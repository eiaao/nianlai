<script lang="ts">
  import { onMount, tick } from "svelte";
  import { t } from "../lib/i18n.svelte";
  import * as ipc from "../lib/ipc";
  import { isMac } from "../lib/platform";
  import type { AppSettings, GuideSettings, LicenseNotices, SettingsUpdate } from "../lib/ipc";
  import appIcon from "../../src-tauri/icons/128x128.png?url";
  import { message, size, time } from "./format";
  import SaveMark, { type SaveMarkState } from "./SaveMark.svelte";

  const IDLE: SaveMarkState = { phase: "idle", message: "", error: "" };
  let { guide, update = null, disabled = false, onsave, saveState = () => IDLE, openRecovery, onopenguide, dealPending, ondeal }: {
    guide: GuideSettings;
    update?: ipc.UpdateStatus | null;
    disabled?: boolean;
    onsave: (key: string, update: SettingsUpdate, message: string) => Promise<AppSettings | null>;
    saveState?: (key: string) => SaveMarkState;
    openRecovery: { pending: boolean } | null;
    onopenguide: () => Promise<boolean>;
    dealPending: boolean;
    ondeal: () => Promise<string | null>;
  } = $props();

  let version = $state("…");
  let dataDir = $state<string | null>(null);
  let dataDirFailed = $state(false);
  let notices = $state<LicenseNotices | null>(null);
  let noticesError = $state("");
  let directoryError = $state("");
  let openingDirectory = $state(false);
  let licenseOpen = $state(false);
  let licenseDialog = $state<HTMLDialogElement>();
  let licenseButton = $state<HTMLButtonElement>();
  let actionPending = $state<"replay" | "deal" | "open" | null>(null);
  let actionNotice = $state("");
  let accessibility = $state<"reading" | "on" | "off" | "failed" | "manual">("reading");
  const inFirstRun = $derived(guide.phase === "await_copy" || guide.phase === "await_show" || guide.phase === "await_paste");
  const actionDisabled = $derived(disabled || inFirstRun || dealPending || actionPending !== null || saveState("about.guide").phase === "saving");

  // ---- 新版本 ----
  let checkPending = $state(false);
  let updateNotice = $state("");
  const busyPhases = ["downloading", "verifying", "installing", "restarting"];
  const updating = $derived(!!update && busyPhases.includes(update.phase));
  const percent = $derived(update?.total ? Math.min(100, Math.floor((update.received / update.total) * 100)) : null);
  const phaseText = $derived.by(() => {
    if (!update) return "";
    switch (update.phase) {
      case "downloading": return t("about.downloading", { progress: update.total ? `${size(update.received)} / ${size(update.total)}` : size(update.received) });
      case "verifying": return t("about.verifying");
      case "installing": return t("about.installing");
      case "restarting": return t("about.restarting");
      default: return "";
    }
  });
  const accessibilityText = $derived.by(() => {
    switch (accessibility) {
      case "on": return t("about.accessibility_on");
      case "off": return t("about.accessibility_off");
      case "failed": return t("about.accessibility_failed");
      case "manual": return t("feedback.open_accessibility");
      default: return t("common.reading");
    }
  });
  const lastCheckText = $derived.by(() => {
    if (!update) return "";
    if (update.checking) return t("common.checking");
    if (update.last_check_ms === null) return t("common.never_checked");
    const when = time(update.last_check_ms);
    if (update.last_result === "failed") return update.check_error ? t("about.check_failed_reason", { time: when, error: update.check_error }) : t("about.check_failed", { time: when });
    return update.has_update ? t("about.checked_new", { time: when, version: update.latest_version ?? "" }) : t("about.checked_latest", { time: when });
  });
  async function checkNow() {
    if (checkPending || update?.checking || updating) return;
    checkPending = true;
    updateNotice = "";
    try { await ipc.checkUpdateNow(); }
    catch (value) { updateNotice = message(value); }
    finally { checkPending = false; }
  }
  async function updateNow() {
    updateNotice = "";
    try { await ipc.startUpdate(); }
    catch (value) { updateNotice = message(value); }
  }
  async function toggleSkip() {
    if (!update?.has_update) return;
    try { await ipc.setUpdateSkipped(!update.skipped); }
    catch (value) { updateNotice = message(value); }
  }
  async function openDownloadPage() {
    try { await ipc.openDownloadPage(); }
    catch (value) { updateNotice = t("about.page_failed", { error: message(value) }); }
  }
  let linkNotice = $state("");
  async function openLink(what: "site" | "github" | "author_x") {
    linkNotice = "";
    try { await ipc.openProjectLink(what); }
    catch (value) { linkNotice = t("about.link_failed", { error: message(value) }); }
  }
  const saveAutoCheck = (enabled: boolean) => onsave("about.update", { update: { auto_check: enabled } }, enabled ? t("about.auto_on") : t("about.auto_off"));

  onMount(() => {
    let alive = true;
    const refreshAccessibility = () => {
      void ipc.macAccessibilityStatus()
        .then((enabled) => { if (alive) accessibility = enabled ? "on" : "off"; })
        .catch(() => { if (alive) accessibility = "failed"; });
    };
    if (isMac) { refreshAccessibility(); window.addEventListener("focus", refreshAccessibility); }
    void ipc.appVersion()
      .then((value) => { if (alive) version = value; })
      .catch(() => { if (alive) version = t("about.version_failed"); });
    void ipc.getDataDir()
      .then((value) => { if (alive) dataDir = value; })
      .catch(() => { if (alive) dataDirFailed = true; });
    void loadNotices();
    return () => { alive = false; if (isMac) window.removeEventListener("focus", refreshAccessibility); };
  });

  async function loadNotices() {
    try {
      const value = await ipc.getLicenseNotices();
      notices = value;
      noticesError = "";
    } catch (value) {
      noticesError = t("about.licenses_failed", { error: message(value) });
    }
  }

  async function openDirectory() {
    if (openingDirectory || dataDir === null) return;
    openingDirectory = true;
    directoryError = "";
    try { await ipc.openDataDir(); }
    catch (value) { directoryError = t("about.folder_failed", { error: message(value) }); }
    finally { openingDirectory = false; }
  }

  async function guideAction(action: "replay" | "deal") {
    if (actionDisabled) return;
    actionPending = action;
    actionNotice = "";
    try {
      if (action === "deal") {
        const notice = await ondeal();
        if (notice) actionNotice = notice;
        return;
      }
      const saved = await onsave("about.guide", { guide: { version: 1, phase: "await_copy", baseline_ms: null, baseline_total: 0, sample_id: null, cards_dealt: false } }, t("about.guide_saved"));
      if (!saved) return;
      // 已保存的 await_copy 不回滚；父层保留 open 失败恢复，页面重挂后仍能只重试开窗。
      if (await onopenguide()) actionNotice = t("about.guide_reopened");
    } finally {
      actionPending = null;
    }
  }

  async function retryGuideOpen() {
    if (disabled || actionPending || openRecovery?.pending) return;
    actionPending = "open";
    actionNotice = "";
    try {
      if (await onopenguide()) actionNotice = t("about.guide_reopened");
    } finally {
      actionPending = null;
    }
  }

  async function viewLicenses() {
    licenseOpen = true;
    await tick();
    licenseDialog?.showModal();
  }
  function closeLicenses() { licenseDialog?.close(); }
  async function closedLicenses() {
    licenseOpen = false;
    await tick();
    licenseButton?.focus();
  }
</script>

<section class="page about-page">
  <div class="identity">
    <img src={appIcon} alt={t("app.name")} width="72" height="72" />
    <div class="wordmark">{t("app.name")}</div>
    <div class="pinyin">niān lái</div>
    <p class="slogan">{t("app.slogan")}</p>
    <p class="gloss"><strong>拈</strong><span>{t("app.gloss")}</span></p>
  </div>

  {#if update}
    <div class="card update-card" data-update-card>
      <div class="setting">
        <span class="setting-copy">
          <strong>{update.has_update ? t("update.found", { version: update.latest_version ?? "" }) : t("about.updates")}{#if update.has_update && update.date}<span class="muted"> · {update.date}</span>{/if}</strong>
          <small>{!update.has_update && update.last_result === "latest" ? t("about.current_latest", { version: update.current }) : t("about.current", { version: update.current })}{#if update.preview} · {t("about.preview_mode")}{/if}</small>
        </span>
        {#if update.has_update}
          <span class="update-actions">
            {#if update.install_block}
              <button type="button" class="primary" data-update-action="download-page" onclick={openDownloadPage}>{t("about.download_page")}</button>
            {:else}
              <button type="button" class="primary" data-update-action="install" disabled={disabled || updating || update.checking} onclick={updateNow}>{updating ? t("about.updating") : t("about.update_now")}</button>
            {/if}
            <button type="button" data-update-action="skip" disabled={updating} onclick={toggleSkip}>{update.skipped ? t("about.unskip") : t("about.skip")}</button>
          </span>
        {/if}
      </div>
      {#if update.has_update}
        {#if update.notes.length}
          <div class="update-notes" data-update-notes>
            {#each update.notes as note (note.version)}
              <section>
                <h3>{note.version}</h3>
                <ul>{#each note.items as item}<li>{item}</li>{/each}</ul>
              </section>
            {/each}
          </div>
        {/if}
        {#if update.install_block}<p class="update-line" data-update-block>{update.install_block}</p>{/if}
        {#if update.skipped}<p class="update-line">{t("about.skipped")}</p>{/if}
        {#if updating}
          <div class="update-line" data-update-progress role="status">
            <span>{phaseText}</span>
            {#if update.phase === "downloading" && percent !== null}<progress max="100" value={percent}></progress>{/if}
          </div>
        {/if}
        {#if update.phase === "failed" && update.error}
          <div class="update-line error" data-update-error role="alert">
            <span>{t("about.update_failed", { error: update.error })}</span>
            <button type="button" data-update-action="download-page" onclick={openDownloadPage}>{t("about.download_page")}</button>
          </div>
        {/if}
      {/if}
      {#if updateNotice}<p class="update-line error" role="alert">{updateNotice}</p>{/if}
      <div class="setting">
        <span class="setting-copy"><strong>{t("about.auto")}</strong><small>{t("about.auto_hint")} {lastCheckText}</small></span>
        <input class="switch" type="checkbox" role="switch" data-update-auto aria-label={t("about.auto")} checked={update.auto_check} disabled={disabled} onchange={(event) => { void saveAutoCheck(event.currentTarget.checked); }}>
        <button type="button" data-update-action="check" disabled={checkPending || update.checking || updating} onclick={checkNow}>{checkPending || update.checking ? t("common.checking") : t("about.check_now")}</button>
      </div>
      <div class="guide-feedback" data-save-row="about.update"><SaveMark state={saveState("about.update")} /></div>
    </div>
  {/if}

  <div class="card about-rows" data-project-links>
    <div class="setting">
      <span class="setting-copy"><strong>{t("about.website")}</strong><small>nianlai.top · {t("about.website_hint")}</small></span>
      <button type="button" data-project-link="site" onclick={() => { void openLink("site"); }}>{t("common.open")}</button>
    </div>
    <div class="setting">
      <span class="setting-copy"><strong>{t("about.source")}</strong><small>github.com/eiaao/nianlai · {t("about.source_hint")}</small></span>
      <button type="button" data-project-link="github" onclick={() => { void openLink("github"); }}>{t("common.open")}</button>
    </div>
    <div class="setting">
      <span class="setting-copy"><strong>{t("about.author_x")}</strong><small>x.com/aming_ai</small></span>
      <button type="button" data-project-link="author_x" onclick={() => { void openLink("author_x"); }}>{t("common.open")}</button>
    </div>
    {#if linkNotice}<p class="update-line error" role="alert">{linkNotice}</p>{/if}
  </div>

  <div class="card about-rows">
    {#if isMac}
      <div class="setting">
        <span class="setting-copy"><strong>{t("about.accessibility")}</strong><small>{accessibilityText}</small></span>
        <button type="button" onclick={() => { void ipc.macOpenAccessibilitySettings().catch(() => { accessibility = "manual"; }); }}>{t("feedback.open_settings")}</button>
      </div>
    {/if}
    <div class="setting">
      <span class="setting-copy"><strong>{t("about.version")} <span data-about-version>{version}</span></strong><small>{t("about.local_only")}</small></span>
    </div>
    <div class="setting directory-row">
      <span class="setting-copy"><strong>{t("about.data_folder")}</strong><small class="path" data-about-dir>{dataDir ?? (dataDirFailed ? t("about.data_folder_failed") : "…")}</small>{#if directoryError}<small class="error" role="alert">{directoryError}</small>{/if}</span>
      <button type="button" disabled={openingDirectory || dataDir === null} onclick={openDirectory}>{openingDirectory ? t("common.opening") : t("about.open_folder")}</button>
    </div>
    <div class="setting">
      <span class="setting-copy"><strong>{t("about.replay")}</strong><small>{inFirstRun ? t("about.guide_running") : t("about.replay_hint")}</small></span>
      <button type="button" data-guide-action="replay" disabled={actionDisabled} onclick={() => { void guideAction("replay"); }}>{actionPending === "replay" ? t("common.saving") : t("about.replay_action")}</button>
    </div>
    <div class="setting">
      <span class="setting-copy"><strong>{t("about.tips")}</strong><small>{inFirstRun ? t("about.guide_running") : t("about.tips_hint")}</small></span>
      <button type="button" data-guide-action="deal" disabled={actionDisabled} onclick={() => { void guideAction("deal"); }}>{actionPending === "deal" ? t("common.saving") : t("about.tips_action")}</button>
    </div>
    {#if openRecovery}
      <div class="setting" data-guide-open-recovery>
        <span class="setting-copy"><strong>{t("about.guide_not_open")}</strong><small class="error" role="alert">{t("about.guide_not_open_hint")}</small></span>
        <button type="button" data-guide-action="open" disabled={disabled || actionPending !== null || openRecovery.pending} onclick={() => { void retryGuideOpen(); }}>{openRecovery.pending || actionPending === "open" ? t("common.opening") : t("about.reopen_window")}</button>
      </div>
    {/if}
    <div class="guide-feedback" data-save-row="about.guide">
      <SaveMark state={saveState("about.guide")} />
      {#if actionNotice}<p class="notice" role="status">{actionNotice}</p>{/if}
    </div>
    <div class="setting">
      <span class="setting-copy"><strong>{t("about.licenses")}</strong><small>{t("about.licenses_hint")}</small></span>
      <button bind:this={licenseButton} type="button" class="link" onclick={viewLicenses}>{t("about.view_licenses")}</button>
    </div>
  </div>
</section>

{#if licenseOpen}
  <dialog bind:this={licenseDialog} data-license-dialog aria-labelledby="license-title"
    onclose={closedLicenses}
    oncancel={(event) => { event.preventDefault(); closeLicenses(); }}
    onkeydown={(event) => { if (event.key === "Escape") { event.preventDefault(); closeLicenses(); } }}>
    <div class="license-head"><h2 id="license-title">{t("about.licenses")}</h2><button type="button" onclick={closeLicenses}>{t("common.close")}</button></div>
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div class="license-scroll" role="region" aria-label={t("about.licenses")} tabindex="0" data-settings-scroll>
      {#if noticesError}
        <p class="error" role="alert">{noticesError}</p>
        <button type="button" onclick={() => { void loadNotices(); }}>{t("common.reload")}</button>
      {:else if !notices}
        <p>{t("common.reading")}</p>
      {:else}
        <section><h3>{t("about.license_own")}</h3><pre>{notices.nianlai}</pre></section>
        <section><h3>{t("about.license_third")}</h3><pre>{notices.third_party}</pre></section>
      {/if}
    </div>
  </dialog>
{/if}

<style>
  .about-page { gap: 20px; }
  .identity { display: grid; justify-items: center; gap: 4px; padding: 8px 0 0; text-align: center; }
  .identity img { width: 72px; height: 72px; margin-bottom: 4px; }
  .wordmark { font: 600 20px var(--font-display); letter-spacing: .08em; }
  .pinyin { color: var(--hand-ink-2); font-size: 12px; }
  .slogan { margin: 4px 0 0; font-size: 15px; }
  .gloss { display: flex; align-items: center; gap: 8px; margin: 4px 0 0; color: var(--hand-ink-2); font-size: 12px; }
  .gloss strong { width: 28px; height: 28px; display: grid; place-items: center; border-radius: 4px; background: var(--hand-seal); color: var(--hand-on-seal); font: 600 20px var(--font-display); }
  .about-rows, .update-card { overflow: hidden; }
  .muted { color: var(--hand-ink-2); font-weight: 400; }
  .update-actions { display: flex; flex: none; gap: 8px; }
  button.primary { border-color: var(--update); background: var(--update-bg); color: var(--update); font-weight: 600; }
  .update-notes { display: grid; gap: 12px; padding: 4px 16px 12px; border-bottom: 1px solid var(--hand-line); }
  .update-notes h3 { margin: 0 0 4px; font-size: 12px; color: var(--hand-ink-2); font-weight: 600; }
  .update-notes ul { margin: 0; padding-left: 18px; font-size: 13px; line-height: 1.7; }
  .update-line { display: flex; align-items: center; gap: 12px; margin: 0; padding: 10px 16px; border-bottom: 1px solid var(--hand-line); font-size: 12px; line-height: 1.6; color: var(--hand-ink-2); }
  .update-line.error { color: var(--state-critical); }
  .update-line.error span { flex: 1; }
  .update-line progress { flex: 1; max-width: 240px; height: 6px; accent-color: var(--update); }
  .setting { min-height: 64px; }
  .setting strong span { font-weight: 400; }
  .path { font-family: var(--font-mono); overflow-wrap: anywhere; user-select: text; }
  button { min-height: 32px; flex: none; padding: 4px 12px; border: 1px solid var(--hand-line-strong); border-radius: 4px; background: var(--hand-card-back); color: var(--hand-ink); font-size: 12px; }
  button.link { border-color: transparent; background: transparent; color: var(--hand-seal); text-decoration: underline; }
  button:disabled { opacity: .6; }
  .guide-feedback { padding: 0 16px; }
  .update-card .guide-feedback:empty { display: none; }
  .guide-feedback p { margin: 8px 0 12px; font-size: 12px; line-height: 1.6; }
  .error { color: var(--state-critical); }
  .notice { color: var(--hand-ink-2); }
  dialog { width: min(760px, calc(100vw - 64px)); height: min(600px, calc(100vh - 64px)); padding: 0; overflow: hidden; border: 1px solid var(--hand-line-strong); border-radius: 8px; background: var(--hand-paper); color: var(--hand-ink); box-shadow: var(--hand-lift); }
  dialog::backdrop { background: rgba(0, 0, 0, .42); }
  .license-head { height: 56px; display: flex; align-items: center; justify-content: space-between; gap: 16px; padding: 0 20px; border-bottom: 1px solid var(--hand-line); }
  .license-head h2 { margin: 0; }
  .license-scroll { height: calc(100% - 56px); overflow: auto; padding: 20px; }
  .license-scroll section + section { margin-top: 24px; padding-top: 20px; border-top: 1px solid var(--hand-line); }
  h3 { margin: 0 0 12px; font-size: 15px; }
  pre { margin: 0; color: var(--hand-ink); font: 12px/1.65 var(--font-mono); white-space: pre-wrap; overflow-wrap: anywhere; user-select: text; }
  @media (max-width: 720px) { .directory-row { align-items: flex-start; flex-direction: column; } }
</style>
