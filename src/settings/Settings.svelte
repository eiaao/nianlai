<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { t } from "../lib/i18n.svelte";
  import * as ipc from "../lib/ipc";
  import GeneralPage from "./GeneralPage.svelte";
  import CapturePage from "./CapturePage.svelte";
  import StoragePage from "./StoragePage.svelte";
  import OpenPage from "./OpenPage.svelte";
  import OrganizePage from "./OrganizePage.svelte";
  import AboutPage from "./AboutPage.svelte";
  import SaveMark, { type SaveMarkState } from "./SaveMark.svelte";
  import { navigate, type SettingsPageId, type StorageView } from "../lib/settingsNavigation";
  import type { AppSettings, CaptureSettings, CleanupSettings, GuideSettings, InteractionSettings, SettingsUpdate } from "../lib/ipc";
  import { defaultGuideSettings } from "../lib/guideCards";
  import {
    applyPreferences, DEFAULT_PREFERENCES, normalizePreferences,
    type Preferences,
  } from "../lib/preferences";

  const pages: { id: SettingsPageId; icon: string }[] = [
    { id: "general", icon: '<path d="M3 6h7M14 6h3M3 14h3M10 14h7"/><circle cx="12" cy="6" r="2"/><circle cx="8" cy="14" r="2"/>' },
    { id: "open", icon: '<rect x="3" y="5" width="14" height="10" rx="2"/><path d="M6 8.5h.01M9 8.5h.01M12 8.5h.01M14.5 8.5h.01M7 12h6"/>' },
    { id: "fav", icon: '<path d="M10 3l2.1 4.4 4.9.6-3.6 3.3.9 4.8L10 13.8l-4.3 2.3.9-4.8L3 8l4.9-.6z"/>' },
    { id: "privacy", icon: '<path d="M10 2.5l6 2.2v4.6c0 3.8-2.5 6.6-6 8.2-3.5-1.6-6-4.4-6-8.2V4.7z"/><path d="M7.5 10l1.8 1.8 3.4-3.6"/>' },
    { id: "data", icon: '<path d="M10 3l7 3.5-7 3.5-7-3.5zM3 10l7 3.5 7-3.5M3 13.5L10 17l7-3.5"/>' },
    { id: "about", icon: '<circle cx="10" cy="10" r="7"/><path d="M10 9v4.5M10 6.5h.01"/>' },
  ];
  const pageName = (id: SettingsPageId) => {
    switch (id) {
      case "general": return t("settings.general");
      case "open": return t("settings.open");
      case "fav": return t("settings.favorites");
      case "privacy": return t("settings.privacy");
      case "data": return t("settings.data");
      case "about": return t("settings.about");
    }
  };
  const viewName = (view: StorageView) => {
    switch (view) {
      case "main": return "";
      case "trash": return t("trash.title");
      case "snapshots": return t("storage.all_snapshots");
      case "images": return t("storage.images");
      case "export": return t("backup.export_title");
      case "import": return t("storage.import_title");
    }
  };
  const IDLE_MARK: SaveMarkState = { phase: "idle", message: "", error: "" };
  let page = $state<SettingsPageId>("general");
  let recordHotkey = $state(false);
  let hotkeyRequest = $state<string>();
  // 面板里的回收站入口仍通过 #trash 和 settings:navigate 到达原组件。
  let storageView = $state<StorageView>("main");

  function show(target: string) {
    const next = navigate(target);
    page = next.page;
    storageView = next.storageView;
    recordHotkey = next.recordHotkey === true;
    hotkeyRequest = next.hotkeyRequest;
  }

  onMount(() => {
    show(location.hash.slice(1));
    let stop: (() => void) | undefined;
    let disposed = false;
    void listen<string>("settings:navigate", (event) => show(event.payload)).then((unlisten) => {
      if (disposed) unlisten(); else stop = unlisten;
    });
    return () => { disposed = true; stop?.(); };
  });

  // 新版本状态：后端 update 模块是唯一来源，设置窗口只读它并响应 update:changed。
  let update = $state<ipc.UpdateStatus | null>(null);
  onMount(() => {
    let disposed = false;
    let stop: ipc.UnlistenFn | undefined;
    void ipc.getUpdateStatus().then((value) => { if (!disposed) update = value; }).catch(() => {});
    void ipc.onUpdateChanged((value) => { if (!disposed) update = value; })
      .then((unlisten) => { if (disposed) unlisten(); else stop = unlisten; }).catch(() => {});
    return () => { disposed = true; stop?.(); };
  });
  const showBanner = $derived(page !== "about" && !!update?.show_banner && !!update.latest_version);
  const bannerVersion = $derived(update?.latest_version ?? "");
  function dismissBanner() { void ipc.dismissUpdateBanner().catch(() => {}); }

  let preferences = $state<Preferences>({ ...DEFAULT_PREFERENCES });
  let hotkey = $state("Ctrl+`");
  let winV = $state(false);
  let language = $state("auto");
  let capture = $state<CaptureSettings | null>(null);
  let snapshotMaxMb = $state(1024);
  let interaction = $state<InteractionSettings | null>(null);
  let guide = $state<GuideSettings>(defaultGuideSettings());
  // open 已成功保存 await_copy 后的失败恢复属于设置窗口，而不是会被页面切换销毁的 About 局部状态。
  let aboutGuideOpen = $state<{ pending: boolean } | null>(null);
  async function openAboutGuide(): Promise<boolean> {
    if (aboutGuideOpen?.pending) return false;
    aboutGuideOpen = { pending: true };
    try {
      await ipc.openGuide();
      aboutGuideOpen = null;
      return true;
    } catch {
      aboutGuideOpen = { pending: false };
      return false;
    }
  }
  // deal 从保存到定向通知完成只有这一把父层锁；About 重挂不会释放它，旧操作结束前也不能启动新操作。
  let aboutGuideDealPending = $state(false);
  async function dealAboutGuide(): Promise<string | null> {
    if (aboutGuideDealPending) return null;
    aboutGuideDealPending = true;
    try {
      const saved = await save("about.guide", { guide: { cards_dealt: true, dismissed: [] } }, t("settings.tips_saved"));
      if (!saved) return null;
      try {
        await ipc.notifyGuideCardsDealt();
        return t("settings.tips_restored");
      } catch {
        // 设置确已保存；通知失败只影响当前可见面板，下一次 shown 会从持久 guide 恢复。
        return t("settings.tips_next_time");
      }
    } finally {
      aboutGuideDealPending = false;
    }
  }
  let reuseToTop = $state(true);
  let cleanup = $state<CleanupSettings>({ enabled: false, days: 90, max_items: 0, max_mb: 0 });
  let loading = $state(true);
  let loadError = $state("");
  let systemReduced = $state(false);
  let saveStates = $state<Record<string, SaveMarkState>>({});

  onMount(() => {
    const media = matchMedia("(prefers-reduced-motion: reduce)");
    systemReduced = media.matches;
    const onMedia = () => { systemReduced = media.matches; };
    media.addEventListener("change", onMedia);
    return () => media.removeEventListener("change", onMedia);
  });

  function apply(settingsValue: AppSettings) {
    hotkey = settingsValue.hotkey ?? "Ctrl+`";
    winV = settingsValue.win_v === true;
    language = settingsValue.language ?? "auto";
    capture = (settingsValue.capture as CaptureSettings | undefined) ?? null;
    snapshotMaxMb = settingsValue.snapshots?.max_mb ?? 1024;
    interaction = (settingsValue.interaction as InteractionSettings | undefined) ?? null;
    if (settingsValue.guide) guide = settingsValue.guide;
    reuseToTop = settingsValue.history?.reuse_to_top !== false;
    cleanup = { enabled: false, days: 90, max_items: 0, max_mb: 0, ...settingsValue.history?.cleanup };
    preferences = normalizePreferences(settingsValue);
    applyPreferences(preferences);
  }

  type SaveOperation = {
    id: number;
    key: string;
    update: SettingsUpdate;
    message: string;
    status: "pending" | "success" | "failed";
  };
  type UnknownRecord = Record<string, unknown>;
  const isRecord = (value: unknown): value is UnknownRecord => !!value && typeof value === "object" && !Array.isArray(value);

  // 与 Rust settings::merge 一致：对象逐字段合并，数组和标量整体替换。
  function mergeValue(base: unknown, update: unknown): unknown {
    if (isRecord(base) && isRecord(update)) {
      const merged = { ...base };
      for (const [key, value] of Object.entries(update)) merged[key] = mergeValue(merged[key], value);
      return merged;
    }
    return update;
  }
  const mergeSettings = (base: AppSettings, update: SettingsUpdate) => mergeValue(base, update) as AppSettings;

  // 跨行响应可能乱序：最新响应只是基底，本轮所有成功/等待中的局部更新按调用顺序叠回。
  // 全部结束后把最终视图压成一个快照，操作历史不会随窗口打开时间无限增长。
  let baseSettings: AppSettings = {};
  let operations: SaveOperation[] = [];
  let nextOperation = 0;
  const latestByKey = new Map<string, number>();
  const queues = new Map<string, Promise<void>>();
  const markTimers = new Map<string, ReturnType<typeof setTimeout>>();

  function recomputeSettings() {
    let view = baseSettings;
    for (const operation of operations) {
      if (operation.status !== "failed") view = mergeSettings(view, operation.update);
    }
    if (!operations.some((operation) => operation.status === "pending")) {
      baseSettings = view;
      operations = [];
    }
    apply(view);
  }

  function row(key: string): SaveMarkState { return saveStates[key] ?? IDLE_MARK; }
  // 标题旁显示最近一次保存的结果。逐行保存的页面，失败写在出错的那一行；记录和数据两页整页共用一个标记。
  let lastSaved = $state("");
  const pageMark = $derived(page === "privacy" || page === "data");
  const headMark = $derived.by(() => {
    const mark = row(pageMark ? page : lastSaved);
    return !pageMark && mark.phase === "failed" ? IDLE_MARK : mark;
  });
  function markAutostart(state: SaveMarkState) {
    saveStates["general.autostart"] = state;
    if (state.phase !== "idle") lastSaved = "general.autostart";
  }
  function clearMarkTimer(key: string) {
    const timer = markTimers.get(key);
    if (timer !== undefined) clearTimeout(timer);
    markTimers.delete(key);
  }
  function showSaved(operation: SaveOperation) {
    clearMarkTimer(operation.key);
    saveStates[operation.key] = { phase: "saved", message: operation.message, error: "" };
    markTimers.set(operation.key, setTimeout(() => {
      // 新调用会先清旧计时器；再核对标记，避免旧回调清掉新一轮状态。
      if (latestByKey.get(operation.key) === operation.id && saveStates[operation.key]?.phase === "saved") {
        saveStates[operation.key] = IDLE_MARK;
      }
      markTimers.delete(operation.key);
    }, 1500));
  }
  const errorMessage = (error: unknown) => error instanceof Error ? error.message : typeof error === "string" ? error : t("err.settings_kept");

  async function performSave(operation: SaveOperation): Promise<AppSettings | null> {
    try {
      const saved = await ipc.setSettings(operation.update);
      operation.status = "success";
      baseSettings = saved;
      recomputeSettings();
      if (latestByKey.get(operation.key) === operation.id) showSaved(operation);
      return saved;
    } catch (error) {
      operation.status = "failed";
      recomputeSettings();
      if (latestByKey.get(operation.key) === operation.id) {
        clearMarkTimer(operation.key);
        saveStates[operation.key] = { phase: "failed", message: operation.message, error: errorMessage(error) };
      }
      return null;
    }
  }

  export function save(key: string, update: SettingsUpdate, message: string): Promise<AppSettings | null> {
    if (loading) return Promise.resolve(null);
    const operation: SaveOperation = { id: ++nextOperation, key, update, message, status: "pending" };
    operations.push(operation);
    latestByKey.set(key, operation.id);
    lastSaved = key;
    clearMarkTimer(key);
    saveStates[key] = { phase: "saving", message, error: "" };
    recomputeSettings();

    // 同一行按调用顺序串行；不同 key 不共享 saving 锁，可以独立进行。
    const previous = queues.get(key) ?? Promise.resolve();
    const result = previous.then(() => performSave(operation));
    const queued = result.then(() => undefined);
    queues.set(key, queued);
    void queued.then(() => { if (queues.get(key) === queued) queues.delete(key); });
    return result;
  }

  const saveCapture = (update: SettingsUpdate, message: string) => save("privacy", update, message);
  const saveStorage = (update: SettingsUpdate, message: string) => save("data", update, message);

  onMount(async () => {
    try {
      baseSettings = await ipc.getSettings();
      recomputeSettings();
      loadError = "";
    } catch {
      loadError = t("settings.load_failed");
    } finally {
      loading = false;
    }
  });
  onMount(() => {
    let disposed = false;
    let stop: ipc.UnlistenFn | undefined;
    void ipc.onSettingsChanged((settings) => {
      if (disposed) return;
      baseSettings = settings;
      recomputeSettings();
    }).then((unlisten) => {
      if (disposed) unlisten(); else stop = unlisten;
    }).catch(() => {});
    return () => { disposed = true; stop?.(); };
  });
  // 内容滚上去之后，标题下面才画一条线。
  let scrolled = $state(false);
  $effect(() => { void page; void storageView; scrolled = false; });

  onDestroy(() => { for (const key of markTimers.keys()) clearMarkTimer(key); });
</script>

<svelte:head><title>{t("app.title.settings")}</title></svelte:head>

<section class="settings" aria-label={t("app.title.settings")}>
  <nav class="nav" aria-label={t("settings.title")}>
    <div class="nav-brand"><span class="nav-mark" aria-hidden="true">拈</span><strong>{t("app.name")}</strong></div>
    <div class="nav-pages">
      {#each pages as entry (entry.id)}
        {#if entry.id === "about"}<hr />{/if}
        <button type="button" data-page={entry.id} class:active={page === entry.id} aria-current={page === entry.id ? "page" : undefined} onclick={() => show(entry.id)}>
          <svg viewBox="0 0 20 20" aria-hidden="true">{@html entry.icon}</svg><span>{pageName(entry.id)}</span>
          {#if entry.id === "about" && update?.show_dot}<i class="update-dot" data-update-dot role="img" aria-label={t("settings.update_dot")}></i>{/if}
        </button>
      {/each}
    </div>
    <div class="nav-foot">{t("settings.local")}</div>
  </nav>

  <main class="main" data-settings-page data-page={page} data-storage-view={storageView} data-settings-loading={loading ? "true" : "false"}>
    <header class="main-head" class:scrolled>
      <div class="head-inner">
        <h1>
          {#if page === "data" && storageView !== "main"}
            <button type="button" class="back" onclick={() => { storageView = "main"; }}>{pageName(page)}</button><span class="crumb-mark" aria-hidden="true">›</span>{viewName(storageView)}
          {:else}{pageName(page)}{/if}
        </h1>
        <div data-save-row={pageMark ? page : undefined} data-head-mark aria-hidden={pageMark ? undefined : "true"}><SaveMark state={headMark} /></div>
      </div>
    </header>
    {#if showBanner}
      <div class="update-banner" data-update-banner role="status">
        <span>{t("update.found", { version: bannerVersion ?? "" })}</span>
        <button type="button" class="banner-link" onclick={() => show("about")}>{t("common.view")}</button>
        <button type="button" class="banner-close" aria-label={t("common.close")} onclick={dismissBanner}>
          <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M5.5 5.5l9 9M14.5 5.5l-9 9"/></svg>
        </button>
      </div>
    {/if}
    {#if loading}<p class="load-status" role="status">{t("common.reading")}</p>{/if}
    {#if loadError}<p class="load-error" role="alert">{loadError}</p>{/if}
    <div class="content" data-settings-scroll onscroll={(event) => { scrolled = event.currentTarget.scrollTop > 0; }}>
      {#if page === "general"}
        <GeneralPage {language} {preferences} {systemReduced} disabled={loading} onsave={save} saveState={row} onautostart={markAutostart} />
      {:else if page === "open"}
        <OpenPage {hotkey} {winV} {interaction} {reuseToTop} {recordHotkey} {hotkeyRequest} onRecordHotkeyConsumed={() => { recordHotkey = false; hotkeyRequest = undefined; }} disabled={loading} onsave={save} saveState={row} />
      {:else if page === "privacy"}
        <CapturePage {capture} disabled={loading} onsave={saveCapture} />
      {:else if page === "data"}
        <StoragePage maxMb={snapshotMaxMb} {cleanup} disabled={loading} onsave={saveStorage} bind:view={storageView} />
      {:else if page === "fav"}
        <OrganizePage disabled={loading} />
      {:else}
        <AboutPage {guide} {update} disabled={loading} onsave={save} saveState={row} openRecovery={aboutGuideOpen} onopenguide={openAboutGuide} dealPending={aboutGuideDealPending} ondeal={dealAboutGuide} />
      {/if}
    </div>
  </main>
</section>

<style>
  .settings { width: 100%; height: 100%; display: grid; grid-template-columns: 176px minmax(0, 1fr); overflow: hidden; border: 1px solid var(--hand-line-strong); border-radius: 8px; background: var(--hand-paper); color: var(--hand-ink); }
  .nav { min-height: 0; display: flex; flex-direction: column; overflow-y: auto; padding: 20px 10px 14px; border-right: 1px solid var(--hand-line); background: var(--hand-card-back); scrollbar-width: thin; }
  .nav-brand { display: flex; align-items: center; gap: 10px; padding: 0 8px 18px; }
  .nav-mark { width: 28px; height: 28px; display: grid; place-items: center; flex: none; border-radius: 4px; background: var(--hand-seal); color: var(--hand-on-seal); font: 600 15px var(--font-display); }
  .nav-brand strong { font: 600 20px var(--font-display); letter-spacing: .06em; }
  .nav-pages { display: grid; gap: 2px; }
  .nav-pages hr { width: calc(100% - 20px); margin: 6px 10px; border: 0; border-top: 1px solid var(--hand-line); }
  .nav-pages > button { min-height: 36px; display: flex; align-items: center; gap: 10px; padding: 6px 10px; border: 0; border-radius: 6px; background: transparent; color: var(--hand-ink-2); text-align: left; font-size: 13px; line-height: 1.3; }
  .nav-pages > button > span { min-width: 0; }
  .nav-pages > button:hover { background: color-mix(in srgb, var(--hand-card) 55%, transparent); }
  .nav-pages > button.active { background: var(--hand-card); color: var(--hand-ink); font-weight: 600; box-shadow: var(--hand-row-shadow); }
  .nav-pages > button.active svg { color: var(--hand-seal); }
  .nav-pages > button:focus-visible { outline-offset: -2px; }
  .nav-pages svg { width: 18px; height: 18px; flex: none; fill: none; stroke: currentColor; stroke-width: 1.4; stroke-linecap: round; stroke-linejoin: round; }
  .nav-pages > button { position: relative; }
  /* 新版本提示点：琥珀色（--update），配一圈缓慢的呼吸光晕；关闭动画或系统减少动画时只保留静止的点。 */
  .update-dot { width: 7px; height: 7px; margin-left: auto; flex: none; border-radius: 50%; background: var(--update); animation: update-breathe 2.8s ease-in-out infinite; }
  @keyframes update-breathe {
    0%, 100% { opacity: .5; box-shadow: 0 0 0 0 color-mix(in srgb, var(--update) 30%, transparent); }
    50% { opacity: 1; box-shadow: 0 0 0 3px color-mix(in srgb, var(--update) 22%, transparent); }
  }
  :global(html[data-motion="none"]) .update-dot, :global(html[data-reduce-motion="true"]) .update-dot { animation: none; opacity: 1; }
  .update-banner { flex: none; min-height: 36px; display: flex; align-items: center; gap: 8px; padding: 6px 16px 6px 28px; border-bottom: 1px solid var(--hand-line); background: var(--update-bg); color: var(--update); font-size: 13px; }
  .update-banner > span { font-weight: 600; }
  .banner-link { min-height: 24px; padding: 0 4px; border: 0; background: transparent; color: inherit; font-size: 13px; text-decoration: underline; box-shadow: none; }
  .banner-close { width: 24px; height: 24px; margin-left: auto; padding: 0; display: grid; place-items: center; border: 0; border-radius: 4px; background: transparent; color: inherit; box-shadow: none; }
  .banner-close:hover { background: color-mix(in srgb, currentColor 12%, transparent); }
  .banner-close svg { width: 14px; height: 14px; fill: none; stroke: currentColor; stroke-width: 1.6; stroke-linecap: round; }
  .nav-foot { margin-top: auto; padding: 16px 10px 0; color: var(--hand-ink-3); font-size: 12px; line-height: 1.5; }
  .main { position: relative; min-width: 0; min-height: 0; display: flex; flex-direction: column; background: var(--hand-paper); }
  .main-head { flex: none; padding: 0 28px; border-bottom: 1px solid transparent; }
  .main-head.scrolled { border-bottom-color: var(--hand-line); }
  .head-inner { min-height: 60px; max-width: 700px; display: flex; align-items: center; gap: 12px; margin: 0 auto; }
  .main-head h1 { margin: 0; color: var(--hand-ink); font: 600 20px var(--font-ui); }
  .back { padding: 0; border: 0; background: none; color: var(--hand-ink-3); font-weight: 400; }
  .back:hover { color: var(--hand-ink); text-decoration: underline; text-underline-offset: 4px; text-decoration-thickness: 1px; }
  .crumb-mark { margin: 0 8px; color: var(--hand-ink-3); font-weight: 400; }
  .content { flex: 1; min-height: 0; overflow: auto; padding: 4px 28px 32px; }
  .load-status, .load-error { flex: none; margin: 0; padding: 10px 28px; font-size: 13px; line-height: 1.6; }
  .load-status { color: var(--hand-ink-2); }
  .load-error { background: var(--state-critical-bg); color: var(--state-critical); }
  @media (max-width: 800px) {
    .main-head, .content, .load-status, .load-error { padding-left: 20px; padding-right: 20px; }
  }
  @media (forced-colors: active) {
    .nav-pages > button.active { outline: 2px solid Highlight; outline-offset: -2px; }
    .settings, .nav-pages > button { border-color: CanvasText; }
  }
</style>
