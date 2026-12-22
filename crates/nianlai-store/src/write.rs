use crate::{
    content::{Content, Data, Fingerprint, Hash, TEXT},
    *,
};
use rusqlite::{OptionalExtension, params};
use std::{
    collections::BTreeMap,
    fs::{File, OpenOptions},
    path::PathBuf,
    sync::{Arc, Mutex, RwLock, mpsc},
    thread::{self, JoinHandle},
    time::Duration,
};

type Job = Box<dyn FnOnce(&mut Writer) + Send>;
struct Inner {
    sender: mpsc::Sender<Option<Job>>,
    thread: Mutex<Option<JoinHandle<()>>>,
    cache: Arc<RwLock<Cache>>,
    stats: Arc<Mutex<Stats>>,
    directory: PathBuf,
    pool: Arc<Pool>,
    memory: bool,
    hash: Hash,
    report: OpenReport,
}
#[derive(Clone)]
pub struct Store(Arc<Inner>);
#[derive(Default)]
struct Stats {
    writes: usize,
    failures: usize,
    micros: BTreeMap<u64, usize>,
}
pub(crate) struct Writer {
    pub(crate) connection: Connection,
    hash: Hash,
    cache: Arc<RwLock<Cache>>,
    stats: Arc<Mutex<Stats>>,
    last: Option<(usize, CopyEvent)>,
    echoes: Vec<(Fingerprint, Instant)>,
    fail_after_formats: bool,
    sort_order: i64,
    // 内存库的容量约束；文件库没有。
    limits: Option<MemoryOptions>,
    // 图片文件目录（v5）；内存库没有，图片照旧存在库里。
    images: Option<PathBuf>,
    _lock: Option<File>,
}

/// 内存库的设置。内存库和文件库走同一套表结构、迁移和搜索索引，只是不落盘。
#[derive(Clone, Copy, Debug)]
pub struct MemoryOptions {
    /// 新内容的编号从它之后开始，用来和磁盘库里的编号错开（界面里残留的旧请求不会取到新内容）。
    pub id_floor: usize,
    /// 列表里最多留几条（回收站和收藏不算在淘汰范围内：收藏不被淘汰，回收站不计数）。
    pub max_records: usize,
    /// 列表里内容总字节数上限；单条超过它直接不记（reason=capacity）。
    pub max_bytes: usize,
}
impl MemoryOptions {
    /// 历史退到内存模式时用的约束：最近 300 条、256 MiB，编号与磁盘库错开。
    pub fn fallback() -> Self {
        Self {
            id_floor: 1 << 52,
            max_records: CACHE_LIMIT,
            max_bytes: 256 * 1024 * 1024,
        }
    }
    /// 不淘汰、不限大小。
    pub fn unbounded() -> Self {
        Self {
            id_floor: 0,
            max_records: usize::MAX,
            max_bytes: usize::MAX,
        }
    }
}

enum Target {
    Disk(PathBuf),
    Memory(MemoryOptions),
}

pub(crate) fn lock(directory: &Path) -> Result<File> {
    lock_named(directory, "history.lock", false)
}
pub(crate) fn lock_named(directory: &Path, name: &str, shared: bool) -> Result<File> {
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(directory.join(name))?;
    if shared {
        lock.lock_shared()?;
    } else {
        lock.try_lock().map_err(|_| Error::Busy)?;
    }
    Ok(lock)
}

impl Store {
    pub fn open(directory: &Path, hash: Hash) -> Result<Self> {
        Self::start(Target::Disk(directory.to_path_buf()), hash)
    }
    /// 开一个内存库：每个 Store 各有一份独立的库，互不可见，丢掉最后一个句柄数据就没了。
    /// 读和写共用写入线程里的那一条连接，所以读到的一定是已提交的最新数据；
    /// 不需要数据目录，也不碰磁盘（没有 WAL、锁文件、迁移前备份）。
    pub fn open_memory(hash: Hash, options: MemoryOptions) -> Result<Self> {
        Self::start(Target::Memory(options), hash)
    }
    fn start(target: Target, hash: Hash) -> Result<Self> {
        let (directory, memory) = match &target {
            Target::Disk(path) => (path.clone(), false),
            Target::Memory(_) => (PathBuf::new(), true),
        };
        let cache = Arc::new(RwLock::new(Cache::default()));
        let shared = cache.clone();
        let stats = Arc::new(Mutex::new(Stats::default()));
        let shared_stats = stats.clone();
        let (sender, receiver) = mpsc::channel::<Option<Job>>();
        let (ready, opened) = mpsc::sync_channel(1);
        let thread = thread::Builder::new()
            .name("history-writer".into())
            .spawn(move || {
                let initialized = (|| -> Result<(Writer, OpenReport)> {
                    let started = Instant::now();
                    let (mut connection, lock, path, limits) = match &target {
                        Target::Disk(path) => {
                            let db = path.join("history.db");
                            // 先只读探测版本；拒绝新版时不设置 journal_mode，不触发迁移。
                            if db.exists() {
                                let probe = Connection::open_with_flags(
                                    &db,
                                    OpenFlags::SQLITE_OPEN_READ_ONLY,
                                )?;
                                schema::version(&probe)?;
                            }
                            std::fs::create_dir_all(path)?;
                            let lock = lock(path)?;
                            (writable(&db)?, Some(lock), path.clone(), None)
                        }
                        Target::Memory(options) => {
                            let connection = Connection::open_in_memory()?;
                            // 排序、临时表也不落到临时目录。
                            connection.execute_batch(
                                "PRAGMA foreign_keys=ON; PRAGMA temp_store=MEMORY;",
                            )?;
                            (connection, None, PathBuf::new(), Some(*options))
                        }
                    };
                    let memory_target = limits.is_some();
                    let migrated_from = schema::initialize(&mut connection, &path)?;
                    if let Some(options) = &limits
                        && options.id_floor > 0
                    {
                        // AUTOINCREMENT 的下一个编号取 sqlite_sequence 里的值加一。
                        connection.execute(
                            "INSERT INTO sqlite_sequence(name,seq) VALUES('contents',?1)",
                            [options.id_floor as i64],
                        )?;
                    }
                    let counts = schema::counts(&connection)?;
                    let sort_order = connection.query_row(
                        "SELECT coalesce(max(sort_order),0) FROM contents",
                        [],
                        |r| r.get(0),
                    )?;
                    let open_ms = started.elapsed().as_secs_f64() * 1000.0;
                    let load = Instant::now();
                    let items = schema::recent(&connection)?;
                    let last_recorded_ms = connection
                        .query_row("SELECT max(time_ms) FROM copy_events", [], |r| {
                            r.get::<_, Option<i64>>(0)
                        })?
                        .map(|v| v as u64);
                    *shared.write().unwrap() = Cache {
                        items,
                        total: counts.contents - counts.trashed,
                        last_recorded_ms,
                        latest_sequence: None,
                    };
                    let report = OpenReport {
                        version: VERSION,
                        migrated_from,
                        open_ms,
                        load_ms: load.elapsed().as_secs_f64() * 1000.0,
                        counts,
                    };
                    Ok((
                        Writer {
                            connection,
                            hash,
                            cache: shared,
                            stats: shared_stats,
                            last: None,
                            echoes: Vec::new(),
                            fail_after_formats: false,
                            sort_order,
                            limits,
                            images: (!memory_target).then(|| blobs::images(&path)),
                            _lock: lock,
                        },
                        report,
                    ))
                })();
                match initialized {
                    Ok((mut writer, report)) => {
                        if ready.send(Ok(report)).is_err() {
                            return;
                        }
                        while let Ok(Some(job)) = receiver.recv() {
                            job(&mut writer);
                        }
                    }
                    Err(error) => {
                        let _ = ready.send(Err(error));
                    }
                }
            })?;
        let report = match opened.recv().map_err(|_| Error::Closed).and_then(|r| r) {
            Ok(report) => report,
            Err(error) => {
                let _ = thread.join();
                return Err(error);
            }
        };
        Ok(Self(Arc::new(Inner {
            sender,
            thread: Mutex::new(Some(thread)),
            cache,
            stats,
            pool: Pool::new(directory.clone()),
            directory,
            memory,
            hash,
            report,
        })))
    }
    pub(crate) fn call<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut Writer) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let (reply, result) = mpsc::sync_channel(1);
        self.0
            .sender
            .send(Some(Box::new(move |writer| {
                let _ = reply.send(job(writer));
            })))
            .map_err(|_| Error::Closed)?;
        result.recv().map_err(|_| Error::Closed)?
    }
    pub fn latest_sequence(&self) -> Option<u32> {
        self.0.cache.read().unwrap().latest_sequence
    }
    /// 自某时刻（epoch 毫秒）起成功写入的复制次数；同一内容再次复制各计一次，
    /// 被规则跳过的内容不产生 copy_events，天然不计。删除不回滚历史事件。
    pub fn copied_since(&self, since_ms: u64) -> Result<usize> {
        // SQLite 时间戳是 i64；起点超出可表示范围时，不可能有非负事件时间达到它。
        if since_ms > i64::MAX as u64 {
            return Ok(0);
        }
        // 只读计数走读连接，不占写入队列（引导页在主线程调用）。
        self.reader()?.copied_since(since_ms as i64)
    }
    pub fn cache(&self) -> Cache {
        self.0.cache.read().unwrap().clone()
    }
    pub fn report(&self) -> &OpenReport {
        &self.0.report
    }
    /// 数据目录；内存库没有目录，返回空路径——调用方要先用 `is_memory` 判断。
    pub fn directory(&self) -> &Path {
        &self.0.directory
    }
    pub fn is_memory(&self) -> bool {
        self.0.memory
    }
    pub fn reader(&self) -> Result<Reader> {
        if self.0.memory {
            Ok(Reader::memory(self.clone(), self.0.hash))
        } else {
            Reader::pooled(&self.0.pool, self.0.hash)
        }
    }
    pub fn ingest(
        &self,
        content: Arc<Content>,
        event: CopyEvent,
        partial: bool,
        now: Instant,
    ) -> Result<Ingest> {
        self.call(move |w| w.ingest(content, event, partial, now))
    }
    pub fn seed(&self, content: Arc<Content>, event: CopyEvent) -> Result<Ingest> {
        self.call(move |w| {
            let last = w.last.take();
            let sequence = w.cache.write().unwrap().latest_sequence.take();
            let result = w.ingest(content, event, false, Instant::now());
            w.last = last;
            w.cache.write().unwrap().latest_sequence = sequence;
            result
        })
    }
    pub fn skipped_sequence(&self, sequence: u32) -> Result<()> {
        self.call(move |w| {
            let mut cache = w.cache.write().unwrap();
            if cache
                .latest_sequence
                .is_none_or(|latest| !older(sequence, latest))
            {
                if cache.latest_sequence != Some(sequence) {
                    w.last = None;
                }
                cache.latest_sequence = Some(sequence);
            }
            Ok(())
        })
    }
    // 校验的是记录本身的指纹；登记回声的是实际写进剪贴板的内容，降级成文字时两者不同。
    pub fn before_write(
        &self,
        id: usize,
        fingerprint: Fingerprint,
        written: Fingerprint,
        now: Instant,
    ) -> Result<bool> {
        self.call(move |w| {
            let exists = w.connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM contents WHERE id=?1 AND fingerprint=?2)",
                params![id as i64, fingerprint.as_slice()],
                |r| r.get(0),
            )?;
            if exists {
                w.echoes
                    .retain(|(_, at)| now.saturating_duration_since(*at) < Duration::from_secs(5));
                w.echoes.push((written, now));
            }
            Ok(exists)
        })
    }
    pub fn reuse(&self, id: usize, time_ms: u64) -> Result<()> {
        self.call(move |w| {
            let started = Instant::now();
            let result = (|| -> Result<()> {
                let tx = w.connection.transaction()?;
                if tx.execute(
                    "UPDATE contents SET sort_ms=?2,sort_order=?3 WHERE id=?1",
                    params![id as i64, time_ms as i64, w.sort_order + 1],
                )? == 0
                {
                    return Err(Error::Invalid("record_missing"));
                }
                let item = schema::metadata(&tx, id)?;
                tx.commit()?;
                w.sort_order += 1;
                update_cache(&mut w.cache.write().unwrap(), item, &[], 0);
                Ok(())
            })();
            let mut stats = w.stats.lock().unwrap();
            if result.is_ok() {
                stats.writes += 1;
                *stats
                    .micros
                    .entry(started.elapsed().as_micros() as u64)
                    .or_default() += 1;
            } else {
                stats.failures += 1;
            }
            result
        })
    }
    pub fn stats(&self) -> WriteStats {
        let stats = self.0.stats.lock().unwrap();
        let threshold = (stats.writes * 95).div_ceil(100);
        let mut seen = 0;
        let p95 = stats
            .micros
            .iter()
            .find_map(|(us, count)| {
                seen += count;
                (seen >= threshold).then_some(*us as f64 / 1000.0)
            })
            .unwrap_or(0.0);
        WriteStats {
            writes: stats.writes,
            failures: stats.failures,
            p95_ms: p95,
        }
    }
    // 收藏 / 取消收藏（E01）。收藏放最后，顺序一经分配永不改变；取消后再收藏会排到最后。
    pub fn set_favorite(&self, id: usize, favorite: bool) -> Result<Option<Metadata>> {
        self.call(move |w| {
            let tx = w.connection.transaction()?;
            let exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM contents WHERE id=?1)",
                [id as i64],
                |r| r.get(0),
            )?;
            if !exists {
                return Ok(None);
            }
            if favorite {
                let now = now_ms() as i64;
                tx.execute(
                    "INSERT INTO favorites(content_id,position,title,note,created_ms,updated_ms) \
                     VALUES(?1,(SELECT coalesce(max(position),0)+1 FROM favorites),'','',?2,?2) \
                     ON CONFLICT(content_id) DO NOTHING",
                    params![id as i64, now],
                )?;
            } else {
                tx.execute("DELETE FROM favorites WHERE content_id=?1", [id as i64])?;
            }
            let item = schema::metadata(&tx, id)?;
            tx.commit()?;
            update_cached_item(&mut w.cache.write().unwrap(), &item);
            Ok(Some(item))
        })
    }
    // 重排收藏（E03）：ids 是当前未在回收站的全部收藏的新顺序。
    // 只在这些收藏现有的 position 槽位里置换，回收站里的收藏保持原位。
    pub fn reorder_favorites(&self, ids: &[usize]) -> Result<Vec<Metadata>> {
        let ids = ids.to_vec();
        self.call(move |w| {
            let tx = w.connection.transaction()?;
            let live: Vec<(i64, i64)> = tx
                .prepare(
                    "SELECT fv.content_id,fv.position FROM favorites fv \
                     WHERE NOT EXISTS(SELECT 1 FROM trash t WHERE t.content_id=fv.content_id) \
                     ORDER BY fv.position",
                )?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<std::result::Result<_, _>>()?;
            let mut seen = std::collections::BTreeSet::new();
            if !ids.iter().all(|id| seen.insert(*id)) {
                return Err(Error::Invalid("reorder_duplicate"));
            }
            let mut expected: Vec<i64> = live.iter().map(|(id, _)| *id).collect();
            expected.sort_unstable();
            let given: Vec<i64> = seen.iter().map(|id| *id as i64).collect();
            if expected != given {
                return Err(Error::Invalid("reorder_mismatch"));
            }
            // position 有 UNIQUE 约束：先全部挪到负数，再写最终值。
            for (id, position) in &live {
                tx.execute(
                    "UPDATE favorites SET position=?2 WHERE content_id=?1",
                    params![id, -position],
                )?;
            }
            for (id, (_, position)) in ids.iter().zip(&live) {
                tx.execute(
                    "UPDATE favorites SET position=?2 WHERE content_id=?1",
                    params![*id as i64, position],
                )?;
            }
            let items = schema::favorites(&tx)?;
            tx.commit()?;
            let mut cache = w.cache.write().unwrap();
            for item in &items {
                update_cached_item(&mut cache, item);
            }
            Ok(items)
        })
    }
    // 修改收藏的标题与备注（E04）；不是收藏则报错。
    pub fn set_favorite_label(&self, id: usize, title: &str, note: &str) -> Result<Metadata> {
        let title = clean_title(title);
        let note = clean_note(note);
        self.call(move |w| {
            let tx = w.connection.transaction()?;
            if tx.execute(
                "UPDATE favorites SET title=?2,note=?3,updated_ms=?4 WHERE content_id=?1",
                params![id as i64, title, note, now_ms() as i64],
            )? == 0
            {
                return Err(Error::Invalid("not_favorite"));
            }
            let item = schema::metadata(&tx, id)?;
            tx.commit()?;
            update_cached_item(&mut w.cache.write().unwrap(), &item);
            Ok(item)
        })
    }
    // 删除一条历史（PRD 6.7 Delete）：放进回收站（B12），不物理删除；收藏的内容也可以（B13 由界面确认）。
    // 返回 false 表示内容不存在或已在回收站。
    pub fn delete(&self, id: usize) -> Result<bool> {
        self.call(move |w| {
            let tx = w.connection.transaction()?;
            let moved = tx.execute(
                "INSERT INTO trash(content_id,deleted_ms) SELECT id,?2 FROM contents WHERE id=?1 \
                 ON CONFLICT(content_id) DO NOTHING",
                params![id as i64, now_ms() as i64],
            )? > 0;
            tx.commit()?;
            if moved {
                if w.last.as_ref().is_some_and(|(last, _)| *last == id) {
                    w.last = None;
                }
                let mut cache = w.cache.write().unwrap();
                cache.items.retain(|item| item.id != id);
                cache.total = cache.total.saturating_sub(1);
            }
            Ok(moved)
        })
    }
    /// 编辑一条文字内容：直接改原来那行，编号、位置、收藏、来源和复制记录都不变，附带的 HTML、RTF 等格式去掉。
    /// 改成和另一条一样时按判重规则把那条并进来。换行沿用原文的写法。
    /// 不存在、在回收站里或不是文字时返回 `Edited::Missing`；没有改动时原样返回，格式也不动。
    pub fn edit(&self, id: usize, text: &str) -> Result<Edited> {
        let text = text.replace("\r\n", "\n");
        self.call(move |w| w.edit(id, &text))
    }
    /// 撤销一次编辑：恢复原文和格式，编辑时并进来的条目也放回去。
    /// 这条在编辑之后又变过（再次编辑、又复制到、进了回收站）时不动，返回 None。
    pub fn undo_edit(&self, undo: EditUndo) -> Result<Option<Metadata>> {
        self.call(move |w| w.undo_edit(&undo))
    }
    // 垃圾清理（M2-3）：一次把多条移进回收站，收藏的、已在回收站或不存在的跳过。返回实际移进去的。
    pub fn trash_many(&self, ids: Vec<usize>) -> Result<Vec<usize>> {
        self.call(move |w| {
            let tx = w.connection.transaction()?;
            let mut moved = Vec::new();
            let now = now_ms() as i64;
            for id in ids {
                if tx.execute(
                    "INSERT INTO trash(content_id,deleted_ms) SELECT c.id,?2 FROM contents c \
                     WHERE c.id=?1 AND NOT EXISTS(SELECT 1 FROM favorites WHERE content_id=c.id) \
                     ON CONFLICT(content_id) DO NOTHING",
                    params![id as i64, now],
                )? > 0
                {
                    moved.push(id);
                }
            }
            tx.commit()?;
            if !moved.is_empty() {
                if w.last
                    .as_ref()
                    .is_some_and(|(last, _)| moved.contains(last))
                {
                    w.last = None;
                }
                let mut cache = w.cache.write().unwrap();
                cache.items.retain(|item| !moved.contains(&item.id));
                cache.total = cache.total.saturating_sub(moved.len());
            }
            Ok(moved)
        })
    }
    // 压缩（M2-3）：把删除后空出来的页还给磁盘。VACUUM 期间写入线程忙，采集排队等它结束。
    pub fn compact(&self) -> Result<()> {
        if self.0.memory {
            return Ok(());
        }
        // 文件被整体改写：先清空读连接池，VACUUM 之后新借的连接重新打开。
        self.0.pool.clear();
        let result = self.call(|w| {
            w.connection
                .execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")?;
            Ok(())
        });
        self.0.pool.clear();
        result
    }
    /// 把还存在库里的图片挪成文件（v5 之前存下的、导入备份带进来的）：每次处理 id 大于 `after` 的
    /// 至多 `limit` 条内容，一个事务；返回挪了几个格式和这批最后一条的 id，没有更多时为 None。
    /// 正文和指纹对不上的格式原样留在库里（它本来就读不出来），不会被反复挑中。
    pub fn externalize(&self, after: usize, limit: usize) -> Result<(usize, Option<usize>)> {
        self.call(move |w| {
            let Some(images) = w.images.clone() else {
                return Ok((0, None));
            };
            let hash = w.hash;
            let tx = w.connection.transaction()?;
            let ids: Vec<i64> = tx
                .prepare(
                    "SELECT DISTINCT f.content_id FROM formats f JOIN contents c ON c.id=f.content_id \
                     WHERE f.external=0 AND f.encoding=0 AND length(f.data)>0 AND c.kind=?1 AND f.content_id>?2 \
                     ORDER BY f.content_id LIMIT ?3",
                )?
                .query_map(
                    params![schema::IMAGE_KIND, after as i64, limit as i64],
                    |r| r.get(0),
                )?
                .collect::<std::result::Result<_, _>>()?;
            let mut moved = 0;
            for id in &ids {
                let rows: Vec<(String, Vec<u8>, Vec<u8>)> = tx
                    .prepare(
                        "SELECT name,fingerprint,data FROM formats \
                         WHERE content_id=?1 AND external=0 AND encoding=0 AND length(data)>0",
                    )?
                    .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                    .collect::<std::result::Result<_, _>>()?;
                for (name, fingerprint, data) in rows {
                    let Ok(fingerprint) = Fingerprint::try_from(fingerprint) else {
                        continue;
                    };
                    if hash(&data).ok() != Some(fingerprint) {
                        continue;
                    }
                    blobs::write(&images, &fingerprint, &data, hash)?;
                    tx.execute(
                        "UPDATE formats SET external=1,data=x'' WHERE content_id=?1 AND name=?2",
                        params![id, name],
                    )?;
                    moved += 1;
                }
            }
            tx.commit()?;
            Ok((moved, ids.last().map(|id| *id as usize)))
        })
    }
    /// 关掉读连接池里的空闲连接（释放它们的页缓存）；借出的连接照常归还，下次读再按需新开。
    pub fn release_idle_readers(&self) {
        self.0.pool.release_idle();
    }
    #[cfg(test)]
    pub(crate) fn pool(&self) -> &Arc<Pool> {
        &self.0.pool
    }
    // 从回收站恢复：回到原来的位置（排序时间不变）。不在回收站里返回 None。
    pub fn restore(&self, id: usize) -> Result<Option<Metadata>> {
        self.call(move |w| {
            let tx = w.connection.transaction()?;
            if tx.execute("DELETE FROM trash WHERE content_id=?1", [id as i64])? == 0 {
                return Ok(None);
            }
            let item = schema::metadata(&tx, id)?;
            tx.commit()?;
            update_cache(&mut w.cache.write().unwrap(), item.clone(), &[], 1);
            Ok(Some(item))
        })
    }
    // 物理删除回收站里的内容：`ids` 为 None 时按删除时间早于 `before_ms` 的全部清掉。
    // 收藏行先删（外键不级联）；formats、trash 随内容级联，copy_events 只保留匿名计数事实。
    pub fn purge(&self, ids: Option<Vec<usize>>, before_ms: u64) -> Result<usize> {
        self.call(move |w| {
            let tx = w.connection.transaction()?;
            let targets: Vec<i64> = match ids {
                Some(ids) => {
                    let mut found = Vec::new();
                    for id in ids {
                        if schema::trashed(&tx, id)? {
                            found.push(id as i64);
                        }
                    }
                    found
                }
                None => tx
                    .prepare("SELECT content_id FROM trash WHERE deleted_ms<?1")?
                    .query_map([before_ms.min(i64::MAX as u64) as i64], |r| r.get(0))?
                    .collect::<std::result::Result<_, _>>()?,
            };
            for id in &targets {
                tx.execute("DELETE FROM favorites WHERE content_id=?1", [id])?;
                tx.execute("DELETE FROM contents WHERE id=?1", [id])?;
            }
            tx.commit()?;
            if w.last
                .as_ref()
                .is_some_and(|(last, _)| targets.contains(&(*last as i64)))
            {
                w.last = None;
            }
            Ok(targets.len())
        })
    }
    // 合并备份（M2-4）：把已检查通过的临时目录里的备份并进现役库，一个事务，随后整体重载缓存。
    pub fn import_merge(&self, token: &str) -> Result<MergeReport> {
        if self.0.memory {
            return Err(Error::Invalid("memory_store"));
        }
        let staging =
            backup::staging(&self.0.directory, token).ok_or(Error::Invalid("import_missing"))?;
        let icons = self.0.directory.join("icons");
        self.call(move |w| {
            std::fs::create_dir_all(&icons)?;
            let (report, sort_order, events_changed) = backup::merge_into(
                &mut w.connection,
                &staging.join("history.db"),
                &staging.join("icons"),
                &icons,
                w.sort_order,
            )?;
            w.sort_order = sort_order;
            if report.added_items > 0 || report.added_favorites > 0 || events_changed {
                let counts = schema::counts(&w.connection)?;
                let items = schema::recent(&w.connection)?;
                let last_recorded_ms = w
                    .connection
                    .query_row("SELECT max(time_ms) FROM copy_events", [], |r| {
                        r.get::<_, Option<i64>>(0)
                    })?
                    .map(|v| v as u64);
                let mut cache = w.cache.write().unwrap();
                cache.items = items;
                cache.total = counts.contents - counts.trashed;
                cache.last_recorded_ms = last_recorded_ms;
                drop(cache);
                w.last = None;
            }
            Ok(report)
        })
    }
    // 后台刷新来源应用（A06）：更新显示名和图标缓存引用。图标文件由调用方先写好。
    pub fn refresh_source_app(
        &self,
        app_id: i64,
        display_name: String,
        icon_key: String,
        icon_file: String,
    ) -> Result<()> {
        self.call(move |w| {
            let tx = w.connection.transaction()?;
            tx.execute(
                "UPDATE source_apps SET display_name=?2,icon_key=?3,icon_file=?4,updated_ms=?5 \
                 WHERE id=?1",
                params![app_id, display_name, icon_key, icon_file, now_ms() as i64],
            )?;
            tx.commit()?;
            // 来源应用信息变了，最近列表缓存整体重载（图标刷新不频繁，重载开销可忽略）。
            w.cache.write().unwrap().items = schema::recent(&w.connection)?;
            Ok(())
        })
    }
    #[cfg(test)]
    pub(crate) fn inject_after_formats(&self) -> Result<()> {
        self.call(|w| {
            w.fail_after_formats = true;
            Ok(())
        })
    }
}
impl Drop for Inner {
    fn drop(&mut self) {
        self.pool.clear();
        let _ = self.sender.send(None);
        if let Some(thread) = self.thread.lock().unwrap().take() {
            let _ = thread.join();
        }
    }
}

fn update_cache(cache: &mut Cache, item: Metadata, deleted: &[usize], delta: isize) {
    cache.total = cache.total.saturating_add_signed(delta);
    cache
        .items
        .retain(|old| old.id != item.id && !deleted.contains(&old.id));
    cache.items.push(item);
    cache
        .items
        .sort_by_key(|item| std::cmp::Reverse((item.copied_ms, item.sort_order)));
    cache.items.truncate(CACHE_LIMIT);
    // 只计算元数据的占用，原始图片和文件列表 BLOB 不进入缓存。
    let mut bytes = 0usize;
    cache.items.retain(|item| {
        bytes += item.preview.len()
            + item.source.len()
            + item.source_name.as_deref().map_or(0, str::len)
            + item.file_names.iter().map(String::len).sum::<usize>()
            + item
                .formats
                .iter()
                .map(|f| f.name.len() + 64)
                .sum::<usize>()
            + 256;
        bytes <= 256 * 1024 * 1024
    });
}

const TITLE_LIMIT: usize = 200;
const NOTE_LIMIT: usize = 2000;
// 标题：换行折成空格、去首尾空白，最多 200 个字符。
pub fn clean_title(title: &str) -> String {
    let folded: String = title
        .chars()
        .map(|c| if matches!(c, '\r' | '\n') { ' ' } else { c })
        .collect();
    folded.trim().chars().take(TITLE_LIMIT).collect()
}
// 备注：保留内部换行、去首尾空白，最多 2000 个字符。
pub fn clean_note(note: &str) -> String {
    note.trim().chars().take(NOTE_LIMIT).collect()
}

// 收藏状态变化只改缓存里这一项的字段，顺序和其余条目不动（愉悦标准：可预期）。
fn update_cached_item(cache: &mut Cache, item: &Metadata) {
    if let Some(cached) = cache.items.iter_mut().find(|cached| cached.id == item.id) {
        cached.favorite = item.favorite;
        cached.favorite_position = item.favorite_position;
        cached.title.clone_from(&item.title);
        cached.note.clone_from(&item.note);
    }
}

/// `Store::edit` 的结果。
pub enum Edited {
    Missing,
    Unchanged(Metadata),
    Changed(Metadata, EditUndo),
}

/// 撤销一次编辑要用的东西，只留在内存里。
pub struct EditUndo {
    id: usize,
    edited: Fingerprint,
    original: Arc<Content>,
    partial: bool,
    favorite: bool,
    // 编辑完成时的复制记录数：之后又复制到改后的内容，这条就不能再退回原文。
    copies: i64,
    removed: Vec<usize>,
    folded: Vec<Folded>,
}

impl EditUndo {
    /// 编辑时被并进来、已经不在了的条目。
    pub fn removed(&self) -> &[usize] {
        &self.removed
    }
}

// 编辑时被并进来的一条：内容、位置、复制记录和收藏，撤销时照原样放回去。
struct Folded {
    content: Arc<Content>,
    partial: bool,
    sort: (i64, i64),
    events: Vec<i64>,
    favorite: Option<(i64, String, String, i64, i64)>,
}

fn folded(tx: &Connection, id: usize, content: Arc<Content>) -> Result<Folded> {
    let (partial, sort) = tx.query_row(
        "SELECT partial,sort_ms,sort_order FROM contents WHERE id=?1",
        [id as i64],
        |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))),
    )?;
    Ok(Folded {
        content,
        partial,
        sort,
        events: tx
            .prepare("SELECT id FROM copy_events WHERE content_id=?1")?
            .query_map([id as i64], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?,
        favorite: tx
            .query_row(
                "SELECT position,title,note,created_ms,updated_ms FROM favorites WHERE content_id=?1",
                [id as i64],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?,
    })
}

// 和 `content` 算同一条的其它行：完整指纹相同，或判重键相同。
fn same_contents(tx: &Connection, id: usize, content: &Content) -> Result<Vec<usize>> {
    let key = content.dedupe_key();
    Ok(tx
        .prepare_cached(
            "SELECT id FROM contents WHERE (fingerprint=?1 OR dedupe_key=?2) AND id!=?3",
        )?
        .query_map(
            params![
                content.fingerprint.as_slice(),
                key.as_ref().map(|key| key.as_slice()),
                id as i64
            ],
            |r| schema::number(r, 0),
        )?
        .collect::<rusqlite::Result<_>>()?)
}

// 把一行的内容整个换掉；位置、收藏、复制记录不动。
fn replace_content(
    tx: &Connection,
    id: usize,
    content: &Content,
    partial: bool,
    hash: Hash,
) -> Result<()> {
    let key = content.dedupe_key();
    tx.execute(
        "UPDATE contents SET fingerprint=?2,kind=?3,preview=?4,file_names=?5,bytes=?6,partial=?7,search_text=?8,dedupe_key=?9 WHERE id=?1",
        params![id as i64,content.fingerprint.as_slice(),content.kind,content.preview,serde_json::to_string(&content.file_names).unwrap(),content.bytes as i64,partial,search_text(content)?,key.as_ref().map(|key| key.as_slice())],
    )?;
    tx.execute("DELETE FROM formats WHERE content_id=?1", [id as i64])?;
    insert_formats(tx, id, content, None, hash)
}

// 复制次数和来源取自这一行现有的复制记录。
fn refresh_events(tx: &Connection, id: usize) -> Result<()> {
    tx.execute("UPDATE contents SET copy_count=(SELECT count(*) FROM copy_events WHERE content_id=?1),source=coalesce((SELECT source_process FROM copy_events WHERE content_id=?1 ORDER BY time_ms DESC,id DESC LIMIT 1),''),source_app_id=(SELECT source_app_id FROM copy_events WHERE content_id=?1 ORDER BY time_ms DESC,id DESC LIMIT 1) WHERE id=?1",[id as i64])?;
    Ok(())
}

fn copies(tx: &Connection, id: usize) -> Result<i64> {
    Ok(tx.query_row(
        "SELECT count(*) FROM copy_events WHERE content_id=?1",
        [id as i64],
        |r| r.get(0),
    )?)
}

// 编辑和撤销编辑的收尾：提交，更新缓存；少了或多了条目时重读最近一页，避免缺口。
fn finish_edit(
    tx: rusqlite::Transaction<'_>,
    cache: &RwLock<Cache>,
    last: &mut Option<(usize, CopyEvent)>,
    id: usize,
    deleted: &[usize],
    delta: isize,
) -> Result<Metadata> {
    let item = schema::metadata(&tx, id)?;
    let refill = if deleted.is_empty() {
        None
    } else {
        Some(schema::recent(&tx)?)
    };
    tx.commit()?;
    // 改过的内容不再接收上一次复制迟到的格式。
    if last
        .as_ref()
        .is_some_and(|(last, _)| *last == id || deleted.contains(last))
    {
        *last = None;
    }
    let mut cache = cache.write().unwrap();
    update_cache(&mut cache, item.clone(), deleted, delta);
    if let Some(items) = refill {
        cache.items = items;
    }
    Ok(item)
}

impl Writer {
    fn edit(&mut self, id: usize, text: &str) -> Result<Edited> {
        let tx = self
            .connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if schema::trashed(&tx, id)? {
            return Ok(Edited::Missing);
        }
        let Some(original) = schema::content(&tx, id, self.hash, self.images.as_deref())? else {
            return Ok(Edited::Missing);
        };
        let Some(before) = original
            .text_value()
            .filter(|_| matches!(original.kind, "文本" | "富文本"))
        else {
            return Ok(Edited::Missing);
        };
        if before.replace("\r\n", "\n") == text {
            return Ok(Edited::Unchanged(schema::metadata(&tx, id)?));
        }
        if text.trim().is_empty() {
            return Err(Error::Invalid("edit_empty"));
        }
        // Windows 的编辑框只认 CRLF：原文用 CRLF，或原来只有一行时，新的换行写成 CRLF。
        let crlf = before.contains("\r\n") || (cfg!(windows) && !before.contains('\n'));
        let text = if crlf {
            text.replace('\n', "\r\n")
        } else {
            text.to_owned()
        };
        let content = Content::text(&text, self.hash).map_err(|_| Error::Invalid("hash_failed"))?;
        if self
            .limits
            .is_some_and(|limits| content.bytes > limits.max_bytes)
        {
            return Err(Error::Invalid("text_too_large"));
        }
        let mut undo = EditUndo {
            id,
            edited: content.fingerprint,
            original,
            partial: tx.query_row(
                "SELECT partial FROM contents WHERE id=?1",
                [id as i64],
                |r| r.get(0),
            )?,
            favorite: !schema::deletable(&tx, id)?,
            copies: 0,
            removed: Vec::new(),
            folded: Vec::new(),
        };
        let mut deleted = Vec::new();
        let mut delta = 0;
        for other in same_contents(&tx, id, &content)? {
            // 回收站里的那条本来就删了，撤销时不用放回去。
            if !schema::trashed(&tx, other)?
                && let Some(content) =
                    schema::content(&tx, other, self.hash, self.images.as_deref())?
            {
                undo.folded.push(folded(&tx, other, content)?);
            }
            if fold(&tx, id, other)? {
                delta -= 1;
            }
            deleted.push(other);
        }
        replace_content(&tx, id, &content, false, self.hash)?;
        refresh_events(&tx, id)?;
        undo.copies = copies(&tx, id)?;
        undo.removed.clone_from(&deleted);
        let item = finish_edit(tx, &self.cache, &mut self.last, id, &deleted, delta)?;
        Ok(Edited::Changed(item, undo))
    }

    fn undo_edit(&mut self, undo: &EditUndo) -> Result<Option<Metadata>> {
        let id = undo.id;
        let tx = self
            .connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let current: Option<Vec<u8>> = tx
            .query_row(
                "SELECT fingerprint FROM contents WHERE id=?1",
                [id as i64],
                |r| r.get(0),
            )
            .optional()?;
        if current.as_deref() != Some(undo.edited.as_slice())
            || schema::trashed(&tx, id)?
            || copies(&tx, id)? != undo.copies
        {
            return Ok(None);
        }
        let mut deleted = Vec::new();
        let mut delta = 0;
        // 编辑之后又复制过原文：那条并回来，仍然只留一条。
        for other in same_contents(&tx, id, &undo.original)? {
            if fold(&tx, id, other)? {
                delta -= 1;
            }
            deleted.push(other);
        }
        replace_content(&tx, id, &undo.original, undo.partial, self.hash)?;
        // 收藏是编辑时从并进来的条目带过来的，随它放回去。
        if !undo.favorite && undo.folded.iter().any(|row| row.favorite.is_some()) {
            tx.execute("DELETE FROM favorites WHERE content_id=?1", [id as i64])?;
        }
        for row in &undo.folded {
            let content = &row.content;
            tx.execute("INSERT INTO contents(fingerprint,kind,preview,file_names,bytes,partial,sort_ms,sort_order,source,copy_count,search_text) VALUES(?1,'','','[]',0,0,?2,?3,'',0,'')",
                params![content.fingerprint.as_slice(), row.sort.0, row.sort.1])?;
            let other = tx.last_insert_rowid() as usize;
            replace_content(&tx, other, content, row.partial, self.hash)?;
            for event in &row.events {
                tx.execute(
                    "UPDATE copy_events SET content_id=?1 WHERE id=?2 AND content_id=?3",
                    params![other as i64, event, id as i64],
                )?;
            }
            if let Some((position, title, note, created, updated)) = &row.favorite {
                tx.execute(
                    "INSERT INTO favorites(content_id,position,title,note,created_ms,updated_ms) \
                     VALUES(?1,CASE WHEN EXISTS(SELECT 1 FROM favorites WHERE position=?2) \
                     THEN (SELECT max(position)+1 FROM favorites) ELSE ?2 END,?3,?4,?5,?6)",
                    params![other as i64, position, title, note, created, updated],
                )?;
            }
            refresh_events(&tx, other)?;
            delta += 1;
        }
        refresh_events(&tx, id)?;
        // 放回来的条目不在缓存里，和删掉条目时一样重读最近一页。
        if !undo.folded.is_empty() && deleted.is_empty() {
            deleted.push(id);
        }
        finish_edit(tx, &self.cache, &mut self.last, id, &deleted, delta).map(Some)
    }
}

impl Writer {
    fn ingest(
        &mut self,
        content: Arc<Content>,
        event: CopyEvent,
        partial: bool,
        now: Instant,
    ) -> Result<Ingest> {
        let started = Instant::now();
        let result = self.transaction(content, event, partial, now);
        let mut stats = self.stats.lock().unwrap();
        match result {
            Ok(mut result) => {
                result.write_ms = started.elapsed().as_secs_f64() * 1000.0;
                if result.transaction_ok {
                    stats.writes += 1;
                    *stats
                        .micros
                        .entry(started.elapsed().as_micros() as u64)
                        .or_default() += 1;
                }
                Ok(result)
            }
            Err(error) => {
                stats.failures += 1;
                Err(error)
            }
        }
    }
    fn transaction(
        &mut self,
        content: Arc<Content>,
        event: CopyEvent,
        partial: bool,
        now: Instant,
    ) -> Result<Ingest> {
        if self
            .cache
            .read()
            .unwrap()
            .latest_sequence
            .is_some_and(|latest| older(event.sequence, latest))
        {
            return Ok(Ingest::skipped("stale", None));
        }
        if let Some(limits) = self.limits
            && content.bytes > limits.max_bytes
        {
            self.cache.write().unwrap().latest_sequence = Some(event.sequence);
            self.last = None;
            return Ok(Ingest::skipped("skipped", Some("capacity")));
        }
        if self.echoes.iter().any(|(fingerprint, at)| {
            *fingerprint == content.fingerprint
                && now.saturating_duration_since(*at) < Duration::from_secs(5)
        }) {
            self.cache.write().unwrap().latest_sequence = Some(event.sequence);
            self.last = None;
            return Ok(Ingest::skipped("skipped", Some("own_echo")));
        }
        if content.formats.is_empty() {
            return Err(Error::Invalid("empty_content"));
        }
        let tx = self
            .connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        // 来源应用行只做一次点查，找不到才插入；版本信息和图标由采集线程之外的后台刷新补上。
        let source_app_id = upsert_source_app(&tx, &event)?;
        let mut same = false;
        let mut merged = content.clone();
        let mut partial = partial;
        let mut merge_id = None;
        if let Some((id, previous)) = &self.last {
            same = previous.sequence == event.sequence;
            let candidate = event.owner_pid != 0
                && event.owner_pid == previous.owner_pid
                && event.owner_process == previous.owner_process
                && event.observed >= previous.observed
                && event.observed.duration_since(previous.observed) <= Duration::from_secs(1);
            // 上一条的图片文件丢了或坏了：它读不出来，就不当作合并对象，这次照常新记一条。
            let old = if same || candidate {
                match schema::content(&tx, *id, self.hash, self.images.as_deref()) {
                    Err(Error::Invalid("image_missing" | "image_damaged")) => None,
                    other => other?,
                }
            } else {
                None
            };
            if let Some(old) = old {
                let late = !same && content.expanded_from(&old);
                if same || late {
                    partial |= content.formats.iter().any(|(name, new)| {
                        old.formats
                            .get(name)
                            .is_some_and(|old| old.data != new.data)
                    });
                    merged = old
                        .merge(&content, self.hash)
                        .map_err(|_| Error::Invalid("hash_failed"))?;
                    merge_id = Some(*id);
                }
            }
        }
        if let Some(limits) = self.limits
            && merged.bytes > limits.max_bytes
        {
            // 合并后超限：什么都不改（事务随 tx 丢弃回滚），旧记录原样保留。
            self.cache.write().unwrap().latest_sequence = Some(event.sequence);
            self.last = None;
            return Ok(Ingest::skipped("skipped", Some("capacity")));
        }
        let duplicate: Option<usize> = tx
            .query_row(
                "SELECT id FROM contents WHERE fingerprint=?1",
                [merged.fingerprint.as_slice()],
                |r| schema::number(r, 0),
            )
            .optional()?;
        let mut deleted = Vec::new();
        let outcome;
        let id;
        let mut delta = 0;
        if let Some(existing) = merge_id {
            let mut keep = existing;
            // 回收站里的行不计入列表总数：合并前活着几行，合并后只剩一行活的。
            let mut live_before = usize::from(!schema::trashed(&tx, existing)?);
            outcome = if same {
                "merged_same_observation"
            } else {
                "merged_late_formats"
            };
            if let Some(other) = duplicate.filter(|other| *other != existing) {
                // 补齐后与另一条内容同指纹，必须并成一行；保留被收藏的那行（B03），收藏随保留行迁移。
                let keeper = if schema::deletable(&tx, existing)? && !schema::deletable(&tx, other)?
                {
                    other
                } else {
                    existing
                };
                let dropped = if keeper == existing { other } else { existing };
                live_before += usize::from(!schema::trashed(&tx, other)?);
                fold(&tx, keeper, dropped)?;
                deleted.push(dropped);
                keep = keeper;
            }
            tx.execute("DELETE FROM trash WHERE content_id=?1", [keep as i64])?;
            delta += 1 - live_before as isize;
            let text = search_text(&merged)?;
            tx.execute("UPDATE contents SET fingerprint=?2,kind=?3,preview=?4,file_names=?5,bytes=?6,partial=?7,sort_ms=?8,search_text=?9 WHERE id=?1",
                params![keep as i64,merged.fingerprint.as_slice(),merged.kind,merged.preview,serde_json::to_string(&merged.file_names).unwrap(),merged.bytes as i64,partial,event.time_ms as i64,text])?;
            tx.execute("DELETE FROM formats WHERE content_id=?1", [keep as i64])?;
            insert_formats(&tx, keep, &merged, self.images.as_deref(), self.hash)?;
            id = keep;
        } else if let Some(existing) = duplicate {
            id = existing;
            outcome = "duplicate";
            // 同一张图又复制了一次：图片文件丢了或坏了就借这次补回来（完好的只刷新修改时间）。
            if let Some(images) = self
                .images
                .as_deref()
                .filter(|_| merged.kind == schema::IMAGE_KIND)
            {
                for format in merged.formats.values() {
                    if let Data::Bytes(bytes) = &format.data
                        && !bytes.is_empty()
                    {
                        blobs::write(images, &format.fingerprint, bytes, self.hash)?;
                    }
                }
            }
            // 回收站里的内容又被复制：它又是活的，回到列表。
            if tx.execute("DELETE FROM trash WHERE content_id=?1", [id as i64])? > 0 {
                delta += 1;
            }
            tx.execute(
                "UPDATE contents SET partial=?2,sort_ms=?3 WHERE id=?1",
                params![id as i64, partial, event.time_ms as i64],
            )?;
        } else {
            outcome = "saved";
            delta += 1;
            tx.execute("INSERT INTO contents(fingerprint,kind,preview,file_names,bytes,partial,sort_ms,source,copy_count,search_text) VALUES(?1,?2,?3,?4,?5,?6,?7,'',0,?8)",
                params![merged.fingerprint.as_slice(),merged.kind,merged.preview,serde_json::to_string(&merged.file_names).unwrap(),merged.bytes as i64,partial,event.time_ms as i64,search_text(&merged)?])?;
            id = tx.last_insert_rowid() as usize;
            insert_formats(&tx, id, &merged, self.images.as_deref(), self.hash)?;
        }
        let key = merged.dedupe_key();
        tx.execute(
            "UPDATE contents SET sort_order=?2,dedupe_key=?3 WHERE id=?1",
            params![
                id as i64,
                self.sort_order + 1,
                key.as_ref().map(|key| key.as_slice())
            ],
        )?;
        // 判重键相同的旧条目（别的应用复制的同一段文字、同一批文件、同一张图）并进这一条，
        // 历史里只留最新复制的这条；之前留下的多条重复也在这时一起并掉。
        if let Some(key) = key {
            let others: Vec<usize> = tx
                .prepare_cached("SELECT id FROM contents WHERE dedupe_key=?1 AND id!=?2")?
                .query_map(params![key.as_slice(), id as i64], |r| schema::number(r, 0))?
                .collect::<rusqlite::Result<_>>()?;
            for other in others {
                if fold(&tx, id, other)? {
                    delta -= 1;
                }
                deleted.push(other);
            }
        }
        if std::mem::take(&mut self.fail_after_formats) {
            return Err(Error::Invalid("injected_after_formats"));
        }
        let event_id = if merge_id.is_none() {
            tx.execute("INSERT INTO copy_events(content_id,event_key,event_origin,time_ms,source_process,owner_process,owner_pid,sequence,source_app_id) VALUES(?1,randomblob(16),?2,?3,?4,?5,?6,?7,?8)",
                params![id as i64,EVENT_ORIGIN_RANDOM,event.time_ms as i64,event.source_process,event.owner_process,event.owner_pid,event.sequence,(source_app_id != 0).then_some(source_app_id)])?;
            Some(tx.last_insert_rowid())
        } else {
            None
        };
        tx.execute("UPDATE contents SET copy_count=(SELECT count(*) FROM copy_events WHERE content_id=?1),source=(SELECT source_process FROM copy_events WHERE content_id=?1 ORDER BY time_ms DESC,id DESC LIMIT 1),source_app_id=(SELECT source_app_id FROM copy_events WHERE content_id=?1 ORDER BY time_ms DESC,id DESC LIMIT 1) WHERE id=?1",[id as i64])?;
        let item = schema::metadata(&tx, id)?;
        // 合并删掉缓存内条目时，补回第 301 条，避免最近列表出现缺口。
        let refill = if deleted.is_empty() {
            None
        } else {
            Some(schema::recent(&tx)?)
        };
        tx.commit()?;
        self.sort_order += 1;
        let result = Ingest {
            outcome,
            reason: None,
            record_id: Some(id),
            event_id,
            kind: Some(item.kind.clone()),
            copy_count: Some(item.copy_count),
            write_ms: 0.0,
            transaction_ok: true,
        };
        let mut cache = self.cache.write().unwrap();
        update_cache(&mut cache, item, &deleted, delta);
        if let Some(items) = refill {
            cache.items = items;
        }
        cache.last_recorded_ms = Some(event.time_ms);
        cache.latest_sequence = Some(event.sequence);
        drop(cache);
        self.last = Some((id, event));
        // 淘汰失败不影响这次写入已经成功；下一次写入会再试。
        let _ = self.evict();
        Ok(result)
    }
    // 内存库的容量淘汰：只动列表里未收藏的内容，最旧的先走，直到条数和字节数都在上限内。
    // 收藏占名额但不被淘汰；回收站不计数（它本来就随退出丢掉）。
    fn evict(&mut self) -> Result<()> {
        let Some(limits) = self.limits else {
            return Ok(());
        };
        let (count, bytes): (usize, i64) = self.connection.query_row(
            &format!(
                "SELECT count(*),coalesce(sum(c.bytes),0) FROM contents c WHERE {}",
                schema::LIVE
            ),
            [],
            |r| Ok((schema::number(r, 0)?, r.get(1)?)),
        )?;
        let mut bytes = bytes.max(0) as usize;
        let mut count = count;
        if count <= limits.max_records && bytes <= limits.max_bytes {
            return Ok(());
        }
        let candidates: Vec<(i64, usize)> = self
            .connection
            .prepare(&format!(
                "SELECT c.id,c.bytes FROM contents c WHERE {} \
                 AND NOT EXISTS(SELECT 1 FROM favorites fv WHERE fv.content_id=c.id) \
                 ORDER BY c.sort_ms ASC,c.sort_order ASC",
                schema::LIVE
            ))?
            .query_map([], |r| Ok((r.get(0)?, schema::number(r, 1)?)))?
            .collect::<std::result::Result<_, _>>()?;
        let mut evicted = Vec::new();
        for (id, size) in candidates {
            if count <= limits.max_records && bytes <= limits.max_bytes {
                break;
            }
            evicted.push(id);
            count -= 1;
            bytes = bytes.saturating_sub(size);
        }
        let tx = self.connection.transaction()?;
        for id in &evicted {
            tx.execute("DELETE FROM contents WHERE id=?1", [id])?;
        }
        tx.commit()?;
        let mut cache = self.cache.write().unwrap();
        let before = cache.items.len();
        cache
            .items
            .retain(|item| !evicted.contains(&(item.id as i64)));
        cache.total = count;
        // 被淘汰的通常是缓存之外最旧的那几条；缓存里有被淘汰的、而库里还有更多时才重新取。
        if cache.items.len() < before && cache.items.len() < count.min(CACHE_LIMIT) {
            cache.items = schema::recent(&self.connection)?;
        }
        drop(cache);
        if self
            .last
            .as_ref()
            .is_some_and(|(last, _)| evicted.contains(&(*last as i64)))
        {
            self.last = None;
        }
        Ok(())
    }
}

fn search_text(content: &Content) -> Result<String> {
    if content
        .raw(TEXT)
        .is_some_and(|bytes| bytes.len() > 2 * 1024 * 1024)
    {
        return Err(Error::Invalid("text_too_large"));
    }
    let mut text = content.text_value().unwrap_or_default();
    for name in &content.file_names {
        text.push('\n');
        text.push_str(name);
    }
    Ok(text.to_ascii_lowercase())
}

// 来源应用显示名的退回值（A06）：有路径用不带扩展名的文件名，否则用进程名。
// FileDescription 由后台刷新覆盖，这里只保证列表立即有东西可显示。
fn fallback_display_name(process_name: &str, exe_path: &str) -> String {
    if !exe_path.is_empty()
        && let Some(stem) = std::path::Path::new(exe_path)
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .filter(|stem| !stem.is_empty())
    {
        return stem;
    }
    process_name.to_owned()
}

/// 把 `dropped` 并进 `keep`：复制记录和收藏改挂到 `keep`，再删掉 `dropped`。
/// 返回 `dropped` 原来是否在列表里（不在回收站）。
fn fold(tx: &Connection, keep: usize, dropped: usize) -> Result<bool> {
    let live = !schema::trashed(tx, dropped)?;
    tx.execute(
        "UPDATE copy_events SET content_id=?1 WHERE content_id=?2",
        params![keep as i64, dropped as i64],
    )?;
    // 两行都被收藏时二合一：position 撞车的收藏行（保留行先占了位置）直接并入。
    tx.execute(
        "UPDATE OR IGNORE favorites SET content_id=?1 WHERE content_id=?2",
        params![keep as i64, dropped as i64],
    )?;
    tx.execute(
        "DELETE FROM favorites WHERE content_id=?1",
        [dropped as i64],
    )?;
    tx.execute("DELETE FROM contents WHERE id=?1", [dropped as i64])?;
    Ok(live)
}

// 事件落库时找到（或建出）来源应用行；进程名拿不到就不建（v1 以来 source_process 可为空）。
fn upsert_source_app(tx: &Connection, event: &CopyEvent) -> Result<i64> {
    if event.source_process.is_empty() {
        return Ok(0);
    }
    let existing: Option<i64> = tx
        .query_row(
            "SELECT id FROM source_apps WHERE process_name=?1 AND exe_path=?2",
            params![event.source_process, event.source_path],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        return Ok(id);
    }
    tx.execute(
        "INSERT INTO source_apps(process_name,exe_path,display_name,icon_file,icon_key,updated_ms) \
         VALUES(?1,?2,?3,'','',?4)",
        params![
            event.source_process,
            event.source_path,
            fallback_display_name(&event.source_process, &event.source_path),
            event.time_ms as i64
        ],
    )?;
    Ok(tx.last_insert_rowid())
}

/// 写入一条内容的全部格式。文件库里的图片正文先写成文件（见 blobs.rs），库里只留引用；
/// 文件都写好之后这个事务才会提交。
fn insert_formats(
    tx: &Connection,
    id: usize,
    content: &Content,
    images: Option<&Path>,
    hash: Hash,
) -> Result<()> {
    let mut statement=tx.prepare_cached("INSERT INTO formats(content_id,name,fingerprint,bytes,encoding,data,external) VALUES(?1,?2,?3,?4,?5,?6,?7)")?;
    let images = images.filter(|_| content.kind == schema::IMAGE_KIND);
    for (name, format) in &content.formats {
        let encoded;
        let (encoding, bytes) = match &format.data {
            Data::Bytes(bytes) => (0, bytes.as_ref()),
            Data::Files(paths) => {
                encoded = serde_json::to_vec(paths.as_ref()).unwrap();
                (1, encoded.as_slice())
            }
        };
        let external = encoding == 0 && !bytes.is_empty() && images.is_some();
        if let Some(images) = images.filter(|_| external) {
            blobs::write(images, &format.fingerprint, bytes, hash)?;
        }
        statement.execute(params![
            id as i64,
            name,
            format.fingerprint.as_slice(),
            format.data.size() as i64,
            encoding,
            if external { &[][..] } else { bytes },
            external
        ])?;
    }
    Ok(())
}
