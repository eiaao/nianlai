<script lang="ts">
  // 右边的预览：总是显示选中的那条。Tab 放大后盖住列表，再按一次收回。
  import type { PasteMode } from "../ipc";
  import { isMac, keyLabel } from "../platform";
  import { cardKind, imageSize, KIND_NAME, ORIGIN_X, ORIGIN_Y, relativeTime, ROW_X, sourceName, SPREAD_TOP, SPREAD_VIEW, VIEW_W, VIEW_X, WIDE_W } from "../cards";
  import { sourceIcon } from "../icons";
  import type { PanelState } from "../state.svelte";
  import Preview from "./Preview.svelte";

  let { panel }: { panel: PanelState } = $props();
  const item = $derived(panel.currentItem);
  const wide = $derived(panel.previewOpen);
  const kind = $derived(item ? cardKind(item) : null);
  const icon = $derived(item && !item.action ? sourceIcon(item) : null);
  let failedIcon = $state<string | null>(null);
  const order = $derived(panel.stack.findIndex((entry) => entry.id === item?.id) + 1);
  const amount = $derived.by(() => {
    if (!item || !kind || item.action) return "";
    if (kind === "image") return imageSize(item);
    if (kind === "file") return `${item.file_names.length} 个文件`;
    // 摘要最多 300 字：到了这个数就等全文的字数，不先报一个错的。
    const brief = [...(item.preview ?? "")].length;
    const chars = panel.fullChars ?? (brief < 300 ? brief : null);
    return chars === null ? "" : `${chars.toLocaleString("zh-CN")} 字`;
  });
  const manual = $derived(panel.mode === "search" && panel.manualPaste);
  const editable = $derived(panel.canEdit(item));
  const keep = (event: PointerEvent) => event.preventDefault();
  const paste = (mode: PasteMode, event: MouseEvent) => void panel.choose(panel.selected, mode, event);
  const x = $derived(ORIGIN_X + (wide ? ROW_X : VIEW_X)), width = $derived(wide ? WIDE_W : VIEW_W);
</script>

{#snippet act(label: string, keys: string, run: (event: MouseEvent) => void)}
  <button type="button" tabindex="-1" onpointerdown={keep} onclick={run}>{label}{#if keys}<kbd>{keyLabel(keys)}</kbd>{/if}</button>
{/snippet}

<section class="view" class:wide role={wide ? "dialog" : undefined} aria-label={wide ? "放大预览" : "预览"}
  style={`left:${x}px;top:${ORIGIN_Y + SPREAD_TOP}px;width:${width}px;height:${SPREAD_VIEW}px`}>
  {#if item}
    <header>
      {#if icon && failedIcon !== icon}<img src={icon} alt="" draggable="false" onerror={() => { failedIcon = icon; }} />{/if}
      <b>{item.title || (item.action ? "操作" : sourceName(item))}</b>
      {#if !item.action}<span>{item.title ? `${sourceName(item)} · ` : ""}{relativeTime(item.copied_ms, panel.openedAt)}</span>{/if}
      {#if panel.stack.length}<span>{order ? `已选第 ${order} 条` : "这条没选"}</span>{/if}
      <span class="amount" title={kind ? KIND_NAME[kind] : undefined}>{amount}</span>
      {#if wide}
        {#if kind === "image"}
          <span class="zoom" role="group" aria-label="缩放">
            <button type="button" tabindex="-1" class:on={panel.previewZoom === "fit"} onpointerdown={keep} onclick={() => { panel.previewZoom = "fit"; }}>适应</button>
            <button type="button" tabindex="-1" class:on={panel.previewZoom === "original"} onpointerdown={keep} onclick={() => { panel.previewZoom = "original"; }}>原图</button>
          </span>
        {/if}
        <button class="close" type="button" tabindex="-1" aria-label="收回预览" title={`收回（${keyLabel("Tab")} / ${keyLabel("Esc")}）`} onpointerdown={keep} onclick={() => { panel.previewOpen = false; }}>×</button>
      {/if}
    </header>
    <div class="view-body" class:flush={kind === "image"}><Preview {panel} {item} {wide} /></div>
    {#if panel.stack.length}
      <footer class="acts">
        {@render act("一起粘贴", "↵", (event) => void panel.startStackQueue(true, "paste", event))}
        {@render act(panel.stack.every((entry) => entry.favorite) ? "取消收藏" : "收藏", "Ctrl+D", () => void panel.favoriteStack())}
        {@render act("删除已选", panel.mode === "search" ? "Ctrl+Del" : isMac ? "" : "Delete", () => void panel.deleteStack())}
        {@render act("清空已选", "Esc", () => panel.clearStack())}
      </footer>
    {:else if !item.action}
      <footer class="acts">
        {#if editable}
          {@render act(manual ? "复制纯文本" : "纯文本", "Ctrl+↵", (event) => paste("text", event))}
          {@render act("去换行", "Ctrl+J", (event) => paste("flat", event))}
          {@render act("编辑", "Ctrl+E", panel.startEdit)}
        {/if}
        {@render act(item.favorite ? "取消收藏" : "收藏", "Ctrl+D", () => void panel.toggleFavorite(item.id))}
        {#if !item.favorite}{@render act("删除", panel.mode === "search" ? "Ctrl+Del" : isMac ? "Backspace" : "Del", panel.deleteItem)}{/if}
      </footer>
    {/if}
  {/if}
</section>

<style>
  .view { position: absolute; z-index: 90; display: flex; flex-direction: column; overflow: hidden; border-radius: 10px; background: var(--hand-card); box-shadow: 0 0 0 1px var(--hand-line); }
  .view.wide { z-index: 140; }
  header { flex: none; height: 36px; display: flex; align-items: center; gap: 8px; padding: 0 14px; border-bottom: 1px solid var(--hand-line); color: var(--hand-ink-3); font-size: 12px; white-space: nowrap; }
  header img { width: 16px; height: 16px; flex: none; }
  header b { min-width: 0; overflow: hidden; color: var(--hand-ink-2); font-weight: 600; text-overflow: ellipsis; }
  header span { flex: none; }
  .amount { margin-left: auto; }
  .view-body { position: relative; flex: 1; min-height: 0; overflow: auto; padding: 14px 16px; scrollbar-width: thin; scrollbar-color: var(--hand-line-strong) transparent; }
  .view-body.flush { padding: 0; }
  .acts { flex: none; height: 36px; display: flex; align-items: center; padding: 0 8px; border-top: 1px solid var(--hand-line); }
  button { border: 0; background: transparent; color: var(--hand-ink-2); font-size: 12px; white-space: nowrap; }
  .acts button { height: 26px; padding: 0 6px; border-radius: 6px; }
  .acts button:hover { background: var(--hand-card-back); color: var(--hand-ink); }
  .acts kbd { margin-left: 3px; color: var(--hand-ink-3); font: inherit; font-size: 11px; }
  .zoom { display: inline-flex; overflow: hidden; border-radius: 5px; box-shadow: inset 0 0 0 1px var(--hand-line); }
  .zoom button { height: 24px; padding: 0 8px; }
  .zoom button.on { background: var(--hand-card-back); color: var(--hand-ink); }
  .close { width: 28px; height: 28px; margin-right: -8px; padding: 0; color: var(--hand-ink-3); font-size: 20px; }
</style>
