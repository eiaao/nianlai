<script lang="ts">
  import { isMac, keyLabel } from "../platform";
  // 面板的唯一摆放入口：左边列表、右边预览。列表按版面算出每一行的位置；以 id 为 key，滚动时同一个元素补间。
  import type { PanelState } from "../state.svelte";
  import PanelTools from "./PanelTools.svelte";
  import HandCard from "./HandCard.svelte";
  import SearchBox from "./SearchBox.svelte";
  import PreviewPane from "./PreviewPane.svelte";
  import EditOverlay from "./EditOverlay.svelte";
  import Preview from "./Preview.svelte";
  import RecordBanner from "./RecordBanner.svelte";
  import Footer from "./Footer.svelte";
  import { FAN, HEAD_H, ORIGIN_X, ORIGIN_Y, PANEL_H, PANEL_W, ROW_H, ROW_W, ROW_X, rowAt, SPREAD_TOP, SPREAD_VIEW, VIEW_X, type Box } from "../cards";

  let { panel }: { panel: PanelState } = $props();
  const WINDOW_W = 960;
  const MOVE_MS = 140;

  const view = { top: ORIGIN_Y + SPREAD_TOP, bottom: ORIGIN_Y + SPREAD_TOP + SPREAD_VIEW };
  const left = ORIGIN_X + ROW_X;

  type Entry = { index: number; box: Box; keycap: string; clip: string };
  const entries = $derived.by((): Entry[] => {
    const items = panel.handSource;
    const layout = panel.spread;
    return layout.rendered.map((index) => {
      const row = layout.rows[index];
      const y = view.top + row.y - layout.scroll;
      const digit = layout.visible.indexOf(index);
      const keycap = digit >= 0 && digit < FAN ? String(digit + 1) : index === panel.selected ? "↵" : "";
      // 按可视区裁掉越界部分。
      const top = Math.max(0, view.top - y), bottom = Math.max(0, y + row.h - view.bottom);
      const clip = top > 0.5 || bottom > 0.5 ? `inset(${top}px 0 ${bottom}px 0)` : "";
      return { index, clip, box: { x: left, y, w: ROW_W, h: row.h }, keycap };
    }).filter((entry) => items[entry.index]);
  });
  const heads = $derived(panel.spread.heads.map((head) => ({ ...head, y: view.top + head.y - panel.spread.scroll }))
    .filter((head) => head.y >= view.top - 2 && head.y + HEAD_H <= view.bottom + 2));

  // 拖动松手：还在面板里算取消。
  const inside = (x: number, y: number) => x >= ORIGIN_X && x <= ORIGIN_X + PANEL_W && y >= ORIGIN_Y && y <= ORIGIN_Y + PANEL_H;

  // 按键提示只有一处：面板底部；只列当前能用的键。
  const toast = $derived(!!(panel.feedback || panel.notice || panel.undo || panel.message || panel.holdDelete?.phase === "hint"));
  const showHint = $derived(panel.handSource.length > 0 && !panel.editing && !panel.dragging && !toast && !panel.imeActive && !panel.searchPending);
  const image = $derived(panel.currentItem?.kind === "图片");

  const inList = (event: MouseEvent) => event.clientX >= left && event.clientX <= left + ROW_W && event.clientY >= view.top && event.clientY <= view.bottom;

  // 滚轮：列表上翻列表；预览上交给预览自己滚。一格约两三行，触控板按位移累积。
  let wheelSum = 0;
  function wheel(event: WheelEvent) {
    if (!inList(event)) return;
    wheelSum += event.deltaMode === 1 ? event.deltaY * ROW_H : event.deltaY;
    const rows = Math.trunc(wheelSum / ROW_H);
    if (!rows) return;
    wheelSum -= rows * ROW_H;
    panel.scrollList(rows, event.clientY - view.top);
    pointed = panel.selected;
    armed = true;
  }

  // 鼠标指到哪条就选中哪条。面板可能正好弹在指针底下，键盘选着的时候手也可能碰到鼠标：
  // 呼出后、以及键盘换过选中之后，指针要先明确移动一段才开始跟。
  const ARM_PX = 10;
  let anchor: { x: number; y: number } | null = null;
  let armed = false;
  let pointed = -1;
  const disarm = () => { pointed = -1; anchor = null; armed = false; };
  $effect(() => { void panel.session; disarm(); });
  $effect(() => { if (panel.selected !== pointed) disarm(); });
  function pointerMove(event: PointerEvent) {
    if (!armed) {
      anchor ??= { x: event.screenX, y: event.screenY };
      if (Math.hypot(event.screenX - anchor.x, event.screenY - anchor.y) < ARM_PX) return;
      armed = true;
    }
    if (!inList(event)) return;
    const index = rowAt(panel.spread, event.clientY - view.top + panel.spread.scroll);
    if (index < 0 || index === panel.selected) return;
    panel.hover(index);
    pointed = panel.selected;
  }
</script>

{#snippet keys(list: string[], label: string)}<span>{#each list as key}<kbd>{keyLabel(key)}</kbd>{/each}{label}</span>{/snippet}

<section class="hand-view" aria-label="手牌" onwheel={wheel} onpointermove={pointerMove}>
  <!-- 真实输入框始终在 DOM 里（焦点和输入法要靠它）。放在 interactive 判断之外：
       激活式面板（管理员前台）准备焦点期间 interactive 还是 false，输入框也必须已经挂载、且之后不再换。 -->
  {#if panel.inputSurface}
    <div class="search-float" data-hit style={`translate:${left}px ${ORIGIN_Y + 8}px;width:${ROW_W}px`}><SearchBox {panel} /></div>
  {/if}
  {#if panel.interactive || (panel.warming && !panel.visible)}
    <div class="banner-float"><RecordBanner {panel} /></div>

    <!-- 面板底板，也是命中区域。 -->
    <div class="mat" data-hit style={`translate:${ORIGIN_X}px ${ORIGIN_Y}px;width:${PANEL_W}px;height:${PANEL_H}px`}></div>

    <div class="top" style={`translate:${ORIGIN_X + VIEW_X}px ${ORIGIN_Y + 10}px;width:${PANEL_W - VIEW_X - ROW_X}px`}>
      <div class="tabs" role="tablist" aria-label="列表">
        {#each [["recent", "最近"], ["favorites", "收藏"]] as [list, label]}
          {@const on = !panel.searching && panel.handList === list}
          <button type="button" role="tab" tabindex="-1" aria-selected={on} class:on
            onpointerdown={(event) => event.preventDefault()} onclick={() => void panel.openTab(list as "recent" | "favorites")}>{label}</button>
        {/each}
      </div>
      {#if !panel.imeActive && !panel.searchFailed}
        <div class="position" title={(panel.searching ? panel.hasMore : panel.handList === "recent" && panel.recentMore) ? "往下翻会接着加载更早的" : undefined}>
          {#if panel.searchPending}正在搜索…
          {:else if panel.moreLoading}正在加载更早的…
          {:else if panel.searchActions.length}快捷操作
          {:else if panel.searching}<b>{panel.filtered.length}</b>{panel.hasMore ? "+" : ""} 条结果
          {:else if panel.handList === "recent" && panel.arrivals}新来 {panel.arrivals} 条，下次呼出时显示{/if}
        </div>
      {/if}
      <button type="button" class="settings-link" tabindex="-1" onpointerdown={(e) => e.preventDefault()} onclick={panel.openSettings}>设置</button>
    </div>

    {#each heads as head (`${head.name}:${head.index}`)}
      <div class="group-head" style={`translate:${left}px ${head.y}px;width:${ROW_W}px;height:${HEAD_H}px`}>{head.name}</div>
    {/each}
    {#if !panel.handSource.length && !panel.imeActive && !panel.searchPending}
      <div class="blank-row" style={`translate:${left}px ${view.top}px;width:${ROW_W}px`}>
        {#if panel.searchFailed}搜索失败<button type="button" onpointerdown={(e) => e.preventDefault()} onclick={() => panel.searchRevision++}>重试</button>
        {:else if panel.searching}{#if panel.filterHint}没有匹配的内容。按 {keyLabel("Tab")} 只看“{panel.filterHint.label}”。{:else}没有匹配的内容，试试缩短关键词或减少筛选条件。{/if}<button type="button" onpointerdown={(e) => e.preventDefault()} onclick={panel.clearSearch}>清空搜索</button>
        {:else if panel.handList === "favorites"}
          {#if panel.favoritesLoading}正在读取收藏…
          {:else if panel.favoritesFailed}没能读取收藏<button type="button" onpointerdown={(e) => e.preventDefault()} onclick={panel.refreshFavorites}>重试</button>
          {:else}还没有收藏。选中一条按 {keyLabel("Ctrl+D")} 收藏。{/if}
        {:else}复制点什么，它就出现在这里。文字、图片、文件都可以。{/if}
      </div>
    {/if}

    {#each entries as entry (panel.handSource[entry.index].id)}
      {@const item = panel.handSource[entry.index]}
      <div class="slot">
        <HandCard {panel} {item} index={entry.index} kind={panel.kinds[entry.index]} box={entry.box}
          selected={entry.index === panel.selected} keycap={entry.keycap} clip={entry.clip} {inside} duration={panel.searching ? 0 : MOVE_MS} />
      </div>
    {/each}

    <PreviewPane {panel} />

    {#if showHint}
      <div class="hint" style={`translate:${left + 8}px ${ORIGIN_Y + PANEL_H - 36}px`}>
        {#if panel.stack.length}
          <span>已选 <b>{panel.stack.length}</b> 条</span>
          {#if panel.heldModifier === "ctrl"}{@render keys(["Ctrl", "↵"], "按纯文本一起粘贴")}{#if !isMac}{@render keys(["Ctrl", "Shift", "↵"], "逐张放")}{/if}{@render keys(["Ctrl", "D"], "收藏已选")}
          {:else}{@render keys(["↵"], "一起粘贴")}{#if !isMac}{@render keys(["Ctrl", "Shift", "↵"], "逐张放")}{/if}{#if panel.mode === "quick"}{@render keys(["空格"], "选 / 不选")}{/if}{@render keys(["Esc"], panel.previewOpen ? "收回" : panel.searching ? "清空搜索" : "清空已选")}{/if}
        {:else if panel.currentItem?.action}
          {@render keys(["↵"], "打开设置")}{@render keys(["Esc"], "清空搜索")}
        {:else if panel.heldModifier === "shift"}
          {@render keys(["Shift", "↵"], "只复制这一张，不粘贴")}
        {:else if panel.heldModifier === "ctrl"}
          {#if panel.mode === "search"}{@render keys(["Ctrl", "1–7"], "取用对应条目")}{/if}{@render keys(["Ctrl", "↵"], "纯文本")}{@render keys(["Ctrl", "D"], panel.currentItem?.favorite ? "取消收藏" : "设为收藏")}{#if panel.canEdit(panel.currentItem)}{@render keys(["Ctrl", "E"], "编辑")}{@render keys(["Ctrl", "J"], "去换行粘贴")}{/if}{#if panel.undo}{@render keys(["Ctrl", "Z"], "撤销删除")}{/if}
        {:else if panel.previewOpen}
          {@render keys(["↵"], panel.pasteLabel)}{@render keys(["←", "→"], "换一条")}{@render keys(["↑", "↓"], "滚动")}{#if image}{@render keys(["Z"], panel.previewZoom === "fit" ? "查看原图" : "适应窗口")}{:else}{@render keys(["Ctrl", "C"], "复制选中的字")}{/if}{@render keys(["Tab"], "收回")}
        {:else if panel.mode === "search"}
          {@render keys(["↵"], panel.pasteLabel)}{@render keys(["Ctrl", "1–7"], "直接贴")}{@render keys(["Tab"], panel.filterHint ? `只看“${panel.filterHint.label}”` : "放大")}{@render keys(["Esc"], panel.searching ? "清空" : "收起")}
        {:else}
          {@render keys(["↵"], "粘贴")}{@render keys(["1–7"], "直接贴")}{@render keys(["空格"], "多选")}{@render keys(["←", "→"], "最近 / 收藏")}{@render keys(["Tab"], "放大")}
        {/if}
      </div>
    {/if}
    {#if toast}
      <div class="toast" style={`left:${left + 4}px;top:${ORIGIN_Y + PANEL_H - 40}px`}><Footer {panel} /></div>
    {:else if panel.mode === "quick" && !panel.previewOpen}
      <button class="trash-link" type="button" tabindex="-1" title="在设置里查看回收站" style={`right:${WINDOW_W - ORIGIN_X - PANEL_W + 14}px;top:${ORIGIN_Y + PANEL_H - 32}px`}
        onpointerdown={(event) => event.preventDefault()} onclick={panel.openTrash}>回收站</button>
    {/if}
    <PanelTools {panel} />
    <EditOverlay {panel} />
  {:else if panel.interaction === "passive"}
    <div class="passive-card" data-hit><Preview {panel} item={panel.currentItem} compact /></div>
    <div class="toast passive" style="left:480px;top:445px"><Footer {panel} /></div>
  {/if}
</section>

<style>
  .hand-view { position: relative; width: 100%; height: 100%; color: var(--hand-ink); --accent:var(--hand-seal); --text:var(--hand-ink); --muted:var(--hand-ink-2); --faint:var(--hand-ink-3); --line:var(--hand-line-strong); --line-soft:var(--hand-line); --panel:var(--hand-card); --panel-raised:var(--hand-paper); --preview:var(--hand-card); }
  .hand-view > :is(.mat, .search-float, .top, .group-head, .blank-row, .slot, .hint) { position: absolute; left: 0; top: 0; }
  .banner-float { position: absolute; z-index: 150; left: 50%; top: 52px; width: 520px; transform: translateX(-50%); }
  .mat { z-index: 4; border-radius: 12px; background: var(--hand-paper); box-shadow: var(--hand-pop); animation: appear 160ms linear; }
  .search-float { z-index: 130; height: 32px; }
  .top { z-index: 100; height: 28px; display: flex; align-items: center; gap: 10px; }
  .tabs { flex: none; height: 28px; display: flex; gap: 2px; padding: 2px; border-radius: 8px; background: var(--hand-card-back); }
  .tabs button { min-width: 48px; height: 24px; padding: 0 12px; border: 0; border-radius: 6px; background: transparent; color: var(--hand-ink-2); font-size: 13px; }
  .tabs button:hover { color: var(--hand-ink); }
  .tabs button.on { background: var(--hand-card); box-shadow: 0 0 0 1px var(--hand-line), 0 1px 2px rgba(0,0,0,.08); color: var(--hand-ink); font-weight: 600; }
  .settings-link { flex: none; height: 24px; margin-left: auto; padding: 0 4px; }
  .settings-link, .blank-row button { color: var(--hand-ink-2); border: 0; background: transparent; font-size: 13px; }
  .settings-link:hover, .blank-row button { color: var(--hand-seal); text-decoration: underline; }
  .position { min-width: 0; overflow: hidden; color: var(--hand-ink-3); font-size: 12px; text-overflow: ellipsis; white-space: nowrap; }
  .position b { color: var(--hand-ink-2); font-weight: 600; }
  .group-head { z-index: 12; display: flex; align-items: center; padding-left: 8px; color: var(--hand-ink-3); font-size: 12px; white-space: nowrap; }
  .blank-row { z-index: 20; min-height: 88px; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 6px; padding: 12px 20px; color: var(--hand-ink-2); font-size: 13px; line-height: 1.6; text-align: center; }
  .slot { z-index: 20; width: 0; height: 0; }
  .slot:has(:global(.dragging)) { z-index: 400; }
  .hint { z-index: 120; height: 32px; display: flex; align-items: center; gap: 14px; color: var(--hand-ink-2); font-size: 12px; white-space: nowrap; }
  .hint span { display: inline-flex; align-items: center; gap: 4px; }
  .hint b { color: var(--hand-seal); }
  kbd { min-width: 20px; height: 20px; display: inline-flex; align-items: center; justify-content: center; padding: 0 5px; border-radius: 4px; background: var(--hand-key); box-shadow: inset 0 0 0 1px var(--hand-key-line); color: var(--hand-ink); font: 600 12px/1 var(--font-ui); }
  .toast { position: absolute; z-index: 145; max-width: 780px; }
  .toast.passive { translate: -50% 0; max-width: 720px; }
  .trash-link { position: absolute; z-index: 100; height: 24px; padding: 0 6px; border: 0; background: transparent; color: var(--hand-ink-3); font-size: 12px; }
  .trash-link:hover { color: var(--hand-ink); }
  .passive-card { position: absolute; left: 50%; top: 40px; width: 520px; max-height: 360px; padding: 20px; overflow: auto; transform: translateX(-50%); border-radius: 12px; background: var(--hand-card); box-shadow: var(--hand-pop); }
  @keyframes appear { from { opacity: 0; } to { opacity: 1; } }
  :global(html[data-motion="none"]) .mat, :global(html[data-reduce-motion="true"]) .mat { animation: none; }
</style>
