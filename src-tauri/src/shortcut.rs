//! 呼出键字符串的解析、保留组合与冲突提示；纯函数，不依赖运行时注册（settings 与 hotkey 共用）。
use crate::platform;
use nianlai_i18n::t;
use tauri_plugin_global_shortcut::{Modifiers, Shortcut};

fn modifier(value: &str) -> Option<Modifiers> {
    match value.to_ascii_lowercase().as_str() {
        "ctrl" | "control" | "controlleft" | "controlright" => Some(Modifiers::CONTROL),
        "alt" | "altleft" | "altright" | "option" => Some(Modifiers::ALT),
        "shift" | "shiftleft" | "shiftright" => Some(Modifiers::SHIFT),
        "win" | "super" | "meta" | "metaleft" | "metaright" | "cmd" | "command" => {
            Some(Modifiers::SUPER)
        }
        _ => None,
    }
}

pub fn parse(value: &str) -> Result<Shortcut, String> {
    let mut mods = Modifiers::empty();
    let mut key = None;
    for part in value.trim().split('+').map(str::trim) {
        if part.is_empty() {
            return Err(t!(HOTKEY_NO_KEY).into());
        }
        if let Some(one) = modifier(part) {
            if key.is_some() {
                return Err(t!(HOTKEY_MODIFIER_ORDER).into());
            }
            if mods.contains(one) {
                return Err(t!(HOTKEY_MODIFIER_REPEAT).into());
            }
            mods |= one;
        } else if key.replace(part).is_some() {
            return Err(t!(HOTKEY_ONE_KEY).into());
        }
    }
    let key = key.ok_or(t!(HOTKEY_ONLY_MODIFIERS))?;
    if mods.is_empty() {
        return Err(t!(HOTKEY_NEED_MODIFIER).into());
    }
    // Win 是界面名称，底层解析器使用 Super；主键统一使用物理 Code。
    let mut parts = Vec::new();
    for (flag, name) in [
        (Modifiers::CONTROL, "Ctrl"),
        (Modifiers::ALT, "Alt"),
        (Modifiers::SHIFT, "Shift"),
        (Modifiers::SUPER, "Super"),
    ] {
        if mods.contains(flag) {
            parts.push(name);
        }
    }
    parts.push(key);
    let shortcut: Shortcut = parts.join("+").parse().map_err(|_| t!(HOTKEY_BAD_KEY))?;
    let key = shortcut.key.to_string();
    if let Some(reason) = reserved(&key, mods) {
        return Err(reason.into());
    }
    if !platform::hook::supported(&shortcut) {
        return Err(t!(HOTKEY_UNSUPPORTED).into());
    }
    Ok(shortcut)
}

fn reserved(key: &str, mods: Modifiers) -> Option<&'static str> {
    let ctrl = Modifiers::CONTROL;
    let alt = Modifiers::ALT;
    let shift = Modifiers::SHIFT;
    let win = Modifiers::SUPER;
    if mods == (ctrl | alt | shift) && matches!(key, "KeyQ" | "KeyL") {
        return Some(t!(HOTKEY_RESERVED_APP));
    }
    if key == "Delete" && mods.contains(ctrl | alt) {
        return Some(t!(HOTKEY_RESERVED_SECURE));
    }
    if key == "F12" {
        return Some(t!(HOTKEY_RESERVED_F12));
    }
    if (mods == alt || mods == (alt | shift)) && matches!(key, "Tab" | "Escape" | "F4" | "Space") {
        return Some(t!(HOTKEY_RESERVED_WINDOW));
    }
    if (mods == ctrl || mods == (ctrl | shift)) && key == "Escape" {
        return Some(t!(HOTKEY_RESERVED_START));
    }
    if mods == win
        && matches!(
            key,
            "KeyA"
                | "KeyB"
                | "KeyC"
                | "KeyD"
                | "KeyE"
                | "KeyG"
                | "KeyH"
                | "KeyI"
                | "KeyK"
                | "KeyL"
                | "KeyM"
                | "KeyN"
                | "KeyP"
                | "KeyR"
                | "KeyS"
                | "KeyT"
                | "KeyU"
                | "KeyV"
                | "KeyW"
                | "KeyX"
                | "KeyZ"
                | "Tab"
                | "Space"
                | "Enter"
                | "Escape"
                | "Home"
                | "Pause"
                | "PrintScreen"
                | "Equal"
                | "Minus"
                | "ArrowLeft"
                | "ArrowRight"
                | "ArrowUp"
                | "ArrowDown"
                | "Digit0"
                | "Digit1"
                | "Digit2"
                | "Digit3"
                | "Digit4"
                | "Digit5"
                | "Digit6"
                | "Digit7"
                | "Digit8"
                | "Digit9"
        )
    {
        return Some(t!(HOTKEY_RESERVED_WIN));
    }
    if (mods == (win | shift)
        && matches!(
            key,
            "KeyS" | "KeyM" | "ArrowLeft" | "ArrowRight" | "ArrowUp" | "ArrowDown"
        ))
        || (mods == (win | ctrl)
            && matches!(
                key,
                "KeyD" | "KeyF" | "F4" | "ArrowLeft" | "ArrowRight" | "Enter" | "Space"
            ))
        || (mods == (win | ctrl | shift) && key == "KeyB")
        || (mods == (win | alt) && matches!(key, "KeyR" | "PrintScreen"))
        || (mods.contains(win) && key == "KeyL")
    {
        return Some(t!(HOTKEY_RESERVED_SYSTEM));
    }
    None
}

pub fn warning(shortcut: &Shortcut) -> Option<&'static str> {
    let mods = shortcut.mods;
    let key = shortcut.key.to_string();
    if mods == Modifiers::SHIFT {
        Some(t!(HOTKEY_WARN_SHIFT))
    } else if (mods == Modifiers::CONTROL || mods == (Modifiers::CONTROL | Modifiers::SHIFT))
        && matches!(
            key.as_str(),
            "KeyA"
                | "KeyC"
                | "KeyF"
                | "KeyN"
                | "KeyO"
                | "KeyP"
                | "KeyS"
                | "KeyT"
                | "KeyV"
                | "KeyW"
                | "KeyX"
                | "KeyY"
                | "KeyZ"
                | "Space"
                | "Tab"
        )
    {
        Some(t!(HOTKEY_WARN_COMMON))
    } else if mods.contains(Modifiers::CONTROL | Modifiers::ALT) {
        Some(t!(HOTKEY_WARN_ALTGR))
    } else if mods == Modifiers::ALT {
        Some(t!(HOTKEY_WARN_MENU))
    } else if mods.contains(Modifiers::SUPER) {
        Some(t!(HOTKEY_WARN_WIN))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(value: &str) -> Shortcut {
        parse(value).unwrap()
    }

    #[test]
    fn validation_requires_modifiers_and_exactly_one_supported_main_key() {
        for (value, reason) in [
            ("", "主键不能为空"),
            ("Ctrl+", "主键不能为空"),
            ("Ctrl+Shift", "不能只使用修饰键"),
            ("Win", "不能只使用修饰键"),
            ("Ctrl+ShiftLeft", "不能只使用修饰键"),
            ("A", "至少选择一个修饰键"),
            ("Ctrl+A+B", "只能选择一个主键"),
            ("Ctrl+Ctrl+A", "不能重复"),
            ("Ctrl+not-a-key", "主键无效"),
        ] {
            assert!(parse(value).unwrap_err().contains(reason), "{value}");
        }
        for value in [
            "Ctrl+`",
            "control+Backquote",
            "Alt+V",
            "Ctrl+Shift+F11",
            "Win+F8",
            "Shift+KeyA",
            "Ctrl+Numpad3",
        ] {
            assert!(parse(value).is_ok(), "{value}");
        }
        assert_eq!(key("Win+F8"), key("Super+F8"));
    }

    #[test]
    fn conflict_warnings_use_program_and_exact_v11_copy() {
        let cases = [
            (
                "Ctrl+V",
                "此组合常用于编辑器、浏览器或输入法，可能覆盖其他程序的操作；仍可保存。",
            ),
            (
                "Ctrl+Alt+V",
                "Ctrl+Alt 组合可能与其他程序或 AltGr 输入冲突；仍可保存。",
            ),
            (
                "Alt+V",
                "此组合可能与其他程序的菜单或快捷键冲突；仍可保存。",
            ),
        ];
        let actual = cases.map(|(value, _)| warning(&key(value)));
        let expected = cases.map(|(_, message)| Some(message));
        assert_eq!(actual, expected);
    }

    #[test]
    fn reserved_combinations_are_blocked_but_common_application_conflicts_only_warn() {
        for value in [
            "Win+L",
            "Win+Shift+L",
            "Super+V",
            "Ctrl+Alt+Delete",
            "Ctrl+Alt+Shift+Delete",
            "Alt+Tab",
            "Alt+F4",
            "Ctrl+Shift+Escape",
            "Ctrl+F12",
            "Win+Shift+S",
            "Win+Ctrl+Shift+B",
            "Ctrl+Alt+Shift+Q",
            "Ctrl+Alt+Shift+L",
        ] {
            assert!(parse(value).is_err(), "{value}");
        }
        for value in [
            "Ctrl+V",
            "Ctrl+C",
            "Ctrl+Shift+P",
            "Ctrl+Space",
            "Alt+V",
            "Ctrl+Alt+V",
        ] {
            let shortcut = key(value);
            assert!(warning(&shortcut).is_some(), "{value}");
        }
    }
}
