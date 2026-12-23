<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { language as currentLanguage, t } from "../lib/i18n.svelte";
  import * as ipc from "../lib/ipc";
  import type { AppSettings, SettingsUpdate } from "../lib/ipc";
  import type { MotionPreference, Preferences, ThemePreference } from "../lib/preferences";
  import SaveMark, { type SaveMarkState } from "./SaveMark.svelte";
  import Segmented from "./Segmented.svelte";

  let { language, preferences, systemReduced, disabled, onsave, saveState, onautostart }: {
    language: string;
    preferences: Preferences;
    systemReduced: boolean;
    disabled: boolean;
    onsave: (key: string, update: SettingsUpdate, message: string) => Promise<AppSettings | null>;
    saveState: (key: string) => SaveMarkState;
    onautostart: (state: SaveMarkState) => void;
  } = $props();

  // 可选的语言和“跟随系统”现在实际是哪种；换了语言再读一次。
  let languages = $state.raw<ipc.Languages | null>(null);
  $effect(() => { void currentLanguage(); void ipc.getLanguage().then((value) => { languages = value; }).catch(() => {}); });

  const themes = $derived<{ id: ThemePreference; label: string }[]>([
    { id: "system", label: t("general.system") },
    { id: "light", label: t("general.light") },
    { id: "dark", label: t("general.dark") },
  ]);
  const motions = $derived<{ id: MotionPreference; label: string }[]>([
    { id: "spring", label: t("general.motion_full") },
    { id: "soft", label: t("general.motion_soft") },
    { id: "none", label: t("common.off") },
  ]);
  const errorMessage = (value: unknown) => value instanceof Error ? value.message : typeof value === "string" ? value : t("err.generic");

  // autostart 不属于 settings.json：初次进入、重进组件和窗口聚焦都直接读插件真实状态。
  const IDLE: SaveMarkState = { phase: "idle", message: "", error: "" };
  let autostart = $state(false);
  let autostartReady = $state(false);
  let autostartBusy = $state(false);
  let autostartMark = $state<SaveMarkState>(IDLE);
  $effect(() => onautostart(autostartMark));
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
  onDestroy(() => { autostartRequest += 1; clearAutostartTimer(); onautostart(IDLE); });
</script>

<section class="page general-page" aria-label={t("settings.general")}>
  <!-- 语言放在第一行：看不懂当前语言的人也能一眼找到。 -->
  <div class="card">
    <label class="setting" data-save-row="general.language">
      <span class="setting-copy"><strong>{t("general.language")}</strong></span><SaveMark state={saveState("general.language")} />
      <select data-setting="language" aria-label={t("general.language")} value={language} {disabled} onchange={(event) => onsave("general.language", { language: event.currentTarget.value }, t("common.saved"))}>
        <option value="auto">{t("general.system")}{languages && language === "auto" ? ` (${languages.choices.find((choice) => choice.tag === languages!.current)?.name})` : ""}</option>
        {#each languages?.choices ?? [] as choice (choice.tag)}<option value={choice.tag} lang={choice.tag}>{choice.name}</option>{/each}
      </select>
    </label>
    <label class="setting" data-save-row="general.autostart">
      <span class="setting-copy"><strong>{t("tray.autostart")}</strong></span><SaveMark state={autostartMark} />
      <input class="switch" data-setting="autostart" aria-label={t("tray.autostart")} type="checkbox" role="switch" checked={autostart} disabled={disabled || autostartBusy || !autostartReady} onchange={changeAutostart} />
    </label>
  </div>

  <div class="group">
    <h2 class="group-title">{t("general.group_look")}</h2>
    <div class="card">
      <div class="setting" data-save-row="general.theme">
        <span class="setting-copy"><strong>{t("general.theme")}</strong></span><SaveMark state={saveState("general.theme")} />
        <Segmented setting="theme" label={t("general.theme")} options={themes} value={preferences.theme} {disabled} onchange={(theme) => onsave("general.theme", { theme }, t("general.theme_saved"))} />
      </div>
      <div class="setting" data-save-row="general.motion">
        <span class="setting-copy"><strong>{t("general.motion")}</strong></span><SaveMark state={saveState("general.motion")} />
        <Segmented setting="motion" label={t("general.motion")} options={motions} value={preferences.motion} {disabled} onchange={(motion) => onsave("general.motion", { feedback: { motion } }, t("general.motion_saved"))} />
      </div>
      <label class="setting" data-save-row="general.follow-system">
        <span class="setting-copy"><strong>{t("general.follow_system")}</strong><small>{t("general.follow_system_hint")} {systemReduced ? t("general.system_reduced") : ""}</small></span><SaveMark state={saveState("general.follow-system")} />
        <input class="switch" data-setting="follow-system" aria-label={t("general.follow_system")} type="checkbox" role="switch" checked={preferences.followSystemMotion} {disabled} onchange={(event) => onsave("general.follow-system", { feedback: { follow_system: event.currentTarget.checked } }, event.currentTarget.checked ? t("general.follow_on") : t("general.follow_off"))} />
      </label>
    </div>
  </div>
</section>
