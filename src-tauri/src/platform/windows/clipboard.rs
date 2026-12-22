use super::{formats, window};
use crate::{
    history::{
        History,
        content::{Content, Data, FILES, Fingerprint, HTML, RTF, TEXT},
    },
    log::Logger,
    paste::{capture_access::CaptureAccess, native_access, queue},
    platform::Result,
};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    sync::{Arc, Mutex, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{
            GetLastError, GlobalFree, HANDLE, HGLOBAL, HINSTANCE, HWND, LPARAM, LRESULT,
            SetLastError, WIN32_ERROR, WPARAM,
        },
        System::{
            DataExchange::*,
            LibraryLoader::GetModuleHandleW,
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
        },
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

const COMMAND: u32 = WM_APP + 10;

pub struct Read {
    at: Instant,
    process_name: String,
    known: bool,
    is_target: bool,
}

#[derive(Default)]
pub struct Observation {
    immediate: bool,
    first: Option<Read>,
    destroyed: bool,
    render_failed: bool,
    delay_failed: bool,
    pub publication: Option<native_access::Publication>,
    pub publication_error: Option<&'static str>,
    #[cfg(test)]
    pub publication_trace: Option<crate::paste::native_publication_trace::PublicationTrace>,
}

impl Observation {
    pub fn observed(&self) -> bool {
        self.first.is_some()
    }

    pub fn report(&self, sent: Instant) -> Value {
        if self.immediate {
            return json!({"status":"not_observable","observable":false,
                "first_reader":null,"is_target":null,"relative_to_send_ms":null,
                "timed_out":false,"first_read_only":false,
                "ownership_lost":self.destroyed,"render_failed":self.render_failed,
                "delay_failed":self.delay_failed});
        }
        let delta = self.first.as_ref().map(|read| {
            if read.at >= sent {
                read.at.duration_since(sent).as_secs_f64() * 1000.0
            } else {
                -(sent.duration_since(read.at).as_secs_f64() * 1000.0)
            }
        });
        let status = match &self.first {
            _ if self.delay_failed => "delay_failed",
            None => "timeout",
            Some(read)
                if read.at > sent && read.at.duration_since(sent) > Duration::from_secs(1) =>
            {
                "timeout"
            }
            Some(read) if !read.known => "unknown_reader_first",
            Some(read) if !read.is_target => "other_process_first",
            Some(read) if read.at < sent => "before_send",
            Some(_) if self.render_failed => "render_failed",
            Some(_) => "target_read",
        };
        json!({"status":status,"observable":true,"first_reader":self.first.as_ref().map(|read| &read.process_name),
            "is_target":self.first.as_ref().and_then(|read| read.known.then_some(read.is_target)), "relative_to_send_ms":delta,
            "timed_out":status=="timeout", "first_read_only":true,
            "ownership_lost":self.destroyed,"render_failed":self.render_failed,"delay_failed":self.delay_failed})
    }
}

struct Memory(HGLOBAL);
impl Memory {
    fn new(bytes: &[u8]) -> Result<Self> {
        Self::padded(bytes, 0)
    }
    fn padded(bytes: &[u8], padding: usize) -> Result<Self> {
        unsafe {
            let memory = Self(
                GlobalAlloc(GMEM_MOVEABLE, (bytes.len() + padding).max(1))
                    .map_err(|_| "clipboard_allocate_failed")?,
            );
            let pointer = GlobalLock(memory.0);
            if pointer.is_null() {
                return Err("clipboard_lock_failed".into());
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), pointer.cast(), bytes.len());
            std::ptr::write_bytes(pointer.cast::<u8>().add(bytes.len()), 0, padding);
            let _ = GlobalUnlock(memory.0);
            Ok(memory)
        }
    }
    fn transfer(self, format: u32) -> std::result::Result<(), Self> {
        if unsafe { SetClipboardData(format, Some(HANDLE(self.0.0))) }.is_err() {
            return Err(self);
        }
        std::mem::forget(self);
        Ok(())
    }
}
impl Drop for Memory {
    fn drop(&mut self) {
        unsafe {
            let _ = GlobalFree(Some(self.0));
        }
    }
}
struct Open(bool);
impl Open {
    fn close(mut self) -> bool {
        if unsafe { CloseClipboard() }.is_ok() {
            self.0 = false;
            true
        } else {
            // 首次失败即不能提交；Drop 仅尽力释放，不能把第二次关闭当成许可。
            false
        }
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                let _ = CloseClipboard();
            }
        }
    }
}

#[derive(Default)]
struct NativeProbe {
    open: Option<Open>,
}
impl native_access::Clipboard for NativeProbe {
    fn open(&mut self) -> bool {
        if unsafe { OpenClipboard(None) }.is_err() {
            return false;
        }
        self.open = Some(Open(true));
        true
    }
    fn sequence(&mut self) -> u32 {
        unsafe { GetClipboardSequenceNumber() }
    }
    fn owner(&mut self) -> usize {
        unsafe { GetClipboardOwner() }.unwrap_or_default().0 as usize
    }
    fn close(&mut self) -> bool {
        self.open.take().is_some_and(Open::close)
    }
}

// 与生产路径共用的实际探针入口；显式桌面诊断也必须经过同一 Open/stamp/Close 顺序。
pub(crate) fn probe_native(publication: native_access::Publication) -> native_access::Probe {
    native_access::probe(&mut NativeProbe::default(), publication)
}

struct Pending {
    formats: BTreeMap<u32, (String, Data)>,
    target: u32,
    observation: Arc<Mutex<Observation>>,
}
thread_local! { static PENDING: RefCell<Option<Pending>> = const { RefCell::new(None) }; }

// 剪贴板变化观察者（逐张放队列用它发现用户自己复制了新内容）。回调在剪贴板线程上执行，
// 参数是同一个稳定采样里的持有者与序号；None 表示不再观察。
pub type Watcher = Box<dyn Fn(queue::Stamp) + Send>;
thread_local! { static WATCHER: RefCell<Option<Watcher>> = const { RefCell::new(None) }; }

fn stamp() -> queue::Stamp {
    queue::Stamp {
        owner: unsafe { GetClipboardOwner() }.unwrap_or_default().0 as usize,
        sequence: unsafe { GetClipboardSequenceNumber() },
    }
}

fn queue_error(reason: queue::Stop) -> &'static str {
    match reason {
        queue::Stop::ClipboardChanged => "native_clipboard_changed",
        queue::Stop::Cancelled => "request_cancelled",
        queue::Stop::Timeout | queue::Stop::ItemTimeout => "native_clipboard_busy",
        _ => "clipboard_write_failed",
    }
}

fn memory(name: &str, data: &Data) -> Result<Memory> {
    match data {
        Data::Bytes(bytes) => Memory::padded(
            bytes,
            match name {
                TEXT => 2,
                HTML | RTF => 1,
                _ => 0,
            },
        ),
        Data::Files(paths) => Memory::new(&formats::build_dropfiles(paths)?),
    }
}

fn render(format: Option<u32>, record_reader: bool) {
    // SetClipboardData 可能触发同步消息，调用期间不持有 RefCell 的借用。
    let pending = PENDING.with(|state| state.borrow_mut().take());
    if let Some(mut pending) = pending {
        let mut reader_process = None;
        if record_reader
            && format.is_some_and(|id| pending.formats.contains_key(&id))
            && !pending
                .observation
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .observed()
        {
            let at = Instant::now();
            let mut process = 0;
            if let Ok(reader) = unsafe { GetOpenClipboardWindow() } {
                unsafe {
                    GetWindowThreadProcessId(reader, Some(&mut process));
                }
            }
            pending
                .observation
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .first = Some(Read {
                at,
                process_name: String::new(),
                known: process != 0,
                is_target: process != 0 && process == pending.target,
            });
            reader_process = Some(process);
        }
        let ids: Vec<_> = pending
            .formats
            .keys()
            .copied()
            .filter(|id| format.is_none_or(|requested| requested == *id))
            .collect();
        for id in ids {
            let (name, data) = &pending.formats[&id];
            if memory(name, data)
                .and_then(|memory| {
                    memory
                        .transfer(id)
                        .map_err(|_| "clipboard_render_failed".into())
                })
                .is_ok()
            {
                pending.formats.remove(&id);
            } else {
                pending
                    .observation
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .render_failed = true;
            }
        }
        // 先交付正文再解析进程名，避免进程查询拖住目标的 GetClipboardData。
        if let Some(process) = reader_process {
            let name = window::process_name(process);
            if let Some(first) = pending
                .observation
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .first
                .as_mut()
            {
                first.process_name = name;
            }
        }
        PENDING.with(|state| *state.borrow_mut() = Some(pending));
    }
}

fn render_all(owner: HWND) -> bool {
    if !PENDING.with(|state| {
        state
            .borrow()
            .as_ref()
            .is_some_and(|pending| !pending.formats.is_empty())
    }) {
        return true;
    }
    let started = Instant::now();
    loop {
        if unsafe { OpenClipboard(Some(owner)) }.is_ok() {
            break;
        }
        if started.elapsed() >= Duration::from_millis(200) {
            return false;
        }
        thread::sleep(Duration::from_millis(5));
    }
    let _open = Open(true);
    if unsafe { GetClipboardOwner() }.ok() == Some(owner) {
        render(None, false);
    }
    !PENDING.with(|state| {
        state
            .borrow()
            .as_ref()
            .is_some_and(|pending| !pending.formats.is_empty())
    })
}

unsafe extern "system" fn procedure(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match message {
        WM_RENDERFORMAT => {
            render(Some(wp.0 as u32), true);
            LRESULT(0)
        }
        WM_RENDERALLFORMATS => {
            let _ = render_all(hwnd);
            LRESULT(0)
        }
        WM_DESTROYCLIPBOARD => {
            PENDING.with(|state| {
                if let Some(pending) = state.borrow_mut().take() {
                    pending
                        .observation
                        .lock()
                        .unwrap_or_else(|error| error.into_inner())
                        .destroyed = true;
                }
            });
            LRESULT(0)
        }
        WM_CLIPBOARDUPDATE => {
            // 只读元数据并转发；不在剪贴板线程里做任何粘贴或窗口操作。
            let stamp = stamp();
            WATCHER.with(|watcher| {
                if let Some(callback) = watcher.borrow().as_ref() {
                    callback(stamp);
                }
            });
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, message, wp, lp) },
    }
}

// 历史里的那条记录。写入前要确认它还在、指纹没变；实际写入的内容降级成文字时和它不同。
#[derive(Clone, Copy)]
pub struct Record {
    pub id: usize,
    pub fingerprint: Fingerprint,
}

struct WriteRequest<'a> {
    owner: HWND,
    // Some 是普通粘贴：登记回声并写阻断标记；None 只用于 guide 示例，交给正常采集。
    record: Option<Record>,
    content: &'a Content,
    history: &'a History,
    target: u32,
    delayed: bool,
    observation: Arc<Mutex<Observation>>,
    lease: Option<queue::Lease<'a>>,
}

fn before_clipboard_write(record: Option<Record>, before: impl FnOnce(Record) -> bool) -> bool {
    record.is_none_or(before)
}

fn writes_blocking_markers(record: Option<Record>) -> bool {
    record.is_some()
}

fn after_clipboard_write(record: Option<Record>, reuse: impl FnOnce(Record)) {
    if let Some(record) = record {
        reuse(record);
    }
}

fn write(
    WriteRequest {
        owner,
        record,
        content,
        history,
        target,
        delayed,
        observation,
        mut lease,
    }: WriteRequest<'_>,
) -> Result<()> {
    observation.lock().unwrap().immediate = !delayed;
    let mut pending = BTreeMap::new();
    for (name, format) in &content.formats {
        pending.insert(
            formats::register(name)?,
            (name.clone(), format.data.clone()),
        );
    }
    if content.formats.contains_key(FILES) {
        pending.insert(
            formats::register("Preferred DropEffect")?,
            (
                "Preferred DropEffect".into(),
                Data::Bytes(1u32.to_le_bytes().to_vec().into()),
            ),
        );
    }
    let immediate = if delayed {
        Vec::new()
    } else {
        pending
            .iter()
            .map(|(id, (name, data))| Ok((*id, memory(name, data)?)))
            .collect::<Result<Vec<_>>>()?
    };
    let names = [
        w!("Clipboard Viewer Ignore"),
        w!("ExcludeClipboardContentFromMonitorProcessing"),
        w!("CanIncludeInClipboardHistory"),
        w!("CanUploadToCloudClipboard"),
    ];
    let mut markers = Vec::new();
    if writes_blocking_markers(record) {
        for (index, name) in names.iter().enumerate() {
            let format = unsafe { RegisterClipboardFormatW(*name) };
            if format == 0 {
                return Err("clipboard_register_format_failed".into());
            }
            markers.push((
                format,
                Memory::new(&(if index < 2 { 1u32 } else { 0u32 }).to_ne_bytes())?,
            ));
        }
    }
    // 普通粘贴登记回声要经过存储的写线程，放在打开剪贴板之前；guide 示例没有 record，绝不登记。
    if !before_clipboard_write(record, |record| {
        history.before_write(
            record.id,
            record.fingerprint,
            content.fingerprint,
            Instant::now(),
        )
    }) {
        return Err("record_missing".into());
    }
    let started = Instant::now();
    let mut before_sequence = None;
    loop {
        if let Some(lease) = lease.as_mut() {
            lease.check(stamp()).map_err(queue_error)?;
        }
        if unsafe { OpenClipboard(Some(owner)) }.is_ok() {
            if let Some(lease) = lease.as_mut() {
                let stamp = stamp();
                if stamp.sequence == 0 {
                    return Err("clipboard_sequence_unavailable".into());
                }
                // 租约锁仍持有，且此处就在 EmptyClipboard 紧前复核 owner + sequence。
                lease.begin(stamp).map_err(queue_error)?;
                before_sequence = Some(stamp.sequence);
            }
            break;
        }
        if started.elapsed() >= Duration::from_millis(200) {
            return Err("clipboard_busy".into());
        }
        thread::sleep(Duration::from_millis(5));
    }
    let open = Open(true);
    unsafe {
        EmptyClipboard().map_err(|_| "clipboard_empty_failed")?;
    }
    for (format, marker) in markers {
        marker
            .transfer(format)
            .map_err(|_| "clipboard_marker_failed")?;
    }
    if delayed {
        let ids: Vec<_> = pending.keys().copied().collect();
        let evidence = observation.clone();
        PENDING.with(|state| {
            *state.borrow_mut() = Some(Pending {
                formats: pending,
                target,
                observation: observation.clone(),
            })
        });
        for id in ids {
            unsafe {
                // 延迟渲染成功时也返回 NULL；windows-rs 的非空句柄包装会将它当成错误。
                SetLastError(WIN32_ERROR(0));
                let _ = SetClipboardData(id, None);
                if GetLastError().0 == 0 {
                    continue;
                }
            }
            // 剪贴板已经清空，不能一边报“写入失败”一边留下这条内容：改为当场写入全部格式，
            // 第 2 层证据如实记为不可用。
            evidence.lock().unwrap().delay_failed = true;
            render(None, false);
            if PENDING.with(|state| {
                state
                    .borrow()
                    .as_ref()
                    .is_some_and(|pending| !pending.formats.is_empty())
            }) {
                return Err("clipboard_render_failed".into());
            }
            break;
        }
    } else {
        for (id, memory) in immediate {
            memory.transfer(id).map_err(|_| "clipboard_format_failed")?;
        }
    }
    // 成功写入的事实和“可以安全提交”分开：关闭或快照失败仍然返回写入成功。
    // Close 成功后、可能等待存储线程的 reuse 前采样；不假设 Close 前后 sequence 相等。
    #[cfg(test)]
    let trace_started = Instant::now();
    #[cfg(test)]
    let trace = crate::paste::native_publication_trace::Recorder::new(|| trace_started.elapsed());
    let publication = native_access::publish(
        owner.0 as usize,
        || {
            // 仅测试构建额外观察一次锁内序号，不参与发布判断。
            #[cfg(test)]
            trace.baseline(unsafe { GetClipboardSequenceNumber() });
            let closed = open.close();
            #[cfg(test)]
            trace.close(closed);
            closed
        },
        || {
            let sequence = unsafe { GetClipboardSequenceNumber() };
            #[cfg(test)]
            trace.sequence(sequence);
            sequence
        },
        || {
            let current = unsafe { GetClipboardOwner() }.unwrap_or_default().0 as usize;
            #[cfg(test)]
            trace.owner(current, owner.0 as usize);
            current
        },
    );
    #[cfg(test)]
    let trace = trace.finish();
    {
        let mut observed = observation.lock().unwrap();
        #[cfg(test)]
        {
            observed.publication_trace = Some(trace);
        }
        match publication {
            Ok(publication) => observed.publication = Some(publication),
            Err(reason) => observed.publication_error = Some(reason),
        }
    }
    if let Some(lease) = lease.as_mut() {
        match publication {
            Ok(publication) => {
                let stamp = queue::Stamp {
                    owner: publication.owner(),
                    sequence: publication.sequence(),
                };
                if before_sequence == Some(stamp.sequence) {
                    // sequence 没变时再用租约确认 owner；变化时精确 owner 已由 publish 证明。
                    lease.check(stamp).map_err(queue_error)?;
                }
                lease.published(stamp);
            }
            Err(error) => {
                // 队列没有可确认的发布事实：通知 watcher 并让发送资格立即失效，不能静默退回。
                lease.begin(stamp()).map_err(queue_error)?;
                return Err(if error == native_access::CLOSE_FAILED {
                    "clipboard_close_failed".into()
                } else {
                    "clipboard_sequence_changed".into()
                });
            }
        }
    }
    after_clipboard_write(record, |record| history.reuse(record.id));
    Ok(())
}

fn create_sample_owner() -> Result<HWND> {
    // 必须区别于 Service.owner，否则现有采集器会把这次变化归为 own_write。
    unsafe {
        let instance = HINSTANCE(
            GetModuleHandleW(None)
                .map_err(|_| "clipboard_module_failed")?
                .0,
        );
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("NianlaiG0Clipboard"),
            w!("guide sample"),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(instance),
            None,
        )
        .map_err(|_| "clipboard_window_failed".into())
    }
}

fn write_sample_with(
    service_owner: HWND,
    content: &Content,
    history: &History,
    create_owner: impl FnOnce() -> Result<HWND>,
    publish: impl FnOnce(WriteRequest<'_>) -> Result<()>,
    destroy_owner: impl FnOnce(HWND),
) -> Result<()> {
    let sample_owner = create_owner()?;
    if sample_owner.0 == service_owner.0 {
        // 相同 owner 会被正常采集判为 own_write；绝不能把它当成外部示例发布。
        return Err("clipboard_sample_owner_conflict".into());
    }
    let result = publish(WriteRequest {
        owner: sample_owner,
        record: None,
        content,
        history,
        target: 0,
        delayed: false,
        observation: Arc::new(Mutex::new(Observation::default())),
        lease: None,
    });
    destroy_owner(sample_owner);
    result.map(drop)
}

enum Command {
    Write {
        record: Record,
        content: Arc<Content>,
        target: u32,
        delayed: bool,
        observation: Arc<Mutex<Observation>>,
        guard: Option<Arc<queue::Guard>>,
        reply: mpsc::SyncSender<Result<()>>,
    },
    WriteSample {
        content: Arc<Content>,
        reply: mpsc::SyncSender<Result<()>>,
    },
    Watch {
        watcher: Option<Watcher>,
        reply: mpsc::SyncSender<()>,
    },
    Stop,
}
struct Inner {
    owner: usize,
    capture_access: Arc<CaptureAccess>,
    sender: mpsc::Sender<Command>,
    // 生产实现仍是 PostMessageW；测试可替换通知，但命令、WriteSample 和采集观察都走生产入口。
    notify: Arc<dyn Fn(usize) -> Result<()> + Send + Sync>,
    thread: Mutex<Option<JoinHandle<()>>>,
}
#[derive(Clone)]
pub struct Service(Arc<Inner>);

impl Service {
    pub fn start(logger: Logger, history: History) -> Result<Self> {
        let (sender, commands) = mpsc::channel();
        let (ready, receiver) = mpsc::sync_channel(1);
        let thread = thread::Builder::new()
            .name("paste-clipboard".into())
            .spawn(move || {
                let result = (|| -> Result<HWND> {
                    unsafe {
                        let instance = HINSTANCE(
                            GetModuleHandleW(None)
                                .map_err(|_| "clipboard_module_failed")?
                                .0,
                        );
                        let class = WNDCLASSW {
                            lpfnWndProc: Some(procedure),
                            hInstance: instance,
                            lpszClassName: w!("NianlaiG0Clipboard"),
                            ..Default::default()
                        };
                        if RegisterClassW(&class) == 0 {
                            return Err("clipboard_class_failed".into());
                        }
                        CreateWindowExW(
                            WINDOW_EX_STYLE(0),
                            class.lpszClassName,
                            w!(""),
                            WINDOW_STYLE(0),
                            0,
                            0,
                            0,
                            0,
                            Some(HWND_MESSAGE),
                            None,
                            Some(instance),
                            None,
                        )
                        .map_err(|_| "clipboard_window_failed".into())
                    }
                })();
                let owner = match result {
                    Ok(owner) => owner,
                    Err(error) => {
                        let _ = ready.send(Err(error));
                        return;
                    }
                };
                logger.event("clipboard_thread_started", json!({"message_only":true}));
                // 监听剪贴板变化（WM_CLIPBOARDUPDATE）；观察者由 Service::set_clipboard_watcher 设置。
                unsafe {
                    let _ = AddClipboardFormatListener(owner);
                }
                if ready.send(Ok(owner.0 as usize)).is_err() {
                    unsafe {
                        let _ = DestroyWindow(owner);
                    }
                    return;
                }
                let mut message = MSG::default();
                'messages: loop {
                    let result = unsafe { GetMessageW(&mut message, None, 0, 0) }.0;
                    if result <= 0 {
                        break;
                    }
                    if message.message == COMMAND {
                        while let Ok(command) = commands.try_recv() {
                            match command {
                                Command::Write {
                                    record,
                                    content,
                                    target,
                                    delayed,
                                    observation,
                                    guard,
                                    reply,
                                } => {
                                    let lease = guard.as_ref().map(|guard| guard.lease());
                                    let _ = reply.send(write(WriteRequest {
                                        owner,
                                        record: Some(record),
                                        content: &content,
                                        history: &history,
                                        target,
                                        delayed,
                                        observation,
                                        lease,
                                    }));
                                }
                                Command::WriteSample { content, reply } => {
                                    let result = write_sample_with(
                                        owner,
                                        &content,
                                        &history,
                                        create_sample_owner,
                                        write,
                                        |sample_owner| unsafe {
                                            let _ = DestroyWindow(sample_owner);
                                        },
                                    );
                                    let _ = reply.send(result);
                                }
                                Command::Watch { watcher, reply } => {
                                    WATCHER.with(|slot| *slot.borrow_mut() = watcher);
                                    let _ = reply.send(());
                                }
                                Command::Stop => {
                                    logger.event(
                                        "clipboard_shutdown_render",
                                        json!({"success":render_all(owner)}),
                                    );
                                    break 'messages;
                                }
                            }
                        }
                    } else {
                        unsafe {
                            let _ = TranslateMessage(&message);
                            DispatchMessageW(&message);
                        }
                    }
                }
                unsafe {
                    let _ = RemoveClipboardFormatListener(owner);
                    let _ = DestroyWindow(owner);
                }
                PENDING.with(|state| state.borrow_mut().take());
                logger.event("clipboard_thread_stopped", json!({}));
            })
            .map_err(|_| "clipboard_thread_failed")?;
        let owner = receiver.recv().map_err(|_| "clipboard_start_failed")??;
        Ok(Self(Arc::new(Inner {
            owner,
            capture_access: Arc::new(CaptureAccess::default()),
            sender,
            notify: Arc::new(|owner| unsafe {
                PostMessageW(Some(window::hwnd(owner)), COMMAND, WPARAM(0), LPARAM(0))
                    .map_err(|_| "clipboard_post_failed".into())
            }),
            thread: Mutex::new(Some(thread)),
        })))
    }

    fn command(&self, command: Command) -> Result<()> {
        if self.0.thread.lock().unwrap().is_none() {
            return Err("clipboard_stopped".into());
        }
        self.0
            .sender
            .send(command)
            .map_err(|_| "clipboard_stopped")?;
        (self.0.notify)(self.0.owner)
    }

    pub fn owner(&self) -> usize {
        self.0.owner
    }

    /// 设置/清除剪贴板变化观察者（WM_CLIPBOARDUPDATE）。回调在剪贴板线程上执行，收到的是
    /// 这次变化的持有者与序号；序号 0 或无持有者由队列按外部变化保守停止。
    pub fn set_clipboard_watcher(&self, watcher: Option<Watcher>) -> Result<()> {
        let (reply, receiver) = mpsc::sync_channel(1);
        self.command(Command::Watch { watcher, reply })?;
        receiver.recv().map_err(|_| "clipboard_watch_failed".into())
    }

    pub fn stamp(&self) -> queue::Stamp {
        stamp()
    }

    pub fn capture_access(&self) -> Arc<CaptureAccess> {
        self.0.capture_access.clone()
    }

    pub fn write(
        &self,
        record: Record,
        content: Arc<Content>,
        target: u32,
        delayed: bool,
    ) -> Result<Arc<Mutex<Observation>>> {
        self.write_inner(record, content, target, delayed, None)
    }

    pub fn write_guarded(
        &self,
        record: Record,
        content: Arc<Content>,
        target: u32,
        delayed: bool,
        guard: Arc<queue::Guard>,
    ) -> Result<Arc<Mutex<Observation>>> {
        self.write_inner(record, content, target, delayed, Some(guard))
    }

    fn write_inner(
        &self,
        record: Record,
        content: Arc<Content>,
        target: u32,
        delayed: bool,
        guard: Option<Arc<queue::Guard>>,
    ) -> Result<Arc<Mutex<Observation>>> {
        let observation = Arc::new(Mutex::new(Observation::default()));
        let (reply, receiver) = mpsc::sync_channel(1);
        self.command(Command::Write {
            record,
            content,
            target,
            delayed,
            observation: observation.clone(),
            guard,
            reply,
        })?;
        receiver.recv().map_err(|_| "clipboard_write_failed")??;
        Ok(observation)
    }

    /// guide 示例复用同一个写线程和格式发布代码，但使用独立 owner、无阻断标记、无历史回声。
    /// 返回值只表示剪贴板写入完成；暂停、排除、敏感和容量判断仍由正常采集器决定。
    pub fn write_for_capture(&self, content: Arc<Content>) -> Result<()> {
        let _access = self
            .0
            .capture_access
            .native(native_access::BUDGET, || false)
            .map_err(|error| error.reason().to_owned())?;
        let (reply, receiver) = mpsc::sync_channel(1);
        self.command(Command::WriteSample { content, reply })?;
        receiver
            .recv()
            .map_err(|_| "clipboard_write_failed".to_owned())?
    }

    pub fn shutdown(&self) {
        self.0.shutdown();
    }
}
impl Inner {
    fn shutdown(&self) {
        let thread = self.thread.lock().unwrap().take();
        if let Some(thread) = thread {
            let _ = self.sender.send(Command::Stop);
            let _ = (self.notify)(self.owner);
            let _ = thread.join();
        }
    }
}
impl Drop for Inner {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task11_guide_sample_uses_write_path_without_echo_or_blocking_markers() {
        let record = Record {
            id: 17,
            fingerprint: [9; 32],
        };
        assert!(before_clipboard_write(Some(record), |seen| {
            assert_eq!(seen.id, 17);
            assert_eq!(seen.fingerprint, [9; 32]);
            true
        }));
        assert!(writes_blocking_markers(Some(record)));
        let mut reused = None;
        after_clipboard_write(Some(record), |seen| reused = Some(seen.id));
        assert_eq!(reused, Some(17));

        assert!(before_clipboard_write(None, |_| {
            panic!("示例复制不得登记历史回声")
        }));
        assert!(!writes_blocking_markers(None));
        after_clipboard_write(None, |_| panic!("示例复制不得复用或改写既有历史记录"));
        assert!(!before_clipboard_write(Some(record), |_| false));
    }

    #[test]
    fn task11_fix_sample_command_reaches_normal_capture_as_an_external_write() {
        use crate::paste::capture_access::{CaptureAttempt, OwnerSnapshot};
        use std::{convert::Infallible, sync::atomic::AtomicBool};

        const SERVICE_OWNER: usize = 41;
        const SAMPLE_OWNER: usize = 77;
        let directory = crate::settings::tests::Directory::new();
        let directories = crate::settings::Directories {
            settings_file: directory.0.join("settings.json"),
            data: directory.0.join("data"),
            logs: directory.0.join("logs"),
            data_source: "测试",
            test_data_dir: true,
        };
        let logger = Logger::with_settings(&directories, 20).unwrap();
        let history = History::new(crate::platform::hash::sha256, logger);
        let (sender, commands) = mpsc::channel();
        let (published, publication) = mpsc::sync_channel(1);
        let worker = thread::spawn(move || {
            while let Ok(command) = commands.recv() {
                match command {
                    Command::WriteSample { content, reply } => {
                        let published_content = content.clone();
                        let published = published.clone();
                        let result = write_sample_with(
                            window::hwnd(SERVICE_OWNER),
                            &content,
                            &history,
                            || Ok(window::hwnd(SAMPLE_OWNER)),
                            move |request| {
                                assert!(request.record.is_none());
                                assert!(!request.delayed);
                                assert!(request.lease.is_none());
                                assert!(std::ptr::eq(request.content, &*published_content));
                                published
                                    .send((request.owner.0 as usize, published_content.clone()))
                                    .unwrap();
                                Ok(())
                            },
                            |_| {},
                        );
                        let _ = reply.send(result);
                    }
                    Command::Stop => break,
                    Command::Watch { reply, .. } => {
                        let _ = reply.send(());
                    }
                    Command::Write { .. } => panic!("本测试只注入 guide WriteSample"),
                }
            }
        });
        let service = Service(Arc::new(Inner {
            owner: SERVICE_OWNER,
            capture_access: Arc::new(CaptureAccess::default()),
            sender,
            notify: Arc::new(|_| Ok(())),
            thread: Mutex::new(Some(worker)),
        }));

        crate::app::copy_guide_sample_to(&service).unwrap();
        let (owner, content) = publication
            .recv_timeout(Duration::from_secs(1))
            .expect("write_for_capture 必须真的发出 WriteSample");
        assert_eq!(
            content.text_value().as_deref(),
            Some(crate::guide_window::sample_text())
        );
        let stopping = AtomicBool::new(false);
        let observed = crate::platform::capture::observe_clipboard(
            &service.capture_access(),
            &stopping,
            service.owner(),
            || OwnerSnapshot {
                sequence_before: 9,
                owner,
                sequence_after: 9,
            },
            || Ok::<_, Infallible>(()),
        )
        .unwrap();
        assert!(
            matches!(observed, CaptureAttempt::Opened(_)),
            "独立 sample owner 必须穿过正常采集观察点；Service.owner 会被判为 own_write"
        );
    }

    #[test]
    fn immediate_publication_is_not_observable_even_without_a_reader() {
        let observation = Observation {
            immediate: true,
            ..Default::default()
        };
        for elapsed in [Duration::ZERO, Duration::from_secs(2)] {
            let report = observation.report(Instant::now() - elapsed);
            assert_eq!(report["status"], "not_observable");
            assert_eq!(report["observable"], false);
            assert_eq!(report["timed_out"], false);
            assert!(report["first_reader"].is_null());
            assert!(report["is_target"].is_null());
            assert!(report["relative_to_send_ms"].is_null());
        }
    }

    #[test]
    fn classifies_only_the_first_read_inside_the_evidence_window() {
        let sent = Instant::now();
        let observation = |at, is_target| Observation {
            first: Some(Read {
                at,
                process_name: "example.exe".into(),
                known: true,
                is_target,
            }),
            ..Default::default()
        };
        assert_eq!(Observation::default().report(sent)["status"], "timeout");
        let early = observation(sent - Duration::from_millis(10), true).report(sent);
        assert_eq!(early["status"], "before_send");
        assert_eq!(early["relative_to_send_ms"], -10.0);
        assert_eq!(
            observation(sent + Duration::from_millis(10), true).report(sent)["status"],
            "target_read"
        );
        assert_eq!(
            observation(sent + Duration::from_millis(10), false).report(sent)["status"],
            "other_process_first"
        );
        let mut unknown = observation(sent + Duration::from_millis(10), false);
        unknown.first.as_mut().unwrap().known = false;
        let unknown = unknown.report(sent);
        assert_eq!(unknown["status"], "unknown_reader_first");
        assert!(unknown["is_target"].is_null());
        for is_target in [true, false] {
            assert_eq!(
                observation(sent + Duration::from_millis(1001), is_target).report(sent)["status"],
                "timeout"
            );
        }
    }
}
