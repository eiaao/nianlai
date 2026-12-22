<script lang="ts">
  import { displayHotkey, isMac } from "../lib/platform";
  import { onDestroy, onMount, untrack } from "svelte";
  import { language as currentLanguage, t } from "../lib/i18n.svelte";
  import * as ipc from "../lib/ipc";
  import type {
    AppSettings, InteractionSettings, Placement, SettingsUpdate,
  } from "../lib/ipc";
  import type { MotionPreference, Preferences, ThemePreference } from "../lib/preferences";
  import HotkeyEditor from "./HotkeyEditor.svelte";
  import WinVRow from "./WinVRow.svelte";
  import SaveMark, { type SaveMarkState } from "./SaveMark.svelte";

  let { language, hotkey, winV, interaction, preferences, systemReduced, disabled, onsave, saveState, recordHotkey = false, hotkeyRequest, onRecordHotkeyConsumed = () => {} }: {
    language: string;
    hotkey: string;
    winV: boolean;
    interaction: InteractionSettings | null;
    preferences: Preferences;
    systemReduced: boolean;
    disabled: boolean;
    onsave: (key: string, update: SettingsUpdate, message: string) => Promise<AppSettings | null>;
    saveState: (key: string) => SaveMarkState;
    recordHotkey?: boolean;
    hotkeyRequest?: string;
    onRecordHotkeyConsumed?: () => void;
  } = $props();

  // 可选的语言和“跟随系统”现在实际是哪种；换了语言再读一次。
  let languages = $state.raw<ipc.Languages | null>(null);
  $effect(() => { void currentLanguage(); void ipc.getLanguage().then((value) => { languages = value; }).catch(() => {}); });

  let hotkeyEditor = $state<ReturnType<typeof HotkeyEditor>>();
  $effect(() => {
    const editor = hotkeyEditor;
    if (!recordHotkey || disabled || !editor) return;
    untrack(() => {
      void editor.startFromGuide(hotkeyRequest);
      onRecordHotkeyConsumed();
    });
  });

  const places = $derived<{ id: Placement; label: string; hint: string }[]>([
    { id: "caret", label: t("general.place_caret"), hint: t("general.place_caret_hint") },
    { id: "mouse", label: t("general.place_mouse"), hint: t("general.place_mouse_hint") },
    { id: "center", label: t("general.place_center"), hint: t("general.place_center_hint") },
  ]);
  const placement = $derived(interaction?.placement ?? "caret");
  const reduceMotion = $derived(preferences.motion === "none" || (preferences.followSystemMotion && systemReduced));
  const saveHotkey = (update: SettingsUpdate, message: string) => onsave("general.hotkey", update, message);
  const errorMessage = (value: unknown) => value instanceof Error ? value.message : typeof value === "string" ? value : t("err.generic");

  // 预览只持有自己的演示次数。设置改变会重播，但不写存储，也不调用任何面板命令。
  let demoCount = $state(0);
  let settingsSignature = "";
  export function demonstrate() {
    if (!disabled) demoCount += 1;
  }
  $effect(() => {
    const signature = JSON.stringify([
      hotkey, placement, preferences.theme, preferences.motion,
      preferences.followSystemMotion, systemReduced,
    ]);
    if (settingsSignature && settingsSignature !== signature) demonstrate();
    settingsSignature = signature;
  });

  // autostart 不属于 settings.json：初次进入、重进组件和窗口聚焦都直接读插件真实状态。
  const IDLE: SaveMarkState = { phase: "idle", message: "", error: "" };
  let autostart = $state(false);
  let autostartReady = $state(false);
  let autostartBusy = $state(false);
  let autostartMark = $state<SaveMarkState>(IDLE);
  let autostartRequest = 0;
  let autostartRefreshPending = false;
  let autostartTimer: ReturnType<typeof setTimeout> | undefined;

  function clearAutostartTimer() {
    if (autostartTimer !== undefined) clearTimeout(autostartTimer);
    autostartTimer = undefined;
  }
  function autostartSaved(actual: boolean) {
    clearAutostartTimer();
    autostartMark = { phase: "saved", message: actual ? t("general.autostart_on") : t("general.autostart_off"), error: "" };
    autostartTimer = setTimeout(() => { autostartMark = IDLE; }, 1500);
  }
  async function refreshAutostart() {
    if (autostartBusy) {
      // 保存途中的聚焦只登记；set/catch 的旧回读结束后，必须再读一次最新插件状态。
      autostartRefreshPending = true;
      return;
    }
    const request = ++autostartRequest;
    clearAutostartTimer();
    try {
      const actual = await ipc.getAutostart();
      if (request !== autostartRequest) return;
      autostart = actual;
      autostartReady = true;
      autostartMark = IDLE;
    } catch (failure) {
      if (request !== autostartRequest) return;
      autostartReady = true;
      autostartMark = { phase: "failed", message: "", error: errorMessage(failure) };
    }
  }
  async function changeAutostart(event: Event) {
    const control = event.currentTarget as HTMLInputElement;
    const requested = control.checked;
    control.checked = autostart;
    if (disabled || autostartBusy) return;
    const request = ++autostartRequest;
    autostartBusy = true;
    clearAutostartTimer();
    autostartMark = { phase: "saving", message: "", error: "" };
    try {
      const actual = await ipc.setAutostart(requested);
      if (request !== autostartRequest) return;
      autostart = actual;
      autostartReady = true;
      autostartSaved(actual);
    } catch (failure) {
      // 命令失败不带来源不明的布尔值；再读一次，能读到就展示外部实际状态，错误标记仍保留。
      try {
        const actual = await ipc.getAutostart();
        if (request === autostartRequest) { autostart = actual; autostartReady = true; }
      } catch { /* 保留请求前的状态，绝不能按请求值勾选。 */ }
      if (request === autostartRequest) {
        autostartMark = { phase: "failed", message: "", error: errorMessage(failure) };
      }
    } finally {
      if (request === autostartRequest) {
        autostartBusy = false;
        if (autostartRefreshPending) {
          autostartRefreshPending = false;
          void refreshAutostart();
        }
      }
    }
  }
  onMount(() => {
    void refreshAutostart();
    const onFocus = () => { void refreshAutostart(); };
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  });
  onDestroy(() => { autostartRequest += 1; clearAutostartTimer(); });
</script>

<section class="page general-page" aria-label={t("settings.general")}>
  <!-- 放在第一屏最上面：看不懂当前语言的人也能一眼找到。 -->
  <div class="card">
    <label class="setting" data-save-row="general.language"><span class="setting-copy"><strong>{t("general.language")}</strong><small>{t("general.language_hint")}</small></span><SaveMark state={saveState("general.language")} /><select data-setting="language" aria-label={t("general.language")} value={language} {disabled} onchange={(event) => onsave("general.language", { language: event.currentTarget.value }, t("common.saved"))}><option value="auto">{t("general.system")}{languages && language === "auto" ? ` (${languages.choices.find((choice) => choice.tag === languages!.current)?.name})` : ""}</option>{#each languages?.choices ?? [] as choice (choice.tag)}<option value={choice.tag} lang={choice.tag}>{choice.name}</option>{/each}</select></label>
  </div>

  <div
    class="mini-preview"
    data-mini-preview
    data-placement={placement}
    data-theme={preferences.theme}
    data-motion={preferences.motion}
    data-reduced-motion={reduceMotion ? "true" : "false"}
    data-demo-count={demoCount}
    data-demo-state={demoCount ? "open" : "idle"}
    aria-label={t("general.preview")}
  >
    <div class="mini-screen" aria-hidden="true">
      <div class="mini-document"><i></i><i></i><i></i><i></i></div>
      {#if placement === "caret"}<span class="mini-caret"></span>{:else if placement === "mouse"}<span class="mini-mouse">↖</span>{/if}
      {#key demoCount}
        <div class:open={demoCount > 0} class="mini-hand">
          {#each [0, 1, 2, 3, 4] as index}
            <span class="mini-card" class:selected={index === 0} style={`--delay:${index * 40}ms`}><b>{index + 1}</b><i></i></span>
          {/each}
        </div>
      {/key}
    </div>
    <div class="preview-caption">
      <span>{t("general.current_hotkey")} <kbd>{displayHotkey(hotkey.trim() || "Ctrl+`")}</kbd> · {t("general.demo_hint")}</span>
      <button type="button" data-action="demonstrate" disabled={disabled} onclick={demonstrate}>{t("general.demo")}</button>
    </div>
  </div>

  <div class="group">
    <span class="group-title">{t("general.group_open")}</span>
    <div data-setting="hotkey" data-save-row="general.hotkey">
      <HotkeyEditor bind:this={hotkeyEditor} {hotkey} {disabled} onsave={saveHotkey} saveState={saveState("general.hotkey")} />
    </div>
    {#if !isMac}
      <WinVRow enabled={winV} {disabled} onsave={(update, message) => onsave("general.win-v", update, message)} saveState={saveState("general.win-v")} />
    {/if}
    <div class="card setting placement-row" data-save-row="general.placement">
      <span class="setting-copy"><strong>{t("general.placement")}</strong><small>{t("general.place_caret_hint")}</small></span>
      <SaveMark state={saveState("general.placement")} />
      <div class="placement-options" data-setting="placement" role="radiogroup" aria-label={t("general.placement")}>
        {#each places as place (place.id)}
          <button type="button" role="radio" data-value={place.id} aria-checked={placement === place.id} title={place.hint} disabled={disabled || !interaction}
            onclick={() => onsave("general.placement", { interaction: { placement: place.id } }, t("general.placement_saved", { place: place.label }))}>{place.label}</button>
        {/each}
      </div>
    </div>
  </div>

  <div class="group">
    <span class="group-title">{t("general.group_look")}</span>
    <div class="card">
      <label class="setting" data-save-row="general.theme"><span class="setting-copy"><strong>{t("general.theme")}</strong><small>{t("general.theme_hint")}</small></span><SaveMark state={saveState("general.theme")} /><select data-setting="theme" aria-label={t("general.theme")} value={preferences.theme} disabled={disabled} onchange={(event) => onsave("general.theme", { theme: event.currentTarget.value as ThemePreference }, t("general.theme_saved"))}><option value="light">{t("general.light")}</option><option value="dark">{t("general.dark")}</option><option value="system">{t("general.system")}</option></select></label>
      <label class="setting" data-save-row="general.motion"><span class="setting-copy"><strong>{t("general.motion")}</strong><small>{t("general.motion_hint")}</small></span><SaveMark state={saveState("general.motion")} /><select data-setting="motion" aria-label={t("general.motion")} value={preferences.motion} disabled={disabled} onchange={(event) => onsave("general.motion", { feedback: { motion: event.currentTarget.value as MotionPreference } }, t("general.motion_saved"))}><option value="spring">{t("general.motion_full")}</option><option value="soft">{t("general.motion_soft")}</option><option value="none">{t("common.off")}</option></select></label>
      <label class="setting" data-save-row="general.follow-system"><span class="setting-copy"><strong>{t("general.follow_system")}</strong><small>{t("general.follow_system_hint")} {systemReduced ? t("general.system_reduced") : ""}</small></span><SaveMark state={saveState("general.follow-system")} /><input class="switch" data-setting="follow-system" aria-label={t("general.follow_system")} type="checkbox" role="switch" checked={preferences.followSystemMotion} disabled={disabled} onchange={(event) => onsave("general.follow-system", { feedback: { follow_system: event.currentTarget.checked } }, event.currentTarget.checked ? t("general.follow_on") : t("general.follow_off"))}></label>
      <label class="setting" data-save-row="general.autostart"><span class="setting-copy"><strong>{t("tray.autostart")}</strong><small>{isMac ? t("general.autostart_hint_mac") : t("general.autostart_hint")}</small></span><SaveMark state={autostartMark} /><input class="switch" data-setting="autostart" aria-label={t("tray.autostart")} type="checkbox" role="switch" checked={autostart} disabled={disabled || autostartBusy || !autostartReady} onchange={changeAutostart}></label>
    </div>
  </div>
</section>

<style>
  .mini-preview { overflow: hidden; border: 1px solid var(--hand-line-strong); border-radius: 8px; background: var(--hand-card-back); }
  .mini-screen { position: relative; height: 184px; overflow: hidden; background: var(--hand-paper); }
  .mini-document { position: absolute; inset: 20px 24px; border: 1px solid var(--hand-line); border-radius: 4px; background: var(--hand-card); }
  .mini-document i { position: absolute; left: 24px; height: 4px; border-radius: 2px; background: var(--hand-line-strong); }
  .mini-document i:nth-child(1) { top: 24px; width: 112px; }
  .mini-document i:nth-child(2) { top: 44px; width: 192px; }
  .mini-document i:nth-child(3) { top: 64px; width: 88px; }
  .mini-document i:nth-child(4) { top: 104px; width: 152px; opacity: .45; }
  .mini-caret { position: absolute; left: 39%; top: 56px; width: 2px; height: 20px; background: var(--hand-ink); }
  .mini-mouse { position: absolute; right: 20%; top: 40px; color: var(--hand-ink); font-size: 20px; }
  .mini-hand { position: absolute; left: 50%; top: 42px; width: 120px; display: grid; gap: 3px; padding: 5px; transform: translateX(-50%); border-radius: 6px; background: var(--hand-paper); box-shadow: var(--hand-pop); }
  .mini-preview[data-placement="caret"] .mini-hand { left: 40%; top: 80px; transform: none; }
  .mini-preview[data-placement="mouse"] .mini-hand { left: 74%; top: 60px; }
  .mini-preview[data-placement="center"] .mini-hand { left: 50%; top: 42px; }
  .mini-card { height: 15px; display: flex; align-items: center; gap: 6px; padding: 0 6px; border: 1px solid var(--hand-line); border-radius: 3px; background: var(--hand-card); opacity: 1; }
  .mini-card.selected { border-color: var(--hand-seal); }
  .mini-card b { color: var(--hand-ink-2); font: 600 12px/1 var(--font-mono); }
  .mini-card.selected b { color: var(--hand-seal); }
  .mini-card i { display: block; flex: 1; height: 4px; border-radius: 2px; background: var(--hand-line-strong); }
  .mini-card:nth-child(2n) i { flex: none; width: 56%; }
  .mini-hand.open { animation: mini-open 200ms ease-out both; }
  .mini-hand.open .mini-card { animation: mini-row 260ms cubic-bezier(.2, .8, .2, 1) var(--delay) both; }
  .mini-preview[data-motion="soft"] .mini-hand.open .mini-card { animation-duration: 200ms; animation-timing-function: ease-out; }
  .mini-preview[data-reduced-motion="true"] .mini-hand.open, .mini-preview[data-reduced-motion="true"] .mini-hand.open .mini-card { animation: none; }
  @keyframes mini-open { from { opacity: 0; } to { opacity: 1; } }
  @keyframes mini-row { from { opacity: 0; translate: 0 -6px; } to { opacity: 1; translate: none; } }
  .preview-caption { display: flex; align-items: center; justify-content: space-between; gap: 16px; padding: 12px 16px; color: var(--hand-ink-2); font-size: 12px; line-height: 1.6; }
  .preview-caption kbd { color: var(--hand-ink); font: 600 12px var(--font-mono); }
  .preview-caption button, .placement-options button { min-height: 32px; padding: 4px 12px; border: 1px solid var(--hand-line-strong); border-radius: 4px; background: var(--hand-card); color: var(--hand-ink); font-size: 12px; }
  .preview-caption button { flex: none; }
  .preview-caption button:hover:not(:disabled), .placement-options button:hover:not(:disabled) { border-color: var(--hand-seal); }
  .placement-row { flex-wrap: wrap; }
  .placement-options { display: flex; flex: none; gap: 4px; }
  .placement-options button[aria-checked="true"] { border-color: var(--hand-seal); background: var(--hand-card-back); color: var(--hand-seal); font-weight: 600; }
  @media (max-width: 720px) {
    .preview-caption { align-items: flex-start; flex-direction: column; gap: 8px; }
    .placement-options { width: 100%; }
    .placement-options button { flex: 1; }
  }
  @media (forced-colors: active) {
    .mini-preview, .mini-document, .mini-card, .preview-caption button, .placement-options button { border-color: CanvasText; }
    .placement-options button[aria-checked="true"] { outline: 2px solid Highlight; outline-offset: -4px; }
  }
</style>
