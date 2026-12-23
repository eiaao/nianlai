<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { keyLabel } from "../lib/platform";
  // 操作习惯只负责鼠标和旧内容顺序；呼出位置已移到通用页，存储字段保持原样。
  import SaveMark, { type SaveMarkState } from "./SaveMark.svelte";
  import type { AppSettings, ClickAction, InteractionSettings, SettingsUpdate } from "../lib/ipc";

  let { interaction, reuseToTop, disabled, onsave, saveState }: {
    interaction: InteractionSettings | null;
    reuseToTop: boolean;
    disabled: boolean;
    onsave: (key: string, update: SettingsUpdate, message: string) => Promise<AppSettings | null>;
    saveState: (key: string) => SaveMarkState;
  } = $props();

  const off = $derived(!interaction || disabled);
  const actions = $derived<{ id: ClickAction; label: string }[]>([
    { id: "paste", label: t("panel.paste") },
    { id: "copy", label: t("menu.copy_only") },
    { id: "text", label: t("menu.paste_plain") },
    { id: "none", label: t("habits.none") },
  ]);
</script>

<section class="page habits-page">
  <div><h2>{t("settings.habits")}</h2><p class="page-intro">{t("habits.intro")}</p></div>

  <div class="mouse-figure">
    <svg viewBox="0 0 44 64" aria-hidden="true"><rect x="2" y="2" width="40" height="60" rx="20" fill="var(--hand-card)" stroke="var(--hand-ink-2)" stroke-width="1.5"/><path d="M2 26h40M22 2v24" stroke="var(--hand-ink-2)" stroke-width="1.5"/><path d="M22 2.75A19.25 19.25 0 0 0 2.75 22v3.25H22z" fill="var(--hand-seal)" opacity=".85"/><rect x="19" y="9" width="6" height="11" rx="3" fill="var(--hand-ink-2)"/></svg>
    <p>{t("habits.mouse_intro")}</p>
  </div>

  <div class="group">
    <span class="group-title">{t("habits.mouse")}</span>
    <div class="card">
      <label class="setting" data-save-row="habits.click"><span class="setting-copy"><strong>{t("habits.click")}</strong><small>{t("habits.click_hint", { key: keyLabel("Enter") })}</small></span><SaveMark state={saveState("habits.click")} />
        <select data-setting="click" aria-label={t("habits.click")} value={interaction?.click ?? "paste"} disabled={off} onchange={(event) => onsave("habits.click", { interaction: { click: event.currentTarget.value as ClickAction } }, t("habits.click_saved"))}>
          {#each actions as action (action.id)}<option value={action.id}>{action.label}</option>{/each}
        </select>
      </label>
      <label class="setting" data-save-row="habits.middle-click"><span class="setting-copy"><strong>{t("habits.middle")}</strong><small>{t("habits.middle_hint")}</small></span><SaveMark state={saveState("habits.middle-click")} />
        <select data-setting="middle-click" aria-label={t("habits.middle")} value={interaction?.middle_click ?? "text"} disabled={off} onchange={(event) => onsave("habits.middle-click", { interaction: { middle_click: event.currentTarget.value as ClickAction } }, t("habits.middle_saved"))}>
          {#each actions as action (action.id)}<option value={action.id}>{action.label}</option>{/each}
        </select>
      </label>
    </div>
  </div>

  <div class="group">
    <span class="group-title">{t("panel.paste")}</span>
    <div class="card">
      <label class="setting" data-save-row="habits.trim-paste"><span class="setting-copy"><strong>{t("habits.trim")}</strong><small>{t("habits.trim_hint")}</small></span><SaveMark state={saveState("habits.trim-paste")} />
        <input class="switch" data-setting="trim-paste" aria-label={t("habits.trim")} type="checkbox" role="switch" checked={interaction?.trim_paste !== false} disabled={off}
          onchange={(event) => onsave("habits.trim-paste", { interaction: { trim_paste: event.currentTarget.checked } }, event.currentTarget.checked ? t("habits.trim_on") : t("habits.trim_off"))} />
      </label>
    </div>
  </div>

  <div class="group">
    <span class="group-title">{t("habits.order")}</span>
    <div class="card">
      <label class="setting reuse-row" data-save-row="habits.reuse-to-top"><span class="setting-copy"><strong>{t("habits.reuse")}</strong><small>{t("habits.reuse_hint")}</small><span class="reuse-figure" aria-hidden="true"><i>1</i><i>2</i><i class="changed">5</i><em>{t("habits.reuse_after")} →</em><i class="changed">1</i><i>2</i><i>3</i></span></span><SaveMark state={saveState("habits.reuse-to-top")} />
        <input class="switch" data-setting="reuse-to-top" aria-label={t("habits.reuse")} type="checkbox" role="switch" checked={reuseToTop} disabled={disabled}
          onchange={(event) => onsave("habits.reuse-to-top", { history: { reuse_to_top: event.currentTarget.checked } }, event.currentTarget.checked ? t("habits.reuse_on") : t("habits.reuse_off"))} />
      </label>
    </div>
  </div>
</section>

<style>
  .mouse-figure { display: flex; align-items: center; gap: 16px; padding: 16px; border: 1px solid var(--hand-line); border-radius: 4px; background: var(--hand-card-back); }
  .mouse-figure svg { width: 44px; height: 64px; flex: none; }
  .mouse-figure p { margin: 0; color: var(--hand-ink-2); font-size: 12px; line-height: 1.7; }
  .reuse-row { align-items: flex-start; }
  .reuse-row .switch { margin-top: 4px; }
  .reuse-figure { display: flex; align-items: center; flex-wrap: wrap; gap: 4px; margin-top: 12px; }
  .reuse-figure i { width: 24px; height: 28px; display: grid; place-items: center; border: 1px solid var(--hand-line-strong); border-radius: 2px; background: var(--hand-card-back); color: var(--hand-ink-2); font: normal 12px var(--font-mono); }
  .reuse-figure i.changed { border-color: var(--hand-seal); color: var(--hand-seal); }
  .reuse-figure em { margin: 0 4px; color: var(--hand-ink-2); font-size: 12px; font-style: normal; }
  @media (forced-colors: active) {
    .mouse-figure, .reuse-figure i { border-color: CanvasText; }
  }
</style>
