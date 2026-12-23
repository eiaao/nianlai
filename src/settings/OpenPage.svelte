<script lang="ts">
  // 呼出与粘贴：怎么叫出面板、面板出现在哪、点一条会怎样、粘贴时怎么处理。
  import { untrack } from "svelte";
  import { t } from "../lib/i18n.svelte";
  import { isMac } from "../lib/platform";
  import type { AppSettings, ClickAction, InteractionSettings, Placement, SettingsUpdate } from "../lib/ipc";
  import HotkeyEditor from "./HotkeyEditor.svelte";
  import SaveMark, { type SaveMarkState } from "./SaveMark.svelte";
  import Segmented from "./Segmented.svelte";
  import WinVRow from "./WinVRow.svelte";

  let { hotkey, winV, interaction, reuseToTop, disabled, onsave, saveState, recordHotkey = false, hotkeyRequest, onRecordHotkeyConsumed = () => {} }: {
    hotkey: string;
    winV: boolean;
    interaction: InteractionSettings | null;
    reuseToTop: boolean;
    disabled: boolean;
    onsave: (key: string, update: SettingsUpdate, message: string) => Promise<AppSettings | null>;
    saveState: (key: string) => SaveMarkState;
    recordHotkey?: boolean;
    hotkeyRequest?: string;
    onRecordHotkeyConsumed?: () => void;
  } = $props();

  // 从面板的“换个呼出键”过来时，直接进入录制。
  let hotkeyEditor = $state<ReturnType<typeof HotkeyEditor>>();
  $effect(() => {
    const editor = hotkeyEditor;
    if (!recordHotkey || disabled || !editor) return;
    untrack(() => {
      void editor.startFromGuide(hotkeyRequest);
      onRecordHotkeyConsumed();
    });
  });

  const off = $derived(!interaction || disabled);
  const places = $derived<{ id: Placement; label: string; hint: string }[]>([
    { id: "caret", label: t("general.place_caret"), hint: t("general.place_caret_hint") },
    { id: "mouse", label: t("general.place_mouse"), hint: t("general.place_mouse_hint") },
    { id: "center", label: t("general.place_center"), hint: t("general.place_center_hint") },
  ]);
  const actions = $derived<{ id: ClickAction; label: string }[]>([
    { id: "paste", label: t("panel.paste") },
    { id: "copy", label: t("menu.copy_only") },
    { id: "text", label: t("menu.paste_plain") },
    { id: "none", label: t("habits.none") },
  ]);
  // 小图里面板左上角的位置。
  const SPOTS: Record<Placement, [number, number]> = { caret: [42, 28], mouse: [48, 30], center: [31, 20] };
</script>

{#snippet place(id: Placement)}
  {@const [x, y] = SPOTS[id]}
  <svg viewBox="0 0 104 64" aria-hidden="true">
    <path d="M10 12h40M10 20h26" stroke="var(--hand-ink-3)" stroke-width="2" opacity=".35" />
    {#if id === "caret"}<path d="M40 16v8" stroke="var(--hand-ink)" stroke-width="1.5" />{/if}
    <rect {x} {y} width="42" height="24" rx="2.5" fill="var(--hand-card)" stroke="var(--hand-ink-3)" />
    <rect x={x + 3} y={y + 4} width="15" height="3" rx="1" fill="var(--hand-seal)" />
    <path d={`M${x + 3} ${y + 12}h15M${x + 3} ${y + 17}h11M${x + 22} ${y + 5}h16M${x + 22} ${y + 10}h12`} stroke="var(--hand-ink-3)" stroke-width="1.5" opacity=".5" />
    {#if id === "mouse"}<path d="M42 22v10l3-2.5 2 4 1.5-.8-2-3.9 3.8-.3z" fill="var(--hand-ink)" />{/if}
  </svg>
{/snippet}

<section class="page open-page" aria-label={t("settings.open")}>
  <div class="group">
    <h2 class="group-title">{t("general.group_open")}</h2>
    <div class="card">
      <HotkeyEditor bind:this={hotkeyEditor} {hotkey} {disabled} onsave={(update, message) => onsave("open.hotkey", update, message)} saveState={saveState("open.hotkey")} />
      {#if !isMac}
        <WinVRow enabled={winV} {disabled} onsave={(update, message) => onsave("open.win-v", update, message)} saveState={saveState("open.win-v")} />
      {/if}
      <div class="setting" data-save-row="open.placement">
        <span class="setting-copy"><strong>{t("general.placement")}</strong><small>{t("general.place_caret_hint")}</small></span><SaveMark state={saveState("open.placement")} />
        <Segmented setting="placement" label={t("general.placement")} options={places} value={interaction?.placement ?? "caret"} disabled={off} art={place}
          onchange={(placement) => onsave("open.placement", { interaction: { placement } }, t("general.placement_saved", { place: places.find((entry) => entry.id === placement)!.label }))} />
      </div>
    </div>
  </div>

  <div class="group">
    <h2 class="group-title">{t("habits.on_item")}</h2>
    <div class="card">
      <label class="setting" data-save-row="open.click"><span class="setting-copy"><strong>{t("habits.click")}</strong></span><SaveMark state={saveState("open.click")} />
        <select data-setting="click" aria-label={t("habits.click")} value={interaction?.click ?? "paste"} disabled={off} onchange={(event) => onsave("open.click", { interaction: { click: event.currentTarget.value as ClickAction } }, t("habits.click_saved"))}>
          {#each actions as action (action.id)}<option value={action.id}>{action.label}</option>{/each}
        </select>
      </label>
      <label class="setting" data-save-row="open.middle-click"><span class="setting-copy"><strong>{t("habits.middle")}</strong></span><SaveMark state={saveState("open.middle-click")} />
        <select data-setting="middle-click" aria-label={t("habits.middle")} value={interaction?.middle_click ?? "text"} disabled={off} onchange={(event) => onsave("open.middle-click", { interaction: { middle_click: event.currentTarget.value as ClickAction } }, t("habits.middle_saved"))}>
          {#each actions as action (action.id)}<option value={action.id}>{action.label}</option>{/each}
        </select>
      </label>
    </div>
  </div>

  <div class="group">
    <h2 class="group-title">{t("panel.paste")}</h2>
    <div class="card">
      <label class="setting" data-save-row="open.trim-paste"><span class="setting-copy"><strong>{t("habits.trim")}</strong><small>{t("habits.trim_hint")}</small></span><SaveMark state={saveState("open.trim-paste")} />
        <input class="switch" data-setting="trim-paste" aria-label={t("habits.trim")} type="checkbox" role="switch" checked={interaction?.trim_paste !== false} disabled={off}
          onchange={(event) => onsave("open.trim-paste", { interaction: { trim_paste: event.currentTarget.checked } }, event.currentTarget.checked ? t("habits.trim_on") : t("habits.trim_off"))} />
      </label>
      <label class="setting" data-save-row="open.reuse-to-top"><span class="setting-copy"><strong>{t("habits.reuse")}</strong><small>{t("habits.reuse_hint")}</small></span><SaveMark state={saveState("open.reuse-to-top")} />
        <input class="switch" data-setting="reuse-to-top" aria-label={t("habits.reuse")} type="checkbox" role="switch" checked={reuseToTop} {disabled}
          onchange={(event) => onsave("open.reuse-to-top", { history: { reuse_to_top: event.currentTarget.checked } }, event.currentTarget.checked ? t("habits.reuse_on") : t("habits.reuse_off"))} />
      </label>
    </div>
  </div>
</section>
