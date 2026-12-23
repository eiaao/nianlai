<script lang="ts">
  import { dateOptions, kindOptions } from "../cards";
  import { t } from "../i18n.svelte";
  import { displayHotkey, isMac, keyLabel } from "../platform";
  import type { PanelState } from "../state.svelte";
  import type { PasteMode } from "../ipc";

  let { panel }: { panel: PanelState } = $props();
  const dates = $derived([{ label: t("filter.any"), patch: { since_ms: undefined, before_ms: undefined } }, ...dateOptions(panel.openedAt)]);
  const digits = $derived(panel.guideTips.some((tip) => tip.guide_id === "t1"));
  const help = $derived(panel.guideTips.find((tip) => tip.guide_id === "t2"));
  const hotkey = $derived(panel.guideTips.find((tip) => tip.guide_id === "t3"));
  const startup = $derived(panel.guideTips.find((tip) => tip.guide_id === "t4"));
  $effect(() => {
    if (panel.menu && panel.menu.id !== panel.currentItem?.id) panel.menu = null;
  });
  function closePopups() {
    panel.menu = null;
    panel.filterOpen = false;
  }
  function useRow(mode: PasteMode, event: MouseEvent) {
    if (!panel.menu || panel.menu.id !== panel.currentItem?.id) return;
    closePopups();
    void panel.choose(panel.selected, mode, event);
  }
  const manual = $derived(panel.mode === "search" && panel.manualPaste);
  const textual = $derived(panel.canEdit(panel.currentItem));
  function keepFocus(event: PointerEvent) { event.preventDefault(); }
</script>

{#snippet action(label: string, keys: string, run: (event: MouseEvent) => void, title?: string)}
  <button type="button" tabindex="-1" {title} onpointerdown={keepFocus} onclick={run}>{label}{#if keys}<kbd>{keyLabel(keys)}</kbd>{/if}</button>
{/snippet}

<svelte:window onblur={closePopups} />
{#if panel.menu || panel.filterOpen}
  <button class="backdrop" type="button" tabindex="-1" aria-label={t("menu.close")} onpointerdown={keepFocus} onclick={closePopups}></button>
{/if}
{#if panel.filterOpen && panel.mode === "search"}
  <section class="tools filters" data-hit aria-label={t("filter.title")} onwheel={(e) => e.stopPropagation()}>
    <div><b>{t("filter.type")}</b>
      {#each [{ label: t("filter.any"), patch: { kind: undefined } }, ...kindOptions()] as { label, patch }}
        <button type="button" tabindex="-1" aria-pressed={panel.filter.kind === patch.kind} onpointerdown={keepFocus}
          onclick={() => panel.filter = { ...panel.filter, ...patch }}>{label}</button>
      {/each}
    </div>
    <div><b>{t("filter.time")}</b>
      {#each dates as date}
        <button type="button" tabindex="-1" aria-pressed={panel.filter.since_ms === date.patch.since_ms} onpointerdown={keepFocus}
          onclick={() => panel.filter = { ...panel.filter, ...date.patch }}>{date.label}</button>
      {/each}
    </div>
    <div><b>{t("filter.source")}</b>
      <button type="button" tabindex="-1" aria-pressed={!panel.filter.source} onpointerdown={keepFocus} onclick={() => panel.filter = { ...panel.filter, source: undefined }}>{t("filter.any")}</button>
      {#each panel.sources as { label, patch } (patch.source)}
        <button type="button" tabindex="-1" title={patch.source} aria-pressed={panel.filter.source === patch.source} onpointerdown={keepFocus}
          onclick={() => panel.filter = { ...panel.filter, ...patch }}>{label}</button>
      {/each}
    </div>
    <footer>
      <span>{t("filter.tip", { key: keyLabel("Tab") })}</span>
      <button type="button" tabindex="-1" onpointerdown={keepFocus} onclick={() => panel.filter = {}}>{t("filter.reset")}</button>
      <button type="button" class="done" tabindex="-1" onpointerdown={keepFocus} onclick={closePopups}>{t("common.done")}</button>
    </footer>
  </section>
{:else if panel.menu && panel.currentItem?.id === panel.menu.id}
  <section class="tools actions" aria-label={t("menu.title")} data-hit style:left={panel.menu.x + "px"} style:top={panel.menu.y + "px"}>
    {@render action(panel.pasteLabel, "↵", (e) => useRow("paste", e))}
    {@render action(t("menu.copy_only"), "Shift+↵", (e) => useRow("copy", e))}
    {#if textual}
      {@render action(manual ? t("panel.copy_plain") : t("menu.paste_plain"), "Ctrl+↵", (e) => useRow("text", e))}
      {@render action(manual ? t("menu.copy_flat") : t("menu.paste_flat"), "Ctrl+J", (e) => useRow("flat", e))}
      {#if !manual}{@render action(t("menu.type"), "", (e) => useRow("type", e), t("menu.type_tip"))}{/if}
      {@render action(t("editor.title"), "Ctrl+E", () => { closePopups(); panel.startEdit(); })}
    {/if}
    {@render action(panel.previewOpen ? t("preview.shrink") : t("preview.enlarge"), "Tab", () => { closePopups(); panel.togglePreview(); })}
    {@render action(panel.currentItem.favorite ? t("panel.unfavorite") : t("panel.favorite"), panel.stack.length ? "" : "Ctrl+D", () => { const id = panel.menu!.id; closePopups(); void panel.toggleFavorite(id); })}
    {#if !panel.currentItem.favorite}
      {@render action(t("menu.trash"), panel.stack.length ? "" : panel.mode === "search" ? "Ctrl+Del" : isMac ? "Backspace" : "Delete", () => { closePopups(); panel.deleteItem(); })}
    {/if}
  </section>
{/if}

{#if panel.guideTips.length && panel.mode === "quick" && panel.handList === "recent" && !panel.previewOpen}
  <aside class="tools tips" data-hit aria-label={t("tips.title")}>
    <div class="advice">
      {#if digits}<span data-guide-id="t1">{t("tips.digits_short", { key: keyLabel("Ctrl+F") })}</span>{/if}
      {#if help}<span data-guide-id="t2" title={help.preview}>{t("tips.more")}</span>{/if}
    </div>
    {#if hotkey}
      <div data-guide-id="t3"><button type="button" data-guide-hotkey tabindex="-1" onpointerdown={keepFocus} onclick={() => panel.openGuideHotkeySettings(hotkey!)}>{t("tips.change_hotkey", { hotkey: displayHotkey(panel.hotkey) })}</button></div>
    {/if}
    {#if startup}
      <div data-guide-id="t4">
        <label>{t("tips.autostart_short")}<input type="checkbox" role="switch" tabindex="-1" data-guide-autostart checked={panel.autostart}
          disabled={!panel.autostartReady || panel.autostartBusy} onpointerdown={keepFocus}
          onchange={(event) => {
            const requested = event.currentTarget.checked;
            event.currentTarget.checked = panel.autostart;
            void panel.setGuideAutostart(requested, startup!);
          }} /></label>
        {#if panel.autostartError}<span role="alert" data-hit>{panel.autostartError}</span>{/if}
      </div>
    {/if}
    <button type="button" aria-label={t("tips.dismiss")} tabindex="-1" onpointerdown={keepFocus} onclick={panel.dismissGuide}>{t("common.got_it")}</button>
  </aside>
{/if}

<style>
  .tools { position: absolute; z-index: 180; padding: 8px; font-size: 13px; border-radius: 10px; background: var(--hand-card); color: var(--hand-ink); box-shadow: var(--hand-lift); }
  button { border: 0; border-radius: 6px; padding: 6px 10px; background: transparent; color: inherit; font: inherit; }
  button:not(.backdrop):hover { background: var(--hand-card-back); }
  button[aria-pressed="true"], .done { background: var(--hand-seal); color: var(--hand-on-seal); }
  button:disabled { opacity: .6; }
  .backdrop { position: absolute; inset: 0; z-index: 160; background: transparent; pointer-events: auto; }
  .filters { left: 82px; top: 58px; width: 460px; }
  .filters div, footer { display: flex; flex-wrap: wrap; gap: 4px; padding: 4px; align-items: center; }
  .filters div { max-height: 144px; overflow: auto; }
  .filters b { margin-right: 4px; }
  .filters button { max-width: 160px; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  footer { margin-top: 8px; padding-top: 8px; border-top: 1px solid var(--hand-line); }
  footer span { flex: 1; font-size: 12px; color: var(--hand-ink-3); }
  .actions { display: grid; width: 200px; }
  .actions button { display: flex; align-items: center; justify-content: space-between; height: 30px; text-align: left; }
  .actions kbd { color: var(--hand-ink-3); font: inherit; font-size: 11px; }
  .tips { left: 70px; top: 497px; width: 820px; display: flex; align-items: center; padding: 4px 8px 4px 14px; color: var(--hand-ink-2); font-size: 12px; }
  .tips label { display: flex; align-items: center; gap: 5px; padding: 0 6px; }
  .tips input { margin: 0; accent-color: var(--hand-seal); }
  .tips [role="alert"] { position: absolute; right: 0; bottom: 40px; padding: 8px 12px; color: var(--state-critical); background: var(--hand-card); border-radius: 8px; box-shadow: var(--hand-pop); }
  .tips .advice { flex: 1; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .tips button { color: var(--hand-seal); }
</style>
