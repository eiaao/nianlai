use crate::{
    app::Controller,
    capture::rules::gate,
    health::{HealthSnapshot, TrayState, select_tray},
    log::Logger,
    panel::{self, Action},
    platform,
    settings::Store,
    settings_window,
};
use nianlai_i18n::t;
#[cfg(windows)]
pub(crate) use platform::theme::window_message;
use platform::theme::{current_small_icon_width, taskbar_uses_light_theme};
use serde_json::json;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tauri::{
    AppHandle, Emitter, Manager, Wry,
    menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem},
    plugin::TauriPlugin,
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_global_shortcut::Modifiers;

const OPEN_PANEL: &str = "tray_open_panel";
const STATUS: &str = "tray_status";
const SETTINGS: &str = "tray_settings";
const AUTOSTART: &str = "tray_autostart";
const PAUSE: &str = "tray_pause";
const IGNORE_NEXT: &str = "tray_ignore_next";
const ABOUT: &str = "tray_about";
const QUIT: &str = "tray_quit";
// 有新版本时动态插入菜单顶部，不属于固定布局 TRAY_MENU_LAYOUT。
const UPDATE: &str = "tray_update";
// Windows 原生菜单用文本中的 Tab 显示右侧键位；加速器始终为空，不注册第二个快捷键。
const OPEN_PANEL_ACCELERATOR: Option<&str> = None;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TrayMenuEntry {
    Action(&'static str),
    Separator,
}

/// 生产 Menu::with_items 与测试共用这一份布局，不允许测试另写顺序自证。
const TRAY_MENU_LAYOUT: [TrayMenuEntry; 12] = [
    TrayMenuEntry::Action(STATUS),
    TrayMenuEntry::Separator,
    TrayMenuEntry::Action(OPEN_PANEL),
    TrayMenuEntry::Separator,
    TrayMenuEntry::Action(PAUSE),
    TrayMenuEntry::Action(IGNORE_NEXT),
    TrayMenuEntry::Separator,
    TrayMenuEntry::Action(SETTINGS),
    TrayMenuEntry::Action(AUTOSTART),
    TrayMenuEntry::Action(ABOUT),
    TrayMenuEntry::Separator,
    TrayMenuEntry::Action(QUIT),
];

fn hotkey_label(value: &str) -> String {
    const FALLBACK: &str = "Ctrl+`";
    if value.chars().any(char::is_control) {
        return FALLBACK.into();
    }
    let Ok(shortcut) = crate::shortcut::parse(value) else {
        return FALLBACK.into();
    };
    let mut parts = Vec::new();
    for (modifier, label) in [
        (Modifiers::CONTROL, t!(KEY_CTRL)),
        (Modifiers::ALT, t!(KEY_ALT)),
        (Modifiers::SHIFT, t!(KEY_SHIFT)),
        (Modifiers::SUPER, t!(KEY_WIN)),
    ] {
        if shortcut.mods.contains(modifier) {
            parts.push(label.to_owned());
        }
    }
    let key = shortcut.key.to_string();
    let key = match key.as_str() {
        "Backquote" => "`".into(),
        "ArrowUp" => "↑".into(),
        "ArrowDown" => "↓".into(),
        "ArrowLeft" => "←".into(),
        "ArrowRight" => "→".into(),
        _ => key
            .strip_prefix("Key")
            .filter(|key| key.len() == 1)
            .map(str::to_owned)
            .or_else(|| key.strip_prefix("Digit").map(str::to_owned))
            .or_else(|| {
                key.strip_prefix("Numpad")
                    .map(|key| t!(KEY_NUMPAD, key = key))
            })
            .unwrap_or(key),
    };
    parts.push(key);
    parts.join("+")
}

/// 生产菜单构造、后续刷新和测试共用；Tab 只是菜单文字，accelerator 参数仍为 None。
fn open_panel_label(hotkey: &str) -> String {
    let label = hotkey_label(hotkey);
    #[cfg(target_os = "macos")]
    let label = platform::theme::hotkey_label(&label);
    t!(TRAY_OPEN, hotkey = label)
}

/// refresh 与测试共用同一 setter 路径；测试用 fake sink 观察真实刷新调用，而非另算标签自证。
fn refresh_open_panel_label(hotkey: &str, set_text: impl FnOnce(String)) {
    set_text(open_panel_label(hotkey));
}

// 静态文字由生产构造与测试共同读取；动态状态和暂停文字仍由 tray_view 刷新。
fn static_menu_label(id: &str) -> Option<&'static str> {
    match id {
        IGNORE_NEXT => Some(t!(TRAY_IGNORE_NEXT)),
        AUTOSTART => Some(t!(TRAY_AUTOSTART)),
        ABOUT => Some(t!(TRAY_ABOUT)),
        _ => None,
    }
}

// 托盘三态资源（v12 方案 A，由 tools/build_icons.py 生成）：16/24 手绘，32 由 16 最近邻放大。
const RECORDING_16: &[u8] = include_bytes!("../icons/tray/recording-16.png");
const RECORDING_24: &[u8] = include_bytes!("../icons/tray/recording-24.png");
const RECORDING_32: &[u8] = include_bytes!("../icons/tray/recording-32.png");
const PAUSED_LIGHT_16: &[u8] = include_bytes!("../icons/tray/paused-light-16.png");
const PAUSED_LIGHT_24: &[u8] = include_bytes!("../icons/tray/paused-light-24.png");
const PAUSED_LIGHT_32: &[u8] = include_bytes!("../icons/tray/paused-light-32.png");
const PAUSED_DARK_16: &[u8] = include_bytes!("../icons/tray/paused-dark-16.png");
const PAUSED_DARK_24: &[u8] = include_bytes!("../icons/tray/paused-dark-24.png");
const PAUSED_DARK_32: &[u8] = include_bytes!("../icons/tray/paused-dark-32.png");
const ERROR_16: &[u8] = include_bytes!("../icons/tray/error-16.png");
const ERROR_24: &[u8] = include_bytes!("../icons/tray/error-24.png");
const ERROR_32: &[u8] = include_bytes!("../icons/tray/error-32.png");

/// 托盘图标按系统小图标的实际宽度选档：16/20（125% 先用 16）→16、24→24、32→32；
/// 其余就近档位，同距取小。
pub fn select_tray_bitmap(px: i32) -> u32 {
    [16, 24, 32]
        .into_iter()
        .min_by_key(|candidate| ((i64::from(px) - i64::from(*candidate)).abs(), *candidate))
        .unwrap()
}

fn tray_png(state: TrayState, light_taskbar: bool, size: u32) -> &'static [u8] {
    match (state, light_taskbar, size) {
        (TrayState::Recording, _, 16) => RECORDING_16,
        (TrayState::Recording, _, 24) => RECORDING_24,
        (TrayState::Recording, _, _) => RECORDING_32,
        (TrayState::Paused, true, 16) => PAUSED_LIGHT_16,
        (TrayState::Paused, true, 24) => PAUSED_LIGHT_24,
        (TrayState::Paused, true, _) => PAUSED_LIGHT_32,
        (TrayState::Paused, false, 16) => PAUSED_DARK_16,
        (TrayState::Paused, false, 24) => PAUSED_DARK_24,
        (TrayState::Paused, false, _) => PAUSED_DARK_32,
        (TrayState::Error, _, 16) => ERROR_16,
        (TrayState::Error, _, 24) => ERROR_24,
        (TrayState::Error, _, _) => ERROR_32,
    }
}

/// 托盘一帧的样子：图标档位、状态行、暂停菜单文字、tooltip。文案集中在测试里钉住。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayView {
    pub state: TrayState,
    pub status_line: String,
    pub pause_label: &'static str,
    pub tooltip: &'static str,
    pub ignore_next: bool,
}

pub fn tray_view(health: &HealthSnapshot, paused: bool, ignore_next: bool) -> TrayView {
    let decision = select_tray(health, paused);
    match decision.state {
        TrayState::Error => TrayView {
            state: TrayState::Error,
            status_line: t!(TRAY_STATUS_ERROR).into(),
            pause_label: if paused {
                t!(TRAY_RESUME)
            } else {
                t!(TRAY_PAUSE)
            },
            tooltip: t!(TRAY_TOOLTIP_ERROR),
            ignore_next,
        },
        TrayState::Paused => TrayView {
            state: TrayState::Paused,
            status_line: t!(TRAY_STATUS_PAUSED).into(),
            pause_label: t!(TRAY_RESUME),
            tooltip: t!(TRAY_TOOLTIP_PAUSED),
            ignore_next,
        },
        TrayState::Recording => TrayView {
            state: TrayState::Recording,
            status_line: t!(TRAY_STATUS_RECORDING, count = health.recorded_today),
            pause_label: t!(TRAY_PAUSE),
            tooltip: t!(TRAY_TOOLTIP_RECORDING),
            ignore_next,
        },
    }
}

/// 消息线程到主线程的唯一回调；全局持有，RunEvent::Exit 必须调用 shutdown 明确释放。
static ON_SETTINGS_CHANGE: Mutex<Option<Arc<dyn Fn() + Send + Sync>>> = Mutex::new(None);

pub fn on_settings_change(callback: Arc<dyn Fn() + Send + Sync>) {
    *ON_SETTINGS_CHANGE.lock().unwrap() = Some(callback);
}

pub fn shutdown() {
    // 清掉捕获 AppHandle 的全局强引用；正在执行的局部 clone 完成后也会释放。
    ON_SETTINGS_CHANGE.lock().unwrap().take();
}

pub(crate) fn fire_settings_change() {
    // 不在全局锁内执行回调；回调只负责转主线程，不直接接触托盘原生对象。
    let callback = ON_SETTINGS_CHANGE.lock().unwrap().clone();
    if let Some(callback) = callback {
        callback();
    }
}

/// 设置保存的生产协调入口：只有 hotkey 变化才请求既有托盘 refresh。
pub(crate) fn notify_hotkey_settings_saved(update_hotkey: bool) {
    if update_hotkey {
        fire_settings_change();
    }
}

/// 从真实健康状态刷新图标、首行、暂停文字和 tooltip。
pub fn refresh(app: &AppHandle) -> Option<HealthSnapshot> {
    let health = current_health(app)?;
    apply(app, health);
    Some(health)
}

/// 读健康快照（会排队等存储写入线程）；可在任意线程调用。
pub fn current_health(app: &AppHandle) -> Option<HealthSnapshot> {
    Some(app.try_state::<Controller>()?.history.health())
}

/// 把健康快照画到托盘图标、提示和菜单上。托盘句柄的调用会同步等主线程，
/// 非主线程请用 `refresh_from_worker`。
pub fn apply(app: &AppHandle, health: HealthSnapshot) {
    let paused = gate().paused();
    let ignore_next = gate().ignoring_next();
    let view = tray_view(&health, paused, ignore_next);
    let light = taskbar_uses_light_theme();
    if let Some(tray) = app.tray_by_id("nianlai") {
        // tray-icon 0.25 的 set_icon 会取消模板属性；Mac 保留静态模板，只刷新文字。
        if cfg!(windows) {
            let size = select_tray_bitmap(current_small_icon_width(&tray));
            if let Ok(image) = tauri::image::Image::from_bytes(tray_png(view.state, light, size)) {
                let _ = tray.set_icon(Some(image));
            }
        }
        let _ = tray.set_tooltip(Some(view.tooltip));
    }
    if let Some(items) = app.try_state::<TrayMenuItems>() {
        let hotkey = app
            .try_state::<Store>()
            .map(|settings| settings.get().hotkey)
            .unwrap_or_else(|| "Ctrl+`".into());
        refresh_open_panel_label(&hotkey, |label| {
            let _ = items.open.set_text(label);
        });
        let _ = items.status.set_text(view.status_line);
        let _ = items.pause.set_text(view.pause_label);
        let _ = items.ignore.set_checked(view.ignore_next);
    }
}

/// 采集/读取线程上的刷新：在当前线程读健康（不让主线程等写入线程），
/// 再把 UI 更新投递到主线程，不阻塞调用方（避免与退出时 join 监听线程互等）。
pub fn refresh_from_worker(app: &AppHandle) {
    let Some(health) = current_health(app) else {
        return;
    };
    let target = app.clone();
    let _ = app.run_on_main_thread(move || apply(&target, health));
}

/// 菜单项句柄，供 refresh 就地改字。
struct TrayMenuItems {
    open: MenuItem<Wry>,
    status: MenuItem<Wry>,
    pause: MenuItem<Wry>,
    ignore: CheckMenuItem<Wry>,
    settings: MenuItem<Wry>,
    autostart: CheckMenuItem<Wry>,
    about: MenuItem<Wry>,
    quit: MenuItem<Wry>,
}

/// 语言变了：换掉固定的菜单文字，会变的那几项随 `refresh` 一起换。
pub fn relabel(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(items) = handle.try_state::<TrayMenuItems>() {
            let _ = items.ignore.set_text(t!(TRAY_IGNORE_NEXT));
            let _ = items.settings.set_text(t!(TRAY_SETTINGS));
            let _ = items.autostart.set_text(t!(TRAY_AUTOSTART));
            let _ = items.about.set_text(t!(TRAY_ABOUT));
            let _ = items.quit.set_text(t!(TRAY_QUIT));
        }
        if let Some(menu) = handle.try_state::<UpdateMenu>()
            && let Some((version, item)) = menu.item.lock().unwrap().as_ref()
        {
            let _ = item.set_text(update_label(version));
        }
        let _ = refresh(&handle);
    });
}

/// 托盘菜单里“有新版本 x.y.z”这一项：版本变化时增删，点击打开设置的“关于”页。
struct UpdateMenu {
    menu: Menu<Wry>,
    item: Mutex<Option<(String, MenuItem<Wry>)>>,
}

fn update_label(version: &str) -> String {
    t!(TRAY_UPDATE, version = version)
}

/// `version` 为 None 时移除这一项。可在任意线程调用，菜单操作转到主线程执行。
pub fn set_update_item(app: &AppHandle, version: Option<String>) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(holder) = handle.try_state::<UpdateMenu>() else {
            return;
        };
        let mut slot = holder.item.lock().unwrap();
        if slot.as_ref().map(|(shown, _)| shown) == version.as_ref() {
            return;
        }
        if let Some((_, item)) = slot.take() {
            let _ = holder.menu.remove(&item);
        }
        let Some(version) = version else { return };
        let Ok(item) =
            MenuItem::with_id(&handle, UPDATE, update_label(&version), true, None::<&str>)
        else {
            return;
        };
        // 放在状态行下面，一眼能看到。
        if holder.menu.insert(&item, 1).is_ok() {
            *slot = Some((version, item));
        }
    });
}

pub fn single_instance() -> TauriPlugin<Wry> {
    tauri_plugin_single_instance::init(|app, _args, _cwd| {
        // 次实例在插件初始化中以 0 退出，由主实例接收通知时留下固定日志。
        record(app, "单实例：已有实例，已转发并退出");
        open_panel(app);
    })
}

pub fn autostart() -> TauriPlugin<Wry> {
    // 初始化只建立管理器；仅用户点击菜单时才修改自启设置。
    // tauri-plugin-autostart 2.5.1 的 Builder 默认使用 MacosLauncher::LaunchAgent。
    tauri_plugin_autostart::Builder::new().build()
}

#[tauri::command]
pub fn get_autostart(app: AppHandle) -> Result<bool, String> {
    let query = app.autolaunch().is_enabled();
    // 设置页初次进入、重进和聚焦读取时，也把托盘菜单同步到同一真实状态。
    if let Some(items) = app.try_state::<TrayMenuItems>() {
        apply_autostart_state(&app, &items.autostart, &query);
    }
    query.map_err(|error| {
        record(&app, "开机自启：状态查询失败");
        t!(AUTOSTART_READ_FAILED, error = error)
    })
}

#[tauri::command]
pub fn set_autostart(app: AppHandle, enabled: bool) -> Result<bool, String> {
    let manager = app.autolaunch();
    let (write, query) = write_autostart(
        enabled,
        |enabled| {
            if enabled {
                manager.enable()
            } else {
                manager.disable()
            }
        },
        || manager.is_enabled(),
    );
    // 设置页和托盘始终展示同一次插件回读；失败也同步真实状态，不能按请求值打勾。
    if let Some(items) = app.try_state::<TrayMenuItems>() {
        apply_autostart_state(&app, &items.autostart, &query);
    }
    write.map_err(|error| {
        record(&app, "开机自启：设置未完成，已重新查询状态");
        t!(AUTOSTART_WRITE_FAILED, error = error)
    })?;
    query.map_err(|error| {
        record(&app, "开机自启：设置后回读失败");
        t!(AUTOSTART_READ_FAILED, error = error)
    })
}

pub fn setup(app: &AppHandle, logger: &Logger) -> Result<(), Box<dyn std::error::Error>> {
    logger.event("单实例：主实例", json!({}));
    // 第一行只说状态，不可点；暂停/故障时它和图标一起变。
    let status = MenuItem::with_id(app, STATUS, t!(TRAY_OPENING), false, None::<&str>)?;
    let open = MenuItem::with_id(
        app,
        OPEN_PANEL,
        open_panel_label(&app.state::<Store>().get().hotkey),
        true,
        OPEN_PANEL_ACCELERATOR,
    )?;
    let settings = MenuItem::with_id(app, SETTINGS, t!(TRAY_SETTINGS), true, None::<&str>)?;
    let about = MenuItem::with_id(
        app,
        ABOUT,
        static_menu_label(ABOUT).expect("静态菜单文字与布局不一致"),
        true,
        None::<&str>,
    )?;
    let query = app.autolaunch().is_enabled();
    let state = autostart_menu_state(app, &query);
    let autostart = CheckMenuItem::with_id(
        app,
        AUTOSTART,
        static_menu_label(AUTOSTART).expect("静态菜单文字与布局不一致"),
        state.enabled,
        state.checked,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, QUIT, t!(TRAY_QUIT), true, None::<&str>)?;
    // A09：暂停只在内存里，重启后自动恢复记录；菜单原位换字，不靠勾选。
    let pause = MenuItem::with_id(app, PAUSE, t!(TRAY_PAUSE), true, None::<&str>)?;
    let ignore = CheckMenuItem::with_id(
        app,
        IGNORE_NEXT,
        static_menu_label(IGNORE_NEXT).expect("静态菜单文字与布局不一致"),
        true,
        gate().ignoring_next(),
        None::<&str>,
    )?;
    let separators = [
        PredefinedMenuItem::separator(app)?,
        PredefinedMenuItem::separator(app)?,
        PredefinedMenuItem::separator(app)?,
        PredefinedMenuItem::separator(app)?,
    ];
    let mut separator_index = 0;
    let mut menu_entries: Vec<&dyn IsMenuItem<Wry>> = Vec::with_capacity(TRAY_MENU_LAYOUT.len());
    for entry in &TRAY_MENU_LAYOUT {
        match entry {
            TrayMenuEntry::Separator => {
                menu_entries.push(&separators[separator_index]);
                separator_index += 1;
            }
            TrayMenuEntry::Action(id) => {
                let item: &dyn IsMenuItem<Wry> = match *id {
                    STATUS => &status,
                    OPEN_PANEL => &open,
                    PAUSE => &pause,
                    IGNORE_NEXT => &ignore,
                    SETTINGS => &settings,
                    AUTOSTART => &autostart,
                    ABOUT => &about,
                    QUIT => &quit,
                    _ => unreachable!("托盘菜单布局包含未知动作"),
                };
                menu_entries.push(item);
            }
        }
    }
    let menu = Menu::with_items(app, &menu_entries)?;
    app.manage(UpdateMenu {
        menu: menu.clone(),
        item: Mutex::new(None),
    });
    {
        // 暂停或“下一次复制不记”变化（含采集线程消耗掉“忽略下一次”）时同步菜单、提示、面板横幅和托盘。
        let (ignore, app) = (ignore.clone(), app.clone());
        gate().subscribe(std::sync::Arc::new(move || {
            let paused = gate().paused();
            let _ = ignore.set_checked(gate().ignoring_next());
            let _ = refresh(&app);
            let _ = app.emit(
                "capture:changed",
                json!({"paused":paused,"ignore_next":gate().ignoring_next()}),
            );
            let _ = panel::dispatch(&app, Action::HistoryChanged);
        }));
    }
    // 设置与 DPI 变化转主线程刷新；回调只由全局槽持有，并在 RunEvent::Exit 清理。
    let settings_callback: Arc<dyn Fn() + Send + Sync> = {
        let app = app.clone();
        Arc::new(move || {
            let app = app.clone();
            let callback_app = app.clone();
            let _ = app.run_on_main_thread(move || {
                let _ = refresh(&callback_app);
            });
        })
    };
    on_settings_change(settings_callback);
    app.manage(TrayMenuItems {
        open: open.clone(),
        status: status.clone(),
        pause: pause.clone(),
        ignore: ignore.clone(),
        settings: settings.clone(),
        autostart: autostart.clone(),
        about: about.clone(),
        quit: quit.clone(),
    });
    let menu_autostart = autostart.clone();
    #[cfg(windows)]
    let initial = tauri::image::Image::from_bytes(RECORDING_16)?;
    #[cfg(target_os = "macos")]
    let initial = tauri::image::Image::from_bytes(platform::theme::TRAY_TEMPLATE)?;

    TrayIconBuilder::with_id("nianlai")
        // Mac 按模板图绘制（只用透明度，随菜单栏深浅变色）；Windows / Linux 上与 icon() 相同。
        .icon_templated(initial)
        .tooltip(t!(APP_NAME))
        .menu(&menu)
        .show_menu_on_left_click(cfg!(target_os = "macos"))
        .on_menu_event(move |app, event| match event.id().as_ref() {
            OPEN_PANEL => open_panel(app),
            STATUS => {} // 状态行不可点。
            UPDATE => crate::update::open_about(app),
            ABOUT => {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    if settings_window::open_page(&app, Some("about")).is_err() {
                        record(&app, "设置：窗口打开失败");
                    }
                });
            }
            PAUSE => {
                let paused = !gate().paused();
                gate().set_paused(paused);
                record(
                    app,
                    if paused {
                        "采集：已暂停记录" // i18n:allow 只进日志
                    } else {
                        "采集：已恢复记录" // i18n:allow 只进日志
                    },
                );
            }
            IGNORE_NEXT => {
                let ignore = !gate().ignoring_next();
                gate().set_ignore_next(ignore);
                record(
                    app,
                    if ignore {
                        "采集：将忽略下一次复制" // i18n:allow 只进日志
                    } else {
                        "采集：取消忽略下一次复制" // i18n:allow 只进日志
                    },
                );
            }
            SETTINGS => {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    if settings_window::open(&app).is_err() {
                        record(&app, "设置：窗口打开失败");
                    }
                });
            }
            AUTOSTART => {
                let manager = app.autolaunch();
                let (update, query) = update_autostart(
                    || manager.is_enabled(),
                    |enabled| {
                        if enabled {
                            manager.enable()
                        } else {
                            manager.disable()
                        }
                    },
                );
                if update.is_err() {
                    record(app, "开机自启：设置未完成，已重新查询状态");
                }
                apply_autostart_state(app, &menu_autostart, &query);
            }
            QUIT => {
                record(app, "托盘：请求退出");
                // 走 Panel 的退出分支和 RunEvent::Exit 清理。
                if panel::dispatch(app, Action::Quit).is_err() {
                    record(app, "托盘：退出请求未完成");
                }
            }
            _ => {}
        })
        .on_tray_icon_event(move |tray, event| {
            dispatch_tray_icon_event(
                event,
                || refresh(tray.app_handle()),
                |health| handle_left_click(tray.app_handle(), health),
                || {
                    let app = tray.app_handle();
                    apply_autostart_state(app, &autostart, &app.autolaunch().is_enabled());
                },
            );
        })
        .build(app)?;
    let _ = refresh(app);
    Ok(())
}

fn dispatch_tray_icon_event(
    event: TrayIconEvent,
    refresh: impl FnOnce() -> Option<HealthSnapshot>,
    left_click: impl FnOnce(Option<HealthSnapshot>),
    sync_autostart: impl FnOnce(),
) {
    match event {
        TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } => {
            // 左键刷新与路由共享同一份实时健康快照，不重复等待 writer 查询。
            let health = refresh();
            left_click(health);
        }
        TrayIconEvent::Enter { .. }
        | TrayIconEvent::Click {
            button: MouseButton::Right,
            button_state: MouseButtonState::Down,
            ..
        } => {
            // Enter/右键只查一次 autostart、刷新一次；Move/Leave 等事件完全无动作。
            sync_autostart();
            let _ = refresh();
        }
        _ => {}
    }
}

fn route_left_click(
    settings_page: Option<&'static str>,
    open_panel: impl FnOnce(),
    open_settings: impl FnOnce(&'static str),
) {
    match settings_page {
        Some(page) => open_settings(page),
        None => open_panel(),
    }
}

fn handle_left_click(app: &AppHandle, health: Option<HealthSnapshot>) {
    // Mac 左键已交给原生菜单，松开时不再呼出面板。
    if cfg!(target_os = "macos") {
        return;
    }
    // 出了问题：左键打开对应设置页（存储 → 数据与备份，记录 → 记录与隐私）。
    let error_page = health.and_then(|health| select_tray(&health, gate().paused()).settings_page);
    route_left_click(
        error_page,
        || open_panel(app),
        |page| {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                if settings_window::open_page(&app, Some(page)).is_err() {
                    record(&app, "设置：窗口打开失败");
                }
            });
        },
    );
}

fn toggle_action(target: platform::Target) -> Action {
    Action::Toggle {
        started: Instant::now(),
        target,
        alt: false,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PanelVisibility {
    Missing,
    Visible,
    Hidden,
    Unavailable,
}

trait OpenPanelContext: Clone + Send + 'static {
    fn run_on_main(&self, job: Box<dyn FnOnce() + Send>) -> Result<(), ()>;
    fn controller_ready(&self) -> bool;
    fn panel_visibility(&self) -> PanelVisibility;
    fn capture_target(&self) -> platform::Target;
    fn dispatch_panel(&self, action: Action) -> Result<(), String>;
    fn record(&self, message: &'static str);
}

impl OpenPanelContext for AppHandle {
    fn run_on_main(&self, job: Box<dyn FnOnce() + Send>) -> Result<(), ()> {
        self.run_on_main_thread(job).map_err(|_| ())
    }

    fn controller_ready(&self) -> bool {
        self.try_state::<Controller>().is_some()
    }

    fn panel_visibility(&self) -> PanelVisibility {
        let Some(window) = self.get_webview_window("panel") else {
            return PanelVisibility::Missing;
        };
        match window.is_visible() {
            Ok(true) => PanelVisibility::Visible,
            Ok(false) => PanelVisibility::Hidden,
            Err(_) => PanelVisibility::Unavailable,
        }
    }

    fn capture_target(&self) -> platform::Target {
        platform::window::capture()
    }

    fn dispatch_panel(&self, action: Action) -> Result<(), String> {
        panel::dispatch(self, action)
    }

    fn record(&self, message: &'static str) {
        record(self, message);
    }
}

fn open_panel_on_main(app: &impl OpenPanelContext) {
    if let Err(message) = try_open_panel_on_main(app) {
        app.record(message);
    }
}

/// 同 open_panel_on_main，但把失败原因交回调用方（引导需要据此提示用户）。
fn try_open_panel_on_main(app: &impl OpenPanelContext) -> Result<(), &'static str> {
    if !app.controller_ready() {
        return Err("面板：尚未初始化，已跳过呼出"); // i18n:allow 只进日志
    }
    // 可见性检查和既有 Toggle 派发在同一主线程执行，重复打开不会反向隐藏。
    match app.panel_visibility() {
        PanelVisibility::Visible => Ok(()),
        PanelVisibility::Hidden => {
            let action = toggle_action(app.capture_target());
            app.dispatch_panel(action)
                .map_err(|_| "面板：呼出请求未完成") // i18n:allow 只进日志
        }
        PanelVisibility::Missing => Err("面板：未找到既有显示入口"), // i18n:allow 只进日志
        PanelVisibility::Unavailable => Err("面板：可见状态查询失败，已跳过呼出"), // i18n:allow 只进日志
    }
}

fn open_panel(app: &impl OpenPanelContext) {
    let handle = app.clone();
    if app
        .run_on_main(Box::new(move || open_panel_on_main(&handle)))
        .is_err()
    {
        app.record("面板：主线程呼出请求未完成");
    }
}

/// 引导第二拍的“帮我打开面板”。必须在非主线程调用：要等主线程执行完才知道成败，
/// 失败时把原因交回前端（Guide.svelte 据此显示“面板没打开…”）。
fn guide_open_panel_entry(app: &impl OpenPanelContext) -> Result<(), String> {
    let handle = app.clone();
    let (sender, receiver) = std::sync::mpsc::channel::<Result<(), &'static str>>();
    if app
        .run_on_main(Box::new(move || {
            let result = if handle.controller_ready()
                && handle.panel_visibility() == PanelVisibility::Visible
            {
                // 仅 guide 的失败重试需要真正换 session：沿用生产 Toggle 先收再开。
                // 普通托盘 / 单实例仍走 open_panel_on_main，Visible 空分支不变。
                let hide = toggle_action(handle.capture_target());
                handle
                    .dispatch_panel(hide)
                    .and_then(|()| handle.dispatch_panel(toggle_action(handle.capture_target())))
                    .map_err(|_| "面板：呼出请求未完成") // i18n:allow 只进日志
            } else {
                try_open_panel_on_main(&handle)
            };
            if let Err(message) = result {
                handle.record(message);
            }
            let _ = sender.send(result);
        }))
        .is_err()
    {
        app.record("面板：主线程呼出请求未完成");
        return Err(t!(GUIDE_OPEN_FAILED).into());
    }
    match receiver.recv_timeout(std::time::Duration::from_secs(3)) {
        Ok(Ok(())) => Ok(()),
        Ok(Err(_)) | Err(_) => Err(t!(GUIDE_OPEN_FAILED).into()),
    }
}

#[tauri::command]
pub async fn guide_open_panel(app: AppHandle) -> Result<(), String> {
    // 异步命令不在主线程上跑，可以安全等主线程回结果。
    tauri::async_runtime::spawn_blocking(move || guide_open_panel_entry(&app))
        .await
        .map_err(|_| t!(GUIDE_OPEN_FAILED).to_owned())?
}

#[derive(Debug, PartialEq, Eq)]
struct AutostartMenuState {
    checked: bool,
    enabled: bool,
}

impl AutostartMenuState {
    fn from_query<E>(query: &Result<bool, E>) -> Self {
        Self {
            checked: query.as_ref().copied().unwrap_or(false),
            enabled: query.is_ok(),
        }
    }
}

fn write_autostart<E>(
    enabled: bool,
    mut set_enabled: impl FnMut(bool) -> Result<(), E>,
    mut query: impl FnMut() -> Result<bool, E>,
) -> (Result<(), E>, Result<bool, E>) {
    // 无论写入成败都回读插件状态；请求值只用于写入，绝不当成实际结果返回。
    let update = set_enabled(enabled);
    (update, query())
}

fn update_autostart<E>(
    mut query: impl FnMut() -> Result<bool, E>,
    mut set_enabled: impl FnMut(bool) -> Result<(), E>,
) -> (Result<(), E>, Result<bool, E>) {
    // 原生菜单可能已经自行改变勾选，切换目标始终从插件查询，写入后也必须回读。
    let update = query().and_then(|enabled| set_enabled(!enabled));
    (update, query())
}

fn autostart_menu_state(
    app: &AppHandle,
    query: &Result<bool, tauri_plugin_autostart::Error>,
) -> AutostartMenuState {
    if query.is_err() {
        record(app, "开机自启：状态查询失败，已禁用菜单项");
    }
    AutostartMenuState::from_query(query)
}

fn apply_autostart_state(
    app: &AppHandle,
    item: &CheckMenuItem<Wry>,
    query: &Result<bool, tauri_plugin_autostart::Error>,
) {
    let state = autostart_menu_state(app, query);
    let checked = item.set_checked(state.checked);
    let enabled = item.set_enabled(state.enabled);
    if checked.is_err() || enabled.is_err() {
        record(app, "开机自启：菜单状态同步失败");
    }
}

fn record(app: &AppHandle, message: &'static str) {
    if let Some(controller) = app.try_state::<Controller>() {
        controller.logger.event(message, json!({}));
        controller.logger.flush();
    } else if let Ok(logger) = crate::settings::open_logger() {
        // 单实例通知可能早于 Controller 初始化，不读取启动参数或工作目录。
        logger.event(message, json!({}));
        logger.flush();
    } else {
        eprintln!("{message}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_menu_item_is_dynamic_and_not_part_of_the_fixed_layout() {
        assert_eq!(update_label("0.1.2"), "有新版本 0.1.2");
        assert!(!TRAY_MENU_LAYOUT.contains(&TrayMenuEntry::Action(UPDATE)));
    }
    use crate::health::{CaptureHealth, StoreHealth};
    #[cfg(windows)]
    use platform::theme::{
        PERSONALIZE_KEY, PERSONALIZE_KEY_WIDE, small_icon_width_from_dpi,
        small_icon_width_from_rect, taskbar_theme_from_registry,
    };
    use tauri::{Position, Rect, Size};
    #[cfg(windows)]
    use windows::Win32::{
        Foundation::LPARAM,
        UI::WindowsAndMessaging::{WM_CLIPBOARDUPDATE, WM_DPICHANGED, WM_SETTINGCHANGE},
    };

    static MESSAGE_TEST_LOCK: Mutex<()> = Mutex::new(());

    fn health(store: StoreHealth, capture: CaptureHealth, today: usize) -> HealthSnapshot {
        HealthSnapshot {
            store,
            capture,
            recorded_today: today,
        }
    }

    #[test]
    fn bitmap_selection_covers_100_125_150_200_percent() {
        assert_eq!(select_tray_bitmap(16), 16);
        assert_eq!(select_tray_bitmap(20), 16, "125% 先用 16");
        assert_eq!(select_tray_bitmap(24), 24);
        assert_eq!(select_tray_bitmap(32), 32);
        assert_eq!(select_tray_bitmap(i32::MIN), 16);
        assert_eq!(select_tray_bitmap(0), 16);
        assert_eq!(select_tray_bitmap(12), 16);
        assert_eq!(select_tray_bitmap(19), 16);
        assert_eq!(select_tray_bitmap(21), 24);
        assert_eq!(select_tray_bitmap(23), 24);
        assert_eq!(select_tray_bitmap(27), 24);
        assert_eq!(select_tray_bitmap(28), 24, "28 与 24/32 同距取小");
        assert_eq!(select_tray_bitmap(29), 32);
        assert_eq!(select_tray_bitmap(33), 32);
        assert_eq!(select_tray_bitmap(40), 32);
        assert_eq!(select_tray_bitmap(i32::MAX), 32);
    }

    #[cfg(windows)]
    #[test]
    fn monitor_dpi_drives_metrics_and_failures_fall_back_to_16() {
        for (dpi, px, expected) in [(96, 16, 16), (120, 20, 16), (144, 24, 24), (192, 32, 32)] {
            let mut queried = None;
            let actual = small_icon_width_from_dpi(Some(dpi), |requested| {
                queried = Some(requested);
                px
            });
            assert_eq!(queried, Some(dpi));
            assert_eq!(actual, px);
            assert_eq!(select_tray_bitmap(actual), expected);
        }
        assert_eq!(
            small_icon_width_from_dpi(None, |_| panic!("没有托盘坐标不能读主屏")),
            16
        );
        assert_eq!(
            small_icon_width_from_dpi(Some(0), |_| panic!("无效 DPI 不能读指标")),
            16
        );
        assert_eq!(small_icon_width_from_dpi(Some(192), |_| 0), 16);
    }

    fn physical_rect(x: i32, y: i32) -> Rect {
        Rect {
            position: Position::Physical((x, y).into()),
            size: Size::Physical((32, 32).into()),
        }
    }

    #[test]
    fn task14_tray_events_refresh_only_their_own_action_once() {
        fn click(button: MouseButton, button_state: MouseButtonState) -> TrayIconEvent {
            TrayIconEvent::Click {
                id: "test".into(),
                position: (0.0, 0.0).into(),
                rect: physical_rect(0, 0),
                button,
                button_state,
            }
        }
        fn hover(enter: bool) -> TrayIconEvent {
            if enter {
                TrayIconEvent::Enter {
                    id: "test".into(),
                    position: (0.0, 0.0).into(),
                    rect: physical_rect(0, 0),
                }
            } else {
                TrayIconEvent::Move {
                    id: "test".into(),
                    position: (0.0, 0.0).into(),
                    rect: physical_rect(0, 0),
                }
            }
        }
        fn trace(event: TrayIconEvent) -> Vec<&'static str> {
            let calls = std::cell::RefCell::new(Vec::new());
            let health = HealthSnapshot {
                store: StoreHealth::Ready,
                capture: CaptureHealth::Recording,
                recorded_today: 7,
            };
            dispatch_tray_icon_event(
                event,
                || {
                    calls.borrow_mut().push("refresh");
                    Some(health)
                },
                |actual| {
                    assert_eq!(actual, Some(health), "路由必须复用刷新时的健康快照");
                    calls.borrow_mut().push("left");
                },
                || calls.borrow_mut().push("autostart"),
            );
            calls.into_inner()
        }

        assert_eq!(
            trace(click(MouseButton::Left, MouseButtonState::Up)),
            ["refresh", "left"],
            "Left Up 仍是先 refresh 再 handle"
        );
        for event in [
            hover(true),
            click(MouseButton::Right, MouseButtonState::Down),
        ] {
            assert_eq!(trace(event), ["autostart", "refresh"], "各自一次查询与刷新");
        }
        for event in [
            hover(false),
            TrayIconEvent::Leave {
                id: "test".into(),
                position: (0.0, 0.0).into(),
                rect: physical_rect(0, 0),
            },
            click(MouseButton::Left, MouseButtonState::Down),
            click(MouseButton::Right, MouseButtonState::Up),
        ] {
            assert!(
                trace(event).is_empty(),
                "Move/Leave 与无动作点击不得刷新或查询"
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn every_metric_read_uses_the_new_live_rect_without_mouse_position_cache() {
        let probes = std::cell::RefCell::new(Vec::new());
        for (rect, dpi, px, expected) in [
            (physical_rect(0, 0), 120, 20, 16),
            (physical_rect(3000, 0), 192, 32, 32),
        ] {
            let actual = small_icon_width_from_rect(
                Some(rect),
                |point| {
                    probes.borrow_mut().push(point);
                    Some(dpi)
                },
                |requested| {
                    assert_eq!(requested, dpi);
                    px
                },
            );
            assert_eq!(select_tray_bitmap(actual), expected);
        }
        assert_eq!(*probes.borrow(), [(16, 16), (3016, 16)]);
        assert_eq!(
            small_icon_width_from_rect(
                None,
                |_| panic!("无实时 rect 不得复用旧点"),
                |_| { panic!("无实时 DPI 不得读指标") }
            ),
            16,
            "旧 rect 消失后必须回 16，不能沿用上一次跨屏位置"
        );
    }

    #[cfg(windows)]
    #[test]
    fn registry_path_constant_is_the_exact_personalize_key() {
        assert_eq!(
            PERSONALIZE_KEY,
            r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"
        );
        let expected: Vec<u16> = PERSONALIZE_KEY.encode_utf16().collect();
        assert_eq!(&PERSONALIZE_KEY_WIDE[..expected.len()], expected);
        assert_eq!(PERSONALIZE_KEY_WIDE[expected.len()], 0);
    }

    #[cfg(windows)]
    #[test]
    fn registry_theme_only_explicit_zero_is_dark() {
        assert!(taskbar_theme_from_registry(None), "读取失败回浅色版");
        assert!(taskbar_theme_from_registry(Some(1)));
        assert!(taskbar_theme_from_registry(Some(2)), "异常值也保守回浅色版");
        assert!(!taskbar_theme_from_registry(Some(0)));
    }

    #[cfg(windows)]
    #[test]
    fn setting_and_dpi_messages_refresh_without_consuming_or_reading_lparam() {
        let _guard = MESSAGE_TEST_LOCK.lock().unwrap();
        use std::sync::atomic::{AtomicUsize, Ordering};
        let calls = Arc::new(AtomicUsize::new(0));
        let callback = {
            let calls = calls.clone();
            Arc::new(move || {
                calls.fetch_add(1, Ordering::Relaxed);
            })
        };
        on_settings_change(callback);
        for lp in [LPARAM(0), LPARAM(1)] {
            assert!(!window_message(WM_SETTINGCHANGE, lp));
            assert!(!window_message(WM_DPICHANGED, lp));
        }
        assert!(!window_message(WM_CLIPBOARDUPDATE, LPARAM(1)));
        assert_eq!(calls.load(Ordering::Relaxed), 4);
        shutdown();
    }

    #[test]
    fn hotkey_save_notification_calls_the_registered_refresh_only_for_hotkey_updates() {
        let _guard = MESSAGE_TEST_LOCK.lock().unwrap();
        use std::sync::atomic::{AtomicUsize, Ordering};
        let calls = Arc::new(AtomicUsize::new(0));
        let callback = {
            let calls = calls.clone();
            Arc::new(move || {
                calls.fetch_add(1, Ordering::Relaxed);
            })
        };
        on_settings_change(callback);
        notify_hotkey_settings_saved(false);
        assert_eq!(calls.load(Ordering::Relaxed), 0, "非呼出键保存不刷新标签");
        notify_hotkey_settings_saved(true);
        assert_eq!(
            calls.load(Ordering::Relaxed),
            1,
            "呼出键保存必须进入生产 refresh 回调"
        );
        shutdown();
    }

    #[test]
    fn shutdown_releases_the_registered_callback_and_clears_its_slot() {
        let _guard = MESSAGE_TEST_LOCK.lock().unwrap();
        let callback: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
        let callback_weak = Arc::downgrade(&callback);
        on_settings_change(callback);
        assert!(callback_weak.upgrade().is_some());
        assert!(ON_SETTINGS_CHANGE.lock().unwrap().is_some());
        shutdown();
        assert!(ON_SETTINGS_CHANGE.lock().unwrap().is_none());
        assert!(
            callback_weak.upgrade().is_none(),
            "明确 teardown 必须释放生产全局槽持有的回调"
        );
    }

    #[test]
    fn production_menu_layout_contains_every_action_in_v11_order() {
        let actions: Vec<_> = TRAY_MENU_LAYOUT
            .iter()
            .filter_map(|entry| match entry {
                TrayMenuEntry::Action(id) => Some(*id),
                TrayMenuEntry::Separator => None,
            })
            .collect();
        assert_eq!(
            actions,
            [
                STATUS,
                OPEN_PANEL,
                PAUSE,
                IGNORE_NEXT,
                SETTINGS,
                AUTOSTART,
                ABOUT,
                QUIT
            ]
        );
        assert_eq!(
            TRAY_MENU_LAYOUT
                .iter()
                .filter(|entry| matches!(entry, TrayMenuEntry::Separator))
                .count(),
            4
        );
    }

    #[test]
    fn production_static_menu_labels_match_v11_copy() {
        let labels: Vec<_> = TRAY_MENU_LAYOUT
            .iter()
            .filter_map(|entry| match entry {
                TrayMenuEntry::Action(id) => static_menu_label(id).map(|label| (*id, label)),
                TrayMenuEntry::Separator => None,
            })
            .collect();
        assert_eq!(
            labels,
            [
                (IGNORE_NEXT, "下一次复制不记"),
                (AUTOSTART, "开机时启动"),
                (ABOUT, "关于拈来"),
            ]
        );
    }

    #[test]
    fn task11_fix_guide_command_reaches_the_shared_production_open_panel_dispatch() {
        #[derive(Default)]
        struct State {
            visibility: Option<PanelVisibility>,
            toggles: Vec<(usize, String, bool)>,
            toggle_states: Vec<PanelVisibility>,
        }

        #[derive(Clone, Default)]
        struct FakeOpenPanel {
            state: Arc<Mutex<State>>,
        }

        impl OpenPanelContext for FakeOpenPanel {
            fn run_on_main(&self, job: Box<dyn FnOnce() + Send>) -> Result<(), ()> {
                job();
                Ok(())
            }

            fn controller_ready(&self) -> bool {
                true
            }

            fn panel_visibility(&self) -> PanelVisibility {
                self.state
                    .lock()
                    .unwrap()
                    .visibility
                    .unwrap_or(PanelVisibility::Hidden)
            }

            fn capture_target(&self) -> platform::Target {
                platform::Target {
                    window: 123,
                    process_name: "notepad.exe".into(),
                    ..platform::Target::default()
                }
            }

            fn dispatch_panel(&self, action: Action) -> Result<(), String> {
                match action {
                    Action::Toggle { target, alt, .. } => {
                        let mut state = self.state.lock().unwrap();
                        let visibility = state.visibility.unwrap_or(PanelVisibility::Hidden);
                        state.toggle_states.push(visibility);
                        state
                            .toggles
                            .push((target.window, target.process_name, alt));
                        state.visibility = Some(match visibility {
                            PanelVisibility::Visible => PanelVisibility::Hidden,
                            _ => PanelVisibility::Visible,
                        });
                        Ok(())
                    }
                    _ => Err("呼出只能派发既有 Toggle".to_owned()),
                }
            }

            fn record(&self, message: &'static str) {
                panic!("测试路径不应记录失败：{message}");
            }
        }

        let app = FakeOpenPanel::default();
        guide_open_panel_entry(&app).unwrap();
        assert_eq!(
            app.state.lock().unwrap().toggles,
            [(123, "notepad.exe".to_owned(), false)]
        );
        app.state.lock().unwrap().visibility = Some(PanelVisibility::Visible);
        guide_open_panel_entry(&app).unwrap();
        {
            let state = app.state.lock().unwrap();
            assert_eq!(state.toggles.len(), 3, "guide Visible 重试必须收窗再开");
            assert_eq!(
                state.toggle_states,
                [
                    PanelVisibility::Hidden,
                    PanelVisibility::Visible,
                    PanelVisibility::Hidden,
                ],
                "专用入口的真实动作序列是 Hidden→show，再 Visible→hide→show"
            );
            assert_eq!(state.visibility, Some(PanelVisibility::Visible));
        }
        open_panel(&app);
        let state = app.state.lock().unwrap();
        assert_eq!(
            state.toggles.len(),
            3,
            "普通托盘 Visible 仍保持空分支，不 dispatch"
        );
        assert_eq!(state.visibility, Some(PanelVisibility::Visible));
    }

    #[test]
    fn left_click_up_handler_routes_open_panel_and_both_error_pages() {
        fn route(page: Option<&'static str>) -> Vec<String> {
            let calls = std::cell::RefCell::new(Vec::new());
            route_left_click(
                page,
                || calls.borrow_mut().push("OpenPanel".to_owned()),
                |page| calls.borrow_mut().push(format!("OpenSettings:{page}")),
            );
            calls.into_inner()
        }
        assert_eq!(route(None), ["OpenPanel"]);
        assert_eq!(route(Some("data")), ["OpenSettings:data"]);
        assert_eq!(route(Some("privacy")), ["OpenSettings:privacy"]);
    }

    #[test]
    fn tray_view_lines_match_the_v11_copy() {
        let view = tray_view(
            &health(StoreHealth::Ready, CaptureHealth::Recording, 42),
            false,
            false,
        );
        assert_eq!(view.status_line, "正在记录 · 今天记下 42 条");
        assert_eq!(view.pause_label, "暂停记录");
        assert_eq!(view.tooltip, "拈来 · 正在记录");
        assert!(!view.ignore_next);

        let view = tray_view(
            &health(StoreHealth::Ready, CaptureHealth::Recording, 0),
            true,
            true,
        );
        assert_eq!(view.status_line, "已暂停 · 现在复制的不会记下");
        assert_eq!(view.pause_label, "继续记录");
        assert_eq!(view.tooltip, "拈来 · 已暂停，现在复制的不会记下");
        assert!(view.ignore_next, "暂停不能把忽略下一次勾选丢掉");

        let view = tray_view(
            &health(StoreHealth::Failed, CaptureHealth::Recording, 3),
            false,
            true,
        );
        assert_eq!(view.status_line, "出了点问题 · 点托盘图标看看");
        assert_eq!(view.pause_label, "暂停记录");
        assert_eq!(view.tooltip, "拈来 · 出了点问题，点开看看");
        assert!(view.ignore_next, "故障刷新也不能把忽略下一次勾选丢掉");
        // 故障 + 暂停并存：故障优先，暂停菜单显示“继续记录”。
        let view = tray_view(
            &health(StoreHealth::Failed, CaptureHealth::Recording, 3),
            true,
            false,
        );
        assert_eq!(view.status_line, "出了点问题 · 点托盘图标看看");
        assert_eq!(view.pause_label, "继续记录");
    }

    #[test]
    fn tray_png_picks_state_size_and_taskbar_theme() {
        assert_eq!(tray_png(TrayState::Recording, false, 16), RECORDING_16);
        assert_eq!(tray_png(TrayState::Recording, true, 24), RECORDING_24);
        assert_eq!(tray_png(TrayState::Recording, false, 32), RECORDING_32);
        assert_eq!(tray_png(TrayState::Paused, true, 16), PAUSED_LIGHT_16);
        assert_eq!(tray_png(TrayState::Paused, false, 16), PAUSED_DARK_16);
        assert_eq!(tray_png(TrayState::Paused, false, 24), PAUSED_DARK_24);
        assert_eq!(tray_png(TrayState::Paused, true, 32), PAUSED_LIGHT_32);
        // 出问题徽标不分深浅。
        assert_eq!(tray_png(TrayState::Error, true, 16), ERROR_16);
        assert_eq!(tray_png(TrayState::Error, false, 32), ERROR_32);
        for state in [TrayState::Recording, TrayState::Paused, TrayState::Error] {
            for light in [false, true] {
                for size in [16, 24, 32] {
                    let bytes = tray_png(state, light, size);
                    assert_eq!(
                        crate::health::png_dimensions(bytes),
                        (size, size),
                        "{state:?} / light={light} / {size}px 必须使用真实同尺寸资源"
                    );
                }
            }
        }
        assert_ne!(PAUSED_LIGHT_16, PAUSED_DARK_16);
        assert_ne!(PAUSED_LIGHT_24, PAUSED_DARK_24);
        assert_ne!(PAUSED_LIGHT_32, PAUSED_DARK_32);
        assert_ne!(RECORDING_16, RECORDING_24);
        assert_ne!(RECORDING_24, RECORDING_32);
    }

    #[cfg(windows)]
    #[test]
    fn taskbar_theme_registry_read_defaults_to_light() {
        // 真机 / CI 上注册表多半存在；无论哪种，都不应 panic。
        let _ = taskbar_uses_light_theme();
    }

    #[test]
    fn autostart_menu_reflects_enabled_disabled_and_unknown_states() {
        for (query, checked, enabled) in [
            (Ok(true), true, true),
            (Ok(false), false, true),
            (Err("查询失败"), false, false),
        ] {
            assert_eq!(
                AutostartMenuState::from_query(&query),
                AutostartMenuState { checked, enabled }
            );
        }
    }

    #[test]
    fn autostart_toggle_uses_plugin_state_and_reads_back_after_writing() {
        for initial in [false, true] {
            let calls = std::cell::RefCell::new(Vec::new());
            let mut reads = [Ok::<_, &str>(initial), Ok(!initial)].into_iter();
            let (update, query) = update_autostart(
                || {
                    calls.borrow_mut().push("查询");
                    reads.next().unwrap()
                },
                |enabled| {
                    assert_eq!(enabled, !initial);
                    calls.borrow_mut().push("设置");
                    Ok(())
                },
            );
            assert_eq!(update, Ok(()));
            assert_eq!(query, Ok(!initial));
            assert_eq!(*calls.borrow(), ["查询", "设置", "查询"]);
        }
    }

    #[test]
    fn failed_autostart_change_restores_the_queried_state() {
        let mut reads = [Ok(true), Ok(true)].into_iter();
        let (update, query) = update_autostart(
            || reads.next().unwrap(),
            |enabled| {
                assert!(!enabled);
                Err("设置失败")
            },
        );
        assert_eq!(update, Err("设置失败"));
        assert_eq!(
            AutostartMenuState::from_query(&query),
            AutostartMenuState {
                checked: true,
                enabled: true,
            }
        );
    }

    #[test]
    fn initial_query_failure_never_changes_autostart() {
        let mut reads = [Err("查询失败"), Ok(false)].into_iter();
        let (update, query) = update_autostart(
            || reads.next().unwrap(),
            |_| panic!("查询失败时不应写入自启设置"),
        );
        assert_eq!(update, Err("查询失败"));
        assert_eq!(query, Ok(false));
    }

    #[test]
    fn external_autostart_change_wins_over_the_requested_state() {
        let mut reads = [Ok::<_, &str>(false), Ok(false)].into_iter();
        let (update, query) = update_autostart(
            || reads.next().unwrap(),
            |enabled| {
                assert!(enabled);
                Ok(())
            },
        );
        assert_eq!(update, Ok(()));
        assert_eq!(
            AutostartMenuState::from_query(&query),
            AutostartMenuState {
                checked: false,
                enabled: true,
            }
        );
    }

    #[test]
    fn failed_readback_disables_the_autostart_menu() {
        let mut reads = [Ok(false), Err("回读失败")].into_iter();
        let (update, query) = update_autostart(|| reads.next().unwrap(), |_| Ok(()));
        assert_eq!(update, Ok(()));
        assert_eq!(
            AutostartMenuState::from_query(&query),
            AutostartMenuState {
                checked: false,
                enabled: false,
            }
        );
    }

    #[cfg(windows)]
    fn refreshed_open_panel_labels(hotkey: &str) -> Vec<String> {
        let mut labels = Vec::new();
        refresh_open_panel_label(hotkey, |label| labels.push(label));
        labels
    }

    #[cfg(windows)]
    #[test]
    fn open_panel_label_shows_current_hotkey_with_safe_fallbacks() {
        assert_eq!(refreshed_open_panel_labels("Ctrl+`"), ["打开拈来\tCtrl+`"]);
        assert_eq!(
            refreshed_open_panel_labels("Ctrl+Shift+F11"),
            ["打开拈来\tCtrl+Shift+F11"]
        );
        assert_eq!(
            refreshed_open_panel_labels("shift+control+KeyK"),
            ["打开拈来\tCtrl+Shift+K"]
        );
        for invalid in ["", "   ", "not-a-key", "Ctrl+\tF11", "Ctrl+\nF11"] {
            assert_eq!(
                refreshed_open_panel_labels(invalid),
                ["打开拈来\tCtrl+`"],
                "{invalid:?}"
            );
        }
        assert_eq!(
            refreshed_open_panel_labels("Ctrl+`").len(),
            1,
            "刷新必须调用一次真实文字 sink"
        );
        assert_eq!(open_panel_label("Ctrl+`").matches('\t').count(), 1);
        assert!(!open_panel_label("Ctrl+`").contains("undefined"));
        assert!(
            OPEN_PANEL_ACCELERATOR.is_none(),
            "标签文字不得变成第二个快捷键"
        );
        assert!(matches!(
            TRAY_MENU_LAYOUT[2],
            TrayMenuEntry::Action(OPEN_PANEL)
        ));
    }

    #[cfg(windows)]
    #[test]
    fn saved_and_reloaded_hotkey_drive_the_same_open_panel_label() {
        let directory = crate::settings::tests::Directory::new();
        let path = directory.0.join("settings.json");
        let (store, _) = crate::settings::Store::load(path.clone());
        assert_eq!(
            refreshed_open_panel_labels(&store.get().hotkey),
            ["打开拈来\tCtrl+`"]
        );
        let (saved, _) =
            crate::settings::save(&store, json!({"hotkey":"Ctrl+Shift+F11"}), |_| {}, |_| {})
                .unwrap();
        assert_eq!(
            refreshed_open_panel_labels(&saved.hotkey),
            ["打开拈来\tCtrl+Shift+F11"]
        );
        let (reloaded, issues) = crate::settings::Store::load(path);
        assert!(issues.is_empty());
        assert_eq!(
            refreshed_open_panel_labels(&reloaded.get().hotkey),
            ["打开拈来\tCtrl+Shift+F11"]
        );
    }

    #[test]
    fn direct_autostart_write_always_reads_back_and_external_state_wins() {
        let calls = std::cell::RefCell::new(Vec::new());
        let (write, query) = write_autostart(
            true,
            |enabled| {
                calls.borrow_mut().push(format!("设置:{enabled}"));
                Ok::<_, &str>(())
            },
            || {
                calls.borrow_mut().push("回读".into());
                Ok(false)
            },
        );
        assert_eq!(write, Ok(()));
        assert_eq!(query, Ok(false), "外部 false 优先于请求 true");
        assert_eq!(*calls.borrow(), ["设置:true", "回读"]);
    }

    #[test]
    fn direct_autostart_write_failure_still_queries_actual_state() {
        let mut queried = false;
        let (write, query) = write_autostart(
            true,
            |_| Err("写失败"),
            || {
                queried = true;
                Ok(false)
            },
        );
        assert_eq!(write, Err("写失败"));
        assert_eq!(query, Ok(false));
        assert!(queried);
    }

    #[test]
    fn direct_autostart_readback_failure_is_not_a_success() {
        let (write, query) = write_autostart(true, |_| Ok::<_, &str>(()), || Err("回读失败"));
        assert_eq!(write, Ok(()));
        assert_eq!(query, Err("回读失败"));
    }
}
