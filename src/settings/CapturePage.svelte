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
  const rulesOn = $derived((status?.rules ?? []).filter(ruleEnabled).length);
  const types = $derived<{ key: "text" | "rich_text" | "images" | "files"; label: string; hint: string; on: boolean; off?: boolean }[]>([
    { key: "text", label: t("kind.short"), hint: t("capture.text_hint"), on: capture?.text ?? true },
    // 不记文字时，带格式的文字也跟着不记。
    { key: "rich_text", label: t("kind.formatted"), hint: t("capture.rich_hint"), on: (capture?.text ?? true) && (capture?.rich_text ?? true), off: !(capture?.text ?? true) },
    { key: "images", label: t("type.image"), hint: t("capture.image_hint"), on: capture?.images ?? true },
    { key: "files", label: t("type.files"), hint: t("file.path_only"), on: capture?.files ?? true },
  ]);
  function setType(key: "text" | "rich_text" | "images" | "files", value: boolean, label: string) {
    return onsave({ capture: { [key]: value } }, value ? t("capture.type_on", { type: label }) : t("capture.type_off", { type: label }));
  }
</script>

<section class="page" aria-label={t("settings.privacy")}>
  <div class="group">
    <h2 class="group-title">{t("capture.now")}</h2>
    <div class="card">
      <label class="setting">
        <span class="setting-copy"><strong>{t("tray.pause")}</strong><small>{isMac ? t("capture.pause_hint_mac") : t("capture.pause_hint")}</small></span>
        <input class="switch" type="checkbox" role="switch" checked={status?.paused ?? false} disabled={!status} onchange={(event) => setPaused(event.currentTarget.checked, event.currentTarget)}>
      </label>
      <label class="setting">
        <span class="setting-copy"><strong>{t("tray.ignore_next")}</strong><small>{t("capture.skip_hint")}</small></span>
        <input class="switch" type="checkbox" role="switch" checked={status?.ignore_next ?? false} disabled={!status} onchange={(event) => setIgnoreNext(event.currentTarget.checked, event.currentTarget)}>
      </label>
    </div>
    {#if stateError}<p class="state-error" role="alert">{stateError}</p>{/if}
  </div>

  <div class="group">
    <h2 class="group-title">{t("capture.types")}</h2>
    <div class="card">
      <div class="types">
        {#each types as type (type.key)}
          <label class="setting" title={type.hint}>
            <span class="setting-copy"><strong>{type.label}</strong></span>
            <input class="switch" type="checkbox" role="switch" checked={type.on} disabled={off || type.off} onchange={(event) => setType(type.key, event.currentTarget.checked, type.label)}>
          </label>
        {/each}
      </div>
      <label class="setting">
        <span class="setting-copy"><strong>{t("capture.max_text")}</strong><small>{t("capture.max_text_hint")}</small></span>
        <select value={String(capture?.max_text_kb ?? 2048)} disabled={off || !(capture?.text ?? true)} onchange={(event) => onsave({ capture: { max_text_kb: Number(event.currentTarget.value) } }, t("capture.max_text_saved"))}>
          <option value="64">64 KB</option><option value="256">256 KB</option><option value="1024">1 MB</option><option value="2048">2 MB {t("common.default_mark")}</option>
        </select>
      </label>
    </div>
  </div>

  <div class="group">
    <h2 class="group-title">{t("capture.skip_group")}</h2>
    <div class="card">
      <div class="setting apps">
        <span class="setting-copy"><strong>{t("capture.apps")}</strong><small>{!status || !capture ? t("common.reading") : missingDefaults.length ? t("capture.apps_partial") : t("capture.apps_all")}</small></span>
        {#if missingDefaults.length}
          <button type="button" class="btn link" disabled={off} onclick={() => saveApps([...excluded, ...missingDefaults], t("capture.defaults_restored"))}>{t("capture.restore_defaults")}</button>
        {/if}
        <ul class="chips" aria-label={t("capture.apps_list")}>
          {#each excluded as app (app)}
            <li><span>{app}</span><button type="button" aria-label={t("capture.remove", { name: app })} disabled={off} onclick={() => saveApps(excluded.filter((name) => name !== app), t("capture.removed", { name: app }))}>×</button></li>
          {:else}
            <li class="empty">{t("capture.apps_empty")}</li>
          {/each}
        </ul>
        <form class="add" onsubmit={(event) => { event.preventDefault(); void addApp(draft); }}>
          <input type="text" aria-label={t("capture.add")} placeholder={isMac ? t("capture.placeholder_mac") : t("capture.placeholder")} bind:value={draft} disabled={off} spellcheck="false" autocomplete="off">
          <button type="submit" class="btn" disabled={off || !draft.trim()}>{t("capture.add")}</button>
        </form>
        {#if draftError}<p class="error" role="alert">{draftError}</p>{/if}
        {#if suggestions.length}
          <div class="suggest"><small>{t("capture.recent_apps")}</small>
            {#each suggestions as app (app)}<button type="button" disabled={off} onclick={() => addApp(app)}>+ {app}</button>{/each}
          </div>
        {/if}
      </div>

      <details class="rules">
        <summary class="setting">
          <span class="setting-copy"><strong>{t("capture.sensitive")}</strong><small>{t("capture.sensitive_note")}</small></span>
          {#if status && capture}<span class="setting-count">{t("capture.rules_on", { on: rulesOn, total: status.rules.length })}</span>{/if}
        </summary>
        {#each status?.rules ?? [] as rule (rule.id)}
          <label class="setting">
            <span class="setting-copy"><strong>{tryText(`rules.${rule.id}`, rule.id)}</strong><small class="masked">{tryText(`rules.${rule.id}.example`, "")}</small></span>
            <input class="switch" type="checkbox" role="switch" checked={ruleEnabled(rule)} disabled={off} onchange={(event) => toggleRule(rule, event.currentTarget.checked)}>
          </label>
        {/each}
      </details>

      <label class="setting">
        <span class="setting-copy"><strong>{t("capture.transient")}</strong><small>{t("capture.transient_hint")}</small></span>
        <input class="switch" type="checkbox" role="switch" checked={capture?.transient ?? true} disabled={off} onchange={(event) => onsave({ capture: { transient: event.currentTarget.checked } }, event.currentTarget.checked ? t("capture.transient_on") : t("capture.transient_off"))}>
      </label>
      {#if capture?.transient ?? true}
        <label class="setting">
          <span class="setting-copy"><strong>{t("capture.wait")}</strong><small>{t("capture.wait_hint")}</small></span>
          <select value={String(capture?.transient_ms ?? 1000)} disabled={off} onchange={(event) => onsave({ capture: { transient_ms: Number(event.currentTarget.value) } }, t("capture.wait_saved"))}>
            {#each [500, 1000, 1500, 2000] as ms}<option value={String(ms)}>{t("capture.seconds", { n: ms / 1000 })}{ms === 1000 ? ` ${t("common.default_mark")}` : ""}</option>{/each}
          </select>
        </label>
      {/if}
    </div>
  </div>

  <p class="footnote">{t("capture.intro")}</p>
</section>

<style>
  .state-error, .error { margin: 0 2px; color: var(--state-critical); font-size: 12px; line-height: 1.6; }
  /* 四种类型排成一行，放不下就两行。 */
  .types { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 1px; border-bottom: 1px solid var(--hand-line); background: var(--hand-line); }
  .types .setting { flex-wrap: nowrap; gap: 8px; border-bottom: 0; background: var(--hand-card); }
  .types .setting:hover { background: color-mix(in srgb, var(--hand-card-back) 30%, var(--hand-card)); }
  .types .setting-copy { flex-basis: 0; }
  .chips { display: flex; flex: 1 0 100%; flex-wrap: wrap; gap: 6px; margin: 0; padding: 0; list-style: none; }
  .chips li { min-height: 26px; display: inline-flex; align-items: center; gap: 4px; padding: 0 3px 0 10px; border-radius: 13px; background: var(--hand-card-back); font-size: 12px; }
  .chips li.empty { padding-right: 10px; background: none; padding-left: 0; color: var(--hand-ink-3); }
  .chips button { width: 20px; height: 20px; padding: 0; border: 0; border-radius: 50%; background: transparent; color: var(--hand-ink-3); line-height: 1; }
  .chips button:hover:not(:disabled) { background: var(--hand-card); color: var(--state-critical); }
  .add { display: flex; flex: 1 0 100%; flex-wrap: wrap; gap: 8px; }
  .add input { min-width: 180px; max-width: 300px; height: 32px; flex: 1; padding: 0 10px; border: 1px solid var(--hand-line-strong); border-radius: 6px; background: var(--hand-paper); font-size: 13px; }
  .error { flex: 1 0 100%; }
  .suggest { display: flex; flex: 1 0 100%; flex-wrap: wrap; align-items: center; gap: 6px; }
  .suggest small { color: var(--hand-ink-3); font-size: 12px; }
  .suggest button { min-height: 26px; padding: 0 10px; border: 1px dashed var(--hand-line-strong); border-radius: 13px; background: transparent; font-size: 12px; }
  .suggest button:hover:not(:disabled) { background: var(--hand-card-back); }
  .chips button:disabled, .suggest button:disabled, input:disabled { opacity: .6; }
  .rules { border-bottom: 1px solid var(--hand-line); }
  .rules > label.setting { min-height: 44px; background: color-mix(in srgb, var(--hand-card-back) 28%, transparent); }
  .rules > label.setting:hover { background: color-mix(in srgb, var(--hand-card-back) 50%, transparent); }
  .masked { user-select: text; }
  @media (max-width: 860px) { .types { grid-template-columns: repeat(2, minmax(0, 1fr)); } }
</style>
