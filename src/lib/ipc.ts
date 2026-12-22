// 面板和后端之间的全部 IPC：命令（invoke）和事件（listen）。命令名、事件名只在这里出现。
// 这些函数直接返回 Tauri 的 Promise，不吞错误、不碰界面状态；出错怎么提示由 state.svelte.ts 决定。
import { invoke } from "@tauri-apps/api/core";
import { getVersion } from "@tauri-apps/api/app";
import { emitTo, listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";

export type { UnlistenFn };

export type HistoryItem = {
  id: number; kind: string; preview: string; file_names: string[]; source: string; copied_ms: number;
  copy_count: number; partial: boolean; favorite: boolean; favorite_position: number | null;
  source_name: string | null; source_icon: string | null;
  // 同一毫秒内的先后：和 copied_ms 一起作为翻页位置。
  sort_order?: number;
  // M2-3：文件条目的失效检查结论；文件都在时没有这个字段。
  file_state?: FileMark;
  // M2-6：常用的标题和备注（E04）；没有时不带。
  title?: string;
  note?: string;
  /** 仅前端合成的新手牌；负数保留 ID 绝不送入内容、历史或队列 IPC。 */
  guide_id?: GuideCardId;
  /** 仅前端合成的面板动作牌（搜索“设置”时置顶）；同样使用负数保留 ID，不进任何后端集合。 */
  action?: PanelActionId;
};
export type PanelActionId = "open_settings";
export type FileMark = { state: "missing" | "partial" | "unknown"; missing: number; unknown: number; total: number; checked_ms: number };
export type PathCheck = { path: string; state: "present" | "missing" | "unknown" };
export type StorageFiles = { count: number; bytes: number };
export type StorageOverview = {
  database_bytes: number;
  image_files: StorageFiles;
  kinds: { kind: string; count: number; bytes: number }[];
  trashed: StorageFiles;
  reclaimable_bytes: number;
  snapshots: StorageFiles;
  exports: StorageFiles;
  leftovers: StorageFiles;
  free_bytes: number | null;
  files: { missing: number; partial: number; unknown: number; checked_ms: number | null };
  images: { all: StorageFiles; older_30: StorageFiles; older_90: StorageFiles };
};
export type ImageItem = { id: number; bytes: number; copied_ms: number; favorite: boolean };
export type TrashItem = HistoryItem & { deleted_ms: number };
export type HistorySnapshot = { items: HistoryItem[]; total: number; recording: boolean; last_recorded_ms: number | null;
  /** 代号，正常为 null。 */
  store_status: "opening" | "paused" | "newer" | "failed" | null };
export type GuidePhase = "await_copy" | "await_show" | "await_paste" | "completed" | "skipped";
export type GuideCardId = "t1" | "t2" | "t3" | "t4";
export type GuideSettings = {
  version: 1;
  phase: GuidePhase;
  baseline_ms: number | null;
  baseline_total: number;
  sample_id: number | null;
  cards_dealt: boolean;
  dismissed: GuideCardId[];
};
export type GuideSessionEvent = { session: number };
export type GuideHealthSnapshot = {
  store: "loading" | "ready" | "failed";
  capture: "starting" | "recording" | "failed" | "stopping";
  recorded_today: number;
};
export type GuidePasteResult = GuideSessionEvent & {
  id: number;
  result: PasteResult["paste_result"] | "native_not_submitted" | "generic_submission_unknown" | "generic_not_submitted" | null;
};
export type GuideCardsDealt = { cards_dealt: true };
export type GuideHotkeySaved = { request: string };
export type CleanupSettings = { enabled: boolean; days: number; max_items: number; max_mb: number };
export type AppSettings = {
  win_v?: boolean;
  hotkey?: string;
  theme?: "system" | "light" | "dark";
  language?: string;
  feedback?: { motion?: "none" | "soft" | "spring"; follow_system?: boolean };
  capture?: Partial<CaptureSettings>;
  snapshots?: { max_mb?: number };
  interaction?: Partial<InteractionSettings>;
  history?: { reuse_to_top?: boolean; cleanup?: Partial<CleanupSettings> };
  guide?: GuideSettings;
  update?: { auto_check?: boolean };
  [key: string]: unknown;
};
export type CaptureSettings = {
  excluded_apps: string[]; sensitive_off: string[]; sensitive_on: string[];
  text: boolean; rich_text: boolean; images: boolean; files: boolean;
  max_text_kb: number; transient: boolean; transient_ms: number;
};
export type Placement = "caret" | "mouse" | "center";
export type ClickAction = "paste" | "copy" | "text" | "none";
export type InteractionSettings = { placement: Placement; click: ClickAction; middle_click: ClickAction; trim_paste?: boolean };
export type SensitiveRule = { id: string; default_on: boolean };
export type CaptureState = { paused: boolean; ignore_next: boolean; rules: SensitiveRule[]; default_excluded_apps: string[] };
export type SnapshotReason = "daily" | "upgrade" | "manual" | "before_restore";
export type SnapshotInfo = { name: string; bytes: number; created_ms: number; reason: SnapshotReason | null; version: number | null };
export type SnapshotState = {
  items: SnapshotInfo[]; keep: number; current_version: number;
  restored: { name: string; error: string | null; kind?: "snapshot" | "import" } | null;
  relaunch: boolean;
};
export type SettingsUpdate = Omit<AppSettings, "guide"> & { guide?: Partial<GuideSettings> };

// 新版本检测与原地更新（后端 update 模块）。
export type UpdateNote = { version: string; items: string[] };
export type UpdatePhase = "idle" | "downloading" | "verifying" | "installing" | "restarting" | "failed";
export type UpdateStatus = {
  current: string;
  auto_check: boolean;
  preview: boolean;
  has_update: boolean;
  latest_version: string | null;
  date: string;
  notes: UpdateNote[];
  skipped: boolean;
  show_dot: boolean;
  show_banner: boolean;
  last_check_ms: number | null;
  last_result: "none" | "latest" | "new" | "failed";
  check_error: string | null;
  checking: boolean;
  phase: UpdatePhase;
  received: number;
  total: number | null;
  error: string | null;
  install_block: string | null;
  download_page: string;
};
export type HotkeyValidation = {
  hotkey: string; key: string; control: boolean; alt: boolean; shift: boolean; win: boolean;
  warning: string | null;
};
export type HotkeyStatus = {
  requested: string; active: string | null; error: string | null; detail: string | null;
  warning: string | null; overridden: boolean; disabled: boolean;
};
export type SearchFilter = { source?: string; kind?: string; since_ms?: number; before_ms?: number; after?: [number, number] };
export type SearchReply = { has_more: boolean; request_id: number; items: HistoryItem[] };
export type SessionEvent = { session: number };
export type Timing = SessionEvent & { hotkeyToShowMs: number; showToPaintMs?: number };
export type PanelInteraction = "quick" | "activation_pending" | "activation_failed" | "activated" | "passive" | "close_only";
// panel:shown 还带 caret / placement（后端避让结果），前端不用，所以不声明。
export type PanelShown = Timing & { history: HistorySnapshot; interaction: PanelInteraction; foregroundRevision: number; terminal_feedback?: boolean; manualPaste?: boolean; guide?: GuideSettings };
export type PanelInteractionEvent = SessionEvent & { interaction: PanelInteraction };
export type ForegroundRevision = SessionEvent & { revision: number };
export type PanelKey = SessionEvent & { key: string };
export type PanelMode = SessionEvent & { mode: "search" };
export type PanelError = SessionEvent & { message: string; manualHint?: boolean; close_only?: boolean; /** 粘贴没成，不是一般提示。 */ not_pasted?: boolean };
/** 编辑框里的处理按钮：去换行、去首尾空格、转大写、转小写。 */
export type TextTransform = "flat" | "trim" | "upper" | "lower";
/** flat 是去换行粘贴；type 是逐字键入：不发粘贴键，把文字一个个打进去。 */
export type PasteMode = "paste" | "copy" | "text" | "flat" | "type";
export type QueueState = SessionEvent & {
  remaining: number;
  total: number;
  automatic: boolean;
  busy: boolean;
  error?: string | null;
  /** 逐张放时跳过（已不在、复制模式不支持等）的张数。 */
  skipped?: number;
  /** 队列结束的原因名（done / cancelled / escape 是正常结束，其余如 idle_timeout 是异常停止），只在结束时出现。 */
  stopped?: string | null;
  /** 异常停止时没放出去的条目 id（按原顺序）。 */
  remaining_ids?: number[];
};
export type HitRegion = { left: number; top: number; right: number; bottom: number };
/** 避让外形（窗口客户区 CSS 像素）：后端只按它挪窗口避开光标行；regions 只管点击。 */
export type Outline = { left: number; top: number; width: number; height: number };
export type SearchSelection = Readonly<{ revision: number; nonce: number }>;
export type PasteResult = SessionEvent & {
  paste_result: "copied" | "sent" | "confirmed" | "copied_only" | "native_submission_unknown";
  reason: string | null;
  actual_key: string | null;
  layer2: { status: string; timed_out: boolean } | null;
  layer3: { conclusion: string };
  as_text: { conversion: "paths" | "image_path" | "plain_text" | null; error?: string } | null;
  selected_to_result_ms: number;
  // 后端确认只复制结果及被动提示时长；前端仅按明确的权限 reason 显示授权入口。
  hint_dwell_ms?: number;
  hint_message?: string;
};

// M2-4 备份（B07）。
export type BackupSummary = { items: number; favorites: number; icons: number; bytes: number; default_name: string };
export type BackupExported = { path: string; bytes: number; items: number; favorites: number; icons: number; missing_images: number };
export type BackupStep = { id: "manifest" | "hashes" | "database"; ok: boolean; detail: string };
export type BackupInspection = {
  token: string; file_name: string; exported_ms: number; app_version: string; schema_version: number;
  upgraded_from: number | null; steps: BackupStep[]; ok: boolean;
  merge: { new_items: number; new_favorites: number } | null;
  overwrite: { items: number } | null;
};
export type BackupImported = { mode: "merge" | "overwrite"; added_items: number; added_favorites: number; relaunch: boolean; auto_restart: boolean };

// ---------- 命令 ----------
export const getHistory = () => invoke<HistorySnapshot>("get_history");
export const searchHistory = (query: string, requestId: number, filter?: SearchFilter) => invoke<SearchReply>("search_history", { query, requestId, filter });
export const getFavorites = () => invoke<HistoryItem[]>("get_favorites");
export const setFavorite = (id: number, favorite: boolean) => invoke<HistoryItem | null>("set_favorite", { id, favorite });
// M2-6 整理：ids 是收藏区（不含回收站里的）想要的完整顺序；返回新的收藏列表。
export const reorderFavorites = (ids: number[]) => invoke<HistoryItem[]>("reorder_favorites", { ids });
export const setFavoriteLabel = (id: number, title: string, note: string) => invoke<HistoryItem>("set_favorite_label", { id, title, note });
// Delete 先挂起、撤销窗口（后端 UNDO_WINDOW，4 秒）后才真删；收藏的返回 false。
export const deleteItem = (id: number) => invoke<boolean>("delete_item", { id });
export const deleteItems = (ids: number[]) => invoke<number[]>("delete_items", { ids });
export const setFavorites = (ids: number[], favorite: boolean) => invoke<HistoryItem[]>("set_favorites", { ids, favorite });
export type EditedItem = { item: HistoryItem; removed: number[]; changed: boolean };
export const editItem = (id: number, text: string) => invoke<EditedItem | null>("edit_item", { id, text });
export const transformText = (text: string, transform: TextTransform) => invoke<string>("transform_text", { text, transform });
/** 撤销最近一次删除（可能是几条）或编辑；item 是恢复的（第一）条。 */
export type Undone = { item: HistoryItem; count: number; edited: boolean };
export const undoDelete = () => invoke<Undone | null>("undo_delete");
export const getTrash = () => invoke<TrashItem[]>("get_trash");
export const restoreItem = (id: number) => invoke<HistoryItem | null>("restore_item", { id });
export const purgeItems = (ids: number[] | null) => invoke<number>("purge_items", { ids });
/** 当前界面语言（后端按设置和系统语言定）和可选的语言。 */
export type Languages = { current: string; choices: { tag: string; name: string }[] };
export const getLanguage = () => invoke<Languages | null>("get_language");
export const getSettings = () => invoke<AppSettings>("get_settings");
export const setSettings = (settings: SettingsUpdate) => invoke<AppSettings>("set_settings", { settings });
// 与托盘共用 tauri-plugin-autostart；返回值始终是插件写后读回的真实状态，不写入 settings.json。
export const getAutostart = () => invoke<boolean>("get_autostart");
export const setAutostart = (enabled: boolean) => invoke<boolean>("set_autostart", { enabled });
export const validateHotkey = (value: string) => invoke<HotkeyValidation>("validate_hotkey", { value });
export const getHotkeyStatus = () => invoke<HotkeyStatus>("get_hotkey_status");
export type WinVStatus = { status: "off" | "active" | "needs_restart" | "restore_pending" | "failed" | "unsupported"; error: string | null };
export const getWinVStatus = () => invoke<WinVStatus>("get_win_v_status");
export const restartExplorer = () => invoke<WinVStatus>("restart_explorer");
// 设置页录制新组合键期间暂时注销呼出键（后端 30 秒后自动恢复兜底）。
export const pauseHotkey = (paused: boolean) => invoke<void>("pause_hotkey", { paused });
export const openSettings = (page?: string) => invoke("open_settings", { page: page ?? null });
export const macAccessibilityStatus = () => invoke<boolean>("mac_accessibility_status");
export const macOpenAccessibilitySettings = () => invoke<void>("mac_open_accessibility_settings");
// 首次启动使用独立窗口和定向事件；不向普通 panel 增加展示、粘贴或历史调用。
export const openGuide = () => invoke<void>("open_guide");
export const guideCopySample = () => invoke<void>("guide_copy_sample");
export const guideOpenPanel = () => invoke<void>("guide_open_panel");
export const getGuideHealth = () => invoke<GuideHealthSnapshot>("get_guide_health");
export const setGuideHitRegions = (regions: HitRegion[], scale: number, armed = true) =>
  invoke<void>("set_guide_hit_regions", { regions, scale, armed });
export const closeGuide = () => getCurrentWindow().close();
// Task 13 在 panel 消费这一定向通知；settings.json 的 cards_dealt 是重开后的持久事实。
export const notifyGuideCardsDealt = () => emitTo("panel", "guide:cards-dealt", { cards_dealt: true } satisfies GuideCardsDealt);
// 只有 t3 深链自动进入的录制成功后才向当前 panel 发绑定本次深链的信号。
export const notifyGuideHotkeySaved = (request: string) => emitTo("panel", "guide:hotkey-saved", { request } satisfies GuideHotkeySaved);
// 存储管理（M2-3）
export const getFilePaths = (id: number) => invoke<PathCheck[] | null>("get_file_paths", { id });
export const getStorage = () => invoke<StorageOverview>("get_storage");
export const checkFiles = () => invoke<void>("check_files");
export const cleanMissing = () => invoke<number>("clean_missing");
export const cleanImages = (olderDays: number | null) => invoke<number>("clean_images", { olderDays });
export const trashItems = (ids: number[]) => invoke<number>("trash_items", { ids });
export const getImages = () => invoke<ImageItem[]>("get_images");
export const getThumbnail = (id: number) => invoke<string | null>("get_thumbnail", { id });
export const cleanExports = () => invoke<StorageFiles>("clean_exports");
export const cleanLeftovers = () => invoke<StorageFiles>("clean_leftovers");
export const compactHistory = () => invoke<number>("compact_history");
// 完整预览（M2-7）
export type TextChunk = { text: string; total: number; shown: number };
export type ImageView = { url: string; width: number; height: number; bytes: number };
export const getFullText = (id: number, limit: number | null) => invoke<TextChunk | null>("get_full_text", { id, limit });
export const getImage = (id: number, max: number | null) => invoke<ImageView | null>("get_image", { id, max });
export const copySelection = (id: number, text: string) => invoke<void>("copy_selection", { id, text });
export const setPreviewKeys = (open: boolean) => invoke<void>("set_preview_keys", { open });
// 采集规则（A07–A11）：暂停和“忽略下一次”只在内存里，重启后恢复记录。
export const getSnapshots = () => invoke<SnapshotState>("get_snapshots");
export const createSnapshot = () => invoke<void>("create_snapshot");
export const restoreSnapshot = (name: string) => invoke<void>("restore_snapshot", { name });
export const getCaptureState = () => invoke<CaptureState>("get_capture_state");
export const setCapturePaused = (paused: boolean) => invoke<void>("set_capture_paused", { paused });
export const setIgnoreNext = (ignore: boolean) => invoke<void>("set_ignore_next", { ignore });
export const frontendReady = () => invoke("frontend_ready");
export const startSearch = (session: number) => invoke("start_search", { session });
export const retryActivation = (session: number) => invoke("retry_activation", { session });
export const searchReady = (session: number) => invoke("search_ready", { session });
export const hidePanel = (session: number) => invoke("hide_panel", { session });
export const pasteItem = (session: number, id: number, mode: PasteMode, selection?: SearchSelection) =>
  invoke("paste_item", { session, id, mode, ...(selection ? { selection } : {}) });
export const startQueue = (session: number, ids: number[], automatic: boolean, mode: PasteMode, selection?: SearchSelection) =>
  invoke("start_queue", { session, ids, automatic, mode, ...(selection ? { selection } : {}) });
export const cancelQueue = (session: number) => invoke("cancel_queue", { session });
// 原生命中区域使用 CSS 像素；后端按当前 devicePixelRatio 转成窗口客户区坐标。
// session 用于后端丢弃旧会话迟到的上报。avoid：undefined 表示这次不带（沿用上次），null 表示没有避让外形。
export const setHitRegions = (regions: HitRegion[], scale: number, armed = true, session?: number, avoid?: Outline | null) =>
  invoke<void>("set_hit_regions", { regions, scale, armed, ...(session === undefined ? {} : { session }), ...(avoid === undefined ? {} : { avoid }) });
export const reportPainted = (session: number) => invoke("report_painted", { session });
// 只报输入类型和时序，不报内容。
export const reportSearchInput = (session: number, inputType: string, composing: boolean, afterReadyMs: number) =>
  invoke("report_search_input", { session, inputType, composing, afterReadyMs });
export const appVersion = () => getVersion();
export const getUpdateStatus = () => invoke<UpdateStatus>("get_update_status");
export const checkUpdateNow = () => invoke<UpdateStatus>("check_update_now");
export const setUpdateSkipped = (skipped: boolean) => invoke<void>("set_update_skipped", { skipped });
export const dismissUpdateBanner = () => invoke<void>("dismiss_update_banner");
export const openDownloadPage = () => invoke<void>("open_download_page");
export const openProjectLink = (what: "site" | "github" | "author_x") => invoke<void>("open_project_link", { what });
export const startUpdate = () => invoke<void>("start_update");
export type LicenseNotices = { nianlai: string; third_party: string };
export const getDataDir = () => invoke<string>("get_data_dir");
export const openDataDir = () => invoke<void>("open_data_dir");
export const getLicenseNotices = () => invoke<LicenseNotices>("get_license_notices");

// ---------- 事件 ----------
type Handler<T> = (payload: T) => void;
const on = <T>(name: string) => (handler: Handler<T>): Promise<UnlistenFn> => listen<T>(name, ({ payload }) => handler(payload));

export const onPanelShown = on<PanelShown>("panel:shown");
export const onPanelInteraction = on<PanelInteractionEvent>("panel:interaction");
export const onForegroundRevision = on<ForegroundRevision>("panel:foreground-revision");
export const onPanelKey = on<PanelKey>("panel:key");
export const onHistoryChanged = on<SessionEvent>("panel:history-changed");
export const onGuideHistoryChanged = on<Record<string, never>>("history:changed");
export const onGuidePanelShown = on<GuideSessionEvent>("guide:panel-shown");
export const onGuidePasteResult = on<GuidePasteResult>("guide:paste-result");
export const onGuideCardsDealt = on<GuideCardsDealt>("guide:cards-dealt");
export const onGuideHotkeySaved = on<GuideHotkeySaved>("guide:hotkey-saved");
export const onPanelMode = on<PanelMode>("panel:mode");
export const onPanelHidden = on<SessionEvent & { queue?: boolean }>("panel:hidden");
export const onQueueChanged = on<QueueState>("queue:changed");
export const onPanelTiming = on<Timing>("panel:timing");
export const onPanelError = on<PanelError>("panel:error");
export const onPasteResult = on<PasteResult>("panel:paste-result");
export const onSettingsChanged = on<AppSettings>("settings:changed");
export const onUpdateChanged = on<UpdateStatus>("update:changed");
export const onCaptureChanged = on<{ paused: boolean; ignore_next: boolean }>("capture:changed");

// ---------- M2-4 备份 ----------
export const backupSummary = () => invoke<BackupSummary>("backup_summary");
export const chooseBackupSave = (defaultName: string) => invoke<string | null>("choose_backup_save", { defaultName });
export const chooseBackupOpen = () => invoke<string | null>("choose_backup_open");
export const exportBackup = (path: string) => invoke<BackupExported>("export_backup", { path });
export const revealInExplorer = (path: string) => invoke<void>("reveal_in_explorer", { path });
export const inspectBackup = (path: string) => invoke<BackupInspection>("inspect_backup", { path });
export const importBackup = (token: string, mode: "merge" | "overwrite") => invoke<BackupImported>("import_backup", { token, mode });
export const discardImport = (token: string) => invoke<void>("discard_import", { token });
