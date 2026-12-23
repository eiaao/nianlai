//! 界面语言：设置里的选择加系统语言，定出当前语言，并让托盘和窗口标题跟着换。
//! 文案本身在 `crates/nianlai-i18n`；前端从 `get_language` 拿结果，自己不再判断系统语言。

use nianlai_i18n::{LANGUAGES, t};
use serde::Serialize;
use tauri::{AppHandle, Manager};

/// 按设置定当前语言；返回是否变了。
pub fn apply(setting: &str) -> bool {
    nianlai_i18n::apply(setting, &system_languages())
}

/// 语言变了以后，更新已经建好的托盘菜单和窗口标题。网页部分由 `settings:changed` 通知。
pub fn relabel(app: &AppHandle) {
    crate::tray::relabel(app);
    for (label, title) in [
        ("settings", t!(APP_TITLE_SETTINGS)),
        ("guide", t!(APP_TITLE_GUIDE)),
    ] {
        if let Some(window) = app.get_webview_window(label) {
            let _ = window.set_title(title);
        }
    }
}

#[derive(Serialize)]
pub struct Choice {
    tag: &'static str,
    name: &'static str,
}
#[derive(Serialize)]
pub struct Languages {
    /// 实际在用的语言。
    current: &'static str,
    choices: Vec<Choice>,
}

#[tauri::command]
pub fn get_language() -> Languages {
    Languages {
        current: nianlai_i18n::current(),
        choices: LANGUAGES
            .iter()
            .map(|language| Choice {
                tag: language.tag,
                name: language.name,
            })
            .collect(),
    }
}

/// 系统的界面语言，按用户的偏好顺序。
#[cfg(windows)]
fn system_languages() -> Vec<String> {
    use windows::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
    use windows::core::PWSTR;
    let (mut count, mut length) = (0, 0);
    let mut buffer: Vec<u16>;
    unsafe {
        let _ = GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, None, &mut length);
        buffer = vec![0; length as usize];
        if length == 0
            || GetUserPreferredUILanguages(
                MUI_LANGUAGE_NAME,
                &mut count,
                Some(PWSTR(buffer.as_mut_ptr())),
                &mut length,
            )
            .is_err()
        {
            return Vec::new();
        }
    }
    // 各项以 0 分隔，末尾两个 0。
    buffer
        .split(|&unit| unit == 0)
        .filter(|part| !part.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

#[cfg(target_os = "macos")]
fn system_languages() -> Vec<String> {
    objc2_foundation::NSLocale::preferredLanguages()
        .iter()
        .map(|language| language.to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_system_reports_at_least_one_language() {
        let languages = super::system_languages();
        assert!(
            languages.iter().all(|language| language.len() >= 2) && !languages.is_empty(),
            "{languages:?}"
        );
    }
}
