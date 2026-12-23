mod app;
mod autocycle;
mod capture;
mod directories;
mod guide_window;
mod health;
mod history;
mod hotkey;
mod language;
mod log;
mod panel;
mod paste;
mod platform;
mod recovery;
mod resuspend;
mod samples;
mod settings;
mod settings_window;
mod shortcut;
mod tray;
mod update;
mod win_v;

use app::Controller;
use history::History;
use nianlai_i18n::t;
use panel::Action;
use serde_json::json;
use std::time::Instant;
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(serde::Serialize)]
struct LicenseNotices {
    nianlai: &'static str,
    third_party: &'static str,
}

fn license_notices() -> LicenseNotices {
    LicenseNotices {
        nianlai: include_str!("../../LICENSE"),
        third_party: include_str!("../../THIRD_PARTY_NOTICES.md"),
    }
}

#[tauri::command]
fn get_license_notices() -> LicenseNotices {
    license_notices()
}

#[cfg(target_os = "macos")]
#[tauri::command]
fn mac_accessibility_status() -> bool {
    platform::ax::accessibility_status()
}

#[cfg(target_os = "macos")]
#[tauri::command]
fn mac_open_accessibility_settings() -> Result<(), String> {
    platform::ax::open_accessibility_settings()
}

#[tauri::command]
fn get_data_dir(app: AppHandle) -> String {
    app.state::<Controller>()
        .logger
        .directories
        .data
        .to_string_lossy()
        .into_owned()
}

fn open_data_directory_with(
    path: &std::path::Path,
    open: impl FnOnce(&std::path::Path) -> Result<(), String>,
) -> Result<(), String> {
    if path.as_os_str().is_empty() {
        return Err(t!(ERR_DIR_UNKNOWN).to_owned());
    }
    if !path.is_dir() {
        return Err(t!(ERR_DIR_MISSING).to_owned());
    }
    open(path)
}

fn open_directory(path: &std::path::Path) -> Result<(), String> {
    let command = cfg!(windows).then_some("explorer.exe").unwrap_or("open");
    std::process::Command::new(command)
        .arg(path)
        .spawn()
        .map(drop)
        .map_err(|_| t!(ERR_DIR_OPEN).to_owned())
}

#[tauri::command]
async fn open_data_dir(app: AppHandle) -> Result<(), String> {
    let path = app.state::<Controller>().logger.directories.data.clone();
    tauri::async_runtime::spawn_blocking(move || open_data_directory_with(&path, open_directory))
        .await
        .map_err(|_| t!(ERR_DIR_OPEN).to_owned())?
}

#[tauri::command]
fn get_settings(app: AppHandle) -> settings::Settings {
    app.state::<settings::Store>().get()
}

#[tauri::command]
async fn set_settings(
    app: AppHandle,
    settings: serde_json::Value,
) -> Result<settings::Settings, String> {
    // 注册/注销由插件派回主线程；不能在主线程持锁等待它们完成。
    tauri::async_runtime::spawn_blocking(move || save_settings(&app, settings))
        .await
        .map_err(|_| t!(ERR_SETTINGS_FAILED).to_owned())?
}

// 保存设置的编排：写盘 → 换呼出键 → 广播 → 即时生效 → 记日志。
// hotkey 只负责换键并留下结果；持锁让跨窗口并发保存按同一顺序执行。
fn save_settings(app: &AppHandle, update: serde_json::Value) -> Result<settings::Settings, String> {
    let runtime = app.state::<hotkey::Runtime>();
    let mut hotkey = runtime.lock(app);
    let controller = app.state::<Controller>();
    let update_hotkey = update.get("hotkey").is_some();
    let update_history = update.get("history").is_some();
    let update_win_v = update.get("win_v").is_some();
    let mut language_changed = false;
    let (saved, issues) = settings::save(
        &app.state::<settings::Store>(),
        update,
        |saved| hotkey.apply(&saved.hotkey),
        |saved| {
            // 先换语言再通知：各窗口收到通知后会来取新的语言。
            language_changed = language::apply(&saved.language);
            if let Err(error) = app.emit("settings:changed", saved) {
                controller.logger.event(
                    "settings_broadcast_failed",
                    json!({"error":error.to_string()}),
                );
            }
        },
    )?;
    for issue in issues {
        issue.record(&controller.logger);
    }
    // 采集规则即时生效：下一次复制就按新规则检查。
    apply_live_settings(&saved);
    // 改了自动清理就马上按新规则清一次，设置页刷新后就能看到结果。
    if update_history {
        app.state::<History>().auto_cleanup();
    }
    if language_changed {
        language::relabel(app);
    }
    if update_win_v {
        win_v::apply(app, saved.win_v, &controller.logger);
    }
    if update_hotkey {
        hotkey.record(&controller.logger);
    }
    // 只刷新托盘既有菜单文字；不注册 accelerator，也不新增面板事件。
    tray::notify_hotkey_settings_saved(update_hotkey);
    controller.logger.event(
        "settings_saved",
        json!({"reason":"设置已保存；呼出键即时应用，其他设置按各自策略生效"}),
    );
    Ok(saved)
}

#[derive(serde::Serialize)]
struct CaptureState {
    paused: bool,
    ignore_next: bool,
    rules: &'static [capture::sensitive::Rule],
    default_excluded_apps: [&'static str; settings::DEFAULT_EXCLUDED_APPS.len()],
}

#[tauri::command]
fn get_capture_state() -> CaptureState {
    let gate = capture::rules::gate();
    CaptureState {
        paused: gate.paused(),
        ignore_next: gate.ignoring_next(),
        rules: capture::sensitive::RULES,
        default_excluded_apps: settings::DEFAULT_EXCLUDED_APPS,
    }
}

#[tauri::command]
fn set_capture_paused(paused: bool) {
    capture::rules::gate().set_paused(paused);
}

#[tauri::command]
fn set_ignore_next(ignore: bool) {
    capture::rules::gate().set_ignore_next(ignore);
}

#[derive(serde::Serialize)]
struct SnapshotState {
    items: Vec<nianlai_store::SnapshotInfo>,
    keep: usize,
    // 当前库版本；快照版本低于它的，恢复后会自动升级。
    current_version: u32,
    // 本次启动时执行的恢复；设置页据此提示成功或失败。
    restored: Option<history::snapshots::Restored>,
    // 是否由守护者拉起：不是的话恢复后不会自动重启，需要手动打开。
    relaunch: bool,
}

fn store_directory(history: &History) -> Result<std::path::PathBuf, String> {
    history
        .store_directory()
        .ok_or_else(|| t!(STORE_NOT_OPEN).to_owned())
}

#[tauri::command]
fn get_snapshots(history: State<'_, History>) -> Result<SnapshotState, String> {
    Ok(SnapshotState {
        items: history::snapshots::list(&store_directory(&history)?)?,
        keep: nianlai_store::SNAPSHOT_KEEP,
        current_version: nianlai_store::VERSION,
        restored: history::snapshots::last_restore(),
        relaunch: recovery::is_child(),
    })
}

#[tauri::command]
async fn create_snapshot(history: State<'_, History>, app: AppHandle) -> Result<(), String> {
    let directory = store_directory(&history)?;
    tauri::async_runtime::spawn_blocking(move || {
        history::snapshots::manual(&directory, &app.state::<Controller>().logger)
    })
    .await
    .map_err(|_| t!(SNAPSHOT_FAILED).to_owned())?
}

#[tauri::command]
async fn restore_snapshot(
    history: State<'_, History>,
    app: AppHandle,
    name: String,
) -> Result<(), String> {
    let directory = store_directory(&history)?;
    let handle = app.clone();
    // 完整校验可能要几秒，不能占着主线程。
    tauri::async_runtime::spawn_blocking(move || {
        history::snapshots::schedule_restore(
            &directory,
            &name,
            &handle.state::<Controller>().logger,
        )
    })
    .await
    .map_err(|_| t!(RESTORE_FAILED).to_owned())??;
    app.state::<Controller>()
        .logger
        .event("quit_source", json!({"source":"snapshot_restore"}));
    panel::dispatch(&app, Action::Relaunch)
}

/// 备份与导入（M2-4）。
#[tauri::command]
async fn backup_summary(history: State<'_, History>) -> Result<history::backup::Summary, String> {
    blocking(history, |history| history.backup_summary()).await
}
/// 原生“另存为”；归设置窗口所有。取消返回 None。
#[tauri::command]
async fn choose_backup_save(
    app: AppHandle,
    default_name: String,
) -> Result<Option<String>, String> {
    choose_backup(app, true, default_name).await
}
#[tauri::command]
async fn choose_backup_open(app: AppHandle) -> Result<Option<String>, String> {
    choose_backup(app, false, String::new()).await
}
async fn choose_backup(
    app: AppHandle,
    save: bool,
    default_name: String,
) -> Result<Option<String>, String> {
    let owner = app
        .get_webview_window(settings_window::LABEL)
        .and_then(|window| platform::window::handle(&window).ok())
        .unwrap_or(0);
    // 只取文件名部分，防止默认名带路径。
    let name = std::path::Path::new(&default_name)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    // 对话框会一直等到用户操作，不能占着主线程或异步线程。
    tauri::async_runtime::spawn_blocking(move || {
        platform::dialog::choose_backup(owner, save, &name)
    })
    .await
    .map_err(|_| t!(ERR_DIALOG).to_owned())?
}
#[tauri::command]
async fn export_backup(
    history: State<'_, History>,
    path: String,
) -> Result<history::backup::Exported, String> {
    blocking(history, move |history| history.export_backup(&path)).await
}
#[tauri::command]
async fn reveal_in_explorer(path: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || history::backup::reveal(&path))
        .await
        .map_err(|_| t!(ERR_GENERIC).to_owned())?
}
#[tauri::command]
async fn inspect_backup(
    history: State<'_, History>,
    path: String,
) -> Result<nianlai_store::Inspection, String> {
    blocking(history, move |history| history.inspect_backup(&path)).await
}
#[tauri::command]
async fn import_backup(
    history: State<'_, History>,
    app: AppHandle,
    token: String,
    mode: history::backup::Mode,
) -> Result<history::backup::Imported, String> {
    let imported = blocking(history, move |history| history.import_backup(&token, mode)).await?;
    if imported.relaunch {
        // 覆盖已登记：和恢复快照一样，退出并由守护者重启，启动时完成替换。
        app.state::<Controller>()
            .logger
            .event("quit_source", json!({"source":"backup_import"}));
        panel::dispatch(&app, Action::Relaunch)?;
    }
    Ok(imported)
}
#[tauri::command]
async fn discard_import(history: State<'_, History>, token: String) -> Result<(), String> {
    blocking(history, move |history| {
        history.discard_import(&token);
        Ok(())
    })
    .await
}

#[tauri::command]
fn get_history(history: State<'_, History>) -> history::Snapshot {
    history.snapshot()
}
#[tauri::command]
fn get_guide_health(history: State<'_, History>) -> health::HealthSnapshot {
    history.health()
}
#[tauri::command]
async fn search_history(
    history: State<'_, History>,
    query: String,
    request_id: u64,
    filter: Option<nianlai_store::SearchFilter>,
) -> Result<history::SearchReply, String> {
    let history = history.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        history.search_filtered(&query, request_id, filter.unwrap_or_default())
    })
    .await
    .map_err(|_| "search_worker_failed".to_owned())?
}
// E01 收藏：命令层经 State<History> 取历史服务。
#[tauri::command]
async fn get_favorites(history: State<'_, History>) -> Result<Vec<history::Preview>, String> {
    // 收藏可早于最近列表的缓存范围，不在窗口线程同步读取整个收藏列表。
    let history = history.inner().clone();
    tauri::async_runtime::spawn_blocking(move || history.favorites())
        .await
        .map_err(|_| "favorites_worker_failed".to_owned())?
}
#[tauri::command]
fn set_favorite(
    history: State<'_, History>,
    id: usize,
    favorite: bool,
) -> Result<Option<history::Preview>, String> {
    history.set_favorite(id, favorite)
}
// E03/E04 收藏整理：ids 是界面当前展示的全部收藏的新顺序。
#[tauri::command]
fn reorder_favorites(
    history: State<'_, History>,
    ids: Vec<usize>,
) -> Result<Vec<history::Preview>, String> {
    history.reorder_favorites(&ids)
}
#[tauri::command]
fn set_favorite_label(
    history: State<'_, History>,
    id: usize,
    title: String,
    note: String,
) -> Result<history::Preview, String> {
    history.set_favorite_label(id, &title, &note)
}
#[tauri::command]
fn delete_item(history: State<'_, History>, id: usize) -> Result<bool, String> {
    history.delete(id)
}
#[tauri::command]
fn undo_delete(history: State<'_, History>) -> Result<Option<history::Undone>, String> {
    history.undo()
}
/// 面板里多选后一起删（收藏的跳过），返回删掉的编号。
#[tauri::command]
async fn delete_items(history: State<'_, History>, ids: Vec<usize>) -> Result<Vec<usize>, String> {
    blocking(history, move |history| history.delete_many(ids)).await
}
#[tauri::command]
async fn set_favorites(
    history: State<'_, History>,
    ids: Vec<usize>,
    favorite: bool,
) -> Result<Vec<history::Preview>, String> {
    blocking(history, move |history| {
        history.set_favorites(&ids, favorite)
    })
    .await
}
#[tauri::command]
async fn edit_item(
    history: State<'_, History>,
    id: usize,
    text: String,
) -> Result<Option<history::EditedItem>, String> {
    blocking(history, move |history| history.edit(id, &text)).await
}
/// 编辑框里的“去换行”等按钮：和右键“处理后粘贴”同一套规则。
#[tauri::command]
fn transform_text(text: String, transform: paste::transform::Transform) -> String {
    transform.apply(&text)
}
#[tauri::command]
fn get_trash(history: State<'_, History>) -> Result<Vec<history::Trashed>, String> {
    history.trash()
}
#[tauri::command]
fn restore_item(
    history: State<'_, History>,
    app: AppHandle,
    id: usize,
) -> Result<Option<history::Preview>, String> {
    let restored = history.restore(id)?;
    // 面板开着时列表跟着刷新。
    let _ = panel::dispatch(&app, Action::HistoryChanged);
    Ok(restored)
}
/// 物理删除回收站里的条目；`ids` 为空表示清空回收站。
#[tauri::command]
fn purge_items(history: State<'_, History>, ids: Option<Vec<usize>>) -> Result<usize, String> {
    history.purge(ids)
}
/// 存储管理（M2-3）的命令都可能读写较多数据，放到阻塞线程池里跑，不卡主线程。
async fn blocking<T: Send + 'static>(
    history: State<'_, History>,
    job: impl FnOnce(History) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let history = history.inner().clone();
    tauri::async_runtime::spawn_blocking(move || job(history))
        .await
        .map_err(|_| t!(ERR_GENERIC).to_owned())?
}
/// 文件条目的每个路径现在还在不在（预览用）；不是文件条目返回 None。
#[tauri::command]
async fn get_file_paths(
    history: State<'_, History>,
    id: usize,
) -> Result<Option<Vec<history::files::PathCheck>>, String> {
    blocking(history, move |history| history.file_paths(id)).await
}
#[tauri::command]
async fn get_storage(history: State<'_, History>) -> Result<history::storage::Overview, String> {
    blocking(history, |history| history.storage_overview()).await
}
/// 立即全量检查文件条目（设置页“重新检查”）。
#[tauri::command]
async fn check_files(history: State<'_, History>) -> Result<(), String> {
    blocking(history, |history| {
        if history.check_files(None, "manual") {
            history.notify_changed();
        }
        Ok(())
    })
    .await
}
#[tauri::command]
async fn clean_missing(history: State<'_, History>) -> Result<usize, String> {
    blocking(history, |history| history.clean_missing()).await
}
/// 清理截图类图片：`older_days` 为空表示全部。
#[tauri::command]
async fn clean_images(
    history: State<'_, History>,
    older_days: Option<u64>,
) -> Result<usize, String> {
    blocking(history, move |history| history.clean_images(older_days)).await
}
#[tauri::command]
async fn trash_items(history: State<'_, History>, ids: Vec<usize>) -> Result<usize, String> {
    blocking(history, move |history| history.trash_items(ids)).await
}
#[tauri::command]
async fn get_images(
    history: State<'_, History>,
) -> Result<Vec<history::storage::ImageItem>, String> {
    blocking(history, |history| history.images()).await
}
#[tauri::command]
async fn get_thumbnail(history: State<'_, History>, id: usize) -> Result<Option<String>, String> {
    blocking(history, move |history| history.thumbnail(id)).await
}
#[tauri::command]
async fn clean_exports(history: State<'_, History>) -> Result<history::storage::Files, String> {
    blocking(history, |history| history.clean_exports()).await
}
#[tauri::command]
async fn clean_leftovers(history: State<'_, History>) -> Result<history::storage::Files, String> {
    blocking(history, |history| history.clean_leftovers()).await
}
#[tauri::command]
async fn compact_history(history: State<'_, History>) -> Result<u64, String> {
    blocking(history, |history| history.compact()).await
}
/// 完整预览的全文（M2-7）：`limit` 为空表示全部。
#[tauri::command]
async fn get_full_text(
    history: State<'_, History>,
    id: usize,
    limit: Option<usize>,
) -> Result<Option<history::preview::TextChunk>, String> {
    blocking(history, move |history| history.full_text(id, limit)).await
}
/// 预览用的图片：`max` 为长边上限，空表示原尺寸。
#[tauri::command]
async fn get_image(
    history: State<'_, History>,
    id: usize,
    max: Option<u32>,
) -> Result<Option<history::preview::ImageView>, String> {
    blocking(history, move |history| history.image(id, max)).await
}
/// 完整预览里选中的文字复制到剪贴板。
#[tauri::command]
async fn copy_selection(app: AppHandle, id: usize, text: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<Controller>().copy_selection(id, &text)
    })
    .await
    .map_err(|_| t!(ERR_COPY_FAILED).to_owned())?
}
/// 完整预览开着时让钩子把 Z、Ctrl+C 交给面板。
#[tauri::command]
fn set_preview_keys(open: bool) {
    platform::hook::set_preview_keys(open);
}
#[tauri::command]
fn frontend_ready(app: AppHandle) -> Result<(), String> {
    panel::dispatch(&app, Action::FrontendReady)
}
#[tauri::command]
fn start_search(app: AppHandle, session: u64) -> Result<(), String> {
    panel::dispatch(
        &app,
        Action::Search {
            session,
            started: None,
        },
    )
}
#[tauri::command]
fn search_ready(app: AppHandle, session: u64) -> Result<(), String> {
    panel::dispatch(&app, Action::SearchReady { session })
}
#[tauri::command]
fn retry_activation(app: AppHandle, session: u64) -> Result<(), String> {
    panel::dispatch(&app, Action::RetryActivation { session })
}
#[tauri::command]
fn hide_panel(app: AppHandle, session: u64) -> Result<(), String> {
    app.state::<Controller>().logger.event(
        "hide_source",
        json!({"session":session,"source":"frontend"}),
    );
    panel::dispatch(&app, Action::Hide { session })
}
#[tauri::command]
fn paste_item(
    app: AppHandle,
    session: u64,
    id: usize,
    mode: paste::request::Mode,
    selection: Option<paste::permit::Selection>,
) -> Result<(), String> {
    panel::dispatch(
        &app,
        Action::Paste {
            session,
            id,
            mode,
            selection,
            started: Instant::now(),
        },
    )
}
#[tauri::command]
fn start_queue(
    app: AppHandle,
    session: u64,
    ids: Vec<usize>,
    automatic: bool,
    mode: paste::request::Mode,
    selection: Option<paste::permit::Selection>,
) -> Result<(), String> {
    // 数量、重复在这里就用中文直接回给前端；面板里还会再查一次。
    paste::queue::validate_ids(&ids)?;
    if mode == paste::request::Mode::Copy {
        return Err(t!(QUEUE_PASTE_MODE_ONLY).into());
    }
    panel::dispatch(
        &app,
        Action::StartQueue {
            session,
            ids,
            automatic,
            mode,
            selection,
        },
    )
}

#[tauri::command]
fn cancel_queue(app: AppHandle, session: u64) -> Result<(), String> {
    panel::dispatch(&app, Action::QueueCancel { session })
}

// 命中区域和避让外形都用 CSS 像素、窗口客户区坐标；后端按窗口 DPI 换算。
// - regions：点击区域（窗口裁剪），空数组按清除处理；
// - avoid：当前姿态的避让外形 {left, top, width, height}，只用于定位；省略或 null 时绝不挪窗口；
// - session：可省，给出时只对当前会话生效；
// - scale：旧调用传的 devicePixelRatio，仍接受但不再使用。
// 坐标无效直接报错，不派发。
#[tauri::command]
fn set_hit_regions(
    app: AppHandle,
    regions: Vec<platform::HitRegion>,
    armed: Option<bool>,
    session: Option<u64>,
    scale: Option<f64>,
    avoid: Option<platform::window::Avoid>,
) -> Result<(), String> {
    let _ = scale;
    platform::window::validate_hit_regions(&regions)?;
    if let Some(avoid) = avoid {
        platform::window::convert_avoid(avoid, 1.0)?;
    }
    panel::dispatch(
        &app,
        Action::SetHitRegions {
            session,
            regions,
            armed: armed.unwrap_or(true),
            avoid,
        },
    )
}

#[tauri::command]
fn report_painted(app: AppHandle, session: u64) -> Result<(), String> {
    panel::dispatch(
        &app,
        Action::Painted {
            session,
            received: Instant::now(),
        },
    )
}
// 只记输入类型：insertText 表示首字直接上屏，insertCompositionText 表示进了输入法。不记内容。
#[tauri::command]
fn report_search_input(
    app: AppHandle,
    session: u64,
    input_type: String,
    composing: bool,
    after_ready_ms: f64,
) {
    let input_type: String = input_type
        .chars()
        .filter(char::is_ascii_alphabetic)
        .take(40)
        .collect();
    app.state::<Controller>().logger.event(
        "search_first_input",
        json!({"session":session,"input_type":input_type,"composing":composing,"after_ready_ms":after_ready_ms}),
    );
}
// 启动和保存设置共用：采集规则、快照上限、重复复制置顶都即时生效。
pub(crate) fn apply_live_settings(settings: &settings::Settings) {
    capture::rules::gate().apply(&settings.capture);
    history::snapshots::set_limit(settings.snapshots.max_mb);
    history::set_reuse_to_top(settings.history.reuse_to_top);
    history::storage::set_cleanup(&settings.history.cleanup);
    paste::as_text::set_trim_paste(settings.interaction.trim_paste);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // 被更新流程拉起时，先等旧进程退出，再往下初始化（否则单实例插件会误判有旧实例）。
    update::process::wait_for_predecessor();
    // 守护者在这里就结束，不初始化 Tauri；真正的应用（--child）继续往下走。
    if let Some(code) = recovery::guard() {
        std::process::exit(code);
    }
    let app = tauri::Builder::default()
        .plugin(tray::single_instance())
        .plugin(tray::autostart())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            get_settings,
            language::get_language,
            set_settings,
            get_license_notices,
            #[cfg(target_os = "macos")]
            mac_accessibility_status,
            #[cfg(target_os = "macos")]
            mac_open_accessibility_settings,
            get_data_dir,
            open_data_dir,
            tray::get_autostart,
            tray::set_autostart,
            get_capture_state,
            set_capture_paused,
            set_ignore_next,
            hotkey::validate_hotkey,
            hotkey::get_hotkey_status,
            hotkey::pause_hotkey,
            win_v::get_win_v_status,
            win_v::restart_explorer,
            get_snapshots,
            create_snapshot,
            restore_snapshot,
            backup_summary,
            choose_backup_save,
            choose_backup_open,
            export_backup,
            reveal_in_explorer,
            inspect_backup,
            import_backup,
            discard_import,
            get_history,
            get_guide_health,
            search_history,
            get_favorites,
            set_favorite,
            reorder_favorites,
            set_favorite_label,
            delete_item,
            undo_delete,
            get_trash,
            restore_item,
            purge_items,
            get_file_paths,
            get_storage,
            check_files,
            clean_missing,
            clean_images,
            trash_items,
            delete_items,
            set_favorites,
            edit_item,
            transform_text,
            get_images,
            get_thumbnail,
            clean_exports,
            clean_leftovers,
            compact_history,
            get_full_text,
            get_image,
            copy_selection,
            set_preview_keys,
            frontend_ready,
            start_search,
            search_ready,
            retry_activation,
            hide_panel,
            paste_item,
            start_queue,
            cancel_queue,
            set_hit_regions,
            report_painted,
            report_search_input,
            settings_window::open_settings,
            tray::guide_open_panel,
            guide_window::guide_copy_sample,
            guide_window::open_guide,
            guide_window::set_guide_hit_regions,
            update::get_update_status,
            update::check_update_now,
            update::set_update_skipped,
            update::dismiss_update_banner,
            update::open_download_page,
            update::open_project_link,
            update::start_update
        ])
        .setup(|app| {
            #[cfg(target_os = "macos")]
            {
                app.set_activation_policy(tauri::ActivationPolicy::Accessory);
                app.handle().plugin(tauri_nspanel::init())?;
            }
            let settings_file = settings::settings_path();
            let (store, issues) = settings::Store::load(settings_file.clone());
            language::apply(&store.get().language);
            let resolved = settings::Resolved::new(store.get(), settings_file);
            let logger = log::Logger::with_settings(
                &resolved.directories,
                resolved.settings.log.max_total_mb,
            )?;
            logger.event(
                "startup",
                json!({
                    "platform":std::env::consts::OS,
                    "version":env!("CARGO_PKG_VERSION"),
                    "guarded":recovery::is_child(),
                }),
            );
            logger.event(
                "directories",
                json!({
                    "settings_dir":logger.directories.settings_file.parent(),
                    "data_dir":logger.directories.data,
                    "log_dir":logger.directories.logs,
                }),
            );
            for issue in issues.iter().chain(&resolved.issues) {
                issue.record(&logger);
            }
            app.manage(update::Updater::new(
                logger.clone(),
                store.get().update.state(),
            ));
            app.manage(store);
            let window = app.get_webview_window("panel").ok_or("panel 窗口不存在")?; // i18n:allow 只进日志
            platform::window::no_activate(&window, true)?;
            platform::webview::initialize(&window)?;
            let plan = autocycle::Plan::from_env(&logger);
            apply_live_settings(&resolved.settings);
            let resuspend = resuspend::from_settings(&resolved.settings.memory, &logger);
            let automatic = plan.is_some();
            let history = History::new(platform::hash::sha256, logger.clone());
            // 命令层经 State<History> 取同一个历史服务，先于任何前端调用登记。
            app.manage(history.clone());
            app.manage(Controller::new(
                window,
                logger.clone(),
                history,
                plan,
                resuspend,
            )?);
            // A06 图标：asset 协议只放开 <数据目录>\icons 这一个目录（非递归），
            // 数据目录其余内容（库、日志、导出文件）不进入 webview 可读范围；
            // 数据目录可由设置指定，所以范围在运行时登记，配置里只留空 scope。
            let icons = resolved.directories.data.join("icons");
            std::fs::create_dir_all(&icons)?;
            app.asset_protocol_scope().allow_directory(&icons, false)?;
            tray::setup(app.handle(), &logger)?;
            update::start(app.handle());
            let handle = app.handle().clone();
            let capture_logger = logger.clone();
            std::thread::Builder::new()
                .name("history-startup".into())
                .spawn(move || {
                    if let Err(error) = handle
                        .state::<Controller>()
                        .start_capture(&handle, automatic)
                    {
                        capture_logger.event("capture_start_failed", json!({"error":error}));
                    }
                })?;
            hotkey::setup(
                app.handle(),
                &logger,
                automatic,
                &resolved.settings.hotkey,
                resolved.hotkey_overridden,
            );
            app.manage(win_v::Runtime::default());
            win_v::apply(app.handle(), resolved.settings.win_v && !automatic, &logger);
            if guide_window::should_open(resolved.settings.guide.phase) {
                let guide_app = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(error) = guide_window::open_guide(guide_app.clone()).await
                        && let Some(controller) = guide_app.try_state::<Controller>()
                    {
                        controller
                            .logger
                            .event("guide_open_failed", json!({"error":error}));
                    }
                });
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                // guide / settings 只销毁自己；只有 panel 等其他窗口维持原退出分支。
                if guide_window::close_action(window.label())
                    == guide_window::CloseAction::DestroySelf
                {
                    if window.label() == guide_window::LABEL
                        && let Some(guide) =
                            window.app_handle().get_webview_window(guide_window::LABEL)
                    {
                        platform::window::clear_hit_regions(&guide);
                    }
                    return;
                }
                api.prevent_close();
                #[cfg(target_os = "macos")]
                if window.label() == "panel" {
                    let _ = panel::dispatch(window.app_handle(), Action::CloseWindow);
                    return;
                }
                if let Some(controller) = window.app_handle().try_state::<Controller>() {
                    controller
                        .logger
                        .event("quit_source", json!({"source":"window_close"}));
                }
                let _ = panel::dispatch(window.app_handle(), Action::Quit);
            }
        })
        .build(tauri::generate_context!())
        .expect("G0 样机初始化失败");
    app.run(|app, event| {
        if matches!(event, tauri::RunEvent::Exit) {
            // 先释放托盘消息回调里的 AppHandle，再走原有退出清理；不改变退出动作。
            tray::shutdown();
            if let Some(controller) = app.try_state::<Controller>() {
                controller.shutdown();
            }
        }
    });
}

#[cfg(test)]
mod task8_tests {
    use super::*;

    #[test]
    fn task8_data_directory_opener_uses_real_path_and_preserves_errors() {
        let root =
            std::env::temp_dir().join(format!("nianlai-task8-open-data-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let mut opened = None;
        open_data_directory_with(&root, |path| {
            opened = Some(path.to_path_buf());
            Ok(())
        })
        .unwrap();
        assert_eq!(opened, Some(root.clone()));

        let error =
            open_data_directory_with(&root, |_| Err("模拟打开失败".to_owned())).unwrap_err();
        assert_eq!(error, "模拟打开失败");
        let missing = root.join("not-here");
        let mut called = false;
        let error = open_data_directory_with(&missing, |_| {
            called = true;
            Ok(())
        })
        .unwrap_err();
        assert!(error.contains("不存在"));
        assert!(!called, "目录不存在时不能调用资源管理器");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn task8_license_notices_embed_real_offline_text() {
        let notices = license_notices();
        assert!(notices.nianlai.starts_with("MIT License\n"));
        assert!(
            notices
                .nianlai
                .contains("Copyright (c) 2026 Nianlai contributors")
        );
        assert!(
            notices
                .nianlai
                .contains("THE SOFTWARE IS PROVIDED \"AS IS\"")
        );
        assert!(notices.third_party.contains("rusqlite 0.41.1"));
        assert!(notices.third_party.contains("完整性限制"));
        assert!(notices.third_party.contains("Apache License"));
        assert!(notices.third_party.len() > 5000);
        assert!(!notices.third_party.contains("TODO"));
    }
}
