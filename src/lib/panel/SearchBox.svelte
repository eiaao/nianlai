<script lang="ts">
  // 手牌只有一个真实输入框；首键、输入法与焦点握手仍由 PanelState 独占。它在列表顶部。
  import type { PanelState } from "../state.svelte";
  import { t } from "../i18n.svelte";
  import { keyLabel } from "../platform";
  let { panel }: { panel: PanelState } = $props();
  const keep = (event: PointerEvent) => event.preventDefault();
</script>

<div class="search-box" class:active={panel.mode === "search"}>
  {#each panel.filterChips as chip (chip.label)}
    <span class="chip"><span>{chip.label}</span><button type="button" tabindex="-1" aria-label={t("filter.remove", { name: chip.label })} onpointerdown={keep} onclick={() => panel.removeFilter(chip.clear)}>×</button></span>
  {/each}
  <input
    bind:this={panel.input}
    bind:value={panel.query}
    type="search"
    aria-label={t("search.label")}
    placeholder={panel.mode === "search" ? t("search.placeholder_active") : t("search.placeholder")}
    readonly={panel.locked}
    tabindex={panel.locked ? -1 : 0}
    spellcheck="false"
    autocomplete="off"
    onpointerdown={panel.searchPointer}
    onbeforeinput={panel.beforeInput}
    onblur={panel.inputBlur}
    oncompositionstart={panel.startComposition}
    oncompositionend={panel.endComposition}
  />
  {#if panel.mode === "search" && panel.query && !panel.imeActive}
    <button type="button" class="clear-query" tabindex="-1" aria-label={t("search.clear_query")} title={t("search.clear_query")}
      onpointerdown={keep} onclick={panel.clearQuery}>×</button>
  {/if}
  {#if panel.imeActive}<span class="label">{t("search.composing")}</span>
  {:else if panel.filterHint}<button class="label tab" type="button" tabindex="-1" onpointerdown={keep} onclick={panel.applyFilterHint}>{t("filter.hint", { key: keyLabel("Tab"), name: panel.filterHint.label })}</button>
  {:else}
    <button class="filters" type="button" tabindex="-1" class:enabled={panel.filterCount > 0 || panel.filterOpen}
      aria-expanded={panel.filterOpen} onpointerdown={(e) => { e.preventDefault(); if (panel.mode === "quick") panel.searchPointer(e); }}
      onclick={() => { panel.filterOpen = !panel.filterOpen; panel.menu = null; }}>{t("filter.title")}</button>
  {/if}
</div>

<style>
  .search-box { width: 100%; height: 100%; display: flex; align-items: center; gap: 8px; padding: 0 12px; border-radius: 8px; background: var(--hand-card); box-shadow: inset 0 0 0 1px var(--hand-line-strong); color: var(--hand-ink-3); }
  .filters { flex: none; padding: 3px 0 3px 9px; border: 0; border-left: 1px solid var(--hand-line); color: var(--hand-ink-2); background: transparent; font-size: 12px; }
  .filters:hover, .filters.enabled { color: var(--hand-seal); font-weight: 600; }
  .clear-query { flex: none; width: 24px; height: 24px; padding: 0; border: 0; border-radius: 50%; background: transparent; color: var(--hand-ink-2); font-size: 18px; line-height: 1; }
  .clear-query:hover { background: var(--hand-card-back); color: var(--hand-seal); }
  .chip { min-width: 28px; max-width: 120px; display: inline-flex; align-items: center; height: 22px; padding-left: 8px; overflow: hidden; border-radius: 5px; background: var(--hand-card-back); color: var(--hand-ink); font-size: 12px; white-space: nowrap; }
  .chip span { overflow: hidden; text-overflow: ellipsis; }
  .chip button { flex: none; width: 20px; height: 22px; padding: 0; border: 0; background: transparent; color: var(--hand-ink-3); }
  .chip button:hover { color: var(--hand-seal); }
  .tab { max-width: 170px; padding: 0; border: 0; background: transparent; }
  .label { min-width: 0; overflow: hidden; text-overflow: ellipsis; color: var(--hand-ink-3); font-size: 12px; white-space: nowrap; }
  input { flex: 1; min-width: 44px; height: 100%; padding: 0; border: 0; outline: 0; background: transparent; color: var(--hand-ink); caret-color: transparent; font-size: 15px; }
  .active input { caret-color: var(--hand-ink); }
  input::placeholder { color: var(--hand-ink-3); font-size: 13px; opacity: 1; }
  input::-webkit-search-cancel-button { display: none; }
</style>
