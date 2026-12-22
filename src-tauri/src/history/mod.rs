pub mod backup;
pub mod content;
pub mod files;
pub mod preview;
pub mod snapshots;
pub mod storage;

use crate::log::{Logger, now_ms};
use content::{Content, Fingerprint, Hash};
#[cfg(any(windows, test))]
pub use nianlai_store::older;
pub use nianlai_store::{CopyEvent, Ingest};
use nianlai_store::{EditUndo, Edited, MemoryOptions, Metadata, Store};
use serde::Serialize;
use serde_json::json;
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock, RwLock,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

type Changed = Arc<dyn Fn() + Send + Sync>;

/// 新复制的内容先留在内存里，等一小段时间再写盘（A11 临时内容）：
/// 文本扩展等工具借用剪贴板后会很快还原成原来的内容，期间被还原就整条丢弃，从未落盘。
struct Deferred {
    content: Arc<Content>,
    event: CopyEvent,
    partial: bool,
    // 这条之前剪贴板上的内容；剪贴板变回它，就说明这条是临时借用。
    previous: Option<Fingerprint>,
    generation: u64,
}

/// 采集线程拿到的结果：已写入、暂存待写、或判定为临时内容而丢弃。
pub enum Captured {
    Stored(Ingest),
    Deferred,
    Transient,
}

/// 回收站保留天数（B12）：删除满这么久的条目在后台定时检查时物理删除。
pub const TRASH_DAYS: u64 = 7;
const DAY_MS: u64 = 24 * 60 * 60 * 1000;
/// 本次运行里可以按 Ctrl+Z 依次撤销的删除条数。
const UNDO_DEPTH: usize = 50;

/// 回收站里的一条：列表项加上删除时间。
#[derive(Clone, Serialize)]
pub struct Trashed {
    #[serde(flatten)]
    pub item: Preview,
    pub deleted_ms: u64,
}

#[derive(Clone, Serialize)]
pub struct Preview {
    pub(crate) id: usize,
    kind: String,
    preview: String,
    file_names: Vec<String>,
    source: String,
    copied_ms: u64,
    // 同一毫秒内的先后；和 copied_ms 一起作为翻页位置（面板滚到底时带回来取更早的一页）。
    sort_order: i64,
    copy_count: usize,
    partial: bool,
    // E01：收藏状态；favorite_position 是收藏顺序（收藏列表的排序键），永不因复制、搜索、粘贴变化。
    favorite: bool,
    favorite_position: Option<u64>,
    // A06：来源应用的显示名（FileDescription，缺省为文件名或进程名）与图标 PNG 的绝对路径。
    source_name: Option<String>,
    source_icon: Option<String>,
    // M2-6：收藏的标题与备注；不是收藏或没写时为空，不序列化。
    #[serde(skip_serializing_if = "String::is_empty")]
    title: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    note: String,
    // M2-3：文件类条目的失效检查结论；文件都在（或不是文件条目）时不带。
    #[serde(skip_serializing_if = "Option::is_none")]
    file_state: Option<files::Mark>,
}
#[derive(Serialize)]
pub struct Snapshot {
    pub(crate) items: Vec<Preview>,
    total: usize,
    recording: bool,
    last_recorded_ms: Option<u64>,
    store_status: Option<&'static str>,
}
#[derive(Serialize)]
pub struct SearchReply {
    has_more: bool,
    request_id: u64,
    items: Vec<Preview>,
}

// 面板控制器（panel.rs）持有唯一的 History，但字段不对外公开；Tauri 命令（lib.rs）
// 通过这里的进程注册表取当前实例。产品进程只有一个，测试不受影响。
// B10：粘贴旧条目后是否把它移到列表最前；启动和保存设置时更新。
static REUSE_TO_TOP: AtomicBool = AtomicBool::new(true);
pub fn set_reuse_to_top(value: bool) {
    REUSE_TO_TOP.store(value, Ordering::Release);
}
// 内存模式的库：同一套存储层，只是开在内存里；编号与磁盘库错开（见 `MemoryOptions::fallback`）。
fn memory_store(hash: Hash) -> Store {
    Store::open_memory(hash, MemoryOptions::fallback()).expect("内存库应当总能打开")
}
// 把存储层的错误码翻成给用户看的话。
fn label_error(error: nianlai_store::Error) -> String {
    match error {
        nianlai_store::Error::Invalid("reorder_duplicate") => "收藏顺序里有重复".into(),
        nianlai_store::Error::Invalid("reorder_mismatch") => "收藏刚变过，重新打开这页再排".into(),
        nianlai_store::Error::Invalid("not_favorite") => "只有收藏的才能设置标题和备注".into(),
        other => user_message(&other),
    }
}

// 存储层错误翻成用户能看懂的话；原始错误由调用方照常写日志。
// SQLite 的扩展错误码低 8 位是主码：5 忙、6 表被锁、13 磁盘满、8 只读、3 无权限、23 授权拒绝、
// 11 损坏、26 不是数据库、14 打不开；扩展码 1032（只读：库文件被移走）单独说明。
pub(crate) fn user_message(error: &nianlai_store::Error) -> String {
    use nianlai_store::Error;
    use std::io::ErrorKind;
    match error {
        Error::Busy => "正忙，稍后再试".into(),
        Error::Sqlite(code) if matches!(code & 0xff, 5 | 6) => "正忙，稍后再试".into(),
        Error::Sqlite(code) if code & 0xff == 13 => "磁盘满了，腾点地方再试".into(),
        Error::Io(ErrorKind::StorageFull) => "磁盘满了，腾点地方再试".into(),
        // 1032 = SQLITE_READONLY_DBMOVED：打开着的库文件被移走或删除了，要放在“只读”之前。
        Error::Sqlite(1032) => "存东西的文件被挪走或删了，请重新打开拈来".into(),
        Error::Sqlite(code) if matches!(code & 0xff, 3 | 8 | 23) => {
            "存东西的文件夹不让写，看看是不是设成了只读".into()
        }
        Error::Io(ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem) => {
            "存东西的文件夹不让写，看看是不是设成了只读".into()
        }
        Error::Sqlite(code) if matches!(code & 0xff, 11 | 26) => {
            "存东西的文件坏了，可以回到某天的存档".into()
        }
        Error::Sqlite(code) if code & 0xff == 14 => {
            "打不开存东西的文件：可能被挪走、删了，或被别的程序占着".into()
        }
        Error::Io(ErrorKind::NotFound) => {
            "打不开存东西的文件：可能被挪走、删了，或被别的程序占着".into()
        }
        Error::NewerSchema { .. } => "这些东西是新版拈来存的，请先更新拈来".into(),
        Error::Sqlite(code) => format!("没做成，稍后再试（代码 {code}）"),
        Error::Io(kind) => format!("没做成，稍后再试（代码 Io {kind:?}）"),
        Error::Invalid("image_missing" | "image_damaged") => {
            "这张图片的文件丢了或坏了，没法再用".into()
        }
        Error::Invalid(reason) => format!("没做成，稍后再试（代码 Invalid {reason}）"),
        Error::Closed => "没做成，稍后再试（代码 Closed）".into(),
    }
}

// 一次可以撤销的操作：一起删掉的几条，或一次编辑。
enum UndoStep {
    Trash(Vec<usize>),
    Edit(EditUndo),
}

// 这些条目的删除已经了结（恢复了，或又删了一次）：从以前的撤销步骤里去掉。
fn forget_trashed(stack: &mut Vec<UndoStep>, ids: &[usize]) {
    stack.retain_mut(|step| match step {
        UndoStep::Trash(old) => {
            old.retain(|id| !ids.contains(id));
            !old.is_empty()
        }
        UndoStep::Edit(_) => true,
    });
}

#[derive(Clone, serde::Serialize)]
pub struct EditedItem {
    pub item: Preview,
    /// 改成和它们一样而并进来的条目，已经不在列表里。
    pub removed: Vec<usize>,
    pub changed: bool,
}

/// 撤销的结果：恢复的条目（一起删掉的取第一条）、恢复了几条、撤销的是不是编辑。
#[derive(Clone, serde::Serialize)]
pub struct Undone {
    pub item: Preview,
    pub count: usize,
    pub edited: bool,
}

// 全部可变状态聚在 Inner 里；对外只有 History（内部是 Arc<Inner>，可 Clone），各处拿到的是同一份。
pub struct Inner {
    application_guard: Mutex<Option<std::fs::File>>,
    directory: OnceLock<PathBuf>,
    // 永远有一个库：启动时先是内存库，打开磁盘库成功后换成磁盘库；
    // 打不开或完整性检查失败时留在（或换回）内存库。区分两者只看 `Store::is_memory`。
    store: RwLock<Store>,
    // 完整性检查失败而被换下的磁盘库：不再使用，但也不关闭。
    // SQLite 关闭最后一个连接时会把 WAL 检查点写回 history.db、删掉 -wal 并释放 history.lock，
    // 被判损坏的库不能因此被改动；所以像旧版本那样一直持有到进程退出。
    retired: Mutex<Vec<Store>>,
    status: Mutex<Option<&'static str>>,
    // 类型化存储健康（v11）：0 Loading / 1 Ready / 2 Failed；不从界面文案反推。
    store_health: AtomicU8,
    // 最近一次成功读到的“今天记下”计数（日起点, 次数）：只读计数暂时失败时沿用，不改健康状态。
    pub(crate) recorded_today_cache: Mutex<Option<(u64, usize)>>,
    recording: AtomicBool,
    // 托盘记录健康：低两位 0 Starting / 1 Recording / 2 Failed / 3 Stopping；bit 2 为读取线程已终止。
    capture: AtomicU8,
    last_write: Mutex<Option<Instant>>,
    refresh: Mutex<Option<crate::platform::apps::Refresher>>,
    // 待删除（撤销窗口内）的那一条；同一时间只挂一条，新的删除会先提交上一条。
    // 本次运行里的删除和编辑，最近的在最后；Ctrl+Z 跨呼出依次撤销。
    undo_stack: Mutex<Vec<UndoStep>>,
    deferred: Mutex<Option<Deferred>>,
    generation: AtomicU64,
    // 最近一次出现在剪贴板上的内容（含我们自己写回的）。
    last_seen: Mutex<Option<Fingerprint>>,
    changed: Mutex<Option<Changed>>,
    health_changed: Mutex<Option<Changed>>,
    #[cfg(test)]
    injected_store_error: Mutex<Option<nianlai_store::Error>>,
    files: files::Marks,
    // 预览图缓存：见 preview.rs。
    images: Mutex<preview::ImageCache>,
    hash: Hash,
    pub(crate) logger: Logger,
}

#[derive(Clone)]
pub struct History(Arc<Inner>);
impl std::ops::Deref for History {
    type Target = Inner;
    fn deref(&self) -> &Inner {
        &self.0
    }
}
impl History {
    pub fn new(hash: Hash, logger: Logger) -> Self {
        Self(Arc::new(Inner {
            application_guard: Mutex::new(None),
            directory: OnceLock::new(),
            store: RwLock::new(memory_store(hash)),
            retired: Mutex::new(Vec::new()),
            status: Mutex::new(Some("正在打开")),
            store_health: AtomicU8::new(0),
            recorded_today_cache: Mutex::new(None),
            recording: AtomicBool::new(false),
            capture: AtomicU8::new(0),
            last_write: Mutex::new(None),
            refresh: Mutex::new(None),
            undo_stack: Mutex::new(Vec::new()),
            deferred: Mutex::new(None),
            generation: AtomicU64::new(0),
            last_seen: Mutex::new(None),
            changed: Mutex::new(None),
            health_changed: Mutex::new(None),
            #[cfg(test)]
            injected_store_error: Mutex::new(None),
            files: files::Marks::default(),
            images: Mutex::default(),
            hash,
            logger,
        }))
    }
    /// 采集线程的入口：按设置决定立即写入，还是先暂存再写（A11）。
    pub fn capture(
        &self,
        content: Arc<Content>,
        event: CopyEvent,
        partial: bool,
        now: Instant,
    ) -> Result<Captured, String> {
        let policy = crate::capture::rules::gate().policy();
        let window = policy
            .transient
            .then(|| Duration::from_millis(policy.transient_ms));
        self.capture_with(content, event, partial, now, window)
    }
    /// 暂存内容写入后用来通知面板刷新。
    pub fn set_changed(&self, changed: Changed) {
        *self.changed.lock().unwrap() = Some(changed);
    }
    /// 只刷新健康外观，不派发 panel:history-changed，错误路径不改变普通面板事件时序。
    pub fn set_health_changed(&self, changed: Changed) {
        *self.health_changed.lock().unwrap() = Some(changed);
    }
    pub fn notify_health_changed(&self) {
        let changed = self.health_changed.lock().unwrap().clone();
        if let Some(changed) = changed {
            changed();
        }
    }
    #[cfg(test)]
    pub(crate) fn inject_store_error(&self, error: nianlai_store::Error) {
        *self.injected_store_error.lock().unwrap() = Some(error);
    }
    pub fn set_recording(&self, value: bool) {
        self.recording.store(value, Ordering::Release);
        // 低两位是监听生命周期，bit 2 持久记录读取线程已经终止；同一个原子避免交错覆盖。
        self.capture
            .try_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                let reader_failed = current & 0b100;
                let next = if current & 0b11 == 3 {
                    3
                } else if value && reader_failed == 0 {
                    1
                } else {
                    2
                };
                Some(next | reader_failed)
            })
            .expect("记录健康迁移总是产生新状态");
    }
    /// 读取线程 panic、协调失败或意外返回是持久事实，监听重挂不能把它擦掉。
    #[cfg(windows)]
    pub fn fail_capture_reader(&self) {
        self.recording.store(false, Ordering::Release);
        self.capture
            .try_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                let state = if current & 0b11 == 3 { 3 } else { 2 };
                Some(state | 0b100)
            })
            .expect("读取故障迁移总是产生新状态");
    }
    /// 托盘用的记录健康状态（v11）。
    pub fn capture_health(&self) -> crate::health::CaptureHealth {
        match self.capture.load(Ordering::Acquire) & 0b11 {
            1 => crate::health::CaptureHealth::Recording,
            2 => crate::health::CaptureHealth::Failed,
            3 => crate::health::CaptureHealth::Stopping,
            _ => crate::health::CaptureHealth::Starting,
        }
    }
    #[cfg(test)]
    pub fn set_capture_health(&self, health: crate::health::CaptureHealth) {
        let code = match health {
            crate::health::CaptureHealth::Starting => 0,
            crate::health::CaptureHealth::Recording => 1,
            crate::health::CaptureHealth::Failed => 2,
            crate::health::CaptureHealth::Stopping => 3,
        };
        self.capture.store(code, Ordering::Release);
    }
    /// 正常退出前标记：随后的 set_recording(false) 不再当故障（v11）。
    pub fn begin_capture_shutdown(&self) {
        self.capture
            .try_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                Some(3 | (current & 0b100))
            })
            .expect("退出健康迁移总是产生新状态");
    }
    /// 存储健康与旧面板提示并列保存；文案本身不参与判断。
    pub fn store_health(&self) -> crate::health::StoreHealth {
        match self.store_health.load(Ordering::Acquire) {
            1 => crate::health::StoreHealth::Ready,
            2 => crate::health::StoreHealth::Failed,
            _ => crate::health::StoreHealth::Loading,
        }
    }
    fn set_store_health(&self, health: crate::health::StoreHealth) {
        let code = match health {
            crate::health::StoreHealth::Loading => 0,
            crate::health::StoreHealth::Ready => 1,
            crate::health::StoreHealth::Failed => 2,
        };
        self.store_health.store(code, Ordering::Release);
    }
    /// 只有真实的存储/连接错误影响健康；内容校验错误不是存储故障。
    pub(crate) fn note_store_error(&self, error: &nianlai_store::Error) -> bool {
        use nianlai_store::Error;
        let failed = matches!(
            error,
            Error::Sqlite(_)
                | Error::Io(_)
                | Error::Busy
                | Error::Closed
                | Error::NewerSchema { .. }
        );
        if failed {
            self.set_store_health(crate::health::StoreHealth::Failed);
        }
        failed
    }
    #[cfg(windows)]
    pub fn last_write(&self) -> Option<Instant> {
        *self.last_write.lock().unwrap()
    }
    pub fn maintenance(&self, changed: Arc<dyn Fn() + Send + Sync>) {
        let Some(store) = self.store() else {
            return;
        };
        let history = self.clone();
        let logger = self.logger.clone();
        if std::thread::Builder::new().name("history-check".into()).spawn(move || {
            let started=Instant::now();
            let result=store.reader().and_then(|r|r.quick_check());
            logger.event("store_check",json!({"success":result.is_ok(),"elapsed_ms":started.elapsed().as_secs_f64()*1000.0,"error_code":result.as_ref().err().map(ToString::to_string)}));
            if result.is_err() {
                history.fall_back_to_memory("存东西的文件出了问题");
                changed();return;
            }
            history.externalize_images();
            // 启动时先检查一次，之后每小时检查是否到了每日快照的时间（程序常常连开好几天）。
            loop {
                let Some(directory)=history.store_directory() else {return};
                snapshots::automatic(&directory, &logger);
                history.auto_cleanup();
                history.purge_expired();
                history.collect_image_garbage();
                if history.check_files_daily() {
                    history.notify_changed();
                }
                std::thread::sleep(snapshots::CHECK_INTERVAL);
            }
        }).is_err() {self.logger.event("store_check_failed",json!({"error_code":"thread_start"}));}
    }
    // 图片降级成路径时 PNG 存在这里；库没打开（内存模式）也照样用数据目录。
    pub fn exports(&self) -> Option<PathBuf> {
        self.exports_path()
    }
    // 采集线程在内容保存成功后调用：把来源 exe 交给后台刷新显示名和图标（A06）。
    pub fn refresh_source_app(&self, exe_path: &str) {
        if let Some(refresher) = self.refresh.lock().unwrap().as_ref() {
            refresher.refresh(exe_path);
        }
    }
}

impl History {
    pub fn store_directory(&self) -> Option<PathBuf> {
        self.store().map(|store| store.directory().to_path_buf())
    }
    /// 磁盘库；内存模式返回 None。快照、备份、存储统计、图标缓存等只在磁盘库上有意义的功能
    /// 都用它判断“能不能做”，其余功能走 `db()`。
    pub(crate) fn store(&self) -> Option<Store> {
        Some(self.db()).filter(|store| !store.is_memory())
    }
    /// 当前的库（磁盘或内存）。
    pub(crate) fn db(&self) -> Store {
        self.store.read().unwrap().clone()
    }
    /// 完整性检查失败：换成一个全新的内存库。旧库留在磁盘上不动：旧 Store 收进 `retired`，
    /// 不再使用也不 drop（drop 会让 SQLite 做检查点、改动 history.db 和 -wal）。
    fn fall_back_to_memory(&self, status: &'static str) {
        let old = std::mem::replace(&mut *self.store.write().unwrap(), memory_store(self.hash));
        if !old.is_memory() {
            self.retired.lock().unwrap().push(old);
        }
        self.images.lock().unwrap().clear();
        *self.status.lock().unwrap() = Some(status);
        self.set_store_health(crate::health::StoreHealth::Failed);
    }
    pub fn initialize(&self) {
        let location = self.logger.directories.data_source;
        let directory = self.logger.directories.data.clone();
        let _ = self.directory.set(directory.clone());
        // 上次登记的快照恢复要在打开库之前完成。
        snapshots::apply_pending(&directory, &self.logger);
        // 导入备份遗留的临时目录（覆盖要用的那份已在上一步用完）。
        nianlai_store::clean_stale_imports(&directory);
        let opened = (|| {
            *self.application_guard.lock().unwrap() =
                Some(nianlai_store::application_guard(&directory)?);
            Store::open(&directory, self.hash)
        })();
        match opened {
            Ok(store) => {
                let mut report = serde_json::to_value(store.report()).unwrap();
                report["location"] = json!(location);
                self.logger.event("store_opened", report);
                *self.status.lock().unwrap() = None;
                *self.last_seen.lock().unwrap() = store
                    .cache()
                    .items
                    .iter()
                    .max_by_key(|item| item.copied_ms)
                    .map(|item| item.fingerprint);
                // 来源应用的显示名与图标在采集线程之外刷新（A06）：门槛 P95 ≤ 500 ms 不受影响。
                let refresher = crate::platform::apps::start(self.clone(), self.logger.clone());
                *self.refresh.lock().unwrap() = Some(refresher);
                *self.store.write().unwrap() = store;
                self.images.lock().unwrap().clear();
                self.set_store_health(crate::health::StoreHealth::Ready);
            }
            Err(error) => {
                *self.status.lock().unwrap() = Some(
                    if matches!(error, nianlai_store::Error::NewerSchema { .. }) {
                        "这些东西是新版拈来存的，请先更新拈来"
                    } else {
                        "存东西的文件出了问题"
                    },
                );
                self.logger.event(
                    "store_open_failed",
                    json!({"location":location,"error_code":error.to_string()}),
                );
                self.set_store_health(crate::health::StoreHealth::Failed);
            }
        }
        if std::env::var("NIANLAI_G0_SAMPLES").as_deref() == Ok("1") {
            let store = self.db();
            let result = crate::samples::all()
                .into_iter()
                .rev()
                .try_for_each(|sample| {
                    let content = Content::text(&sample.text, self.hash)?;
                    store
                        .seed(
                            content,
                            CopyEvent {
                                time_ms: now_ms(),
                                sequence: 0,
                                source_process: "示例".into(),
                                source_path: String::new(),
                                owner_process: "示例".into(),
                                owner_pid: 0,
                                observed: Instant::now(),
                            },
                        )
                        .map(|_| ())
                        .map_err(|e| e.to_string())
                });
            if let Err(error) = result {
                self.logger
                    .event("store_seed_failed", json!({"error_code":error}));
            }
        }
    }
    // 图片降级成路径时 PNG 存在这里；库没打开（内存模式）也照样用数据目录。
    pub fn exports_path(&self) -> Option<PathBuf> {
        self.directory
            .get()
            .map(|directory| directory.join("exports"))
    }
    // 图标缓存目录（A06）：<数据目录>\icons。
    pub fn icons(&self) -> Option<PathBuf> {
        self.directory
            .get()
            .map(|directory| directory.join("icons"))
    }
    // 图标文件的绝对路径：icon_file 是 icons 目录内的相对名。
    fn icon_path(&self, icon_file: Option<&str>) -> Option<String> {
        let file = icon_file.filter(|file| !file.is_empty())?;
        let directory = self.directory.get()?;
        directory
            .join("icons")
            .join(file)
            .to_str()
            .map(str::to_owned)
    }
    fn preview(&self, item: Metadata) -> Preview {
        Preview {
            id: item.id,
            kind: item.kind,
            preview: item.preview,
            file_names: item.file_names,
            source: if item.source.is_empty() {
                "来源不明".into()
            } else {
                item.source
            },
            copied_ms: item.copied_ms,
            sort_order: item.sort_order,
            copy_count: item.copy_count,
            partial: item.partial,
            favorite: item.favorite,
            favorite_position: item.favorite_position,
            source_name: item.source_name,
            source_icon: self.icon_path(item.icon_file.as_deref()),
            title: item.title,
            note: item.note,
            file_state: None,
        }
    }
    /// 给列表项带上文件失效结论。
    fn annotate(&self, items: &mut [Preview]) {
        for item in items {
            item.file_state = self.files.get(item.id);
        }
    }
    pub fn snapshot(&self) -> Snapshot {
        let cache = self.db().cache();
        let mut snapshot = Snapshot {
            items: cache
                .items
                .into_iter()
                .map(|item| self.preview(item))
                .collect(),
            total: cache.total,
            recording: false,
            last_recorded_ms: cache.last_recorded_ms,
            store_status: None,
        };
        self.annotate(&mut snapshot.items);
        snapshot.recording = self.recording.load(Ordering::Acquire);
        snapshot.store_status = self.status.lock().unwrap().or_else(|| {
            crate::capture::rules::gate()
                .paused()
                .then_some("已暂停记录")
        });
        snapshot
    }
    #[cfg(test)]
    pub fn search(&self, query: &str, request_id: u64) -> Result<SearchReply, String> {
        self.search_filtered(query, request_id, Default::default())
    }
    pub fn search_filtered(
        &self,
        query: &str,
        request_id: u64,
        filter: nianlai_store::SearchFilter,
    ) -> Result<SearchReply, String> {
        let started = Instant::now();
        let store = self.db();
        // 内存库用同一套搜索，日志里仍标 memory_substring，便于从日志区分两种模式。
        let memory = store.is_memory();
        let mut raw_error = None;
        let (result, mode, has_more) = match store
            .reader()
            .and_then(|r| r.search_filtered(query, filter))
        {
            Ok(result) => (
                Ok(result
                    .items
                    .into_iter()
                    .map(|item| self.preview(item))
                    .collect()),
                if memory {
                    json!("memory_substring")
                } else {
                    json!(result.mode)
                },
                result.has_more,
            ),
            Err(error) => {
                raw_error = Some(error.to_string());
                (Err(user_message(&error)), json!("failed"), false)
            }
        };
        self.logger.event("search",json!({"words":query.split_whitespace().count(),"characters":query.chars().count(),"mode":mode,
            "results":result.as_ref().map(Vec::len).ok(),"elapsed_ms":started.elapsed().as_secs_f64()*1000.0,"error_code":raw_error}));
        result.map(|mut items: Vec<Preview>| {
            self.annotate(&mut items);
            SearchReply {
                request_id,
                items,
                has_more,
            }
        })
    }
    fn finish_ingest(&self, result: nianlai_store::Result<Ingest>) -> Result<Ingest, String> {
        if let Err(error) = &result
            && self.note_store_error(error)
        {
            // 内容没变，只让托盘健康外观刷新；不得多发普通面板历史事件。
            self.notify_health_changed();
        } else if result.is_ok()
            && self.store_health() == crate::health::StoreHealth::Failed
            && !self.db().is_memory()
        {
            // 同一磁盘库已经真实写成功才恢复；内存降级可写不代表磁盘故障消失。
            self.set_store_health(crate::health::StoreHealth::Ready);
            self.notify_health_changed();
        }
        // 错误只进日志（采集线程），不给用户看，保持原始文本。
        result.map_err(|e| e.to_string())
    }
    pub fn ingest(
        &self,
        content: Arc<Content>,
        event: CopyEvent,
        partial: bool,
        now: Instant,
    ) -> Result<Ingest, String> {
        #[cfg(test)]
        if let Some(error) = self.injected_store_error.lock().unwrap().take() {
            return self.finish_ingest(Err(error));
        }
        let result = self.db().ingest(content, event, partial, now);
        let result = self.finish_ingest(result)?;
        // 合并到已有 id：它的格式被重写了，缩略图缓存里的旧图要作废。
        if result.merged()
            && let Some(id) = result.record_id
        {
            self.images.lock().unwrap().remove(id);
        }
        Ok(result)
    }
    /// 面板隐藏时调用：释放读连接池里的空闲连接和缩略图缓存（下次用到再按需重建）。
    pub fn release_idle(&self) {
        self.db().release_idle_readers();
        self.images.lock().unwrap().clear();
    }
    fn capture_with(
        &self,
        content: Arc<Content>,
        event: CopyEvent,
        partial: bool,
        now: Instant,
        window: Option<Duration>,
    ) -> Result<Captured, String> {
        let fingerprint = content.fingerprint;
        // 整个过程持锁：暂存内容的写入和新内容的处理按复制顺序进行。
        let mut deferred = self.deferred.lock().unwrap();
        if let Some(pending) = deferred.take() {
            if pending.previous == Some(fingerprint) && pending.content.fingerprint != fingerprint {
                // 剪贴板变回了借用前的内容：暂存的那条丢弃，还原回来的也不算一次新复制。
                *self.last_seen.lock().unwrap() = Some(fingerprint);
                self.logger.event(
                    "capture_transient",
                    json!({"held_ms":pending.event.observed.elapsed().as_secs_f64()*1000.0,"kind":pending.content.kind}),
                );
                return Ok(Captured::Transient);
            }
            self.commit_deferred(pending);
        }
        let previous = self.last_seen.lock().unwrap().replace(fingerprint);
        let Some(window) = window else {
            drop(deferred);
            return self
                .ingest(content, event, partial, now)
                .map(Captured::Stored);
        };
        let generation = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        let shared = self.clone();
        let timer = std::thread::Builder::new()
            .name("history-deferred".into())
            .spawn(move || {
                std::thread::sleep(window);
                let mut deferred = shared.deferred.lock().unwrap();
                if deferred
                    .as_ref()
                    .is_some_and(|pending| pending.generation == generation)
                {
                    let pending = deferred.take().unwrap();
                    shared.commit_deferred(pending);
                }
            });
        let pending = Deferred {
            content,
            event,
            partial,
            previous,
            generation,
        };
        if timer.is_err() {
            // 起不了计时线程就直接写，不能让内容一直留在内存里。
            drop(deferred);
            let Deferred {
                content,
                event,
                partial,
                ..
            } = pending;
            return self
                .ingest(content, event, partial, now)
                .map(Captured::Stored);
        }
        *deferred = Some(pending);
        Ok(Captured::Deferred)
    }
    pub fn flush_deferred(&self) {
        let mut deferred = self.deferred.lock().unwrap();
        if let Some(pending) = deferred.take() {
            self.commit_deferred(pending);
        }
    }
    // 调用方持有 deferred 锁。
    fn commit_deferred(&self, pending: Deferred) {
        let source_path = pending.event.source_path.clone();
        let held_ms = pending.event.observed.elapsed().as_secs_f64() * 1000.0;
        let result = self.ingest(
            pending.content,
            pending.event,
            pending.partial,
            Instant::now(),
        );
        self.logger.event("capture_commit", json!({
            "held_ms":held_ms,"outcome":result.as_ref().ok().map(|r| r.outcome),"reason":result.as_ref().ok().and_then(|r| r.reason),
            "record_id":result.as_ref().ok().and_then(|r| r.record_id),"kind":result.as_ref().ok().and_then(|r| r.kind.clone()),
            "copy_count":result.as_ref().ok().and_then(|r| r.copy_count),"write_ms":result.as_ref().ok().map(|r| r.write_ms),
            "error_code":result.as_ref().err()
        }));
        if let Ok(Ingest {
            record_id: Some(_), ..
        }) = result
        {
            if !source_path.is_empty()
                && let Some(refresher) = self.refresh.lock().unwrap().as_ref()
            {
                refresher.refresh(&source_path);
            }
            let changed = self.changed.lock().unwrap().clone();
            if let Some(changed) = changed {
                changed();
            }
        }
    }
    // 仅在采集、搜索或粘贴工作线程调用；界面用 snapshot，绝不读 BLOB。
    pub fn get(&self, id: usize) -> Result<Option<Arc<Content>>, String> {
        self.load(id).map_err(|e| user_message(&e))
    }
    // 同 `get`，但保留原始错误，给只写日志的调用方。
    pub(crate) fn load(&self, id: usize) -> nianlai_store::Result<Option<Arc<Content>>> {
        self.db().reader().and_then(|r| r.content(id))
    }
    pub fn before_write(
        &self,
        id: usize,
        fingerprint: Fingerprint,
        written: Fingerprint,
        now: Instant,
    ) -> bool {
        let found = self
            .db()
            .before_write(id, fingerprint, written, now)
            .unwrap_or(false);
        if found {
            *self.last_write.lock().unwrap() = Some(now);
            *self.last_seen.lock().unwrap() = Some(written);
        }
        found
    }
    pub fn reuse(&self, id: usize) {
        if !REUSE_TO_TOP.load(Ordering::Acquire) {
            return;
        }
        if let Err(error) = self.db().reuse(id, now_ms()) {
            self.logger.event(
                "store_reuse_failed",
                json!({"error_code":error.to_string()}),
            );
        }
    }
    #[cfg(any(windows, test))]
    pub fn latest_sequence(&self) -> Option<u32> {
        self.db().latest_sequence()
    }
    pub fn skipped_sequence(&self, sequence: u32) {
        if let Err(error) = self.db().skipped_sequence(sequence) {
            self.logger
                .event("store_skip_failed", json!({"error_code":error.to_string()}));
        }
    }
    /// 面板 Delete：移进回收站（B12）。收藏的也可以，确认由界面负责（B13）。
    pub fn delete(&self, id: usize) -> Result<bool, String> {
        let result = self.db().delete(id);
        if let Ok(true) = result {
            self.remember(UndoStep::Trash(vec![id]));
        }
        self.logger.event(
            "history_deleted",
            json!({"trashed":result.as_ref().ok(),"error_code":result.as_ref().err().map(ToString::to_string)}),
        );
        result.map_err(|e| user_message(&e))
    }
    /// 面板里多选后一起删：收藏的跳过。返回移进回收站的编号，撤销一次全部恢复。
    pub fn delete_many(&self, ids: Vec<usize>) -> Result<Vec<usize>, String> {
        let result = self.db().trash_many(ids);
        if let Ok(moved) = &result
            && !moved.is_empty()
        {
            self.files.forget(moved);
            self.remember(UndoStep::Trash(moved.clone()));
        }
        self.logger.event(
            "history_deleted_many",
            json!({"count":result.as_ref().ok().map(Vec::len),"error_code":result.as_ref().err().map(ToString::to_string)}),
        );
        result.map_err(|e| user_message(&e))
    }
    /// 面板里多选后一起收藏 / 取消收藏；已经不在了的跳过。返回改过的条目。
    pub fn set_favorites(&self, ids: &[usize], favorite: bool) -> Result<Vec<Preview>, String> {
        let mut items = Vec::new();
        for id in ids {
            items.extend(self.set_favorite(*id, favorite)?);
        }
        Ok(items)
    }
    /// 编辑一条文字。条目不在了或不是文字返回 None；没有改动时原样返回，`changed` 为假。
    pub fn edit(&self, id: usize, text: &str) -> Result<Option<EditedItem>, String> {
        let result = self.db().edit(id, text);
        self.logger.event(
            "history_edited",
            json!({"record_id":id,"changed":matches!(result, Ok(Edited::Changed(..))),
                "error_code":result.as_ref().err().map(ToString::to_string)}),
        );
        let (item, changed, removed) = match result {
            Ok(Edited::Missing) => return Ok(None),
            Ok(Edited::Unchanged(item)) => (item, false, Vec::new()),
            Ok(Edited::Changed(item, undo)) => {
                let removed = undo.removed().to_vec();
                self.remember(UndoStep::Edit(undo));
                (item, true, removed)
            }
            Err(nianlai_store::Error::Invalid("edit_empty")) => {
                return Err("不能存成空的。不想要这条，可以删除它".into());
            }
            Err(nianlai_store::Error::Invalid("text_too_large")) => {
                return Err("太长了，存不下（最多约 100 万字）".into());
            }
            Err(error) => return Err(user_message(&error)),
        };
        Ok(Some(EditedItem {
            item: self.preview(item),
            removed,
            changed,
        }))
    }
    fn remember(&self, step: UndoStep) {
        let mut stack = self.undo_stack.lock().unwrap();
        if let UndoStep::Trash(ids) = &step {
            forget_trashed(&mut stack, ids);
        }
        stack.push(step);
        if stack.len() > UNDO_DEPTH {
            stack.remove(0);
        }
    }
    /// Ctrl+Z：撤销本次运行里最近的一次删除（可能是几条）或编辑；跨呼出有效。
    pub fn undo(&self) -> Result<Option<Undone>, String> {
        loop {
            let Some(step) = self.undo_stack.lock().unwrap().pop() else {
                self.logger.event("history_undo", json!({"success":false}));
                return Ok(None);
            };
            let (items, edited) = match step {
                UndoStep::Trash(ids) => {
                    let mut items = Vec::new();
                    // 已经从回收站恢复、清掉或又被复制回来的跳过。
                    for id in ids {
                        items.extend(self.restore_trashed(id)?);
                    }
                    (items, false)
                }
                UndoStep::Edit(undo) => (
                    self.db()
                        .undo_edit(undo)
                        .map_err(|e| user_message(&e))?
                        .map(|item| self.preview(item))
                        .into_iter()
                        .collect(),
                    true,
                ),
            };
            let count = items.len();
            // 这一步已经没有可恢复的，继续找上一步。
            if let Some(item) = items.into_iter().next() {
                self.logger.event(
                    "history_undo",
                    json!({"success":true,"edited":edited,"count":count}),
                );
                return Ok(Some(Undone {
                    item,
                    count,
                    edited,
                }));
            }
        }
    }
    /// 回收站里恢复指定条目；不在回收站返回 None。
    pub fn restore(&self, id: usize) -> Result<Option<Preview>, String> {
        let restored = self.restore_trashed(id)?;
        forget_trashed(&mut self.undo_stack.lock().unwrap(), &[id]);
        self.logger
            .event("trash_restored", json!({"success":restored.is_some()}));
        Ok(restored)
    }
    fn restore_trashed(&self, id: usize) -> Result<Option<Preview>, String> {
        self.db()
            .restore(id)
            .map(|item| item.map(|item| self.preview(item)))
            .map_err(|e| user_message(&e))
    }
    pub fn trash(&self) -> Result<Vec<Trashed>, String> {
        let items: Vec<_> = self
            .db()
            .reader()
            .and_then(|r| r.trash())
            .map_err(|e| user_message(&e))?
            .into_iter()
            .map(|(item, deleted_ms)| (self.preview(item), deleted_ms))
            .collect();
        Ok(items
            .into_iter()
            .map(|(item, deleted_ms)| Trashed { item, deleted_ms })
            .collect())
    }
    /// 物理删除：`ids` 为 None 时清空整个回收站。
    pub fn purge(&self, ids: Option<Vec<usize>>) -> Result<usize, String> {
        self.purge_before(ids, u64::MAX, "manual")
    }
    /// 把还存在库里的图片挪成文件（v5 之前存下的、导入备份带进来的），挪完压缩一次把空间还给磁盘。
    /// 分小批进行，每批之间让出写入线程，采集不会被长时间挡住。
    pub fn externalize_images(&self) {
        let Some(store) = self.store() else {
            return;
        };
        let started = Instant::now();
        let (mut moved, mut after) = (0, 0);
        let result = loop {
            match store.externalize(after, 16) {
                Ok((count, Some(last))) => {
                    moved += count;
                    after = last;
                    std::thread::sleep(Duration::from_millis(20));
                }
                Ok((count, None)) => break Ok(moved + count),
                Err(error) => break Err(error),
            }
        };
        if result == Ok(0) {
            return;
        }
        let compacted = result.is_ok().then(|| store.compact());
        self.logger.event(
            "images_externalized",
            json!({"formats":moved,"elapsed_ms":started.elapsed().as_secs_f64()*1000.0,
                "error_code":result.err().map(|e| e.to_string()),
                "compact_error":compacted.and_then(|r| r.err()).map(|e| e.to_string())}),
        );
    }
    /// 后台定时调用：清掉没人引用的图片文件和缩略图（见 nianlai_store::collect_garbage）。
    pub fn collect_image_garbage(&self) {
        let Some(directory) = self.store_directory() else {
            return;
        };
        let result = nianlai_store::collect_garbage(&directory);
        if result
            .as_ref()
            .is_ok_and(|garbage| garbage.images + garbage.thumbnails == 0)
        {
            return;
        }
        self.logger.event(
            "images_collected",
            json!({"images":result.as_ref().ok().map(|g| g.images),
                "image_bytes":result.as_ref().ok().map(|g| g.image_bytes),
                "thumbnails":result.as_ref().ok().map(|g| g.thumbnails),
                "error_code":result.as_ref().err().map(ToString::to_string)}),
        );
    }
    /// 后台定时调用：清掉删除满 TRASH_DAYS 天的。
    pub fn purge_expired(&self) {
        let _ = self.purge_before(
            None,
            now_ms().saturating_sub(TRASH_DAYS * DAY_MS),
            "expired",
        );
    }
    fn purge_before(
        &self,
        ids: Option<Vec<usize>>,
        before_ms: u64,
        reason: &str,
    ) -> Result<usize, String> {
        let result = self.db().purge(ids, before_ms);
        self.images.lock().unwrap().clear();
        if result.as_ref().is_ok_and(|count| *count > 0) || result.is_err() {
            self.logger.event(
                "trash_purged",
                json!({"reason":reason,"count":result.as_ref().ok(),"error_code":result.as_ref().err().map(ToString::to_string)}),
            );
        }
        result.map_err(|e| user_message(&e))
    }
    pub fn favorites(&self) -> Result<Vec<Preview>, String> {
        let mut items: Vec<Preview> = self
            .db()
            .reader()
            .and_then(|r| r.favorites())
            .map(|items| items.into_iter().map(|item| self.preview(item)).collect())
            .map_err(|e| user_message(&e))?;
        self.annotate(&mut items);
        Ok(items)
    }
    pub fn set_favorite(&self, id: usize, favorite: bool) -> Result<Option<Preview>, String> {
        self.db()
            .set_favorite(id, favorite)
            .map(|item| item.map(|item| self.preview(item)))
            .map_err(|e| user_message(&e))
    }
    /// 重排收藏：ids 是界面展示的全部收藏的新顺序。返回新的收藏列表。
    pub fn reorder_favorites(&self, ids: &[usize]) -> Result<Vec<Preview>, String> {
        let mut items: Vec<Preview> = self
            .db()
            .reorder_favorites(ids)
            .map(|items| items.into_iter().map(|item| self.preview(item)).collect())
            .map_err(label_error)?;
        self.annotate(&mut items);
        Ok(items)
    }
    /// 修改收藏的标题与备注；不是收藏则报错。
    pub fn set_favorite_label(
        &self,
        id: usize,
        title: &str,
        note: &str,
    ) -> Result<Preview, String> {
        self.db()
            .set_favorite_label(id, title, note)
            .map(|item| self.preview(item))
            .map_err(label_error)
    }
    pub fn summary(&self) {
        let stats = self.store().as_ref().map(Store::stats).unwrap_or_default();
        self.logger.event("store_summary", json!(stats));
    }
}

#[cfg(test)]
mod gate_tests;
#[cfg(test)]
mod tests;

#[cfg(test)]
mod startup_tests {
    use super::*;
    use crate::settings::{Directories, tests::Directory};
    use std::fs;

    fn directories(directory: &Directory) -> Directories {
        Directories {
            settings_file: directory.0.join("settings.json"),
            data: directory.0.join("configured-data"),
            logs: directory.0.join("logs"),
            data_source: "设置文件指定",
            test_data_dir: false,
        }
    }

    #[test]
    fn initializes_store_and_exports_in_startup_data_directory() {
        let directory = Directory::new();
        let directories = directories(&directory);
        let logger = Logger::with_settings(&directories, 20).unwrap();
        let history = History::new(nianlai_store::hash::sha256, logger);
        history.initialize();
        assert_eq!(history.store().unwrap().directory(), directories.data);
        assert!(directories.data.join("history.db").is_file());
        assert_eq!(history.exports(), Some(directories.data.join("exports")));
        assert_eq!(history.icons(), Some(directories.data.join("icons")));
        assert_eq!(history.snapshot().store_status, None);
        assert!(!directories.settings_file.exists());
    }

    #[test]
    fn stored_and_memory_search_logs_never_include_content_or_queries() {
        const CONTENT: &str = "正文隐私哨兵-9c41e2，包含查询隐私词-8e5b72";
        const QUERY: &str = "查询隐私词-8e5b72";
        for persistent in [false, true] {
            let directory = Directory::new();
            let directories = directories(&directory);
            let logger = Logger::with_settings(&directories, 20).unwrap();
            let history = History::new(nianlai_store::hash::sha256, logger.clone());
            if persistent {
                history.initialize();
                assert!(history.store().is_some());
            }
            let now = Instant::now();
            let saved = history
                .ingest(
                    Content::text(CONTENT, nianlai_store::hash::sha256).unwrap(),
                    CopyEvent {
                        time_ms: now_ms(),
                        sequence: 1,
                        source_process: "privacy-test.exe".into(),
                        source_path: String::new(),
                        owner_process: "privacy-test.exe".into(),
                        owner_pid: 1,
                        observed: now,
                    },
                    false,
                    now,
                )
                .unwrap();
            let result = history.search(QUERY, 1).unwrap();
            assert_eq!(result.items.len(), 1);
            assert_eq!(result.items[0].id, saved.record_id.unwrap());
            assert_eq!(result.items[0].preview, CONTENT);
            assert!(
                history
                    .search("零结果查询哨兵-3fd610", 2)
                    .unwrap()
                    .items
                    .is_empty()
            );
            history.summary();
            logger.flush();
            let text = fs::read_dir(&directories.logs)
                .unwrap()
                .map(|entry| fs::read_to_string(entry.unwrap().path()).unwrap())
                .collect::<String>();
            for private in [CONTENT, QUERY, "零结果查询哨兵-3fd610"] {
                assert!(!text.contains(private));
            }
            let rows: Vec<serde_json::Value> = text
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect();
            assert_eq!(
                rows.iter().filter(|row| row["event"] == "search").count(),
                2
            );
            for row in rows {
                for field in [
                    "text",
                    "title",
                    "window_title",
                    "clipboard_text",
                    "query",
                    "preview",
                    "content",
                ] {
                    assert!(row.get(field).is_none(), "日志不应包含字段 {field}");
                }
            }
        }
    }

    #[test]
    fn newer_schema_in_startup_directory_preserves_database_and_reports_upgrade() {
        let directory = Directory::new();
        let directories = directories(&directory);
        let mut database =
            include_bytes!("../../../crates/nianlai-store/tests/fixtures/v1.db").to_vec();
        // SQLite 文件头的 user_version 位于第 60 字节；夹具无 WAL，直接构造更新版本的库。
        database[60..64].copy_from_slice(&(nianlai_store::VERSION + 1).to_be_bytes());
        fs::create_dir(&directories.data).unwrap();
        let database_file = directories.data.join("history.db");
        fs::write(&database_file, &database).unwrap();
        let logger = Logger::with_settings(&directories, 20).unwrap();
        let history = History::new(nianlai_store::hash::sha256, logger);
        history.initialize();
        assert!(history.store().is_none());
        assert_eq!(
            history.snapshot().store_status,
            Some("这些东西是新版拈来存的，请先更新拈来")
        );
        assert_eq!(history.exports(), Some(directories.data.join("exports")));
        assert_eq!(fs::read(database_file).unwrap(), database);
        assert!(!directories.data.join("backups").exists());
    }

    #[test]
    fn task2_health_store_status_text_is_not_a_health_signal() {
        let directory = Directory::new();
        let directories = directories(&directory);
        let logger = Logger::with_settings(&directories, 20).unwrap();
        let history = History::new(nianlai_store::hash::sha256, logger);
        assert_eq!(history.health().store, crate::health::StoreHealth::Loading);
        history.initialize();
        assert_eq!(history.health().store, crate::health::StoreHealth::Ready);
        // store_status 是旧面板文案，不是故障枚举；即使文案变化也不能凭它猜健康状态。
        *history.status.lock().unwrap() = Some("与存储健康无关的界面提示");
        assert_eq!(history.health().store, crate::health::StoreHealth::Ready);
        assert_eq!(
            history.snapshot().store_status,
            Some("与存储健康无关的界面提示")
        );
    }

    #[test]
    fn task2_health_open_failure_and_memory_fallback_are_typed_and_reopen_recovers() {
        let directory = Directory::new();
        let mut directories = directories(&directory);
        directories.data = directory.0.join("blocked");
        fs::write(&directories.data, b"not a directory").unwrap();
        let logger = Logger::with_settings(&directories, 20).unwrap();
        let history = History::new(nianlai_store::hash::sha256, logger);
        history.initialize();
        assert_eq!(history.health().store, crate::health::StoreHealth::Failed);
        assert_eq!(
            history.snapshot().store_status,
            Some("存东西的文件出了问题")
        );

        fs::remove_file(&directories.data).unwrap();
        history.initialize();
        assert_eq!(history.health().store, crate::health::StoreHealth::Ready);
        assert_eq!(history.snapshot().store_status, None);
        history.fall_back_to_memory("存东西的文件出了问题");
        assert_eq!(history.health().store, crate::health::StoreHealth::Failed);
        assert_eq!(
            history.snapshot().store_status,
            Some("存东西的文件出了问题")
        );
    }

    #[test]
    fn task2_health_storage_write_failures_do_not_rewrite_legacy_status() {
        let directory = Directory::new();
        let first_directories = directories(&directory);
        let logger = Logger::with_settings(&first_directories, 20).unwrap();
        let history = History::new(nianlai_store::hash::sha256, logger);
        history.initialize();
        assert!(history.note_store_error(&nianlai_store::Error::Sqlite(13)));
        assert_eq!(history.health().store, crate::health::StoreHealth::Failed);
        assert_eq!(history.snapshot().store_status, None);

        let other_directory = Directory::new();
        let other_directories = directories(&other_directory);
        let other = History::new(
            nianlai_store::hash::sha256,
            Logger::with_settings(&other_directories, 20).unwrap(),
        );
        other.initialize();
        assert!(!other.note_store_error(&nianlai_store::Error::Invalid("text_too_large")));
        assert_eq!(other.health().store, crate::health::StoreHealth::Ready);
    }

    #[test]
    fn task2_fix_ingest_error_notifies_health_without_panel_history_event() {
        let directory = Directory::new();
        let directories = directories(&directory);
        let logger = Logger::with_settings(&directories, 20).unwrap();
        let history = History::new(nianlai_store::hash::sha256, logger);
        history.initialize();
        let panel_events = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let health_events = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let panel_counter = panel_events.clone();
        history.set_changed(Arc::new(move || {
            panel_counter.fetch_add(1, Ordering::Relaxed);
        }));
        let health_counter = health_events.clone();
        history.set_health_changed(Arc::new(move || {
            health_counter.fetch_add(1, Ordering::Relaxed);
        }));
        history.inject_store_error(nianlai_store::Error::Sqlite(13));
        let now = Instant::now();
        let error = history
            .ingest(
                Content::text("真实 ingest 错误注入", nianlai_store::hash::sha256).unwrap(),
                CopyEvent {
                    time_ms: 1_700_000_000_000,
                    sequence: 1,
                    source_process: "health-test.exe".into(),
                    source_path: String::new(),
                    owner_process: "health-test.exe".into(),
                    owner_pid: 1,
                    observed: now,
                },
                false,
                now,
            )
            .unwrap_err();
        assert!(!error.is_empty());
        assert_eq!(history.health().store, crate::health::StoreHealth::Failed);
        assert_eq!(history.snapshot().store_status, None);
        assert_eq!(history.db().copied_since(0).unwrap(), 0);
        assert_eq!(
            panel_events.load(Ordering::Relaxed),
            0,
            "错误不得新增普通面板历史事件"
        );
        assert_eq!(
            health_events.load(Ordering::Relaxed),
            1,
            "只独立通知托盘健康"
        );
    }

    #[test]
    fn task14_disk_ingest_success_recovers_failed_health_once() {
        let directory = Directory::new();
        let directories = directories(&directory);
        let logger = Logger::with_settings(&directories, 20).unwrap();
        let history = History::new(nianlai_store::hash::sha256, logger);
        history.initialize();
        let panel_events = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let health_events = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let panel_counter = panel_events.clone();
        history.set_changed(Arc::new(move || {
            panel_counter.fetch_add(1, Ordering::Relaxed);
        }));
        let health_counter = health_events.clone();
        history.set_health_changed(Arc::new(move || {
            health_counter.fetch_add(1, Ordering::Relaxed);
        }));
        let now = Instant::now();
        let ingest = |text: &str, sequence: u32| {
            history.ingest(
                Content::text(text, nianlai_store::hash::sha256).unwrap(),
                CopyEvent {
                    time_ms: 1_700_000_000_000 + u64::from(sequence),
                    sequence,
                    source_process: "health-test.exe".into(),
                    source_path: String::new(),
                    owner_process: "health-test.exe".into(),
                    owner_pid: 1,
                    observed: now,
                },
                false,
                now,
            )
        };

        history.inject_store_error(nianlai_store::Error::Sqlite(13));
        ingest("故障中的写入", 1).unwrap_err();
        assert_eq!(history.health().store, crate::health::StoreHealth::Failed);
        assert_eq!(health_events.load(Ordering::Relaxed), 1);

        let recovered = ingest("磁盘恢复后的真实记录", 2).unwrap();
        assert_eq!(history.health().store, crate::health::StoreHealth::Ready);
        assert_eq!(health_events.load(Ordering::Relaxed), 2, "恢复只通知一次");
        let id = recovered.record_id.unwrap();
        assert!(
            history.load(id).unwrap().is_some(),
            "恢复后的真实磁盘记录可读"
        );
        assert_eq!(
            panel_events.load(Ordering::Relaxed),
            0,
            "健康恢复不新增面板历史事件"
        );

        ingest("恢复后的第二次真实记录", 3).unwrap();
        assert_eq!(history.health().store, crate::health::StoreHealth::Ready);
        assert_eq!(
            health_events.load(Ordering::Relaxed),
            2,
            "后续成功不反复通知恢复"
        );
        assert_eq!(panel_events.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn task14_memory_ingest_does_not_fake_disk_health_recovery() {
        let directory = Directory::new();
        let directories = directories(&directory);
        let logger = Logger::with_settings(&directories, 20).unwrap();
        let history = History::new(nianlai_store::hash::sha256, logger);
        history.initialize();
        history.fall_back_to_memory("存东西的文件出了问题");
        let health_events = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let health_counter = health_events.clone();
        history.set_health_changed(Arc::new(move || {
            health_counter.fetch_add(1, Ordering::Relaxed);
        }));
        let now = Instant::now();
        let saved = history
            .ingest(
                Content::text("内存降级中的真实记录", nianlai_store::hash::sha256).unwrap(),
                CopyEvent {
                    time_ms: 1_700_000_000_000,
                    sequence: 1,
                    source_process: "health-test.exe".into(),
                    source_path: String::new(),
                    owner_process: "health-test.exe".into(),
                    owner_pid: 1,
                    observed: now,
                },
                false,
                now,
            )
            .unwrap();
        assert_eq!(history.health().store, crate::health::StoreHealth::Failed);
        assert_eq!(
            health_events.load(Ordering::Relaxed),
            0,
            "内存可写不等于磁盘恢复"
        );
        assert!(history.load(saved.record_id.unwrap()).unwrap().is_some());
    }

    // 命令层（lib.rs）拿到的就是这个 History 句柄，磁盘与内存模式行为一致（M1-S）。
    #[test]
    #[cfg(windows)]
    fn history_serves_favorites_for_stored_and_memory_modes() {
        for persistent in [false, true] {
            let directory = Directory::new();
            let directories = directories(&directory);
            let logger = Logger::with_settings(&directories, 20).unwrap();
            let history = History::new(nianlai_store::hash::sha256, logger);
            if persistent {
                history.initialize();
            }
            let shared = &history;
            let now = Instant::now();
            let saved = shared
                .ingest(
                    Content::text("收藏注册表", nianlai_store::hash::sha256).unwrap(),
                    CopyEvent {
                        time_ms: now_ms(),
                        sequence: 1,
                        source_process: "registry-test.exe".into(),
                        source_path: r"C:\Tools\registry-test.exe".into(),
                        owner_process: "registry-test.exe".into(),
                        owner_pid: 1,
                        observed: now,
                    },
                    false,
                    now,
                )
                .unwrap();
            let id = saved.record_id.unwrap();
            assert!(shared.set_favorite(id, true).unwrap().unwrap().favorite);
            let favorites = shared.favorites().unwrap();
            assert_eq!(favorites.len(), 1);
            assert_eq!(favorites[0].id, id);
            assert_eq!(favorites[0].favorite_position, Some(1));
            assert_eq!(favorites[0].source_name.as_deref(), Some("registry-test"));
            // 图标要等后台线程刷新（测试不等待），此处为空。
            assert_eq!(favorites[0].source_icon, None);
            assert!(!shared.set_favorite(id, false).unwrap().unwrap().favorite);
            assert!(shared.favorites().unwrap().is_empty());
            // 列表快照同样带收藏字段。
            let listed = shared.snapshot();
            assert!(listed.items.iter().all(|item| !item.favorite));
        }
    }

    // M2-6：重排、标题备注（含搜索）与 reuse_to_top 开关，存储模式和内存模式行为一致。
    #[test]
    fn reorder_labels_search_and_reuse_switch_work_in_both_modes() {
        for persistent in [false, true] {
            let directory = Directory::new();
            let directories = directories(&directory);
            let logger = Logger::with_settings(&directories, 20).unwrap();
            let history = History::new(nianlai_store::hash::sha256, logger);
            if persistent {
                history.initialize();
            }
            let shared = &history;
            let now = Instant::now();
            let mut ids = Vec::new();
            for sequence in 1..=3u32 {
                let saved = shared
                    .ingest(
                        Content::text(&format!("整理内容{sequence}"), nianlai_store::hash::sha256)
                            .unwrap(),
                        CopyEvent {
                            time_ms: now_ms() + sequence as u64,
                            sequence,
                            source_process: "organize.exe".into(),
                            source_path: String::new(),
                            owner_process: "organize.exe".into(),
                            owner_pid: 1,
                            observed: now,
                        },
                        false,
                        now,
                    )
                    .unwrap();
                ids.push(saved.record_id.unwrap());
            }
            let (a, b, c) = (ids[0], ids[1], ids[2]);
            for id in [a, b, c] {
                shared.set_favorite(id, true).unwrap().unwrap();
            }
            let order = |shared: &History| {
                shared
                    .favorites()
                    .unwrap()
                    .into_iter()
                    .map(|item| item.id)
                    .collect::<Vec<_>>()
            };
            assert_eq!(order(shared), vec![a, b, c]);
            // 重排：返回新列表并持久生效。
            let reordered = shared.reorder_favorites(&[c, a, b]).unwrap();
            assert_eq!(
                reordered.iter().map(|i| i.id).collect::<Vec<_>>(),
                vec![c, a, b]
            );
            assert_eq!(order(shared), vec![c, a, b]);
            // 错误：重复、非收藏、缺项；不改变顺序，并给中文提示。
            for bad in [vec![c, c, b], vec![c, a, 9999], vec![c, a]] {
                let error = shared.reorder_favorites(&bad).err().unwrap();
                assert!(error.contains("收藏"), "{error}");
                assert_eq!(order(shared), vec![c, a, b]);
            }
            // 标题备注：清理、上限、非收藏报错。
            let labeled = shared
                .set_favorite_label(a, "  发票\n清单 ", "\n备注 xyzzy\n第二行\n")
                .unwrap();
            assert_eq!(labeled.title, "发票 清单");
            assert_eq!(labeled.note, "备注 xyzzy\n第二行");
            let long = shared
                .set_favorite_label(b, &"t".repeat(300), &"n".repeat(3000))
                .unwrap();
            assert_eq!(long.title.chars().count(), 200);
            assert_eq!(long.note.chars().count(), 2000);
            shared.set_favorite_label(b, "", "").unwrap();
            shared.set_favorite(c, false).unwrap().unwrap();
            assert!(shared.set_favorite_label(c, "x", "y").is_err());
            assert!(order(shared).iter().all(|id| *id != c));
            // 列表项与收藏列表带标题备注；序列化时空串不输出。
            let favorites = shared.favorites().unwrap();
            let item = favorites.iter().find(|i| i.id == a).unwrap();
            assert_eq!(item.title, "发票 清单");
            let json = serde_json::to_value(&favorites[..]).unwrap();
            let plain = json
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["id"] == b)
                .unwrap();
            assert!(plain.get("title").is_none() && plain.get("note").is_none());
            // 搜索覆盖标题与备注。
            let found = |shared: &History, query: &str| {
                shared
                    .search(query, 1)
                    .unwrap()
                    .items
                    .into_iter()
                    .map(|i| i.id)
                    .collect::<Vec<_>>()
            };
            assert_eq!(found(shared, "XYZZY"), vec![a]);
            assert_eq!(found(shared, "发票"), vec![a]);
            // reuse_to_top：关闭时粘贴旧条目不挪位置，打开时挪到最前。
            let newest = |shared: &History| shared.snapshot().items[0].id;
            assert_eq!(newest(shared), c);
            set_reuse_to_top(false);
            shared.reuse(a);
            let kept = newest(shared);
            set_reuse_to_top(true);
            assert_eq!(kept, c);
            // 让当前时间越过测试写入的未来 1–3ms，保留真实 reuse 的排序语义。
            std::thread::sleep(Duration::from_millis(10));
            shared.reuse(a);
            assert_eq!(newest(shared), a);
        }
    }

    // 多选一起删、一起收藏，和编辑：按操作先后撤销，一次撤销一步。
    #[test]
    fn batch_delete_favorite_and_edit_undo_in_order() {
        let directory = Directory::new();
        let logger = Logger::with_settings(&directories(&directory), 20).unwrap();
        let history = History::new(nianlai_store::hash::sha256, logger);
        let now = Instant::now();
        let save = |text: &str, sequence: u32| {
            history
                .ingest(
                    Content::text(text, nianlai_store::hash::sha256).unwrap(),
                    CopyEvent {
                        time_ms: u64::from(sequence),
                        sequence,
                        source_process: "batch-test.exe".into(),
                        source_path: String::new(),
                        owner_process: "batch-test.exe".into(),
                        owner_pid: sequence,
                        observed: now,
                    },
                    false,
                    now,
                )
                .unwrap()
                .record_id
                .unwrap()
        };
        let ids: Vec<usize> = (1..=4).map(|n| save(&format!("条目{n}"), n)).collect();
        let changed = history.set_favorites(&[ids[0], 999], true).unwrap();
        assert_eq!(changed.len(), 1);
        assert!(changed[0].favorite);
        let edited = history.edit(ids[1], "改过").unwrap().unwrap();
        assert!(edited.changed && edited.item.id == ids[1]);
        assert!(!history.edit(ids[1], "改过").unwrap().unwrap().changed);
        assert!(history.edit(ids[1], "  ").is_err());
        assert!(history.edit(999, "x").unwrap().is_none());
        // 收藏的那条不删。
        assert_eq!(history.delete_many(ids[..3].to_vec()).unwrap(), ids[1..3]);
        assert_eq!(history.snapshot().total, 2);
        let undone = history.undo().unwrap().unwrap();
        assert_eq!((undone.count, undone.edited), (2, false));
        assert_eq!(history.snapshot().total, 4);
        let undone = history.undo().unwrap().unwrap();
        assert!(undone.edited && undone.item.preview == "条目2");
        assert!(history.undo().unwrap().is_none());
    }

    // 面板 Delete：撤销窗口内条目从快照和搜索里消失、可撤销；收藏拒删；再次复制取消挂起；退出前提交。
    #[test]
    fn delete_goes_to_trash_and_undo_restore_purge_work_in_stored_and_memory_modes() {
        for persistent in [false, true] {
            let directory = Directory::new();
            let directories = directories(&directory);
            let logger = Logger::with_settings(&directories, 20).unwrap();
            let history = History::new(nianlai_store::hash::sha256, logger);
            if persistent {
                history.initialize();
            }
            let shared = &history;
            let now = Instant::now();
            let save = |text: &str, sequence: u32| {
                shared
                    .ingest(
                        Content::text(text, nianlai_store::hash::sha256).unwrap(),
                        CopyEvent {
                            time_ms: now_ms(),
                            sequence,
                            source_process: "delete-test.exe".into(),
                            source_path: String::new(),
                            owner_process: "delete-test.exe".into(),
                            owner_pid: 1,
                            observed: now,
                        },
                        false,
                        now,
                    )
                    .unwrap()
                    .record_id
                    .unwrap()
            };
            let kept = save("删除注册表甲", 1);
            let removed = save("删除注册表乙", 2);
            let ids = |shared: &History| {
                shared
                    .snapshot()
                    .items
                    .iter()
                    .map(|item| item.id)
                    .collect::<Vec<_>>()
            };
            let third = save("删除注册表丙", 3);
            shared.set_favorite(kept, true).unwrap().unwrap();
            let in_trash = |shared: &History| {
                shared
                    .trash()
                    .unwrap()
                    .iter()
                    .map(|t| t.item.id)
                    .collect::<Vec<_>>()
            };
            // 收藏的也能删（界面确认），进回收站；列表、搜索、收藏都看不到。
            assert!(shared.delete(kept).unwrap());
            assert!(shared.delete(removed).unwrap());
            assert!(!shared.delete(removed).unwrap());
            assert_eq!(ids(shared), [third]);
            assert_eq!(shared.snapshot().total, 1);
            assert!(shared.favorites().unwrap().is_empty());
            assert!(
                shared
                    .search("删除注册表", 1)
                    .unwrap()
                    .items
                    .iter()
                    .all(|item| item.id == third)
            );
            assert_eq!(in_trash(shared), [removed, kept]);
            // Ctrl+Z 依次撤销最近的删除，与呼出无关；收藏恢复后仍是收藏。
            assert_eq!(shared.undo().unwrap().unwrap().item.id, removed);
            let restored = shared.undo().unwrap().unwrap().item;
            assert!(restored.id == kept && restored.favorite);
            assert!(shared.undo().unwrap().is_none());
            assert_eq!(ids(shared), [third, removed, kept]);
            // 回收站里的内容再被复制：回到列表，撤销栈里的这条跳过。
            assert!(shared.delete(removed).unwrap());
            assert!(shared.delete(third).unwrap());
            assert_eq!(save("删除注册表乙", 4), removed);
            assert_eq!(in_trash(shared), [third]);
            assert_eq!(shared.undo().unwrap().unwrap().item.id, third);
            assert!(shared.undo().unwrap().is_none());
            // 从回收站恢复指定条目、物理删除指定条目、清空、过期清理。
            assert!(shared.delete(third).unwrap());
            assert!(shared.delete(removed).unwrap());
            assert_eq!(shared.restore(third).unwrap().unwrap().id, third);
            assert!(shared.restore(third).unwrap().is_none());
            assert_eq!(shared.purge(Some(vec![removed, third])).unwrap(), 1);
            assert!(shared.get(removed).unwrap().is_none());
            assert!(shared.delete(third).unwrap());
            shared.purge_expired();
            assert_eq!(in_trash(shared), [third], "未满保留期");
            assert_eq!(shared.purge(None).unwrap(), 1);
            assert!(in_trash(shared).is_empty());
            assert!(shared.undo().unwrap().is_none());
            assert!(shared.get(kept).unwrap().is_some());
        }
    }

    #[cfg(windows)]
    #[test]
    fn full_text_comes_in_chunks_and_images_render_with_original_size() {
        let directory = Directory::new();
        let directories = directories(&directory);
        let logger = Logger::with_settings(&directories, 20).unwrap();
        let history = History::new(nianlai_store::hash::sha256, logger);
        history.initialize();
        let shared = &history;
        let now = Instant::now();
        let save = |content: Arc<Content>, sequence: u32| {
            shared
                .ingest(
                    content,
                    CopyEvent {
                        time_ms: now_ms(),
                        sequence,
                        source_process: "preview-test.exe".into(),
                        source_path: String::new(),
                        owner_process: "preview-test.exe".into(),
                        owner_pid: 1,
                        observed: now,
                    },
                    false,
                    now,
                )
                .unwrap()
                .record_id
                .unwrap()
        };
        // 3,750 字的长文（含 Emoji，按字符计）：完整预览先给前 2,000 字，再给全部。
        let long: String = "长文😀".repeat(1250);
        let text = save(
            Content::text(&long, nianlai_store::hash::sha256).unwrap(),
            1,
        );
        let first = shared.full_text(text, Some(2000)).unwrap().unwrap();
        assert_eq!((first.shown, first.total), (2000, 3750));
        assert_eq!(first.text.chars().count(), 2000);
        let all = shared.full_text(text, None).unwrap().unwrap();
        assert_eq!((all.shown, all.total), (3750, 3750));
        assert_eq!(all.text, long);
        assert!(
            shared.image(text, Some(100)).unwrap().is_none(),
            "文字不是图片"
        );

        // 300×100 的 24 位图：缩略图也带回原图尺寸。
        let mut dib = vec![0u8; 40];
        dib[..4].copy_from_slice(&40u32.to_le_bytes());
        dib[4..8].copy_from_slice(&300i32.to_le_bytes());
        dib[8..12].copy_from_slice(&100i32.to_le_bytes());
        dib[12..14].copy_from_slice(&1u16.to_le_bytes());
        dib[14..16].copy_from_slice(&24u16.to_le_bytes());
        dib.extend(std::iter::repeat_n(120u8, 900 * 100));
        let picture = save(
            Content::new(
                std::collections::BTreeMap::from([(
                    content::DIB.to_owned(),
                    content::Data::Bytes(dib.into()),
                )]),
                nianlai_store::hash::sha256,
            )
            .unwrap(),
            2,
        );
        let thumb = shared.image(picture, Some(120)).unwrap().unwrap();
        assert_eq!((thumb.width, thumb.height), (300, 100));
        assert!(thumb.url.starts_with("data:image/png;base64,"));
        let original = shared.image(picture, None).unwrap().unwrap();
        assert!(original.url.len() > thumb.url.len(), "原尺寸比缩略图大");
        assert!(
            shared.full_text(picture, Some(10)).unwrap().is_none(),
            "图片没有文字"
        );
        assert!(shared.image(9999, None).unwrap().is_none());
    }

    #[test]
    fn missing_files_are_marked_cleaned_into_trash_and_skipped_when_pasting() {
        let directory = Directory::new();
        let directories = directories(&directory);
        let logger = Logger::with_settings(&directories, 20).unwrap();
        let history = History::new(nianlai_store::hash::sha256, logger);
        history.initialize();
        let shared = &history;
        let files = directory.0.join("files");
        fs::create_dir_all(&files).unwrap();
        let (kept, gone) = (files.join("在.txt"), files.join("不在.txt"));
        fs::write(&kept, "a").unwrap();
        fs::write(&gone, "b").unwrap();
        let now = Instant::now();
        let save = |paths: Vec<String>, sequence: u32| {
            let content = Content::new(
                std::collections::BTreeMap::from([(
                    content::FILES.to_owned(),
                    content::Data::Files(paths.into()),
                )]),
                nianlai_store::hash::sha256,
            )
            .unwrap();
            shared
                .ingest(
                    content,
                    CopyEvent {
                        time_ms: now_ms(),
                        sequence,
                        source_process: "explorer.exe".into(),
                        source_path: String::new(),
                        owner_process: "explorer.exe".into(),
                        owner_pid: 1,
                        observed: now,
                    },
                    false,
                    now,
                )
                .unwrap()
                .record_id
                .unwrap()
        };
        let path = |p: &std::path::Path| p.to_string_lossy().into_owned();
        let both = save(vec![path(&kept), path(&gone)], 1);
        let only_gone = save(vec![path(&gone)], 2);
        assert!(!shared.check_files(None, "test"), "文件都在，没有变化");
        fs::remove_file(&gone).unwrap();
        assert!(shared.check_files(None, "test"));
        let state = |id| {
            shared
                .snapshot()
                .items
                .into_iter()
                .find(|item| item.id == id)
                .and_then(|item| item.file_state)
                .map(|mark| mark.state)
        };
        assert_eq!(state(both), Some("partial"));
        assert_eq!(state(only_gone), Some("missing"));
        let overview = shared.storage_overview().unwrap();
        assert_eq!((overview.files.missing, overview.files.partial), (1, 1));
        assert!(overview.files.checked_ms.is_some());

        // 粘贴：部分不在只留还在的，全部不在就不粘贴。
        match history.usable_files(&shared.get(both).unwrap().unwrap()) {
            files::Usable::Partial(filtered, skipped) => {
                assert_eq!(skipped, 1);
                assert!(matches!(&filtered.formats[content::FILES].data,
                    content::Data::Files(paths) if paths.to_vec() == [path(&kept)]));
            }
            _ => panic!("应该只粘贴还在的文件"),
        }
        assert!(matches!(
            history.usable_files(&shared.get(only_gone).unwrap().unwrap()),
            files::Usable::Nothing
        ));

        // 清理只清全部不在的，进回收站后不再算失效；恢复回来下次检查再标。
        assert_eq!(shared.clean_missing().unwrap(), 1);
        assert_eq!(state(both), Some("partial"));
        let overview = shared.storage_overview().unwrap();
        assert_eq!((overview.files.missing, overview.trashed.count), (0, 1));
        shared.restore(only_gone).unwrap().unwrap();
        assert!(shared.check_files(None, "test"));
        assert_eq!(state(only_gone), Some("missing"));
        let paths = shared.file_paths(both).unwrap().unwrap();
        assert_eq!(
            paths.iter().map(|p| p.state).collect::<Vec<_>>(),
            [files::PathState::Present, files::PathState::Missing]
        );
        assert!(shared.file_paths(9999).unwrap().is_none());
    }
}

#[cfg(test)]
mod deferred_tests {
    use super::*;
    use crate::settings::{Directories, tests::Directory};
    use std::sync::atomic::AtomicUsize;

    const WINDOW: Duration = Duration::from_millis(200);

    fn history(directory: &Directory) -> History {
        let directories = Directories {
            settings_file: directory.0.join("settings.json"),
            data: directory.0.join("data"),
            logs: directory.0.join("logs"),
            data_source: "设置文件指定",
            test_data_dir: false,
        };
        let logger = Logger::with_settings(&directories, 20).unwrap();
        let history = History::new(nianlai_store::hash::sha256, logger);
        history.initialize();
        assert!(history.store().is_some());
        history
    }

    fn capture(history: &History, text: &str, sequence: u32, window: Option<Duration>) -> Captured {
        let now = Instant::now();
        History::capture_with(
            history,
            Content::text(text, nianlai_store::hash::sha256).unwrap(),
            CopyEvent {
                time_ms: now_ms() + sequence as u64,
                sequence,
                source_process: "expander.exe".into(),
                source_path: String::new(),
                owner_process: "expander.exe".into(),
                owner_pid: 1,
                observed: now,
            },
            false,
            now,
            window,
        )
        .unwrap()
    }

    fn previews(history: &History) -> Vec<(String, usize)> {
        history
            .snapshot()
            .items
            .into_iter()
            .map(|item| (item.preview, item.copy_count))
            .collect()
    }

    #[test]
    fn restored_clipboard_drops_the_borrowed_content_without_writing_it() {
        let directory = Directory::new();
        let history = history(&directory);
        assert!(matches!(
            capture(&history, "原来的内容", 1, None),
            Captured::Stored(_)
        ));
        assert!(matches!(
            capture(&history, "展开的地址-7f3a", 2, Some(WINDOW)),
            Captured::Deferred
        ));
        assert!(matches!(
            capture(&history, "原来的内容", 3, Some(WINDOW)),
            Captured::Transient
        ));
        std::thread::sleep(WINDOW * 2);
        history.flush_deferred();
        assert_eq!(previews(&history), [("原来的内容".to_owned(), 1)]);
        assert!(history.search("展开的地址", 1).unwrap().items.is_empty());
    }

    #[test]
    fn content_that_stays_is_written_after_the_window() {
        let directory = Directory::new();
        let history = history(&directory);
        let notified = Arc::new(AtomicUsize::new(0));
        let counter = notified.clone();
        let (completed, ready) = std::sync::mpsc::channel();
        history.set_changed(Arc::new(move || {
            counter.fetch_add(1, Ordering::Relaxed);
            let _ = completed.send(());
        }));
        assert!(matches!(
            capture(&history, "留下的内容", 1, Some(WINDOW)),
            Captured::Deferred
        ));
        assert!(previews(&history).is_empty());
        ready
            .recv_timeout(Duration::from_secs(10))
            .expect("暂存内容写入通知超时");
        // 保留完整窗口后的观察期，迟到的重复写入也必须被发现。
        std::thread::sleep(WINDOW * 3);
        assert_eq!(previews(&history), [("留下的内容".to_owned(), 1)]);
        assert_eq!(notified.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn a_new_copy_or_flush_writes_the_pending_one_in_order() {
        let directory = Directory::new();
        let history = history(&directory);
        capture(&history, "第一条", 1, Some(WINDOW));
        capture(&history, "第二条", 2, Some(WINDOW));
        // 新复制到来时先写入上一条；呼出面板时立刻写入暂存的这条。
        assert_eq!(previews(&history), [("第一条".to_owned(), 1)]);
        history.flush_deferred();
        assert_eq!(
            previews(&history),
            [("第二条".to_owned(), 1), ("第一条".to_owned(), 1)]
        );
        // 计时线程到期时已经没有暂存内容，不会重复写入。
        std::thread::sleep(WINDOW * 2);
        assert_eq!(previews(&history).len(), 2);
    }

    #[test]
    fn copying_the_same_content_again_is_not_transient() {
        let directory = Directory::new();
        let history = history(&directory);
        capture(&history, "A", 1, None);
        capture(&history, "B", 2, Some(WINDOW));
        assert!(matches!(
            capture(&history, "B", 3, Some(WINDOW)),
            Captured::Deferred
        ));
        history.flush_deferred();
        assert_eq!(
            previews(&history),
            [("B".to_owned(), 2), ("A".to_owned(), 1)]
        );
    }
}
