use super::*;
use content::{Content, Data, FILES, HTML};
use hash::sha256;
use std::{collections::BTreeMap, fs, path::PathBuf, sync::Arc, time::Duration};

pub(crate) struct Temp(pub(crate) PathBuf);
impl Temp {
    pub(crate) fn new() -> Self {
        let path = std::env::temp_dir().join(format!("nianlai-store-test-{}", snapshot::stamp()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    pub(crate) fn store(&self) -> Store {
        Store::open(&self.0, sha256).unwrap()
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
fn text(value: &str) -> Arc<Content> {
    Content::text(value, sha256).unwrap()
}
fn event(sequence: u32, observed: Instant) -> CopyEvent {
    CopyEvent {
        time_ms: sequence as u64,
        sequence,
        source_process: "source.exe".into(),
        source_path: r"C:\Apps\source\source.exe".into(),
        owner_process: "owner.exe".into(),
        owner_pid: 7,
        observed,
    }
}
fn rich(value: &str) -> Arc<Content> {
    text(value)
        .merge(
            &Content::new(
                BTreeMap::from([(HTML.into(), Data::Bytes(b"<b>html</b>".as_slice().into()))]),
                sha256,
            )
            .unwrap(),
            sha256,
        )
        .unwrap()
}
fn ingest(store: &Store, content: Arc<Content>, sequence: u32, at: Instant) -> Ingest {
    store
        .ingest(content, event(sequence, at), false, at)
        .unwrap()
}

#[test]
fn create_reopen_and_refuse_future_version_without_touching_file() {
    let temp = Temp::new();
    let store = temp.store();
    assert_eq!(store.report().version, VERSION);
    let c = store.reader().unwrap();
    assert_eq!(
        c.connection()
            .pragma_query_value(None, "journal_mode", |r| r.get::<_, String>(0))
            .unwrap(),
        "wal"
    );
    drop(c);
    drop(store);
    let c = writable(&temp.0.join("history.db")).unwrap();
    c.execute_batch(&format!(
        "PRAGMA user_version={}; PRAGMA wal_checkpoint(TRUNCATE);",
        VERSION + 1
    ))
    .unwrap();
    drop(c);
    let before = fs::read(temp.0.join("history.db")).unwrap();
    assert!(matches!(
        Store::open(&temp.0, sha256),
        Err(Error::NewerSchema {
            found,
            supported: VERSION
        }) if found == VERSION + 1
    ));
    assert_eq!(before, fs::read(temp.0.join("history.db")).unwrap());
}
#[test]
fn rollback_after_formats_keeps_database_cache_and_observation_unchanged() {
    let temp = Temp::new();
    let store = temp.store();
    let at = Instant::now();
    store.inject_after_formats().unwrap();
    assert!(
        store
            .ingest(text("回滚全文"), event(1, at), false, at)
            .is_err()
    );
    assert_eq!(store.cache().total, 0);
    assert_eq!(store.cache().latest_sequence, None);
    let counts = check(&temp.0).unwrap();
    assert_eq!(
        (
            counts.contents,
            counts.formats,
            counts.events,
            counts.indexed
        ),
        (0, 0, 0, 0)
    );
    assert!(
        store
            .reader()
            .unwrap()
            .search("回滚全文")
            .unwrap()
            .items
            .is_empty()
    );
    assert_eq!(ingest(&store, text("回滚全文"), 1, at).outcome, "saved");
    store.inject_after_formats().unwrap();
    assert!(
        store
            .ingest(rich("回滚全文"), event(1, at), false, at)
            .is_err()
    );
    assert_eq!(
        store
            .reader()
            .unwrap()
            .content(1)
            .unwrap()
            .unwrap()
            .formats
            .len(),
        1
    );
    assert_eq!(store.cache().items[0].formats.len(), 1);
    assert_eq!(check(&temp.0).unwrap().events, 1);
}
#[test]
fn dedup_survives_reopen_and_search_covers_beyond_cache() {
    let temp = Temp::new();
    let store = temp.store();
    let at = Instant::now();
    for i in 1..=305 {
        ingest(&store, text(&format!("历史记录-{i:04}")), i, at);
    }
    assert_eq!(store.cache().items.len(), 300);
    assert_eq!(store.cache().total, 305);
    assert_eq!(
        store.reader().unwrap().search("记录-0001").unwrap().items[0].id,
        1
    );
    drop(store);
    let store = temp.store();
    assert_eq!(
        ingest(&store, text("历史记录-0001"), 306, at).outcome,
        "duplicate"
    );
    assert_eq!(store.cache().total, 305);
    assert_eq!(store.cache().items[0].id, 1);
    assert_eq!(store.cache().items[0].copy_count, 2);
    assert_eq!(check(&temp.0).unwrap().events, 306);
}
#[test]
fn filtered_search_and_favorites_cover_the_whole_library() {
    let temp = Temp::new();
    let store = temp.store();
    let at = Instant::now();
    let reader = store.reader().unwrap();
    for i in 1..=301 {
        ingest(&store, text(&format!("内容记录-{i:04}")), i, at);
        store.set_favorite(i as usize, true).unwrap().unwrap();
        if i == 300 {
            assert!(!reader.search("内容").unwrap().has_more);
        }
    }
    let page = reader.search("内容").unwrap();
    assert!(page.has_more);
    assert_eq!(page.items.len(), CACHE_LIMIT);
    // 带上一页最后一条的位置接着取：两页拼起来正好是全部，不重不漏；最近列表（空查询）同理。
    for query in ["内容", ""] {
        let first = reader.search(query).unwrap();
        let last = first.items.last().unwrap();
        let after = SearchFilter {
            after: Some((last.copied_ms as i64, last.sort_order)),
            ..SearchFilter::default()
        };
        let next = reader.search_filtered(query, after).unwrap();
        assert!(!next.has_more);
        let ids: Vec<_> = first
            .items
            .iter()
            .chain(&next.items)
            .map(|row| row.id)
            .collect();
        assert_eq!(ids, (1..=301).rev().collect::<Vec<_>>());
    }
    let favorites = reader.favorites().unwrap();
    assert_eq!(favorites.len(), 301);
    assert_eq!(favorites[0].id, 1);
    let filter = SearchFilter {
        source: Some("SOURCE.exe".into()),
        kind: Some("文本".into()),
        since_ms: Some(1),
        before_ms: Some(3),
        after: None,
    };
    for query in ["", "内容 记录-00"] {
        let found = reader.search_filtered(query, filter.clone()).unwrap();
        assert_eq!(
            found.items.iter().map(|row| row.id).collect::<Vec<_>>(),
            [2, 1]
        );
        assert!(!found.has_more);
    }
    for miss in [
        SearchFilter {
            source: Some("other".into()),
            ..filter.clone()
        },
        SearchFilter {
            kind: Some("图片".into()),
            ..filter.clone()
        },
        SearchFilter {
            since_ms: Some(3),
            ..filter
        },
    ] {
        assert!(reader.search_filtered("", miss).unwrap().items.is_empty());
    }
}

#[test]
fn same_observation_late_merge_collision_and_index_remain_atomic() {
    for same in [true, false] {
        let temp = Temp::new();
        let store = temp.store();
        let at = Instant::now();
        ingest(&store, rich("中文全文原文"), 1, at);
        ingest(&store, text("中文全文原文"), 2, at);
        let before = store.cache().items[0].fingerprint;
        let result = ingest(&store, rich("中文全文原文"), if same { 2 } else { 3 }, at);
        assert_eq!(
            result.outcome,
            if same {
                "merged_same_observation"
            } else {
                "merged_late_formats"
            }
        );
        assert_eq!(store.cache().total, 1);
        assert_eq!(store.cache().items[0].copy_count, 2);
        assert_ne!(store.cache().items[0].fingerprint, before);
        let reader = store.reader().unwrap();
        assert_eq!(reader.search("全文原").unwrap().items.len(), 1);
        assert!(reader.content(1).unwrap().is_none());
        let counts = check(&temp.0).unwrap();
        assert_eq!(
            (
                counts.contents,
                counts.formats,
                counts.events,
                counts.indexed
            ),
            (1, 2, 2, 1)
        );
    }
}
#[test]
fn original_bytes_win_conflicts_and_search_updates_with_new_format() {
    let temp = Temp::new();
    let store = temp.store();
    let at = Instant::now();
    let html = Content::new(
        BTreeMap::from([(HTML.into(), Data::Bytes(b"html".as_slice().into()))]),
        sha256,
    )
    .unwrap();
    ingest(&store, html, 1, at);
    ingest(&store, text("新增可搜索正文"), 1, at);
    assert_eq!(
        store
            .reader()
            .unwrap()
            .search("可搜索")
            .unwrap()
            .items
            .len(),
        1
    );
    ingest(&store, text("不能覆盖旧文"), 1, at);
    let reader = store.reader().unwrap();
    assert_eq!(
        reader.content(1).unwrap().unwrap().text_value().unwrap(),
        "新增可搜索正文"
    );
    assert!(reader.search("不能覆盖").unwrap().items.is_empty());
    assert!(store.cache().items[0].partial);
    assert_eq!(check(&temp.0).unwrap().events, 1);
}
#[test]
fn search_unicode_literals_quotes_and_and_semantics() {
    let temp = Temp::new();
    let store = temp.store();
    let at = Instant::now();
    ingest(
        &store,
        text("订单尾号 AbC-123 https://Example.com/path?id=12345 100% a_b \\\"引号\" 😀 👩‍💻"),
        1,
        at,
    );
    let reader = store.reader().unwrap();
    for (query, mode) in [
        ("订", SearchMode::Substring),
        ("订单", SearchMode::Substring),
        ("订单尾", SearchMode::Index),
        ("aBc", SearchMode::Index),
        ("ExAmPle.COM", SearchMode::Index),
        ("?id=", SearchMode::Index),
        ("12345", SearchMode::Index),
        ("%", SearchMode::Substring),
        ("_", SearchMode::Substring),
        ("\\", SearchMode::Substring),
        ("😀", SearchMode::Substring),
        ("👩‍💻", SearchMode::Index),
        ("\"引号\"", SearchMode::Index),
        ("订 AbC-123", SearchMode::Mixed),
        ("订单尾号\nABC", SearchMode::Index),
    ] {
        let result = reader.search(query).unwrap();
        assert_eq!(result.mode, mode, "{query}");
        assert_eq!(result.items.len(), 1, "{query}");
    }
    assert!(reader.search("订单 不存在").unwrap().items.is_empty());
    assert!(reader.search("NEAR(a b)").unwrap().items.is_empty());
    assert_eq!(reader.search(" \t").unwrap().mode, SearchMode::Recent);
}
#[test]
fn file_lists_and_binary_roundtrip_and_file_names_are_searchable() {
    let temp = Temp::new();
    let store = temp.store();
    let at = Instant::now();
    let original = Content::new(
        BTreeMap::from([
            (
                FILES.into(),
                Data::Files(vec!["C:/资料/项目报告😀.txt".into(), "D:\\x\\A.txt".into()].into()),
            ),
            ("PNG".into(), Data::Bytes(vec![37; 1024 * 1024].into())),
        ]),
        sha256,
    )
    .unwrap();
    ingest(&store, original.clone(), 1, at);
    drop(store);
    let store = temp.store();
    let reader = store.reader().unwrap();
    let loaded = reader.content(1).unwrap().unwrap();
    assert_eq!(loaded.fingerprint, original.fingerprint);
    for (name, format) in &original.formats {
        assert!(loaded.formats[name].data == format.data);
    }
    assert_eq!(reader.search("项目报告").unwrap().items.len(), 1);
}
#[test]
fn late_merge_requires_same_owner_superset_and_one_second() {
    for case in 0..5 {
        let temp = Temp::new();
        let store = temp.store();
        let at = Instant::now();
        ingest(&store, text("原文"), 1, at);
        let mut event = event(
            2,
            at + Duration::from_millis(if case == 0 { 1001 } else { 1000 }),
        );
        if case == 1 {
            event.owner_pid = 8;
        }
        if case == 2 {
            event.owner_pid = 0;
        }
        let content = rich(if case == 3 { "新文" } else { "原文" });
        let result = store.ingest(content, event, false, at).unwrap();
        assert_eq!(
            result.outcome,
            if case == 4 {
                "merged_late_formats"
            } else {
                "saved"
            }
        );
    }
}
#[test]
fn converted_paste_checks_the_record_but_registers_the_written_text_as_echo() {
    let temp = Temp::new();
    let store = temp.store();
    let at = Instant::now();
    let original = text("原文");
    ingest(&store, original.clone(), 1, at);
    let written = text(r"C:\a.txt");
    assert!(
        !store
            .before_write(1, written.fingerprint, written.fingerprint, at)
            .unwrap()
    );
    assert!(
        store
            .before_write(1, original.fingerprint, written.fingerprint, at)
            .unwrap()
    );
    assert_eq!(
        store
            .ingest(written, event(2, at), false, at)
            .unwrap()
            .reason,
        Some("own_echo")
    );
}
#[test]
fn echo_expiry_stale_wrap_skips_and_reuse_preserve_events() {
    let temp = Temp::new();
    let store = temp.store();
    let at = Instant::now();
    let content = text("测试");
    ingest(&store, content.clone(), u32::MAX - 1, at);
    assert!(
        store
            .before_write(1, content.fingerprint, content.fingerprint, at)
            .unwrap()
    );
    assert!(
        !store
            .before_write(999, content.fingerprint, content.fingerprint, at)
            .unwrap()
    );
    assert_eq!(
        store
            .ingest(
                content.clone(),
                event(u32::MAX, at),
                false,
                at + Duration::from_millis(4999)
            )
            .unwrap()
            .reason,
        Some("own_echo")
    );
    assert_eq!(
        store
            .ingest(content, event(0, at), false, at + Duration::from_secs(5))
            .unwrap()
            .outcome,
        "duplicate"
    );
    assert_eq!(ingest(&store, text("旧"), u32::MAX, at).outcome, "stale");
    store.skipped_sequence(1).unwrap();
    assert_eq!(ingest(&store, rich("另一段"), 2, at).outcome, "saved");
    store.reuse(1, 100).unwrap();
    assert_eq!(store.cache().items[0].id, 1);
    assert_eq!(check(&temp.0).unwrap().events, 3);
    drop(store);
    let store = temp.store();
    assert_eq!(store.cache().items[0].id, 1);
}
#[test]
fn snapshots_online_retention_restore_lock_and_corruption_rejection() {
    let temp = Temp::new();
    let store = temp.store();
    let at = Instant::now();
    ingest(&store, text("快照完整内容"), 1, at);
    assert!(snapshot_due(&temp.0).unwrap());
    let mut report = snapshot(&temp.0).unwrap();
    assert!(!snapshot_due(&temp.0).unwrap());
    assert!(matches!(restore(&temp.0, &report.file), Err(Error::Busy)));
    for _ in 0..7 {
        report = snapshot(&temp.0).unwrap();
    }
    assert_eq!(report.retained, 7);
    assert_eq!(report.deleted, 1);
    ingest(&store, text("快照后新增"), 2, at);
    drop(store);
    let guard = application_guard(&temp.0).unwrap();
    assert!(matches!(restore(&temp.0, &report.file), Err(Error::Busy)));
    drop(guard);
    let db = temp.0.join("history.db");
    let before = fs::read(&db).unwrap();
    let bad = temp.0.join("broken.db");
    fs::write(&bad, b"broken snapshot").unwrap();
    assert!(restore(&temp.0, &bad).is_err());
    assert_eq!(fs::read(&db).unwrap(), before);
    let backup = restore(&temp.0, &report.file).unwrap();
    assert_eq!(fs::read(backup).unwrap(), before);
    assert_eq!(check(&temp.0).unwrap().contents, 1);
}
#[test]
fn snapshot_reasons_listing_and_size_retention() {
    let temp = Temp::new();
    let store = temp.store();
    ingest(&store, text("快照列表"), 1, Instant::now());
    // 没有任何快照：先拍每日快照，不算升级。
    assert_eq!(
        snapshot_reason(&temp.0, "1.0").unwrap(),
        Some(Reason::Daily)
    );
    let first = snapshot_with(
        &temp.0,
        Reason::Daily,
        Some(Retention::default()),
        Some("1.0"),
    )
    .unwrap();
    assert_eq!(snapshot_reason(&temp.0, "1.0").unwrap(), None);
    assert_eq!(
        snapshot_reason(&temp.0, "1.1").unwrap(),
        Some(Reason::Upgrade)
    );
    snapshot_with(
        &temp.0,
        Reason::Upgrade,
        Some(Retention::default()),
        Some("1.1"),
    )
    .unwrap();
    assert_eq!(snapshot_reason(&temp.0, "1.1").unwrap(), None);
    // 不轮换的快照不删旧文件。
    let tight = Retention {
        keep: 1,
        max_bytes: u64::MAX,
    };
    let kept = snapshot_with(&temp.0, Reason::BeforeRestore, None, None).unwrap();
    assert_eq!((kept.retained, kept.deleted), (3, 0));
    let list = list_snapshots(&temp.0).unwrap();
    assert_eq!(
        list.iter().map(|s| s.reason).collect::<Vec<_>>(),
        [
            Some(Reason::BeforeRestore),
            Some(Reason::Upgrade),
            Some(Reason::Daily)
        ]
    );
    assert!(list.iter().all(|s| s.bytes > 0 && s.created_ms > 0));
    let name = first.file.file_name().unwrap().to_str().unwrap();
    assert_eq!(snapshot_file(&temp.0, name), Some(first.file.clone()));
    assert_eq!(snapshot_file(&temp.0, "../history.db"), None);
    // 总大小上限比一份还小：只留最新的一份。
    fs::write(temp.0.join("snapshots").join("history-x.pending"), b"half").unwrap();
    let report = snapshot_with(
        &temp.0,
        Reason::Manual,
        Some(Retention {
            keep: 7,
            max_bytes: 2,
        }),
        None,
    )
    .unwrap();
    assert_eq!((report.retained, report.deleted), (1, 3));
    assert_eq!(
        list_snapshots(&temp.0).unwrap()[0].reason,
        Some(Reason::Manual)
    );
    assert!(!temp.0.join("snapshots").join("history-x.pending").exists());
    let report = snapshot_with(&temp.0, Reason::Daily, Some(tight), None).unwrap();
    assert_eq!((report.retained, report.deleted), (1, 1));
    // 旧版本没有原因后缀的文件名照样列出。
    fs::copy(
        &report.file,
        temp.0
            .join("snapshots")
            .join("history-20200101-000000-000-1-0.db"),
    )
    .unwrap();
    assert_eq!(list_snapshots(&temp.0).unwrap().len(), 2);
    assert!(
        list_snapshots(&temp.0)
            .unwrap()
            .iter()
            .any(|s| s.reason.is_none())
    );
    validate_snapshot(&report.file).unwrap();
    drop(store);
}
#[test]
fn malformed_fts_is_rejected_without_modifying_original_database() {
    let temp = Temp::new();
    let store = temp.store();
    ingest(&store, text("全文索引校验"), 1, Instant::now());
    let report = snapshot(&temp.0).unwrap();
    drop(store);
    let c = writable(&report.file).unwrap();
    c.execute("INSERT INTO search_index(search_index,rowid,search_text) VALUES('delete',1,'全文索引校验')",[]).unwrap();
    drop(c);
    let before = fs::read(temp.0.join("history.db")).unwrap();
    assert!(restore(&temp.0, &report.file).is_err());
    assert_eq!(fs::read(temp.0.join("history.db")).unwrap(), before);
}
#[test]
fn portable_sha256_matches_standard_vectors() {
    for (bytes, expected) in [
        (
            b"".as_slice(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        ),
        (
            b"abc".as_slice(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        ),
        (
            b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq".as_slice(),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1",
        ),
    ] {
        let actual: String = sha256(bytes)
            .unwrap()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(actual, expected);
    }
}

#[test]
fn equal_timestamps_reuse_and_new_copies_keep_committed_order_after_restart() {
    let temp = Temp::new();
    let store = temp.store();
    let at = Instant::now();
    for sequence in 1..=2 {
        let mut e = event(sequence, at);
        e.time_ms = 10;
        store
            .ingest(text(&sequence.to_string()), e, false, at)
            .unwrap();
    }
    store.reuse(1, 10).unwrap();
    assert_eq!(store.cache().items[0].id, 1);
    assert_eq!(store.reader().unwrap().search("").unwrap().items[0].id, 1);
    drop(store);
    let store = temp.store();
    assert_eq!(store.cache().items[0].id, 1);
    let mut e = event(3, at);
    e.time_ms = 10;
    store.ingest(text("2"), e, false, at).unwrap();
    assert_eq!(store.cache().items[0].id, 2);
    assert_eq!(check(&temp.0).unwrap().events, 3);
}

#[test]
fn samples_dedup_without_advancing_the_real_observation_and_readers_see_commits() {
    let temp = Temp::new();
    let store = temp.store();
    let at = Instant::now();
    for _ in 0..2 {
        for i in 0..50 {
            store
                .seed(text(&format!("示例内容-{i}")), event(0, at))
                .unwrap();
        }
    }
    assert_eq!(store.cache().total, 50);
    assert_eq!(store.latest_sequence(), None);
    let reader = store.reader().unwrap();
    let writer = store.clone();
    let thread = std::thread::spawn(move || {
        for i in 0..30 {
            ingest(&writer, text(&format!("并发提交-{i}")), i, at);
        }
    });
    let shot = snapshot(&temp.0).unwrap();
    while !thread.is_finished() {
        reader.search("并发提交").unwrap();
    }
    thread.join().unwrap();
    assert_eq!(reader.search("并发提交").unwrap().items.len(), 30);
    let counts = validate_snapshot(&shot.file).unwrap();
    assert!((50..=80).contains(&counts.contents));
    check(&temp.0).unwrap();
}

// A12：去重合并后每一次复制事件都保留，且内容移到历史最前；同次观察后到的格式不新增事件。
#[test]
fn dedup_keeps_every_event_moves_content_to_front_and_reuse_keeps_order() {
    let temp = Temp::new();
    let store = temp.store();
    let at = Instant::now();
    for i in 1..=5 {
        ingest(&store, text(&format!("第{i}条")), i, at);
    }
    // 再复制第 1 条（duplicate）：追加事件、前移到最前，总记录数不变。
    let result = ingest(&store, text("第1条"), 6, at);
    assert_eq!(result.outcome, "duplicate");
    assert_eq!(store.cache().total, 5);
    assert_eq!(store.cache().items[0].preview, "第1条");
    assert_eq!(store.cache().items[0].copy_count, 2);
    // 粘贴复用（reuse）也前移，但不追加事件。
    store.reuse(3, 700).unwrap();
    assert_eq!(store.cache().items[0].preview, "第3条");
    assert_eq!(store.cache().items[0].copy_count, 1);
    // 再次复制第 3 条仍走 duplicate；随后补齐的富文本格式合并进原记录，不新增事件。
    assert_eq!(ingest(&store, text("第3条"), 7, at).outcome, "duplicate");
    assert_eq!(
        ingest(&store, rich("第3条"), 8, at).outcome,
        "merged_late_formats"
    );
    let counts = check(&temp.0).unwrap();
    assert_eq!(counts.events, 7);
    // 事件明细：每条内容的事件数与内容表一致。
    let c = writable(&temp.0.join("history.db")).unwrap();
    let mismatch: usize = c
        .query_row(
            "SELECT count(*) FROM contents WHERE copy_count!=(SELECT count(*) FROM copy_events WHERE content_id=contents.id)",
            [],
            |r| schema::number(r, 0),
        )
        .unwrap();
    assert_eq!(mismatch, 0);
}

// A06：来源应用行随事件写入并被列表引用；同进程同路径只建一行，最近一次复制决定列表来源。
#[test]
#[cfg(windows)]
fn source_apps_upsert_with_events_and_lists_latest_source() {
    let temp = Temp::new();
    let store = temp.store();
    let at = Instant::now();
    let mut first = event(1, at);
    first.source_process = "app.exe".into();
    first.source_path = r"C:\Tools\app.exe".into();
    store.ingest(text("来自 app"), first, false, at).unwrap();
    let mut second = event(2, at);
    second.source_process = "app.exe".into();
    second.source_path = r"C:\Tools\app.exe".into();
    store
        .ingest(text("再次来自 app"), second, false, at)
        .unwrap();
    // 拿不到路径的进程只记进程名，是另一行（显示名退回进程名）。
    let mut third = event(3, at);
    third.source_process = "app.exe".into();
    third.source_path = String::new();
    store.ingest(text("无路径来源"), third, false, at).unwrap();
    let reader = store.reader().unwrap();
    assert_eq!(reader.counts().unwrap().source_apps, 2);
    let c = writable(&temp.0.join("history.db")).unwrap();
    let rows: Vec<(String, String, String)> = c
        .prepare("SELECT process_name,exe_path,display_name FROM source_apps ORDER BY exe_path")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(
        rows,
        vec![
            ("app.exe".into(), String::new(), "app.exe".into()),
            ("app.exe".into(), r"C:\Tools\app.exe".into(), "app".into()),
        ]
    );
    // 每条内容引用最近一次复制的事件来源：最新记录来自无路径事件，显示名退回进程名。
    assert_eq!(store.cache().items[0].preview, "无路径来源");
    assert_eq!(
        store.cache().items[0].source_name.as_deref(),
        Some("app.exe")
    );
    let missing: usize = c
        .query_row(
            "SELECT count(*) FROM copy_events WHERE source_app_id IS NULL",
            [],
            |r| schema::number(r, 0),
        )
        .unwrap();
    assert_eq!(missing, 0);
    check(&temp.0).unwrap();
}

// E01/B03：收藏的增删、顺序稳定；再次复制、搜索、粘贴复用都不改变收藏顺序。
#[test]
fn favorites_are_stable_ordered_and_survive_copies_search_and_reuse() {
    let temp = Temp::new();
    let store = temp.store();
    let at = Instant::now();
    for i in 1..=4 {
        ingest(&store, text(&format!("内容{i}")), i, at);
    }
    // 收藏 2、4、1（顺序即收藏顺序）。
    store.set_favorite(2, true).unwrap().unwrap();
    store.set_favorite(4, true).unwrap().unwrap();
    store.set_favorite(1, true).unwrap().unwrap();
    let order = |store: &Store| {
        store
            .reader()
            .unwrap()
            .favorites()
            .unwrap()
            .into_iter()
            .map(|item| item.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(order(&store), vec![2, 4, 1]);
    // 再次复制被收藏的内容、搜索、粘贴复用之后顺序不变。
    ingest(&store, text("内容1"), 5, at);
    store.reader().unwrap().search("内容").unwrap();
    store.reuse(4, 600).unwrap();
    assert_eq!(order(&store), vec![2, 4, 1]);
    // 列表项带着收藏状态。
    let listed: Vec<(usize, bool, Option<u64>)> = store
        .cache()
        .items
        .iter()
        .map(|item| (item.id, item.favorite, item.favorite_position))
        .collect();
    assert!(listed.contains(&(2, true, Some(1))));
    assert!(listed.contains(&(4, true, Some(2))));
    assert!(listed.contains(&(1, true, Some(3))));
    assert!(listed.contains(&(3, false, None)));
    // 取消收藏后从列表消失；再收藏排到最后（顺序稳定但不复活旧位置）。
    store.set_favorite(2, false).unwrap().unwrap();
    assert_eq!(order(&store), vec![4, 1]);
    store.set_favorite(2, true).unwrap().unwrap();
    assert_eq!(order(&store), vec![4, 1, 2]);
    // 收藏不存在的内容返回 None。
    assert!(store.set_favorite(999, true).unwrap().is_none());
    check(&temp.0).unwrap();
}

// B03：补齐合并撞上被收藏的重复内容时保留收藏行；外键兜底，被收藏的内容行不能直接物理删除。
#[test]
fn merges_keep_the_favorite_and_favorites_block_physical_delete() {
    let temp = Temp::new();
    let store = temp.store();
    let at = Instant::now();
    ingest(&store, rich("收藏后补齐合并"), 1, at);
    store.set_favorite(1, true).unwrap().unwrap();

    // 已有一条未收藏的纯文本记录；补齐成富文本后与“收藏后补齐合并”同指纹，必须并成一行。
    ingest(&store, text("收藏后补齐合并"), 2, at);
    assert_eq!(
        ingest(&store, rich("收藏后补齐合并"), 3, at).outcome,
        "merged_late_formats"
    );
    let counts = check(&temp.0).unwrap();
    assert_eq!(counts.contents, 1);
    assert_eq!(counts.favorites, 1);
    // 收藏仍在，且指向合并后保留的那一行。
    let favorites = store.reader().unwrap().favorites().unwrap();
    assert_eq!(favorites.len(), 1);
    assert_eq!(favorites[0].preview, "收藏后补齐合并");
    assert!(favorites[0].favorite);
    // 外键兜底：直接删被收藏的内容行会被数据库拒绝。
    let c = writable(&temp.0.join("history.db")).unwrap();
    c.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
    let id: i64 = c
        .query_row("SELECT content_id FROM favorites", [], |r| r.get(0))
        .unwrap();
    assert!(c.execute("DELETE FROM contents WHERE id=?1", [id]).is_err());
}

// A06：后台刷新只改显示名和图标引用，不动事件与指纹。
#[test]
fn refresh_source_app_updates_display_and_icon_reference_only() {
    let temp = Temp::new();
    let store = temp.store();
    let at = Instant::now();
    let mut event = event(1, at);
    event.source_process = "app.exe".into();
    event.source_path = r"C:\Tools\app.exe".into();
    store
        .ingest(text("有来源的记录"), event, false, at)
        .unwrap();
    let app = store
        .reader()
        .unwrap()
        .source_app_by_path(r"C:\Tools\app.exe")
        .unwrap()
        .unwrap();
    store
        .refresh_source_app(
            app.id,
            "工具盒".into(),
            "abc123".into(),
            "abc123.png".into(),
        )
        .unwrap();
    let item = &store.cache().items[0];
    assert_eq!(item.source_name.as_deref(), Some("工具盒"));
    assert_eq!(item.icon_file.as_deref(), Some("abc123.png"));
    let counts = check(&temp.0).unwrap();
    assert_eq!((counts.events, counts.source_apps), (1, 1));
}

// 面板 Delete（B12）：先进回收站，列表、搜索、收藏里都看不到；能恢复回原位；再复制同样内容也会回来。
// 物理删除连带正文、格式、搜索索引和收藏行；计数只保留匿名事件时间。
#[test]
fn delete_moves_to_trash_then_restore_revive_and_purge() {
    let temp = Temp::new();
    let store = temp.store();
    let at = Instant::now();
    for i in 1..=4 {
        ingest(&store, text(&format!("删除测试{i}")), i, at);
    }
    store.set_favorite(3, true).unwrap().unwrap();
    // 收藏的也能删（界面先确认），恢复后仍是收藏。
    assert!(store.delete(3).unwrap());
    std::thread::sleep(std::time::Duration::from_millis(20));
    assert!(store.delete(2).unwrap());
    assert!(!store.delete(2).unwrap());
    assert!(!store.delete(99).unwrap());
    let cache = store.cache();
    assert_eq!(cache.total, 2);
    assert!(cache.items.iter().all(|item| item.id != 2 && item.id != 3));
    let reader = store.reader().unwrap();
    assert!(reader.favorites().unwrap().is_empty());
    assert!(reader.content(2).unwrap().is_some(), "回收站里的内容还在");
    let found = |reader: &Reader| -> Vec<usize> {
        let mut ids: Vec<usize> = reader
            .search("删除测试")
            .unwrap()
            .items
            .into_iter()
            .map(|item| item.id)
            .collect();
        ids.sort_unstable();
        ids
    };
    assert_eq!(found(&reader), [1, 4]);
    assert_eq!(found(&reader), {
        let mut ids: Vec<usize> = reader.recent().unwrap().iter().map(|i| i.id).collect();
        ids.sort_unstable();
        ids
    });
    let trash = reader.trash().unwrap();
    assert_eq!(
        trash.iter().map(|(item, _)| item.id).collect::<Vec<_>>(),
        [2, 3]
    );
    assert!(trash.iter().all(|(_, at)| *at > 0));
    assert!(trash[0].1 > trash[1].1);
    assert!(trash[1].0.favorite);

    // 恢复：回到原来的位置，收藏还在。
    let restored = store.restore(3).unwrap().unwrap();
    assert!(restored.favorite);
    assert!(store.restore(3).unwrap().is_none());
    assert_eq!(store.cache().total, 3);
    assert_eq!(
        store.cache().items.iter().map(|i| i.id).collect::<Vec<_>>(),
        [4, 3, 1]
    );
    // 回收站里的内容再被复制：回到列表，复制次数累加。
    let again = ingest(&store, text("删除测试2"), 5, at);
    assert_eq!((again.outcome, again.record_id), ("duplicate", Some(2)));
    assert_eq!(store.cache().total, 4);
    assert!(store.reader().unwrap().trash().unwrap().is_empty());

    // 物理删除：指定条目，或按删除时间清掉过期的；不在回收站里的不动。
    store.delete(3).unwrap();
    store.delete(1).unwrap();
    assert_eq!(store.purge(Some(vec![3, 4]), 0).unwrap(), 1);
    assert_eq!(store.purge(None, 0).unwrap(), 0, "删除时间不早于 0");
    assert_eq!(store.purge(None, u64::MAX).unwrap(), 1);
    let counts = check(&temp.0).unwrap();
    assert_eq!(
        (counts.contents, counts.trashed, counts.favorites),
        (2, 0, 0)
    );
    let c = writable(&temp.0.join("history.db")).unwrap();
    let orphans: usize = c
        .query_row(
            "SELECT (SELECT count(*) FROM copy_events WHERE content_id IN (1,3))+(SELECT count(*) FROM formats WHERE content_id IN (1,3))",
            [],
            |r| schema::number(r, 0),
        )
        .unwrap();
    assert_eq!(orphans, 0);
    assert_eq!(ingest(&store, text("删除测试3"), 6, at).outcome, "saved");
    drop(store);
    // 重新打开：列表总数不含回收站。
    store_reopen_total(&temp, 3);
}
fn store_reopen_total(temp: &Temp, expected: usize) {
    let store = temp.store();
    store.delete(store.cache().items[0].id).unwrap();
    drop(store);
    assert_eq!(temp.store().cache().total, expected - 1);
}

#[test]
fn storage_usage_file_lists_images_bulk_trash_and_compact() {
    let temp = Temp::new();
    let store = temp.store();
    let at = Instant::now();
    let files = |paths: &[&str]| {
        Content::new(
            BTreeMap::from([(
                FILES.into(),
                Data::Files(
                    paths
                        .iter()
                        .map(|p| p.to_string())
                        .collect::<Vec<_>>()
                        .into(),
                ),
            )]),
            sha256,
        )
        .unwrap()
    };
    let image = |fill: u8, size: usize| {
        Content::new(
            BTreeMap::from([("PNG".into(), Data::Bytes(vec![fill; size].into()))]),
            sha256,
        )
        .unwrap()
    };
    ingest(&store, text("普通文本"), 1, at);
    ingest(&store, files(&["C:\\a.txt", "C:\\b.txt"]), 2, at);
    ingest(&store, image(1, 300_000), 3, at);
    ingest(&store, image(2, 100_000), 4, at);
    ingest(&store, files(&["D:\\c.txt"]), 5, at);
    store.set_favorite(4, true).unwrap().unwrap();
    store.set_favorite(5, true).unwrap().unwrap();

    let reader = store.reader().unwrap();
    let lists = reader.file_lists(None).unwrap();
    assert_eq!(lists.len(), 2);
    assert_eq!(lists[0].id, 2);
    assert_eq!(lists[0].paths, ["C:\\a.txt", "C:\\b.txt"]);
    assert!(!lists[0].favorite && lists[1].favorite);
    // 按 id 过滤的结果等于全量结果里挑出这些 id（含重复、不存在和非文件条目的 id）。
    for pick in [vec![2], vec![5, 2, 2], vec![1, 3, 99], vec![], vec![2, 5]] {
        let expected: Vec<_> = lists.iter().filter(|l| pick.contains(&l.id)).collect();
        let got = reader.file_lists(Some(&pick)).unwrap();
        assert_eq!(got.len(), expected.len(), "{pick:?}");
        for (got, expected) in got.iter().zip(expected) {
            assert_eq!(
                (got.id, got.favorite, &got.paths),
                (expected.id, expected.favorite, &expected.paths)
            );
        }
    }
    // 超过一批的 id 列表也要分批查全。
    let many: Vec<usize> = (0..1200).collect();
    assert_eq!(reader.file_lists(Some(&many)).unwrap().len(), lists.len());

    let usage = reader.usage().unwrap();
    let image_usage = usage.kinds.iter().find(|k| k.kind == "图片").unwrap();
    assert_eq!(image_usage.count, 2);
    assert!(image_usage.bytes >= 400_000);
    assert_eq!(usage.trashed_count, 0);

    // 按大小从大到小，收藏的也在（界面上不让选）；时间筛选取不到未来以前的就为空。
    let images: Vec<usize> = reader.images(None).unwrap().iter().map(|i| i.id).collect();
    assert_eq!(images, [3, 4]);
    assert!(reader.images(Some(0)).unwrap().is_empty());

    // 批量清理跳过收藏、重复和不存在的。
    let moved = store.trash_many(vec![2, 3, 4, 5, 3, 99]).unwrap();
    assert_eq!(moved, [2, 3]);
    assert_eq!(store.cache().total, 3);
    let reader = store.reader().unwrap();
    assert_eq!(
        reader.file_lists(None).unwrap().len(),
        1,
        "回收站里的不再检查"
    );
    let usage = reader.usage().unwrap();
    assert_eq!(usage.trashed_count, 2);
    assert!(usage.trashed_bytes >= 300_000);

    // 图片正文在文件里，不占库的页（v5）。
    assert_eq!(blobs::usage(&temp.0).0, 2);
    // 彻底删除后空出来的页可以压缩回收。
    let big = ingest(&store, text(&"大".repeat(200_000)), 6, at)
        .record_id
        .unwrap();
    assert_eq!(store.trash_many(vec![big]).unwrap(), [big]);
    store.purge(None, u64::MAX).unwrap();
    assert!(store.reader().unwrap().usage().unwrap().reclaimable_bytes > 0);
    store.compact().unwrap();
    assert_eq!(
        store.reader().unwrap().usage().unwrap().reclaimable_bytes,
        0
    );
    assert_eq!(store.cache().total, 3);
}

// E03/E04：重排只在未删除收藏现有的槽位里置换；回收站里的收藏保持原位；出错不改动。
#[test]
fn reorder_favorites_permutes_live_slots_and_rejects_bad_input() {
    let temp = Temp::new();
    let store = temp.store();
    let at = Instant::now();
    for i in 1..=4 {
        ingest(&store, text(&format!("内容{i}")), i, at);
    }
    for id in [1, 2, 3, 4] {
        store.set_favorite(id, true).unwrap().unwrap();
    }
    // 2 进回收站，占着槽位 2。
    assert!(store.delete(2).unwrap());
    let positions = |store: &Store| {
        let tx = store.reader().unwrap();
        tx.favorites()
            .unwrap()
            .into_iter()
            .map(|item| (item.id, item.favorite_position.unwrap()))
            .collect::<Vec<_>>()
    };
    assert_eq!(positions(&store), vec![(1, 1), (3, 3), (4, 4)]);
    let items = store.reorder_favorites(&[4, 1, 3]).unwrap();
    assert_eq!(
        items
            .iter()
            .map(|i| (i.id, i.favorite_position.unwrap()))
            .collect::<Vec<_>>(),
        vec![(4, 1), (1, 3), (3, 4)]
    );
    assert_eq!(positions(&store), vec![(4, 1), (1, 3), (3, 4)]);
    // 恢复后 2 仍在槽位 2。
    store.restore(2).unwrap();
    assert_eq!(
        store
            .reader()
            .unwrap()
            .favorites()
            .unwrap()
            .iter()
            .map(|i| i.id)
            .collect::<Vec<_>>(),
        vec![4, 2, 1, 3]
    );
    // 缓存里的收藏顺序也同步。
    assert!(
        store
            .cache()
            .items
            .iter()
            .any(|i| i.id == 4 && i.favorite_position == Some(1))
    );
    // 错误：重复、非收藏、缺项、多项；都不改变任何东西。
    let before = positions(&store);
    for bad in [
        vec![4, 4, 1, 3],
        vec![4, 2, 1, 99],
        vec![4, 2, 1],
        vec![4, 2, 1, 3, 3],
        vec![],
    ] {
        assert!(store.reorder_favorites(&bad).is_err(), "{bad:?}");
        assert_eq!(positions(&store), before);
    }
    check(&temp.0).unwrap();
}

// E03/E04：标题与备注的清理、上限、非收藏报错，以及 C09 搜索覆盖标题 / 备注。
#[test]
fn favorite_labels_are_cleaned_limited_and_searchable() {
    let temp = Temp::new();
    let store = temp.store();
    let at = Instant::now();
    ingest(&store, text("alpha 正文"), 1, at);
    ingest(&store, text("beta 正文"), 2, at);
    ingest(&store, text("gamma 正文"), 3, at);
    store.set_favorite(1, true).unwrap().unwrap();
    store.set_favorite(2, true).unwrap().unwrap();
    // 不是收藏：报错。
    assert!(store.set_favorite_label(3, "x", "y").is_err());
    let item = store
        .set_favorite_label(1, "  第一行\r\n第二行  ", "\n 备注一\n备注二 \n")
        .unwrap();
    assert_eq!(item.title, "第一行  第二行");
    assert_eq!(item.note, "备注一\n备注二");
    // 缓存同步，且 favorites() 带出标题与备注。
    let cached = store.cache().items.iter().find(|i| i.id == 1).cloned();
    assert_eq!(cached.unwrap().title, "第一行  第二行");
    assert_eq!(
        store.reader().unwrap().favorites().unwrap()[0].note,
        "备注一\n备注二"
    );
    // 上限按字符数。
    let item = store
        .set_favorite_label(1, &"题".repeat(300), &"注".repeat(3000))
        .unwrap();
    assert_eq!(item.title.chars().count(), 200);
    assert_eq!(item.note.chars().count(), 2000);
    // 搜索：标题 / 备注命中，且大小写不敏感。
    store
        .set_favorite_label(1, "Invoice 发票", "needle 备忘")
        .unwrap();
    store.set_favorite_label(2, "", "").unwrap();
    let reader = store.reader().unwrap();
    let ids = |q: &str| {
        reader
            .search(q)
            .unwrap()
            .items
            .into_iter()
            .map(|i| i.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(ids("invoice"), vec![1]); // 长词，只在标题里
    assert_eq!(ids("NEEDLE"), vec![1]); // 长词，只在备注里
    assert_eq!(ids("发票"), vec![1]); // 短词
    assert_eq!(ids("备忘 alpha"), vec![1]); // 短词（标题）+ 长词（正文）
    assert_eq!(ids("invoice 正文"), vec![1]); // 标题命中 + 正文命中
    assert_eq!(ids("invoice beta"), Vec::<usize>::new());
    // 取消收藏后旧标签不再命中。
    store.set_favorite(1, false).unwrap().unwrap();
    let reader = store.reader().unwrap();
    assert!(reader.search("invoice").unwrap().items.is_empty());
    assert!(reader.search("发票").unwrap().items.is_empty());
    assert_eq!(reader.search("alpha").unwrap().items.len(), 1);
    check(&temp.0).unwrap();
}

#[test]
fn copied_since_counts_full_event_history_and_rejects_overflowing_start() {
    let store = Store::open_memory(sha256, MemoryOptions::unbounded()).unwrap();
    let at = Instant::now();
    let day_start = 1_700_000_000_000;
    let save_at = |value: &str, sequence: u32, time_ms: u64| {
        let mut event = event(sequence, at);
        event.time_ms = time_ms;
        store.ingest(text(value), event, false, at).unwrap()
    };

    save_at("昨天", 1, day_start - 1);
    let repeated = save_at("同内容", 2, day_start);
    assert_eq!(save_at("同内容", 3, day_start + 1).outcome, "duplicate");
    let removed = save_at("删除仍保留当天事件", 4, day_start + 2)
        .record_id
        .unwrap();
    let content = text("同内容");
    assert!(
        store
            .before_write(
                repeated.record_id.unwrap(),
                content.fingerprint,
                content.fingerprint,
                at,
            )
            .unwrap()
    );
    assert_eq!(
        save_at("同内容", 5, day_start + 3).reason,
        Some("own_echo"),
        "被挡下的内容不能新增 copy_events"
    );
    for sequence in 6..=310 {
        save_at(&format!("超过最近列表-{sequence}"), sequence, day_start + 4);
    }
    assert!(store.delete(removed).unwrap());
    assert_eq!(store.cache().items.len(), CACHE_LIMIT);
    assert!(store.cache().total > CACHE_LIMIT);
    assert_eq!(store.copied_since(day_start - 1).unwrap(), 309);
    assert_eq!(store.copied_since(day_start).unwrap(), 308);
    assert_eq!(
        store.copied_since(day_start + 1).unwrap(),
        307,
        "起点本身计入，重复复制分别计一次，删除不倒扣"
    );
    assert_eq!(store.copied_since(i64::MAX as u64 + 1).unwrap(), 0);
    assert_eq!(store.copied_since(u64::MAX).unwrap(), 0);
}

#[test]
fn copied_since_survives_manual_purge_clear_expiry_and_reopen() {
    type AnonymousRow = (Option<i64>, String, String, i64, i64, Option<i64>);
    for mode in 0..3 {
        let temp = Temp::new();
        let store = temp.store();
        let at = Instant::now();
        let mut event = event(1, at);
        event.time_ms = 1_700_000_000_000;
        let id = store
            .ingest(text(&format!("彻底删除-{mode}")), event, false, at)
            .unwrap()
            .record_id
            .unwrap();
        store.set_favorite(id, true).unwrap();
        assert!(store.delete(id).unwrap());
        match mode {
            0 => {
                assert_eq!(store.purge(Some(vec![id]), u64::MAX).unwrap(), 1);
            }
            1 => {
                assert_eq!(store.purge(None, u64::MAX).unwrap(), 1);
            }
            _ => {
                let c = writable(&temp.0.join("history.db")).unwrap();
                c.execute(
                    "UPDATE trash SET deleted_ms=0 WHERE content_id=?1",
                    [id as i64],
                )
                .unwrap();
                drop(c);
                assert_eq!(store.purge(None, 1).unwrap(), 1);
            }
        }
        assert_eq!(store.copied_since(0).unwrap(), 1, "purge 模式 {mode}");
        assert!(store.reader().unwrap().content(id).unwrap().is_none());
        let c = writable(&temp.0.join("history.db")).unwrap();
        let remaining: Vec<i64> = c
            .prepare("SELECT (SELECT count(*) FROM contents),(SELECT count(*) FROM formats),(SELECT count(*) FROM trash),(SELECT count(*) FROM favorites)")
            .unwrap()
            .query_row([], |r| Ok(vec![r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?]))
            .unwrap();
        assert_eq!(remaining, [0, 0, 0, 0], "正文及关联生命周期行仍需删除");
        let anonymous: Vec<AnonymousRow> = c
            .prepare("SELECT content_id,source_process,owner_process,owner_pid,sequence,source_app_id FROM copy_events")
            .unwrap()
            .query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
            })
            .unwrap()
            .collect::<std::result::Result<_, _>>()
            .unwrap();
        assert_eq!(
            anonymous,
            [(None, String::new(), String::new(), 0, 0, None)],
            "只留下匿名计数事实，模式 {mode}"
        );
        drop(c);
        drop(store);
        let reopened = temp.store();
        assert_eq!(reopened.copied_since(0).unwrap(), 1, "重开后模式 {mode}");
    }
}

#[test]
fn copied_since_uses_event_time_index() {
    let temp = Temp::new();
    let _store = temp.store();
    let c = writable(&temp.0.join("history.db")).unwrap();
    let mut statement = c
        .prepare("EXPLAIN QUERY PLAN SELECT count(*) FROM copy_events WHERE time_ms >= ?1")
        .unwrap();
    let details: Vec<String> = statement
        .query_map([0i64], |r| r.get(3))
        .unwrap()
        .collect::<std::result::Result<_, _>>()
        .unwrap();
    assert!(
        details.iter().any(|detail| detail.contains("event_time")),
        "计数查询必须按时间索引缩小扫描范围：{details:?}"
    );
}

// 内存库：同一套表结构、迁移和搜索，只是不落盘。
mod memory {
    use super::*;

    fn open() -> Store {
        Store::open_memory(sha256, MemoryOptions::unbounded()).unwrap()
    }

    #[test]
    fn writes_are_visible_to_readers_and_search_uses_the_same_index() {
        let store = open();
        assert!(store.is_memory());
        assert_eq!(store.report().version, VERSION);
        let at = Instant::now();
        let saved = ingest(&store, text("内存库里的 needle-7731 正文"), 1, at);
        assert_eq!(saved.outcome, "saved");
        // 读连接就是写连接：刚提交的数据马上读得到，不用等任何刷新。
        let reader = store.reader().unwrap();
        assert_eq!(reader.recent().unwrap().len(), 1);
        assert_eq!(reader.counts().unwrap().contents, 1);
        let found = reader.search("needle-7731").unwrap();
        assert_eq!(found.mode, SearchMode::Index);
        assert_eq!(found.items.len(), 1);
        assert_eq!(found.items[0].id, saved.record_id.unwrap());
        assert_eq!(reader.search("ab").unwrap().items.len(), 0);
        assert_eq!(reader.search("正文").unwrap().items.len(), 1);
        assert!(
            reader
                .content(saved.record_id.unwrap())
                .unwrap()
                .is_some_and(|c| c.text_value().unwrap().contains("needle-7731"))
        );
        reader.quick_check().unwrap();
        // 之后再写入，已有的读句柄也能看到。
        ingest(&store, text("第二条 needle-7731"), 2, at);
        assert_eq!(reader.search("needle-7731").unwrap().items.len(), 2);
        assert_eq!(store.cache().total, 2);
    }

    #[test]
    fn two_memory_stores_are_independent() {
        let (left, right) = (open(), open());
        let at = Instant::now();
        ingest(&left, text("只在左边-4417"), 1, at);
        assert_eq!(right.reader().unwrap().recent().unwrap().len(), 0);
        assert!(
            right
                .reader()
                .unwrap()
                .search("只在左边-4417")
                .unwrap()
                .items
                .is_empty()
        );
        ingest(&right, text("只在右边-9082"), 1, at);
        assert!(
            left.reader()
                .unwrap()
                .search("只在右边-9082")
                .unwrap()
                .items
                .is_empty()
        );
        assert_eq!(left.cache().total, 1);
        assert_eq!(right.cache().total, 1);
    }

    #[test]
    fn data_is_gone_after_the_store_is_dropped_and_nothing_touches_disk() {
        let before: Vec<_> = fs::read_dir(std::env::temp_dir())
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.file_name()))
            .filter(|n| n.to_string_lossy().contains("history.db"))
            .collect();
        let store = open();
        ingest(&store, text("关闭后消失-5521"), 1, Instant::now());
        assert_eq!(store.directory(), Path::new(""));
        drop(store);
        let again = open();
        assert_eq!(again.reader().unwrap().counts().unwrap().contents, 0);
        assert!(again.cache().items.is_empty());
        let after: Vec<_> = fs::read_dir(std::env::temp_dir())
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.file_name()))
            .filter(|n| n.to_string_lossy().contains("history.db"))
            .collect();
        assert_eq!(before.len(), after.len());
    }

    #[test]
    fn file_only_operations_are_skipped_or_refused() {
        let store = open();
        store.compact().unwrap();
        assert_eq!(
            store.import_merge("anything").err(),
            Some(Error::Invalid("memory_store"))
        );
        let disk = Temp::new();
        assert!(!disk.store().is_memory());
    }

    #[test]
    fn id_floor_keeps_new_ids_apart_from_disk_ids() {
        let store = Store::open_memory(
            sha256,
            MemoryOptions {
                id_floor: 1 << 52,
                ..MemoryOptions::unbounded()
            },
        )
        .unwrap();
        let at = Instant::now();
        let first = ingest(&store, text("a-编号"), 1, at).record_id.unwrap();
        let second = ingest(&store, text("b-编号"), 2, at).record_id.unwrap();
        assert_eq!((first, second), ((1 << 52) + 1, (1 << 52) + 2));
    }

    #[test]
    fn production_fallback_eviction_preserves_anonymous_copy_times() {
        let store = Store::open_memory(sha256, MemoryOptions::fallback()).unwrap();
        let at = Instant::now();
        let day_start = 1_700_000_000_000;
        let total = CACHE_LIMIT as u32 + 1;
        let mut first_id = 0;
        for sequence in 1..=total {
            let mut event = event(sequence, at);
            event.time_ms = day_start + u64::from(sequence);
            let id = store
                .ingest(text(&format!("生产回退-{sequence}")), event, false, at)
                .unwrap()
                .record_id
                .unwrap();
            if sequence == 1 {
                first_id = id;
            }
        }
        let reader = store.reader().unwrap();
        assert!(reader.content(first_id).unwrap().is_none());
        let counts = reader.counts().unwrap();
        assert_eq!(counts.contents, CACHE_LIMIT);
        assert_eq!(counts.formats, CACHE_LIMIT, "淘汰正文和格式不能复活");
        assert_eq!(store.cache().total, CACHE_LIMIT);
        assert_eq!(store.copied_since(day_start).unwrap(), total as usize);
        assert_eq!(counts.events, total as usize, "只多保留匿名事件时间");
    }

    #[test]
    fn capacity_evicts_the_oldest_unfavorited_and_keeps_favorites() {
        let store = Store::open_memory(
            sha256,
            MemoryOptions {
                max_records: 3,
                ..MemoryOptions::unbounded()
            },
        )
        .unwrap();
        let at = Instant::now();
        let ids: Vec<usize> = (1..=3u32)
            .map(|n| {
                ingest(&store, text(&format!("容量-{n}")), n, at)
                    .record_id
                    .unwrap()
            })
            .collect();
        store.set_favorite(ids[0], true).unwrap().unwrap();
        // 第 4 条进来：最旧的是被收藏的 1，收藏不淘汰，轮到 2。
        let fourth = ingest(&store, text("容量-4"), 4, at).record_id.unwrap();
        let reader = store.reader().unwrap();
        assert!(reader.content(ids[1]).unwrap().is_none());
        assert!(reader.content(ids[0]).unwrap().is_some());
        assert_eq!(store.cache().total, 3);
        assert_eq!(
            store.cache().items.iter().map(|i| i.id).collect::<Vec<_>>(),
            [fourth, ids[2], ids[0]]
        );
        // 回收站不计数、不被淘汰。
        assert!(store.delete(ids[2]).unwrap());
        ingest(&store, text("容量-5"), 5, at);
        ingest(&store, text("容量-6"), 6, at);
        assert_eq!(reader.trash().unwrap().len(), 1);
        assert_eq!(store.cache().total, 3);
    }

    #[test]
    fn oversized_content_is_skipped_without_flushing_history() {
        let store = Store::open_memory(
            sha256,
            MemoryOptions {
                max_bytes: 2,
                ..MemoryOptions::unbounded()
            },
        )
        .unwrap();
        let at = Instant::now();
        let kept = ingest(&store, text("a"), 1, at).record_id.unwrap();
        let skipped = ingest(&store, text("ab"), 2, at);
        assert_eq!(
            (skipped.outcome, skipped.reason),
            ("skipped", Some("capacity"))
        );
        assert!(store.reader().unwrap().content(kept).unwrap().is_some());
        assert_eq!(store.latest_sequence(), Some(2));
    }
}

#[test]
fn reader_connections_are_pooled_reused_and_see_new_writes() {
    let temp = Temp::new();
    let store = temp.store();
    let now = Instant::now();
    ingest(&store, text("第一条 pool"), 1, now);
    let pool = store.pool().clone();
    assert_eq!(pool.idle(), 0);
    let first = store.reader().unwrap();
    first
        .connection()
        .execute_batch("CREATE TEMP TABLE marker(x)")
        .unwrap();
    assert_eq!(first.recent().unwrap().len(), 1);
    drop(first);
    assert_eq!(pool.idle(), 1, "drop 时归还");
    let second = store.reader().unwrap();
    let marked: i64 = second
        .connection()
        .query_row(
            "SELECT count(*) FROM sqlite_temp_master WHERE name='marker'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(marked, 1, "复用同一条连接（临时表标记还在）");
    assert_eq!(pool.idle(), 0);
    assert_eq!(second.recent().unwrap().len(), 1);
    // 复用的连接不带过期快照：写入之后立刻读得到。
    ingest(&store, text("第二条 pool"), 2, now);
    assert_eq!(second.recent().unwrap().len(), 2);
    assert_eq!(second.search("第二条").unwrap().items.len(), 1);
    drop(second);
    let third = store.reader().unwrap();
    assert!(third.connection().is_autocommit());
    assert_eq!(third.search("pool").unwrap().items.len(), 2);
}

#[test]
fn pool_is_capped_and_idle_connections_expire() {
    let temp = Temp::new();
    let store = temp.store();
    let pool = store.pool().clone();
    let readers: Vec<_> = (0..6).map(|_| store.reader().unwrap()).collect();
    drop(readers);
    assert_eq!(pool.idle(), POOL_MAX, "超过上限的直接关闭");
    pool.age_idle(POOL_IDLE + Duration::from_secs(1));
    // 取用时丢弃过期的，新开一条；归还后池里只有它。
    drop(store.reader().unwrap());
    assert_eq!(pool.idle(), 1);
}

#[test]
fn pool_is_cleared_by_compact_and_borrowed_connections_are_not_returned_after() {
    let temp = Temp::new();
    let store = temp.store();
    ingest(&store, text("压缩前"), 1, Instant::now());
    let pool = store.pool().clone();
    drop(store.reader().unwrap());
    let held = store.reader().unwrap();
    drop(store.reader().unwrap());
    assert!(pool.idle() >= 1);
    store.compact().unwrap();
    assert_eq!(pool.idle(), 0, "压缩后池被清空");
    drop(held);
    assert_eq!(pool.idle(), 0, "压缩前借出的连接不再收回");
    assert_eq!(store.reader().unwrap().recent().unwrap().len(), 1);
}

#[test]
fn release_idle_readers_closes_idle_connections_but_not_borrowed_ones() {
    let temp = Temp::new();
    let store = temp.store();
    ingest(&store, text("释放空闲"), 1, Instant::now());
    let pool = store.pool().clone();
    let held = store.reader().unwrap();
    drop(store.reader().unwrap());
    drop(store.reader().unwrap());
    assert!(pool.idle() >= 1);
    store.release_idle_readers();
    assert_eq!(pool.idle(), 0, "空闲连接全部关闭");
    drop(held);
    assert_eq!(pool.idle(), 1, "借出的连接照常归还");
    assert_eq!(store.reader().unwrap().recent().unwrap().len(), 1);
}

#[test]
fn reader_with_an_open_transaction_is_not_returned_to_the_pool() {
    let temp = Temp::new();
    let store = temp.store();
    ingest(&store, text("未结束事务"), 1, Instant::now());
    let pool = store.pool().clone();
    let reader = store.reader().unwrap();
    reader.connection().execute_batch("BEGIN").unwrap();
    assert!(!reader.connection().is_autocommit());
    drop(reader);
    assert_eq!(pool.idle(), 0, "带着事务的连接直接关闭");
    let next = store.reader().unwrap();
    assert!(next.connection().is_autocommit());
}

#[test]
fn pool_is_released_with_the_store_and_memory_store_has_none() {
    let temp = Temp::new();
    let store = temp.store();
    let pool = store.pool().clone();
    drop(store.reader().unwrap());
    assert_eq!(pool.idle(), 1);
    drop(store);
    assert_eq!(pool.idle(), 0, "库关闭时池清空");
    let memory = Store::open_memory(sha256, write::MemoryOptions::fallback()).unwrap();
    assert_eq!(memory.pool().idle(), 0);
    drop(memory.reader().unwrap());
    assert_eq!(memory.pool().idle(), 0, "内存库不走池");
}

#[test]
fn pooled_readers_work_across_threads() {
    let temp = Temp::new();
    let store = temp.store();
    ingest(&store, text("跨线程 pool"), 1, Instant::now());
    let handles: Vec<_> = (0..8)
        .map(|_| {
            let store = store.clone();
            std::thread::spawn(move || {
                for _ in 0..50 {
                    let reader = store.reader().unwrap();
                    assert_eq!(reader.search("跨线程").unwrap().items.len(), 1);
                }
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    assert!(store.pool().idle() <= POOL_MAX);
}

#[test]
fn next_page_seeks_in_the_order_index() {
    let temp = Temp::new();
    let _store = temp.store();
    let c = writable(&temp.0.join("history.db")).unwrap();
    let mut statement = c
        .prepare(
            "EXPLAIN QUERY PLAN SELECT c.id FROM contents c INDEXED BY content_order \
             WHERE (c.sort_ms,c.sort_order) < (CAST(?1 AS INTEGER),CAST(?2 AS INTEGER)) \
             ORDER BY c.sort_ms DESC,c.sort_order DESC LIMIT 301",
        )
        .unwrap();
    let details: Vec<String> = statement
        .query_map(["1", "0"], |r| r.get(3))
        .unwrap()
        .collect::<std::result::Result<_, _>>()
        .unwrap();
    // 翻到很后面也要直接定位到上一页末尾，不能从头扫过前面所有页。
    assert!(
        details
            .iter()
            .any(|detail| detail.starts_with("SEARCH") && detail.contains("content_order")),
        "下一页必须在排序索引里直接定位：{details:?}"
    );
}

// v5：图片正文存成文件。
fn picture(fill: u8, size: usize) -> Arc<Content> {
    Content::new(
        BTreeMap::from([
            ("PNG".into(), Data::Bytes(vec![fill; size].into())),
            (
                "CF_DIBV5".into(),
                Data::Bytes(vec![fill ^ 0xff; size].into()),
            ),
        ]),
        sha256,
    )
    .unwrap()
}
fn format_rows(store: &Store, id: usize) -> Vec<(String, bool, usize)> {
    let reader = store.reader().unwrap();
    reader
        .connection()
        .prepare("SELECT name,external,length(data) FROM formats WHERE content_id=?1 ORDER BY name")
        .unwrap()
        .query_map([id as i64], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? as usize))
        })
        .unwrap()
        .collect::<std::result::Result<_, _>>()
        .unwrap()
}
fn age(path: &Path) {
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(2 * 60 * 60))
        .unwrap();
}

#[test]
fn image_formats_live_in_files_and_read_back_intact() {
    let temp = Temp::new();
    let store = temp.store();
    let at = Instant::now();
    let content = picture(7, 50_000);
    let id = ingest(&store, content.clone(), 1, at).record_id.unwrap();
    ingest(&store, text("文字照旧在库里"), 2, at);
    assert_eq!(
        format_rows(&store, id),
        [("CF_DIBV5".into(), true, 0), ("PNG".into(), true, 0)]
    );
    for format in content.formats.values() {
        assert!(blobs::path(&blobs::images(&temp.0), &format.fingerprint).is_file());
    }
    let read = store.reader().unwrap().content(id).unwrap().unwrap();
    assert_eq!(read.fingerprint, content.fingerprint);
    assert_eq!(read.raw("PNG"), content.raw("PNG"));
    // 同一张图再复制一次：还是一份文件。
    ingest(&store, picture(7, 50_000), 3, at);
    assert_eq!(blobs::usage(&temp.0), (2, 100_000));

    // 文件被改坏或删掉：读这条明确报错，不给半截数据。
    let png = blobs::path(&blobs::images(&temp.0), &content.formats["PNG"].fingerprint);
    fs::write(&png, b"broken").unwrap();
    assert_eq!(
        store.reader().unwrap().content(id).err(),
        Some(Error::Invalid("image_damaged"))
    );
    fs::remove_file(&png).unwrap();
    assert_eq!(
        store.reader().unwrap().content(id).err(),
        Some(Error::Invalid("image_missing"))
    );
    // 再复制同一张图会把丢的文件补回来。
    ingest(&store, picture(7, 50_000), 4, at);
    assert!(store.reader().unwrap().content(id).unwrap().is_some());
}

#[test]
fn memory_store_keeps_images_inline() {
    let store = Store::open_memory(sha256, MemoryOptions::fallback()).unwrap();
    let at = Instant::now();
    let id = ingest(&store, picture(3, 1000), 1, at).record_id.unwrap();
    let read = store.reader().unwrap().content(id).unwrap().unwrap();
    assert_eq!(read.raw("PNG"), Some(&[3u8; 1000][..]));
}

#[test]
fn images_still_in_the_database_move_out_in_batches() {
    let temp = Temp::new();
    let store = temp.store();
    let at = Instant::now();
    let mut ids = Vec::new();
    for fill in 1..=3u8 {
        let content = picture(fill, 2000);
        let id = ingest(&store, content.clone(), fill as u32, at)
            .record_id
            .unwrap();
        ids.push(id);
    }
    // 模拟 v5 之前存下的图：正文放回库里，文件删掉；第二张的正文和指纹对不上。
    {
        let c = writable(&temp.0.join("history.db")).unwrap();
        for (index, id) in ids.iter().enumerate() {
            let fill = index as u8 + 1;
            for (name, data) in [
                ("PNG", vec![fill; 2000]),
                ("CF_DIBV5", vec![fill ^ 0xff; 2000]),
            ] {
                let data = if index == 1 && name == "PNG" {
                    vec![0; 2000]
                } else {
                    data
                };
                c.execute(
                    "UPDATE formats SET external=0,data=?3 WHERE content_id=?1 AND name=?2",
                    rusqlite::params![*id as i64, name, data],
                )
                .unwrap();
            }
        }
    }
    fs::remove_dir_all(blobs::images(&temp.0)).unwrap();
    let mut after = 0;
    let mut moved = 0;
    let mut batches = 0;
    while let (count, Some(last)) = store.externalize(after, 2).unwrap() {
        moved += count;
        after = last;
        batches += 1;
    }
    assert_eq!(
        (moved, batches),
        (5, 2),
        "对不上的那个格式留在库里，不会卡住"
    );
    assert_eq!(
        format_rows(&store, ids[1]),
        [("CF_DIBV5".into(), true, 0), ("PNG".into(), false, 2000)]
    );
    for id in [ids[0], ids[2]] {
        assert!(store.reader().unwrap().content(id).unwrap().is_some());
    }
    assert_eq!(store.externalize(0, 10).unwrap(), (0, Some(ids[1])));
    snapshot::relational_check(&schema::readonly(&temp.0.join("history.db")).unwrap()).unwrap();
}

#[test]
fn garbage_collection_keeps_files_any_restorable_database_needs() {
    let temp = Temp::new();
    let store = temp.store();
    let at = Instant::now();
    let kept = ingest(&store, picture(1, 3000), 1, at).record_id.unwrap();
    let in_snapshot = ingest(&store, picture(2, 3000), 2, at).record_id.unwrap();
    let gone = ingest(&store, picture(3, 3000), 3, at).record_id.unwrap();
    // 第二张只有存档快照还引用；第三张谁也不引用了。
    snapshot::snapshot(&temp.0).unwrap();
    for id in [in_snapshot, gone] {
        assert!(store.delete(id).unwrap());
    }
    store.purge(None, u64::MAX).unwrap();
    // 快照之后才删掉的第三张：把快照里的引用也去掉，模拟它从来没进过快照。
    let snapshot_file = fs::read_dir(temp.0.join("snapshots"))
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.extension().is_some_and(|e| e == "db"))
        .unwrap();
    let gone_format = picture(3, 3000);
    {
        let c = writable(&snapshot_file).unwrap();
        c.execute(
            "DELETE FROM contents WHERE fingerprint=?1",
            [gone_format.fingerprint.as_slice()],
        )
        .unwrap();
    }
    let thumbs = temp.0.join(THUMBS);
    fs::create_dir_all(&thumbs).unwrap();
    let live_thumb = thumbs.join(format!(
        "{}-320.bin",
        hash::hex(&picture(1, 3000).fingerprint)
    ));
    let dead_thumb = thumbs.join(format!("{}-320.bin", hash::hex(&gone_format.fingerprint)));
    fs::write(&live_thumb, b"t").unwrap();
    fs::write(&dead_thumb, b"t").unwrap();

    // 刚写的图片文件在宽限期内，一个都不删；缩略图只看内容还在不在。
    let first = collect_garbage(&temp.0).unwrap();
    assert_eq!((first.images, first.thumbnails), (0, 1));
    for folder in fs::read_dir(blobs::images(&temp.0)).unwrap().flatten() {
        for file in fs::read_dir(folder.path()).unwrap().flatten() {
            age(&file.path());
        }
    }
    let garbage = collect_garbage(&temp.0).unwrap();
    assert_eq!((garbage.images, garbage.thumbnails), (2, 0));
    assert!(live_thumb.is_file() && !dead_thumb.exists());
    for format in gone_format.formats.values() {
        assert!(!blobs::path(&blobs::images(&temp.0), &format.fingerprint).exists());
    }
    assert!(store.reader().unwrap().content(kept).unwrap().is_some());
    for format in picture(2, 3000).formats.values() {
        assert!(blobs::path(&blobs::images(&temp.0), &format.fingerprint).is_file());
    }
    // 有一个库读不出来就什么都不删。
    fs::write(
        temp.0.join("snapshots").join("broken.db"),
        b"not a database",
    )
    .unwrap();
    assert!(collect_garbage(&temp.0).is_err());
}

// 自动清理选哪些：收藏和回收站里的不选也不占名额；三个条件任一满足就选。
#[test]
fn cleanup_candidates_skip_favorites_and_count_from_newest() {
    let temp = Temp::new();
    let store = temp.store();
    let at = Instant::now();
    let ids: Vec<usize> = (1..=6)
        .map(|n| {
            ingest(&store, text(&format!("{n}{}", "x".repeat(99))), n, at)
                .record_id
                .unwrap()
        })
        .collect();
    store.set_favorite(ids[1], true).unwrap().unwrap();
    assert!(store.delete(ids[2]).unwrap());
    let reader = store.reader().unwrap();
    let pick = |before, items, bytes| reader.cleanup_candidates(before, items, bytes).unwrap();
    assert!(pick(None, None, None).is_empty());
    assert_eq!(pick(Some(3), None, None), [ids[0]]);
    assert_eq!(pick(None, Some(2), None), [ids[3], ids[0]]);
    assert_eq!(pick(None, None, Some(450)), [ids[3], ids[0]]);
    assert_eq!(pick(Some(6), Some(1), None), [ids[4], ids[3], ids[0]]);
    assert!(pick(Some(0), Some(100), Some(u64::MAX)).is_empty());
}

fn from_app(sequence: u32, at: Instant, pid: u32) -> CopyEvent {
    CopyEvent {
        owner_process: format!("app{pid}.exe"),
        owner_pid: pid,
        ..event(sequence, at)
    }
}

// 判重键：同一段文字从别的应用复制（附带格式不同、首尾空白不同），历史里只留最新这条。
#[test]
fn same_text_from_another_app_replaces_the_older_copy() {
    let temp = Temp::new();
    let store = temp.store();
    let at = Instant::now();
    store
        .ingest(text("  你好\r\n世界\r\n"), from_app(1, at, 1), false, at)
        .unwrap();
    store.set_favorite(1, true).unwrap();
    for i in 2..=5 {
        store
            .ingest(text(&format!("第{i}条")), from_app(i, at, 1), false, at)
            .unwrap();
    }
    let later = at + Duration::from_secs(5);
    let result = store
        .ingest(rich("你好\n世界"), from_app(6, later, 2), false, later)
        .unwrap();
    assert_eq!(result.outcome, "saved");
    let id = result.record_id.unwrap();
    assert_ne!(id, 1);
    let cache = store.cache();
    assert_eq!(cache.total, 5);
    assert_eq!(cache.items[0].id, id);
    assert_eq!(cache.items[0].kind, "富文本");
    assert_eq!(cache.items[0].copy_count, 2);
    assert!(cache.items[0].favorite, "收藏随合并挪到新的这条");
    assert!(cache.items.iter().all(|item| item.id != 1));
    let reader = store.reader().unwrap();
    assert!(reader.content(1).unwrap().is_none());
    assert_eq!(reader.favorites().unwrap().len(), 1);
    assert_eq!(check(&temp.0).unwrap().events, 6);
    // 只有空白的文字没有判重键，只按完整内容去重。
    store
        .ingest(text(" "), from_app(7, later, 1), false, later)
        .unwrap();
    store
        .ingest(text("\n"), from_app(8, later, 2), false, later)
        .unwrap();
    assert_eq!(store.cache().total, 7);
}

#[test]
fn same_files_or_image_with_other_formats_keep_one_copy() {
    let temp = Temp::new();
    let store = temp.store();
    let at = Instant::now();
    let with = |base: (&str, Data), extra: &[u8]| {
        Content::new(
            BTreeMap::from([
                (base.0.into(), base.1),
                ("Shell IDList Array".into(), Data::Bytes(extra.into())),
            ]),
            sha256,
        )
        .unwrap()
    };
    let files = || (FILES, Data::Files(vec!["C:/资料/a.txt".into()].into()));
    let image = || ("PNG", Data::Bytes(vec![9; 64].into()));
    store
        .ingest(with(files(), b"1"), from_app(1, at, 1), false, at)
        .unwrap();
    store
        .ingest(with(image(), b"1"), from_app(2, at, 1), false, at)
        .unwrap();
    let later = at + Duration::from_secs(5);
    store
        .ingest(with(files(), b"2"), from_app(3, later, 2), false, later)
        .unwrap();
    store
        .ingest(with(image(), b"2"), from_app(4, later, 2), false, later)
        .unwrap();
    let cache = store.cache();
    assert_eq!(cache.total, 2);
    assert_eq!(cache.items[0].kind, "图片");
    assert_eq!(cache.items[1].kind, "文件");
    assert!(cache.items.iter().all(|item| item.copy_count == 2));
}

// 升级前留下的重复（同键多条）不主动清理，下次复制到同样的内容时一起并掉。
#[test]
fn existing_duplicates_are_folded_on_the_next_copy() {
    let temp = Temp::new();
    let store = temp.store();
    let at = Instant::now();
    let c = writable(&temp.0.join("history.db")).unwrap();
    store
        .ingest(text("甲"), from_app(1, at, 1), false, at)
        .unwrap();
    c.execute("UPDATE contents SET dedupe_key=NULL", [])
        .unwrap();
    store
        .ingest(rich(" 甲 "), from_app(2, at, 2), false, at)
        .unwrap();
    // 模拟 v6 迁移的回填：两条都补上键，但还留着两条。
    let rows: Vec<(i64, String)> = c
        .prepare("SELECT id,kind FROM contents")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    for (id, kind) in rows {
        let key = schema::dedupe_key(&c, id, &kind).unwrap().unwrap();
        c.execute(
            "UPDATE contents SET dedupe_key=?2 WHERE id=?1",
            rusqlite::params![id, key.as_slice()],
        )
        .unwrap();
    }
    assert_eq!(store.cache().total, 2);
    let later = at + Duration::from_secs(5);
    let result = store
        .ingest(text("甲"), from_app(3, later, 3), false, later)
        .unwrap();
    assert_eq!(result.outcome, "duplicate");
    let cache = store.cache();
    assert_eq!(cache.total, 1);
    assert_eq!(cache.items[0].id, 1);
    assert_eq!(cache.items[0].copy_count, 3);
    drop(store);
    assert_eq!(temp.store().cache().total, 1);
}

fn copied(store: &Store, content: Arc<Content>, sequence: u32) -> usize {
    let at = Instant::now() + Duration::from_secs(u64::from(sequence) * 5);
    store
        .ingest(content, from_app(sequence, at, sequence), false, at)
        .unwrap()
        .record_id
        .unwrap()
}
fn edited(store: &Store, id: usize, text: &str) -> (Metadata, EditUndo) {
    match store.edit(id, text).unwrap() {
        Edited::Changed(item, undo) => (item, undo),
        _ => panic!("应当改到"),
    }
}

// 编辑：原行改内容，位置、收藏、复制次数不变，富文本变纯文本，搜索跟着变；撤销连格式一起恢复。
#[test]
fn edit_keeps_the_row_and_undo_restores_text_and_formats() {
    for persistent in [true, false] {
        let temp = Temp::new();
        let store = if persistent {
            temp.store()
        } else {
            Store::open_memory(sha256, MemoryOptions::unbounded()).unwrap()
        };
        let id = copied(&store, rich("原来的字"), 1);
        store.set_favorite(id, true).unwrap();
        store.set_favorite_label(id, "标题", "备注").unwrap();
        copied(&store, text("后来的一条"), 2);
        let before = store.reader().unwrap().metadata(id).unwrap().unwrap();
        assert!(matches!(
            store.edit(id, "原来的字").unwrap(),
            Edited::Unchanged(_)
        ));
        let (item, undo) = edited(&store, id, "改过的\n字");
        assert_eq!((item.id, item.kind.as_str()), (id, "文本"));
        assert_eq!(
            (item.copied_ms, item.sort_order, item.copy_count),
            (before.copied_ms, before.sort_order, before.copy_count)
        );
        assert_eq!((item.favorite, item.title.as_str()), (true, "标题"));
        assert_eq!(store.cache().items[1].preview, item.preview);
        assert_eq!(store.cache().total, 2);
        let reader = store.reader().unwrap();
        let newline = if cfg!(windows) { "\r\n" } else { "\n" };
        assert_eq!(
            reader.content(id).unwrap().unwrap().text_value().unwrap(),
            format!("改过的{newline}字")
        );
        assert_eq!(reader.search("改过的").unwrap().items.len(), 1);
        assert!(reader.search("原来的").unwrap().items.is_empty());
        drop(reader);
        // 再复制原文是新的一条；撤销时并回来，仍只有一条。
        copied(&store, text("原来的字"), 3);
        assert_eq!(store.cache().total, 3);
        let restored = store.undo_edit(undo).unwrap().unwrap();
        assert_eq!((restored.id, restored.kind.as_str()), (id, "富文本"));
        assert_eq!(store.cache().total, 2);
        let reader = store.reader().unwrap();
        assert_eq!(
            reader.content(id).unwrap().unwrap().fingerprint,
            rich("原来的字").fingerprint
        );
        assert_eq!(reader.search("原来的").unwrap().items.len(), 1);
        drop(reader);
        if persistent {
            check(&temp.0).unwrap();
        }
    }
}

#[test]
fn edit_into_an_existing_text_folds_and_undo_brings_both_back() {
    let temp = Temp::new();
    let store = temp.store();
    let first = copied(&store, text("甲"), 1);
    let second = copied(&store, rich("乙"), 2);
    copied(&store, rich("乙"), 3);
    store.set_favorite(second, true).unwrap();
    store.set_favorite_label(second, "乙标题", "").unwrap();
    let (item, undo) = edited(&store, first, " 乙 ");
    assert_eq!(store.cache().total, 1);
    assert_eq!((item.copy_count, item.title.as_str()), (3, "乙标题"));
    store.undo_edit(undo).unwrap().unwrap();
    let items = store.cache().items.clone();
    assert_eq!(items.len(), 2);
    assert_eq!(store.cache().total, 2);
    assert_eq!((items[0].preview.as_str(), items[0].copy_count), ("乙", 2));
    assert_eq!(
        (items[0].kind.as_str(), items[0].title.as_str()),
        ("富文本", "乙标题")
    );
    assert_eq!(
        (items[1].id, items[1].copy_count, items[1].favorite),
        (first, 1, false)
    );
    check(&temp.0).unwrap();
}

#[test]
fn edit_refuses_what_it_cannot_change_and_stale_undo_does_nothing() {
    let temp = Temp::new();
    let store = temp.store();
    let id = copied(&store, text("甲"), 1);
    let files = Content::new(
        BTreeMap::from([(FILES.into(), Data::Files(vec!["C:/a.txt".into()].into()))]),
        sha256,
    )
    .unwrap();
    let files = copied(&store, files, 2);
    assert!(matches!(store.edit(files, "x").unwrap(), Edited::Missing));
    assert!(matches!(store.edit(999, "x").unwrap(), Edited::Missing));
    assert_eq!(
        store.edit(id, " \n").err(),
        Some(Error::Invalid("edit_empty"))
    );
    // 改完又复制到同样的内容：不能再退回原文，否则刚复制的就没了。
    let (_, undo) = edited(&store, id, "乙");
    assert_eq!(copied(&store, text("乙"), 3), id);
    assert!(store.undo_edit(undo).unwrap().is_none());
    let (_, undo) = edited(&store, id, "丙");
    assert!(store.delete(id).unwrap());
    assert!(store.undo_edit(undo).unwrap().is_none());
    assert!(matches!(store.edit(id, "x").unwrap(), Edited::Missing));
    check(&temp.0).unwrap();
}
