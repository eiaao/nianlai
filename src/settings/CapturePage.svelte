<script lang="ts">
  // 暂停和“下一次复制不记”只改运行状态；其余规则仍按原有设置字段保存。
  import { onMount } from "svelte";
  import { t, tryText } from "../lib/i18n.svelte";
  import * as ipc from "../lib/ipc";
  import { isMac } from "../lib/platform";
  import type { AppSettings, CaptureSettings, CaptureState, SensitiveRule, SettingsUpdate } from "../lib/ipc";
  import { message } from "./format";

  let { capture, disabled, onsave }: {
    capture: CaptureSettings | null;
    disabled: boolean;
    onsave: (update: SettingsUpdate, message: string) => Promise<AppSettings | null>;
  } = $props();

  let status = $state<CaptureState | null>(null);
  let recentApps = $state<Pick<ipc.HistoryItem, "source" | "source_name">[]>([]);
  let draft = $state("");
  let draftError = $state("");
  let stateError = $state("");

  const off = $derived(!capture || disabled);
  const excluded = $derived(capture?.excluded_apps ?? []);
  const missingDefaults = $derived(status?.default_excluded_apps.filter((app) => !excluded.some((name) => same(name, app))) ?? []);
  const suggestions = $derived([...new Set(recentApps
    .filter(({ source, source_name }) => !excluded.some((name) => same(name, source)
      || (isMac && !!source_name && same(name, source_name))))
    .map(({ source }) => source))].slice(0, 8));

  function same(a: string, b: string) { return a.toLowerCase() === b.toLowerCase(); }

  onMount(() => {
    let unlisten: (() => void) | undefined;
    let disposed = false;
    void (async () => {
      try {
        const value = await ipc.getCaptureState();
        if (!disposed) status = value;
      } catch {
        if (!disposed) stateError = t("capture.state_failed");
      }
      try {
        const history = await ipc.getHistory();
        if (!disposed) recentApps = history.items.filter(({ source }) => isMac
          ? !!source && !same(source, "app.nianlai") : /\.exe$/i.test(source));
      } catch {
        if (!disposed) recentApps = [];
      }
      try {
        const stop = await ipc.onCaptureChanged((payload) => {
          if (status) status = { ...status, ...payload };
        });
        if (disposed) stop(); else unlisten = stop;
      } catch (value) {
        if (!disposed) stateError = t("capture.listen_failed", { error: message(value) });
      }
    })();
    return () => { disposed = true; unlisten?.(); };
  });

  async function setPaused(paused: boolean, input: HTMLInputElement) {
    stateError = "";
    try {
      await ipc.setCapturePaused(paused);
      if (status) status = { ...status, paused };
    } catch (value) {
      input.checked = status?.paused ?? false;
      stateError = t("capture.pause_failed", { error: message(value) });
    }
  }
  async function setIgnoreNext(ignore: boolean, input: HTMLInputElement) {
    stateError = "";
    try {
      await ipc.setIgnoreNext(ignore);
      if (status) status = { ...status, ignore_next: ignore };
    } catch (value) {
      input.checked = status?.ignore_next ?? false;
      stateError = t("capture.skip_failed", { error: message(value) });
    }
  }

  function saveApps(apps: string[], text: string) {
    return onsave({ capture: { excluded_apps: apps } }, text);
  }
  async function addApp(name: string) {
    const value = name.trim();
    draftError = "";
    if (!value) return;
    if (/[\\/]/.test(value)) { draftError = isMac ? t("capture.only_name_mac") : t("capture.only_name"); return; }
    if (excluded.some((app) => same(app, value))) { draftError = t("capture.already", { name: value }); return; }
    if (await saveApps([...excluded, value], t("capture.excluded", { name: value }))) draft = "";
  }
  // 默认开的规则关掉时记进 sensitive_off，默认关的规则（身份证号、银行卡号）打开时记进 sensitive_on。
  function ruleEnabled(rule: SensitiveRule) {
    return rule.default_on ? !(capture?.sensitive_off ?? []).includes(rule.id) : (capture?.sensitive_on ?? []).includes(rule.id);
  }
  function toggleRule(rule: SensitiveRule, enabled: boolean) {
    const key = rule.default_on ? "sensitive_off" : "sensitive_on";
    const current = capture?.[key] ?? [];
    const listed = rule.default_on ? !enabled : enabled;
    const next = listed ? [...current.filter((id) => id !== rule.id), rule.id] : current.filter((id) => id !== rule.id);
    return onsave({ capture: { [key]: next } }, enabled ? t("capture.rule_on") : t("capture.rule_off"));
  }
  function setType(key: "text" | "rich_text" | "images" | "files", value: boolean, label: string) {
    return onsave({ capture: { [key]: value } }, value ? t("capture.type_on", { type: label }) : t("capture.type_off", { type: label }));
  }
</script>

<section class="page">
  <div><h2>{t("settings.privacy")}</h2><p class="page-intro">{t("capture.intro")}</p></div>

  <div class="state-grid">
    <label class="setting state-card">
      <span class="setting-copy"><strong>{t("tray.pause")}</strong><small>{isMac ? t("capture.pause_hint_mac") : t("capture.pause_hint")}</small></span>
      <input class="switch" type="checkbox" role="switch" checked={status?.paused ?? false} disabled={!status} onchange={(event) => setPaused(event.currentTarget.checked, event.currentTarget)}>
    </label>
    <label class="setting state-card">
      <span class="setting-copy"><strong>{t("tray.ignore_next")}</strong><small>{t("capture.skip_hint")}</small></span>
      <input class="switch" type="checkbox" role="switch" checked={status?.ignore_next ?? false} disabled={!status} onchange={(event) => setIgnoreNext(event.currentTarget.checked, event.currentTarget)}>
    </label>
  </div>
  {#if stateError}<p class="state-error" role="alert">{stateError}</p>{/if}

  <div class="group"><span class="group-title split">{t("capture.apps")}<em>{!status || !capture ? t("common.reading") : missingDefaults.length ? t("capture.apps_partial") : t("capture.apps_all")}</em></span><div class="card">
    <div class="setting column">
      <span class="setting-copy"><strong>{t("capture.apps_title")}</strong><small>{isMac ? t("capture.apps_hint_mac") : t("capture.apps_hint")}</small></span>
      <ul class="chips" aria-label={t("capture.apps_list")}>
        {#each excluded as app (app)}
          <li><span>{app}</span><button type="button" aria-label={t("capture.remove", { name: app })} disabled={off} onclick={() => saveApps(excluded.filter((name) => name !== app), t("capture.removed", { name: app }))}>×</button></li>
        {:else}
          <li class="empty">{t("capture.apps_empty")}</li>
        {/each}
      </ul>
      <form class="add" onsubmit={(event) => { event.preventDefault(); void addApp(draft); }}>
        <input type="text" aria-label={t("capture.add")} placeholder={isMac ? t("capture.placeholder_mac") : t("capture.placeholder")} bind:value={draft} disabled={off} spellcheck="false" autocomplete="off">
        <button type="submit" disabled={off || !draft.trim()}>{t("capture.add")}</button>
        {#if missingDefaults.length}
          <button type="button" class="link" disabled={off} onclick={() => saveApps([...excluded, ...missingDefaults], t("capture.defaults_restored"))}>{t("capture.restore_defaults")}</button>
        {/if}
      </form>
      {#if draftError}<p class="note error" role="alert">{draftError}</p>{/if}
      {#if suggestions.length}
        <div class="suggest"><small>{t("capture.recent_apps")}</small>
          {#each suggestions as app (app)}<button type="button" disabled={off} onclick={() => addApp(app)}>+ {app}</button>{/each}
        </div>
      {/if}
    </div>
  </div></div>

  <div class="group"><span class="group-title split">{t("capture.sensitive")}<em>{t("capture.sensitive_summary")}</em></span><div class="card">
    <p class="note">{t("capture.sensitive_note")}</p>
    <div class="rules">
      {#each status?.rules ?? [] as rule (rule.id)}
        <label class="setting compact">
          <span class="setting-copy"><strong>{tryText(`rules.${rule.id}`, rule.id)}</strong><small class="masked">{tryText(`rules.${rule.id}.example`, "")}</small></span>
          <input class="switch" type="checkbox" role="switch" checked={ruleEnabled(rule)} disabled={off} onchange={(event) => toggleRule(rule, event.currentTarget.checked)}>
        </label>
      {/each}
    </div>
  </div></div>

  <div class="group"><span class="group-title">{t("capture.types")}</span><div class="card types">
    <label class="setting compact">
      <span class="setting-copy"><strong>{t("kind.short")}</strong><small>{t("capture.text_hint")}</small></span>
      <input class="switch" type="checkbox" role="switch" checked={capture?.text ?? true} disabled={off} onchange={(event) => setType("text", event.currentTarget.checked, t("kind.short"))}>
    </label>
    <label class="setting compact">
      <span class="setting-copy"><strong>{t("kind.formatted")}</strong><small>{t("capture.rich_hint")}</small></span>
      <input class="switch" type="checkbox" role="switch" checked={(capture?.text ?? true) && (capture?.rich_text ?? true)} disabled={off || !(capture?.text ?? true)} onchange={(event) => setType("rich_text", event.currentTarget.checked, t("kind.formatted"))}>
    </label>
    <label class="setting compact">
      <span class="setting-copy"><strong>{t("type.image")}</strong><small>{t("capture.image_hint")}</small></span>
      <input class="switch" type="checkbox" role="switch" checked={capture?.images ?? true} disabled={off} onchange={(event) => setType("images", event.currentTarget.checked, t("type.image"))}>
    </label>
    <label class="setting compact">
      <span class="setting-copy"><strong>{t("type.files")}</strong><small>{t("file.path_only")}</small></span>
      <input class="switch" type="checkbox" role="switch" checked={capture?.files ?? true} disabled={off} onchange={(event) => setType("files", event.currentTarget.checked, t("type.files"))}>
    </label>
  </div></div>

  <details class="capture-more">
    <summary>{t("capture.more")}</summary>
    <div class="more-body">
      <p>{t("capture.more_body")}</p>
      <div class="card">
        <label class="setting compact">
          <span class="setting-copy"><strong>{t("capture.max_text")}</strong><small>{t("capture.max_text_hint")}</small></span>
          <select value={String(capture?.max_text_kb ?? 2048)} disabled={off || !(capture?.text ?? true)} onchange={(event) => onsave({ capture: { max_text_kb: Number(event.currentTarget.value) } }, t("capture.max_text_saved"))}>
            <option value="64">64 KB</option><option value="256">256 KB</option><option value="1024">1 MB</option><option value="2048">2 MB {t("common.default_mark")}</option>
          </select>
        </label>
        <label class="setting">
          <span class="setting-copy"><strong>{t("capture.transient")}</strong><small>{t("capture.transient_hint")}</small></span>
          <input class="switch" type="checkbox" role="switch" checked={capture?.transient ?? true} disabled={off} onchange={(event) => onsave({ capture: { transient: event.currentTarget.checked } }, event.currentTarget.checked ? t("capture.transient_on") : t("capture.transient_off"))}>
        </label>
        <label class="setting compact">
          <span class="setting-copy"><strong>{t("capture.wait")}</strong><small>{t("capture.wait_hint")}</small></span>
          <select value={String(capture?.transient_ms ?? 1000)} disabled={off || !(capture?.transient ?? true)} onchange={(event) => onsave({ capture: { transient_ms: Number(event.currentTarget.value) } }, t("capture.wait_saved"))}>
            {#each [500, 1000, 1500, 2000] as ms}<option value={String(ms)}>{t("capture.seconds", { n: ms / 1000 })}{ms === 1000 ? ` ${t("common.default_mark")}` : ""}</option>{/each}
          </select>
        </label>
      </div>
    </div>
  </details>
</section>

<style>
  .state-grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 12px; }
  .state-card { border: 1px solid var(--hand-line-strong); border-radius: 4px; background: var(--hand-card); }
  .state-error { margin: -12px 0 0; color: var(--state-critical); font-size: 12px; }
  .split { display: flex; justify-content: space-between; gap: 12px; }
  .split em { font-style: normal; font-weight: 400; letter-spacing: 0; }
  .setting.compact { min-height: 56px; padding-top: 12px; padding-bottom: 12px; }
  .setting.column { flex-direction: column; align-items: stretch; gap: 12px; }
  .note { margin: 0; padding: 12px 16px; border-bottom: 1px solid var(--hand-line); color: var(--hand-ink-2); font-size: 12px; line-height: 1.6; }
  .setting .note { padding: 0; border: 0; }
  .note.error { color: var(--state-critical); }
  .chips { display: flex; flex-wrap: wrap; gap: 8px; margin: 0; padding: 4px 0; list-style: none; }
  .chips li { display: inline-flex; align-items: center; gap: 4px; padding: 4px 4px 4px 12px; border: 1px solid var(--hand-line-strong); border-radius: 4px; background: var(--hand-card-back); box-shadow: var(--hand-row-shadow); font: 12px var(--font-mono); transform: rotate(-1deg); }
  .chips li:nth-child(even) { transform: rotate(1deg); }
  .chips li.empty { padding-right: 12px; color: var(--hand-ink-2); font-family: var(--font-ui); transform: none; }
  .chips button { width: 24px; height: 24px; border: 0; background: transparent; color: var(--hand-ink-2); }
  .chips button:hover:not(:disabled) { color: var(--state-critical); }
  .add { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
  .add input { min-width: 220px; flex: 1; min-height: 32px; padding: 4px 8px; border: 1px solid var(--hand-line-strong); border-radius: 4px; background: var(--hand-card); font-size: 12px; }
  .add button, .suggest button { min-height: 32px; padding: 4px 12px; border: 1px solid var(--hand-line-strong); border-radius: 4px; background: var(--hand-card-back); font-size: 12px; }
  .add button.link { border: 0; background: transparent; color: var(--hand-seal); text-decoration: underline; }
  .suggest { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
  .suggest small { color: var(--hand-ink-2); font-size: 12px; }
  .suggest button { font-family: var(--font-mono); }
  button:disabled, input:disabled { opacity: .6; }
  .rules { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .rules .setting:nth-child(odd) { border-right: 1px solid var(--hand-line); }
  .masked { font-family: var(--font-mono); user-select: text; }
  .types { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .types .setting:nth-child(odd) { border-right: 1px solid var(--hand-line); }
  .capture-more { border: 1px solid var(--hand-line-strong); border-radius: 4px; background: var(--hand-card-back); }
  .capture-more summary { min-height: 44px; display: flex; align-items: center; padding: 8px 16px; cursor: pointer; color: var(--hand-ink); font-size: 13px; font-weight: 600; }
  .more-body { display: grid; gap: 12px; padding: 0 16px 16px; }
  .more-body > p { margin: 0; color: var(--hand-ink-2); font-size: 12px; line-height: 1.7; }
  .more-body .card { background: var(--hand-card); }
  @media (max-width: 800px) { .state-grid, .rules, .types { grid-template-columns: 1fr; } .rules .setting:nth-child(odd), .types .setting:nth-child(odd) { border-right: 0; } }
  @media (max-width: 720px) {
    .setting:not(.column) { align-items: flex-start; flex-direction: column; gap: 8px; }
    select { width: 100%; }
    .split { flex-direction: column; gap: 4px; }
  }
</style>
