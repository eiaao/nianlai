//! 可选接管 Win+V（默认关，只在 Windows 上）。
//!
//! 资源管理器自己注册着 Win+V（系统剪贴板历史），别的程序注册会得到 1409“已被注册”。
//! 做法：在 `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced` 的 `DisabledHotkeys`
//! 里加上 `V`，资源管理器下次启动（重启资源管理器或重新登录）就不再占 Win+V，拈来再正常注册。
//! 关掉时只拿掉我们自己加的那个 `V`（`HKCU\Software\Nianlai` 里记着是不是我们加的），
//! 用户原来就写在里面的字母一个不动。不常驻键盘钩子。
use crate::{
    app::Controller,
    log::Logger,
    panel::{self, Action},
    platform,
};
use nianlai_i18n::t;
use serde::Serialize;
use serde_json::json;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

/// 设置页看到的状态。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// 没接管，Win+V 是系统的。
    #[default]
    Off,
    /// 已接管：按 Win+V 打开拈来。
    Active,
    /// 开着，但资源管理器还占着 Win+V：重启资源管理器或重新登录后生效。
    NeedsRestart,
    /// 关了，但资源管理器还没重新读设置：重启资源管理器或重新登录后系统的 Win+V 才回来。
    RestorePending,
    /// 改注册表失败等。
    Failed,
    /// 不是 Windows。
    Unsupported,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Report {
    pub status: Status,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct Runtime {
    report: Mutex<Report>,
    registered: AtomicBool,
}

fn shortcut() -> Shortcut {
    Shortcut::new(Some(Modifiers::SUPER), Code::KeyV)
}

/// `DisabledHotkeys` 里加上或去掉 `V`，其余字母原样保留（大小写不敏感）。
#[cfg(any(windows, test))]
pub fn with_v(current: &str, on: bool) -> String {
    let rest: String = current
        .chars()
        .filter(|c| !c.eq_ignore_ascii_case(&'v'))
        .collect();
    if on { format!("{rest}V") } else { rest }
}

#[cfg(windows)]
mod system {
    use nianlai_i18n::t;
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
    };
    use windows::core::{HSTRING, PCWSTR};

    const ADVANCED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
    const DISABLED: &str = "DisabledHotkeys";
    const OURS_KEY: &str = r"Software\Nianlai";
    const OURS: &str = "ReleasedWinV";

    fn read(key: &str, name: &str) -> Option<String> {
        let (key, name) = (HSTRING::from(key), HSTRING::from(name));
        let mut size = 0u32;
        unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                &key,
                &name,
                RRF_RT_REG_SZ,
                None,
                None,
                Some(&mut size),
            )
            .ok()
            .ok()?;
            let mut buffer = vec![0u16; (size as usize).div_ceil(2).max(1)];
            RegGetValueW(
                HKEY_CURRENT_USER,
                &key,
                &name,
                RRF_RT_REG_SZ,
                None,
                Some(buffer.as_mut_ptr().cast()),
                Some(&mut size),
            )
            .ok()
            .ok()?;
            let end = buffer
                .iter()
                .position(|unit| *unit == 0)
                .unwrap_or(buffer.len());
            Some(String::from_utf16_lossy(&buffer[..end]))
        }
    }

    fn write(key: &str, name: &str, value: &str) -> Result<(), String> {
        let data: Vec<u16> = value.encode_utf16().chain([0]).collect();
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(key),
                &HSTRING::from(name),
                REG_SZ.0,
                Some(data.as_ptr().cast()),
                (data.len() * 2) as u32,
            )
            .ok()
            .map_err(|error| error.message())
        }
    }

    fn delete(key: &str, name: &str) {
        unsafe {
            let _ = RegDeleteKeyValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(key),
                PCWSTR(HSTRING::from(name).as_ptr()),
            );
        }
    }

    pub fn reserved() -> bool {
        read(ADVANCED, DISABLED)
            .is_some_and(|value| value.chars().any(|c| c.eq_ignore_ascii_case(&'v')))
    }

    /// 让资源管理器不再占 Win+V（`on`），或把我们加的 `V` 拿掉。返回注册表有没有变。
    pub fn reserve(on: bool) -> Result<bool, String> {
        let current = read(ADVANCED, DISABLED).unwrap_or_default();
        let has = current.chars().any(|c| c.eq_ignore_ascii_case(&'v'));
        if on {
            if has {
                return Ok(false);
            }
            write(ADVANCED, DISABLED, &super::with_v(&current, true))?;
            write(OURS_KEY, OURS, "1")?;
            return Ok(true);
        }
        if read(OURS_KEY, OURS).is_none() {
            return Ok(false);
        }
        if has {
            let rest = super::with_v(&current, false);
            if rest.is_empty() {
                delete(ADVANCED, DISABLED);
            } else {
                write(ADVANCED, DISABLED, &rest)?;
            }
        }
        delete(OURS_KEY, OURS);
        Ok(has)
    }

    fn explorer_running() -> bool {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("tasklist")
            .args(["/fi", "imagename eq explorer.exe", "/nh"])
            .creation_flags(0x0800_0000)
            .output()
            .is_ok_and(|output| {
                String::from_utf8_lossy(&output.stdout)
                    .to_ascii_lowercase()
                    .contains("explorer.exe")
            })
    }

    /// 重启资源管理器让它重新读 `DisabledHotkeys`。系统通常会自己把外壳拉起来；
    /// 几秒内没起来才由我们启动（否则会多开一个文件夹窗口）。
    pub fn restart_explorer() -> Result<(), String> {
        use std::os::windows::process::CommandExt;
        let killed = std::process::Command::new("taskkill")
            .args(["/f", "/im", "explorer.exe"])
            .creation_flags(0x0800_0000)
            .status()
            .map_err(|error| error.to_string())?;
        if !killed.success() {
            return Err(t!(WINV_EXPLORER_FAILED).into());
        }
        for _ in 0..12 {
            std::thread::sleep(std::time::Duration::from_millis(250));
            if explorer_running() {
                return Ok(());
            }
        }
        std::process::Command::new("explorer.exe")
            .spawn()
            .map(drop)
            .map_err(|error| error.to_string())
    }
}

#[cfg(not(windows))]
mod system {
    use nianlai_i18n::t;
    pub fn reserved() -> bool {
        false
    }
    pub fn reserve(_on: bool) -> Result<bool, String> {
        Ok(false)
    }
    pub fn restart_explorer() -> Result<(), String> {
        Err(t!(WINV_WINDOWS_ONLY).into())
    }
}

impl Runtime {
    fn set(&self, status: Status, error: Option<String>) {
        *self.report.lock().unwrap() = Report { status, error };
    }
}

/// 按设置接管或交还 Win+V。启动、保存设置、重启资源管理器之后都调用；重复调用没有副作用。
pub fn apply(app: &AppHandle, enabled: bool, logger: &Logger) {
    let runtime = app.state::<Runtime>();
    if !cfg!(windows) {
        runtime.set(Status::Unsupported, None);
        return;
    }
    if !enabled {
        if runtime.registered.swap(false, Ordering::AcqRel) {
            let _ = app.global_shortcut().unregister(shortcut());
        }
        let result = system::reserve(false);
        logger.event(
            "win_v",
            json!({"enabled":false,"registry_changed":result.as_ref().ok(),"error":result.as_ref().err()}),
        );
        match result {
            // 我们刚把 V 拿掉，或者之前拿掉了但资源管理器还没重启：系统的 Win+V 还要等一次重启。
            Ok(_) if system::reserved() => runtime.set(Status::Off, None),
            Ok(true) => runtime.set(Status::RestorePending, None),
            Ok(false) => {
                let pending = runtime.report.lock().unwrap().status == Status::RestorePending;
                runtime.set(
                    if pending {
                        Status::RestorePending
                    } else {
                        Status::Off
                    },
                    None,
                );
            }
            Err(error) => runtime.set(Status::Failed, Some(error)),
        }
        return;
    }
    if let Err(error) = system::reserve(true) {
        logger.event("win_v", json!({"enabled":true,"error":error}));
        runtime.set(Status::Failed, Some(t!(WINV_FAILED, error = error)));
        return;
    }
    if runtime.registered.load(Ordering::Acquire) {
        runtime.set(Status::Active, None);
        return;
    }
    let result = app
        .global_shortcut()
        .on_shortcut(shortcut(), |app, _, event| {
            let started = std::time::Instant::now();
            if event.state != ShortcutState::Pressed
                || !app.state::<Runtime>().registered.load(Ordering::Acquire)
            {
                return;
            }
            let _ = panel::dispatch(
                app,
                Action::Toggle {
                    started,
                    target: platform::window::capture(),
                    alt: false,
                },
            );
        });
    logger.event(
        "win_v",
        json!({"enabled":true,"registered":result.is_ok(),"error":result.as_ref().err().map(ToString::to_string)}),
    );
    match result {
        Ok(()) => {
            runtime.registered.store(true, Ordering::Release);
            runtime.set(Status::Active, None);
        }
        Err(_) => runtime.set(Status::NeedsRestart, None),
    }
}

#[tauri::command]
pub fn get_win_v_status(app: AppHandle) -> Report {
    app.state::<Runtime>().report.lock().unwrap().clone()
}

/// 设置页的“重启资源管理器”：重启后按当前设置再接管或交还一次。
#[tauri::command]
pub async fn restart_explorer(app: AppHandle) -> Result<Report, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let logger = app.state::<Controller>().logger.clone();
        let result = system::restart_explorer();
        logger.event("explorer_restarted", json!({"error":result.as_ref().err()}));
        result?;
        // 资源管理器起来后要一会儿才注册完自己的热键；等它读完设置再试。
        std::thread::sleep(std::time::Duration::from_secs(2));
        let enabled = app.state::<crate::settings::Store>().get().win_v;
        if !enabled {
            app.state::<Runtime>().set(Status::Off, None);
        }
        apply(&app, enabled, &logger);
        Ok(app.state::<Runtime>().report.lock().unwrap().clone())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_v_is_added_or_removed() {
        assert_eq!(with_v("", true), "V");
        assert_eq!(with_v("QW", true), "QWV");
        assert_eq!(with_v("QvW", true), "QWV");
        assert_eq!(with_v("QWV", false), "QW");
        assert_eq!(with_v("v", false), "");
        assert_eq!(with_v("", false), "");
    }
}
