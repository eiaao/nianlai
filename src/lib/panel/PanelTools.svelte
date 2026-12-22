<script lang="ts">
  import { sourceName } from "../cards";
  import { displayHotkey, isMac, keyLabel } from "../platform";
  import type { PanelState } from "../state.svelte";
  import type { PasteMode } from "../ipc";

  let { panel }: { panel: PanelState } = $props();
  const apps = $derived.by(() => {
    const names = new Map<string, string>();
    for (const item of [...panel.history.items, ...panel.favorites]) {
      // “来源不明”是预览层给空来源补的显示文案，不是可查询的进程名。
      if (item.source && item.source !== "来源不明") names.set(item.source, sourceName(item));
    }
    if (panel.filter.source && !names.has(panel.filter.source)) names.set(panel.filter.source, panel.filter.source);
    return [...names];
  });
  const dates = $derived.by(() => {
    // 按本地日历日计算，跨夏令时也保持当地午夜的边界。
    const day = (offset: number) => {
      const date = new Date(panel.openedAt);
      date.setHours(0, 0, 0, 0);
      return date.setDate(date.getDate() + offset);
    };
    return [
      { label: "不限", since_ms: undefined, before_ms: undefined },
      { label: "今天", since_ms: day(0), before_ms: undefined },
      { label: "昨天", since_ms: day(-1), before_ms: day(0) },
      { label: "近 7 天", since_ms: day(-6), before_ms: undefined },
      { label: "近 30 天", since_ms: day(-29), before_ms: undefined },
    ];
  });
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
  <button class="backdrop" type="button" tabindex="-1" aria-label="收起操作" onpointerdown={keepFocus} onclick={closePopups}></button>
{/if}
{#if panel.filterOpen && panel.mode === "search"}
  <section class="tools filters" data-hit aria-label="筛选历史" onwheel={(e) => e.stopPropagation()}>
    <div><b>类型</b>
      {#each ["", "文本", "富文本", "图片", "文件"] as kind}
        <button type="button" tabindex="-1" aria-pressed={(panel.filter.kind ?? "") === kind} onpointerdown={keepFocus}
          onclick={() => panel.filter = { ...panel.filter, kind: kind || undefined }}>{kind || "不限"}</button>
      {/each}
    </div>
    <div><b>时间</b>
      {#each dates as date}
        <button type="button" tabindex="-1" aria-pressed={panel.filter.since_ms === date.since_ms} onpointerdown={keepFocus}
          onclick={() => panel.filter = { ...panel.filter, since_ms: date.since_ms, before_ms: date.before_ms }}>{date.label}</button>
      {/each}
    </div>
    <div><b>来源</b>
      <button type="button" tabindex="-1" aria-pressed={!panel.filter.source} onpointerdown={keepFocus} onclick={() => panel.filter = { ...panel.filter, source: undefined }}>不限</button>
      {#each apps as [source, name]}
        <button type="button" tabindex="-1" title={source} aria-pressed={panel.filter.source === source} onpointerdown={keepFocus}
          onclick={() => panel.filter = { ...panel.filter, source }}>{name}</button>
      {/each}
    </div>
    <footer>
      <span>来源选项来自最近和收藏</span>
      <button type="button" tabindex="-1" onpointerdown={keepFocus} onclick={() => panel.filter = {}}>重置</button>
      <button type="button" class="done" tabindex="-1" onpointerdown={keepFocus} onclick={closePopups}>完成</button>
    </footer>
  </section>
{:else if panel.menu && panel.currentItem?.id === panel.menu.id}
  <section class="tools actions" aria-label="条目操作" data-hit style:left={panel.menu.x + "px"} style:top={panel.menu.y + "px"}>
    {@render action(panel.pasteLabel, "↵", (e) => useRow("paste", e))}
    {@render action("只复制", "Shift+↵", (e) => useRow("copy", e))}
    {#if textual}
      {@render action(manual ? "复制纯文本" : "粘贴为纯文本", "Ctrl+↵", (e) => useRow("text", e))}
      {@render action(manual ? "去换行后复制" : "去换行粘贴", "Ctrl+J", (e) => useRow("flat", e))}
      {#if !manual}{@render action("逐字键入", "", (e) => useRow("type", e), "不用粘贴，一个字一个字打进去。适合远程桌面和禁止粘贴的输入框；换行会按回车")}{/if}
      {@render action("编辑", "Ctrl+E", () => { closePopups(); panel.startEdit(); })}
    {/if}
    {@render action("看全", "Tab", () => { closePopups(); panel.togglePreview(); })}
    {@render action(panel.currentItem.favorite ? "取消收藏" : "收藏", panel.stack.length ? "" : "Ctrl+D", () => { const id = panel.menu!.id; closePopups(); void panel.toggleFavorite(id); })}
    {#if !panel.currentItem.favorite}
      {@render action("移到回收站", panel.stack.length ? "" : panel.mode === "search" ? "Ctrl+Del" : isMac ? "Backspace" : "Delete", () => { closePopups(); panel.deleteItem(); })}
    {/if}
  </section>
{/if}

{#if panel.guideTips.length && panel.mode === "quick" && panel.handList === "recent" && !panel.previewOpen}
  <aside class="tools tips" data-hit aria-label="新手提示">
    <div class="advice">
      {#if digits}<span data-guide-id="t1">按数字直接贴，{keyLabel("Ctrl+F")} 搜数字。</span>{/if}
      {#if help}<span data-guide-id="t2" title={help.preview}>右键看更多操作。</span>{/if}
    </div>
    {#if hotkey}
      <div data-guide-id="t3"><button type="button" data-guide-hotkey tabindex="-1" onpointerdown={keepFocus} onclick={() => panel.openGuideHotkeySettings(hotkey!)}>换呼出键 {displayHotkey(panel.hotkey)}</button></div>
    {/if}
    {#if startup}
      <div data-guide-id="t4">
        <label>开机启动<input type="checkbox" role="switch" tabindex="-1" data-guide-autostart checked={panel.autostart}
          disabled={!panel.autostartReady || panel.autostartBusy} onpointerdown={keepFocus}
          onchange={(event) => {
            const requested = event.currentTarget.checked;
            event.currentTarget.checked = panel.autostart;
            void panel.setGuideAutostart(requested, startup!);
          }} /></label>
        {#if panel.autostartError}<span role="alert" data-hit>{panel.autostartError}</span>{/if}
      </div>
    {/if}
    <button type="button" aria-label="不再显示新手提示" tabindex="-1" onpointerdown={keepFocus} onclick={panel.dismissGuide}>知道了</button>
  </aside>
{/if}

<style>
  .tools { position: absolute; z-index: 180; padding: 8px; font-size: 13px; border-radius: 10px; background: var(--hand-card); color: var(--hand-ink); box-shadow: var(--hand-lift); }
  button { border: 0; border-radius: 6px; padding: 6px 10px; background: transparent; color: inherit; font: inherit; }
  button:not(.backdrop):hover { background: var(--hand-card-back); }
  button[aria-pressed="true"], .done { background: var(--hand-seal); color: var(--hand-on-seal); }
  button:disabled { opacity: .6; }
  .backdrop { position: absolute; inset: 0; z-index: 160; background: transparent; pointer-events: auto; }
  .filters { left: 120px; top: 58px; width: 460px; }
  .filters div, footer { display: flex; flex-wrap: wrap; gap: 4px; padding: 4px; align-items: center; }
  .filters div { max-height: 144px; overflow: auto; }
  .filters b { margin-right: 4px; }
  .filters button { max-width: 160px; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  footer { margin-top: 8px; padding-top: 8px; border-top: 1px solid var(--hand-line); }
  footer span { flex: 1; font-size: 12px; color: var(--hand-ink-3); }
  .actions { display: grid; width: 200px; }
  .actions button { display: flex; align-items: center; justify-content: space-between; height: 30px; text-align: left; }
  .actions kbd { color: var(--hand-ink-3); font: inherit; font-size: 11px; }
  .tips { left: 112px; top: 482px; width: 616px; display: flex; align-items: center; padding: 4px 8px 4px 14px; color: var(--hand-ink-2); font-size: 12px; }
  .tips label { display: flex; align-items: center; gap: 5px; padding: 0 6px; }
  .tips input { margin: 0; accent-color: var(--hand-seal); }
  .tips [role="alert"] { position: absolute; right: 0; bottom: 40px; padding: 8px 12px; color: var(--state-critical); background: var(--hand-card); border-radius: 8px; box-shadow: var(--hand-pop); }
  .tips .advice { flex: 1; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .tips button { color: var(--hand-seal); }
</style>
