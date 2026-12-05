<script lang="ts">
  import { isMac, keyLabel } from "../platform";
  // 手牌的唯一摆放入口：一列横条，按列表版面算出每一行的位置和尺寸；以 id 为 key，换选中、滚动时同一个元素补间。
  import type { PanelState } from "../state.svelte";
  import { reducedMotion } from "../preferences";
  import HandCard from "./HandCard.svelte";
  import SearchBox from "./SearchBox.svelte";
  import PreviewOverlay from "./PreviewOverlay.svelte";
  import Preview from "./Preview.svelte";
  import RecordBanner from "./RecordBanner.svelte";
  import Footer from "./Footer.svelte";
  import { cardLabel, COMP_H, FAN, HEAD_H, ORIGIN_X, ORIGIN_Y, ROW_W, ROW_X, SPREAD_TOP, SPREAD_VIEW, SPREAD_W, type Box } from "../cards";

  let { panel }: { panel: PanelState } = $props();
  const WINDOW_W = 960;
  const MOVE_MS = 180;
  const SEARCH_W = 248;

  const view = { top: ORIGIN_Y + SPREAD_TOP, bottom: ORIGIN_Y + SPREAD_TOP + SPREAD_VIEW };
  const instant = () => panel.motion === "none" || reducedMotion();

  type Entry = { index: number; box: Box; keycap: string; z: number; order: number; clip: string };
  const entries = $derived.by((): Entry[] => {
    const items = panel.handSource;
    const layout = panel.spread;
    return layout.rendered.map((index, order) => {
      const row = layout.rows[index];
      const y = view.top + row.y - layout.scroll;
      const digit = layout.visible.indexOf(index);
      const keycap = digit >= 0 && digit < FAN ? (panel.searching ? `Ctrl ${digit + 1}` : String(digit + 1)) : index === panel.selected ? "↵" : "";
      // 按可视区裁掉越界部分。
      const top = Math.max(0, view.top - y), bottom = Math.max(0, y + row.h - view.bottom);
      const clip = top > 0.5 || bottom > 0.5 ? `inset(${top}px -24px ${bottom}px -24px)` : "";
      return { index, order, clip, box: { x: ORIGIN_X + ROW_X, y, w: ROW_W, h: row.h, r: 0 }, keycap, z: index === panel.selected ? 60 : 20 + Math.min(order, 30) };
    }).filter((entry) => items[entry.index]);
  });

  const heads = $derived(panel.spread.heads.map((head) => ({ ...head, y: view.top + head.y - panel.spread.scroll }))
    .filter((head) => head.y >= view.top - 2 && head.y + HEAD_H <= view.bottom + 2));
  const tabs = $derived(!panel.searching);

  // 拖动松手：还在列表里算取消。
  const inside = (x: number, y: number) => x >= ORIGIN_X && x <= ORIGIN_X + SPREAD_W && y >= ORIGIN_Y && y <= ORIGIN_Y + COMP_H;

  // 新出现的行淡入；不再匹配的原地缩到 0.96 淡出。
  function rowIn(_node: HTMLElement) {
    return { duration: instant() ? 100 : 140, css: (t: number) => `opacity:${t}` };
  }
  function cardOut(_node: HTMLElement) {
    if (instant()) return { duration: 100, css: (t: number) => `opacity:${t}` };
    return { duration: 160, css: (t: number) => `opacity:${t};transform:scale(${0.96 + 0.04 * t})`, };
  }

  // 按键提示只有一处：列表底部；只列当前能用的键。
  const toast = $derived(!!(panel.feedback || panel.notice || panel.undo || panel.message || panel.holdDelete?.phase === "hint"));
  const showHint = $derived(panel.handSource.length > 0 && !panel.previewOpen && !panel.dragging && !toast);

  let wheelSum = 0;
  function wheel(event: WheelEvent) {
    wheelSum += event.deltaY || event.deltaX;
    if (Math.abs(wheelSum) < 50) return;
    const direction = wheelSum > 0 ? 1 : -1;
    wheelSum = 0;
    panel.wheel(direction);
  }
</script>

{#snippet keys(list: string[], label: string)}<span>{#each list as key}<kbd>{keyLabel(key)}</kbd>{/each}{label}</span>{/snippet}

<section class="hand-view" class:searching={panel.searching} aria-label="手牌" onwheel={wheel}>
  <!-- 真实输入框始终在 DOM 里（焦点和输入法要靠它）。放在 interactive 判断之外：
       激活式面板（管理员前台）准备焦点期间 interactive 还是 false，输入框也必须已经挂载、且之后不再换。 -->
  {#if panel.inputSurface}
    <div class="search-float" class:wide={!tabs} data-hit style={`translate:${ORIGIN_X + ROW_X}px ${ORIGIN_Y + 8}px`}><SearchBox {panel} /></div>
  {/if}
  {#if panel.interactive || (panel.warming && !panel.visible)}
    <div class="banner-float"><RecordBanner {panel} /></div>

    <!-- 垫在列表下面的纸色底板（616 × 460），也是命中区域。 -->
    <div class="mat" data-hit style={`translate:${ORIGIN_X}px ${ORIGIN_Y}px;width:${SPREAD_W}px;height:${COMP_H}px`}></div>

    {#if tabs}
      <div class="tabs" role="tablist" aria-label="最近 / 收藏" data-hit style={`translate:${ORIGIN_X + ROW_X + SEARCH_W + 10}px ${ORIGIN_Y + 10}px`}>
        {#each [["recent", "最近"], ["favorites", "收藏"]] as [list, label] (list)}
          <button type="button" role="tab" tabindex="-1" aria-selected={panel.handList === list} class:on={panel.handList === list}
            onpointerdown={(event) => event.preventDefault()} onclick={() => panel.switchHandList(list as "recent" | "favorites")}>{label}</button>
        {/each}
      </div>
    {/if}
    <div class="position" data-hit style={`right:${WINDOW_W - ORIGIN_X - SPREAD_W + 12}px;top:${ORIGIN_Y + 12}px`}>
      {#if !panel.handSource.length}{panel.searching ? `没找到“${panel.query}”` : "还没复制过东西"}
      {:else if panel.searching}找到 <b>{panel.filtered.length}</b> 张{#if !panel.currentItem?.action} · 第 {panel.selected + 1 - panel.searchActions.length} 张{/if}
      {:else}第 <b>{panel.selected + 1}</b> 张，共 {panel.handSource.length} 张{#if panel.arrivals && panel.handList === "recent"} · 新来 {panel.arrivals} 张{/if}{/if}
    </div>
    {#each heads as head (`${head.name}:${head.index}`)}
      <div class="group-head" style={`translate:${ORIGIN_X + ROW_X}px ${head.y}px;width:${ROW_W}px`}><b>{head.name}</b><span>{head.count} 张</span></div>
    {/each}
    {#if !panel.handSource.length}
      <div class="blank-row" data-hit style={`translate:${ORIGIN_X + ROW_X}px ${view.top}px;width:${ROW_W}px`}>
        {panel.searching ? `没找到“${panel.query}”。${"换个短点的词试试。按 Esc 回到全部。".replace("Esc", keyLabel("Esc"))}` : "复制点什么，它就出现在这里。文字、图片、文件都可以。"}
      </div>
    {/if}

    {#each entries as entry (panel.handSource[entry.index].id)}
      {@const item = panel.handSource[entry.index]}
      <div class="slot" style={`z-index:${entry.z}`} in:rowIn out:cardOut>
        <HandCard {panel} {item} index={entry.index} kind={panel.kinds[entry.index]} box={entry.box}
          selected={entry.index === panel.selected} keycap={entry.keycap} clip={entry.clip} {inside} duration={MOVE_MS} />
      </div>
    {/each}

    {#if panel.stack.length}
      <div class="stack" data-hit>
        <span>已选 <b>{panel.stack.length}</b> 张</span>
        {#each panel.stack.slice(-6) as item, index (item.id)}<div><em>{panel.stack.length - Math.min(6, panel.stack.length) + index + 1}</em>{cardLabel(item)}</div>{/each}
      </div>
    {/if}

    {#if showHint}
      <div class="hint" data-hit style={`translate:${ORIGIN_X + ROW_X + 4}px ${ORIGIN_Y + COMP_H - 38}px`}>
        {#if panel.stack.length}
          {#if panel.heldModifier === "ctrl"}{@render keys(["Ctrl", "↵"], "按纯文本一起粘贴")}{#if !isMac}{@render keys(["Ctrl", "Shift", "↵"], "逐张放")}{/if}
          {:else}{@render keys(["↵"], "一起粘贴")}{#if !isMac}{@render keys(["Ctrl", "Shift", "↵"], "逐张放")}{/if}{#if !panel.searching}{@render keys(["Backspace"], "放回一张")}{/if}{/if}
        {:else if panel.currentItem?.action}
          {@render keys(["↵"], "打开设置")}{@render keys(["↓"], "看搜索结果")}{@render keys(["Esc"], "清空搜索")}
        {:else if panel.currentItem?.guide_id}
          {@render keys(["↑", "↓"], "选择")}{@render keys([isMac && panel.mode === "quick" ? "Backspace" : "Delete"], "扔掉")}{@render keys(["Tab"], "看全")}{@render keys(["Esc"], panel.searching ? "清空搜索" : "收起")}
        {:else if panel.heldModifier === "shift"}
          {@render keys(["Shift", "↵"], "只复制这一张，不粘贴")}
        {:else if panel.heldModifier === "ctrl"}
          {#if panel.searching}{@render keys(["Ctrl", "1–7"], "粘贴对应一张")}{/if}{@render keys(["Ctrl", "↵"], "按纯文本粘贴")}{@render keys(["Ctrl", "D"], panel.currentItem?.favorite ? "取消收藏" : "设为收藏")}{#if panel.undo}{@render keys(["Ctrl", "Z"], "撤销删除")}{/if}
        {:else if panel.searching}
          {@render keys(["↑", "↓"], "选择")}{@render keys(["↵"], "粘贴")}{@render keys(["Ctrl"], "+数字 粘贴")}{@render keys(["Tab"], "看全")}{@render keys(["Esc"], "清空搜索")}
        {:else}
          {@render keys(["↑", "↓"], "选择")}{@render keys(["↵"], "粘贴")}{@render keys(["1–7"], "直接贴")}{@render keys(["←", "→"], "最近 / 收藏")}{@render keys(["空格"], "多选")}{@render keys(["Tab"], "看全")}
        {/if}
      </div>
    {/if}
    {#if toast}
      <div class="toast" style={`left:${ORIGIN_X + ROW_X + 4}px;top:${ORIGIN_Y + COMP_H - 44}px`}><Footer {panel} /></div>
    {:else if !panel.searching}
      <button class="trash-link" type="button" tabindex="-1" data-hit title="在设置里查看回收站" style={`right:${WINDOW_W - ORIGIN_X - SPREAD_W + 12}px;top:${ORIGIN_Y + COMP_H - 36}px`}
        onpointerdown={(event) => event.preventDefault()} onclick={panel.openTrash}>回收站</button>
    {/if}
    <PreviewOverlay {panel} />
  {:else if panel.interaction === "passive"}
    <div class="passive-card" data-hit><Preview {panel} item={panel.currentItem} compact /></div>
    <div class="toast passive" style="left:480px;top:445px"><Footer {panel} /></div>
  {/if}
</section>

<style>
  .hand-view { position: relative; width: 100%; height: 100%; color: var(--hand-ink); pointer-events: none; --accent:var(--hand-seal); --text:var(--hand-ink); --muted:var(--hand-ink-2); --faint:var(--hand-ink-3); --line:var(--hand-line-strong); --line-soft:var(--hand-line); --panel:var(--hand-card); --panel-raised:var(--hand-paper); --preview:var(--hand-card); }
  .hand-view :global([data-hit]) { pointer-events: auto; }
  .hand-view > :is(.mat, .search-float, .tabs, .group-head, .blank-row, .slot, .hint) { position: absolute; left: 0; top: 0; }
  .banner-float { position: absolute; z-index: 150; left: 50%; top: 52px; width: 520px; transform: translateX(-50%); }
  .mat { z-index: 4; border-radius: 12px; background: var(--hand-paper); box-shadow: var(--hand-pop); animation: appear 160ms linear; }
  .search-float { z-index: 130; width: 248px; height: 32px; }
  /* 搜索时没有标签，搜索框加宽到位置条前面。 */
  .search-float.wide { width: 380px; }
  .tabs { z-index: 100; height: 28px; display: flex; gap: 2px; padding: 2px; border-radius: 8px; background: var(--hand-card-back); }
  .tabs button { min-width: 52px; height: 24px; padding: 0 12px; border: 0; border-radius: 6px; background: transparent; color: var(--hand-ink-2); font-size: 13px; }
  .tabs button:hover { color: var(--hand-ink); }
  .tabs button.on { background: var(--hand-card); box-shadow: 0 0 0 1px var(--hand-line), 0 1px 2px rgba(0,0,0,.08); color: var(--hand-ink); font-weight: 600; }
  .position { position: absolute; z-index: 100; height: 24px; padding: 0 10px; border-radius: 12px; background: var(--hand-paper); box-shadow: 0 0 0 1px var(--hand-line); color: var(--hand-ink-3); font-size: 12px; line-height: 24px; white-space: nowrap; }
  .position b { color: var(--hand-ink-2); font-weight: 600; }
  .group-head { z-index: 12; height: 28px; display: flex; align-items: flex-end; gap: 8px; padding: 0 8px 6px; color: var(--hand-ink-3); font-size: 12px; line-height: 16px; white-space: nowrap; }
  .group-head::after { content: ""; flex: 1; height: 1px; margin-bottom: 7px; background: var(--hand-line); }
  .group-head b { color: var(--hand-ink-2); font-weight: 600; }
  .blank-row { z-index: 20; height: 64px; display: grid; place-items: center; border-radius: 8px; outline: 1.5px dashed var(--hand-line-strong); outline-offset: -1.5px; color: var(--hand-ink-2); font-size: 13px; }
  .slot { width: 0; height: 0; }
  .slot:has(:global(.dragging)) { z-index: 400 !important; }
  .stack { position: absolute; z-index: 110; left: 8px; bottom: 13px; width: 96px; display: grid; gap: 4px; }
  .stack > span { color: var(--hand-ink-2); font-size: 12px; }
  .stack > span b { color: var(--hand-seal); }
  .stack > div { height: 24px; display: flex; align-items: center; gap: 5px; padding: 0 6px; overflow: hidden; border-radius: 6px; background: var(--hand-paper); box-shadow: 0 0 0 1px var(--hand-line); font-size: 12px; white-space: nowrap; }
  .stack em { color: var(--hand-ink-3); font-style: normal; }
  .hint { z-index: 120; height: 32px; display: flex; align-items: center; gap: 12px; padding: 0 4px; color: var(--hand-ink-2); font-size: 12px; white-space: nowrap; }
  .hint span { display: inline-flex; align-items: center; gap: 4px; }
  kbd { min-width: 20px; height: 20px; display: inline-flex; align-items: center; justify-content: center; padding: 0 5px; border-radius: 4px; background: var(--hand-key); box-shadow: inset 0 0 0 1px var(--hand-key-line), inset 0 -1px 0 var(--hand-key-line); color: var(--hand-ink); font: 600 12px/1 var(--font-ui); }
  .toast { position: absolute; z-index: 140; max-width: 600px; }
  .toast.passive { translate: -50% 0; max-width: 720px; }
  .trash-link { position: absolute; z-index: 100; height: 24px; padding: 0 6px; border: 0; background: transparent; color: var(--hand-ink-3); font-size: 12px; }
  .trash-link:hover { color: var(--hand-ink); }
  .passive-card { position: absolute; left: 50%; top: 40px; width: 520px; max-height: 360px; padding: 20px; overflow: auto; transform: translateX(-50%); border-radius: 12px; background: var(--hand-card); box-shadow: var(--hand-pop); }
  @keyframes appear { from { opacity: 0; } to { opacity: 1; } }
  :global(html[data-motion="none"]) .mat, :global(html[data-reduce-motion="true"]) .mat { animation: none; }
</style>
