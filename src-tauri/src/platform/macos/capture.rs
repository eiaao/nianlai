use super::{
    apps,
    clipboard::{self, Board, General},
};
use crate::{
    capture::rules,
    history::{
        Captured, CopyEvent, History,
        content::{Content, Data},
    },
    log::Logger,
    platform::Result,
};
use serde_json::json;
use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

pub struct Service {
    stopped: Arc<AtomicBool>,
    thread: Mutex<Option<JoinHandle<()>>>,
}
impl Service {
    pub fn start(
        logger: Logger,
        history: History,
        clipboard: &clipboard::Service,
        _: bool,
        changed: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self> {
        let stopped = Arc::new(AtomicBool::new(false));
        let stop = stopped.clone();
        let clipboard = clipboard.clone();
        let thread = std::thread::Builder::new()
            .name("pasteboard-capture".into())
            .spawn(move || {
                let mut previous = objc2::rc::autoreleasepool(|_| General::new().change_count());
                // 连续读失败到这么多次才在托盘上报“记录失灵”；偶尔一次（别的程序正占着剪贴板）不算。
                const FAILURE_LIMIT: u32 = 3;
                let mut failures = 0;
                history.set_recording(true);
                history.notify_health_changed();
                while !stop.load(Ordering::Acquire) {
                    std::thread::sleep(Duration::from_millis(300));
                    let result = objc2::rc::autoreleasepool(|_| {
                        let board = General::new();
                        let read = {
                            // 只在读剪贴板时持锁；写历史可能要等库，期间不能挡住粘贴往剪贴板里写。
                            let _lock = clipboard.lock();
                            let count = board.change_count();
                            if count == previous {
                                return Ok(None);
                            }
                            previous = count;
                            clipboard.changed(count);
                            if clipboard.is_own(count) {
                                return Ok(None);
                            }
                            read_change(&board, count, &history, &logger)?
                        };
                        match read {
                            Some(change) => store(change, &history, &logger).map(Some),
                            None => Ok(Some(None)),
                        }
                    });
                    match result {
                        Ok(Some(recorded)) => {
                            failures = 0;
                            history.set_recording(true);
                            history.notify_health_changed();
                            if let Some(bundle) = recorded {
                                history.refresh_source_app(&bundle);
                                changed();
                            }
                        }
                        Ok(None) => {}
                        Err(error) => {
                            failures += 1;
                            logger.event(
                                "capture_read_failed",
                                json!({"error":error,"consecutive":failures}),
                            );
                            if failures == FAILURE_LIMIT {
                                history.set_recording(false);
                                history.notify_health_changed();
                            }
                        }
                    }
                }
                history.set_recording(false);
            })
            .map_err(|error| error.to_string())?;
        Ok(Self {
            stopped,
            thread: Mutex::new(Some(thread)),
        })
    }
    pub fn shutdown(&self) {
        self.stopped.store(true, Ordering::Release);
        if let Some(thread) = self.thread.lock().unwrap().take() {
            let _ = thread.join();
        }
    }
}
/// 一次复制在剪贴板锁里读出来的东西；写历史在锁外做。
struct Change {
    data: BTreeMap<String, Data>,
    count: isize,
    bundle: String,
    name: String,
    pid: u32,
}

/// 读这一次复制（持着剪贴板锁）。暂停、排除的程序、标记为不记录的都不读正文；
/// 读完再看一眼 changeCount，读的过程中剪贴板又变了就放弃这次，下一轮按新内容重读。
fn read_change(
    board: &impl Board,
    count: isize,
    history: &History,
    logger: &Logger,
) -> Result<Option<Change>> {
    // 暂停时连类型都不读：只看 changeCount，不碰剪贴板内容。
    if rules::gate().paused() {
        history.skipped_sequence(count as u32);
        return Ok(None);
    }
    let source = apps::frontmost();
    let (bundle, name) = source
        .as_ref()
        .map(|source| (source.bundle.clone(), source.name.clone()))
        .unwrap_or_default();
    let names = board.types().ok_or("clipboard_read_denied")?;
    let blocked = rules::gate()
        .before_read(&bundle, &name)
        .or_else(|| crate::capture::blocking_marker(names.iter().map(String::as_str), |_| None));
    if let Some(reason) = blocked {
        history.skipped_sequence(count as u32);
        logger.event("capture_skipped", json!({"reason":reason}));
        return Ok(None);
    }
    let data = clipboard::read(board, logger)?;
    if !unchanged(board, count) {
        logger.event("capture_skipped", json!({"reason":"changed_during_read"}));
        return Ok(None);
    }
    if data.is_empty() {
        return Ok(None);
    }
    Ok(Some(Change {
        data,
        count,
        bundle,
        name,
        pid: source.as_ref().map_or(0, |source| source.pid),
    }))
}

fn unchanged(board: &impl Board, count: isize) -> bool {
    board.change_count() == count
}

/// 按规则检查并写进历史（不持剪贴板锁）。返回记下来的那条的来源 bundle。
fn store(mut change: Change, history: &History, logger: &Logger) -> Result<Option<String>> {
    if let Err(skip) = rules::gate().after_read(&mut change.data) {
        history.skipped_sequence(change.count as u32);
        logger.event(
            "capture_skipped",
            json!({"reason":skip.reason,"rule":skip.rule}),
        );
        return Ok(None);
    }
    let content = Content::new(change.data, super::hash::sha256)?;
    let now = Instant::now();
    let captured = history.capture(
        content,
        CopyEvent {
            time_ms: crate::log::now_ms(),
            sequence: change.count as u32,
            source_process: change.bundle.clone(),
            source_path: change.bundle.clone(),
            owner_process: change.name,
            owner_pid: change.pid,
            observed: now,
        },
        false,
        now,
    )?;
    let recorded = matches!(captured, Captured::Stored(result) if result.record_id.is_some());
    Ok(recorded.then_some(change.bundle))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::macos::clipboard::tests::Fake;

    #[test]
    fn a_change_during_reading_is_dropped() {
        let board = Fake {
            count: 7,
            ..Fake::default()
        };
        assert!(unchanged(&board, 7));
        assert!(!unchanged(&board, 6));
    }
}
