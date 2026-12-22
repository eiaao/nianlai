<script lang="ts">
  import { keyLabel } from "../platform";
  import { onDestroy, tick, untrack } from "svelte";
  import * as ipc from "../ipc";
  import type { HistoryItem, ImageView, PathCheck, TextChunk } from "../ipc";
  import { count } from "../format";
  import type { PanelState } from "../state.svelte";
  import { cardKind, colorValue, isMono } from "../cards";
  import { PANEL_ACTION_COPY } from "../panelActions";

  // 预览的内容：全文、图片、颜色、文件。wide 是放大后的样子（图片用原图、可切原尺寸，文字可以选）；
  // compact 是只读提示里的小样子，只用列表里的摘要，不另外读库。
  let { panel, item, wide = false, compact = false }: { panel: PanelState; item: HistoryItem | null; wide?: boolean; compact?: boolean } = $props();
  let root: HTMLDivElement;
  const kind = $derived(item ? cardKind(item) : "short");
  const rich = $derived(item?.kind === "富文本");
  const color = $derived(item ? colorValue(item.preview ?? "") : null);

  // 文件条目：现查每个路径还在不在（M2-3）。切换条目时旧的结果作废。
  let paths = $state<PathCheck[] | null>(null);
  let pathsFor = -1;
  $effect(() => {
    const id = item?.id ?? -1;
    const files = kind === "file";
    if (id === pathsFor) return;
    pathsFor = id;
    paths = null;
    if (!files) return;
    void ipc.getFilePaths(id).then((result) => { if (pathsFor === id) paths = result; }).catch(() => {});
  });
  const mark = $derived(item?.file_state ?? null);

  // 图片：先用列表已经取过的小图顶上，停一下再换清楚的；放大后用原图。切换条目时旧的结果作废。
  const THUMB = 320, CLEAR = 820, SETTLE_MS = 90;
  let image = $state<ImageView | null>(null);
  let imageFailed = $state(false);
  let imageFor = "";
  let imageId = -1;
  // 计时器只在换图时清：小图加载好也会让下面的副作用重跑，不能因此取消清楚的那张。
  let clearer: ReturnType<typeof setTimeout> | undefined;
  onDestroy(() => clearTimeout(clearer));
  $effect(() => {
    const id = item && kind === "image" ? item.id : -1;
    const key = id < 0 ? "" : `${id}:${wide}`;
    if (key === imageFor) return;
    imageFor = key;
    clearTimeout(clearer);
    if (id !== imageId) image = null;
    imageId = id;
    imageFailed = false;
    if (!key) return;
    const load = (max: number | null) => ipc.getImage(id, max)
      .then((result) => { if (imageFor === key) { if (result) image = result; else imageFailed = !image; } })
      .catch(() => { if (imageFor === key) imageFailed = !image; });
    if (untrack(() => !image)) void load(THUMB);
    if (!compact) clearer = setTimeout(() => void load(wide ? null : CLEAR), wide ? 0 : SETTLE_MS);
  });
  const fit = $derived(!wide || panel.previewZoom === "fit");
  let stage = $state<HTMLDivElement>();
  let stageSize = $state({ width: 0, height: 0 });
  const scale = $derived(image && stageSize.width ? Math.min(1, stageSize.width / image.width, stageSize.height / image.height) : 1);
  function measure(node: HTMLElement) {
    const observer = new ResizeObserver(() => { stageSize = { width: node.clientWidth - 2, height: node.clientHeight - 2 }; });
    observer.observe(node);
    return { destroy: () => observer.disconnect() };
  }
  // 原尺寸时按住拖动平移。
  function pan(node: HTMLElement) {
    let start: { x: number; y: number; left: number; top: number } | null = null;
    const down = (event: PointerEvent) => {
      if (fit || event.button !== 0) return;
      start = { x: event.clientX, y: event.clientY, left: node.scrollLeft, top: node.scrollTop };
      node.setPointerCapture(event.pointerId);
      event.preventDefault();
    };
    const move = (event: PointerEvent) => {
      if (!start) return;
      node.scrollLeft = start.left - (event.clientX - start.x);
      node.scrollTop = start.top - (event.clientY - start.y);
    };
    const up = () => { start = null; };
    node.addEventListener("pointerdown", down);
    node.addEventListener("pointermove", move);
    node.addEventListener("pointerup", up);
    node.addEventListener("pointercancel", up);
    return { destroy: () => { node.removeEventListener("pointerdown", down); node.removeEventListener("pointermove", move); node.removeEventListener("pointerup", up); node.removeEventListener("pointercancel", up); } };
  }

  // 全文（M2-7）：先取前 2,000 字，滚到底再取其余。列表里的摘要只有前 300 字，全文到之前先显示它。
  // 搜到的词不在前面时多取一些，好让它显示出来；再长就不找了。
  const FIRST_CHUNK = 2000, HIT_CHUNK = 20_000;
  let full = $state<TextChunk | null>(null);
  let fullFor = -1;
  let loadingRest = false;
  const textual = $derived(kind !== "image" && kind !== "file");
  $effect(() => {
    const id = !compact && item && textual && !item.guide_id && !item.action ? item.id : -1;
    if (id === fullFor) return;
    fullFor = id; full = null; loadingRest = false;
    if (id < 0) return;
    void ipc.getFullText(id, FIRST_CHUNK).then((chunk) => { if (fullFor === id) full = chunk; }).catch(() => {});
  });
  const hasHit = (text: string) => panel.hitWords.some((word) => text.toLowerCase().includes(word.toLowerCase()));
  $effect(() => {
    const id = fullFor;
    if (!full || !panel.hitWords.length || full.shown >= full.total || full.shown >= HIT_CHUNK || hasHit(full.text)) return;
    void ipc.getFullText(id, HIT_CHUNK).then((chunk) => { if (fullFor === id && chunk && hasHit(chunk.text)) full = chunk; }).catch(() => {});
  });
  // 头部按全文的字数显示（摘要的字数不准）。
  $effect(() => { if (!compact) panel.fullChars = full?.total ?? null; });
  const body = $derived(full?.text ?? item?.preview ?? "");
  // 特别长的文字不标命中：逐字拆开太慢。
  const parts = $derived(panel.hitWords.length && body.length <= HIT_CHUNK ? panel.highlights(body) : null);
  // 换了条目或搜索词：回到开头；第一次出现命中时滚过去。之后接着加载后文不再动滚动位置。
  let opened = "", placed = "";
  $effect(() => {
    const key = `${item?.id}|${panel.hitWords.join(" ")}`;
    void parts;
    void tick().then(() => {
      const box = root?.parentElement;
      if (!box || compact) return;
      if (opened !== key) { opened = key; placed = ""; box.scrollTop = 0; }
      const hit = placed === key ? null : root.querySelector<HTMLElement>("mark");
      if (hit) { placed = key; box.scrollTop = Math.max(0, hit.offsetTop - box.clientHeight / 3); }
    });
  });
  function loadRest(node: HTMLElement) {
    const observer = new IntersectionObserver((entries) => {
      const id = fullFor;
      if (!entries.some((entry) => entry.isIntersecting) || !full || full.shown >= full.total || loadingRest) return;
      loadingRest = true;
      void ipc.getFullText(id, null).then((chunk) => { if (fullFor === id) full = chunk; }).catch(() => {}).finally(() => { loadingRest = false; });
    });
    observer.observe(node);
    return { destroy: () => observer.disconnect() };
  }
  const fileName = (path: string) => path.split(/[\\/]/).filter(Boolean).pop() ?? path;
</script>

{#snippet content()}{#if parts}{#each parts as part}{#if part.hit}<mark>{part.text}</mark>{:else}{part.text}{/if}{/each}{:else}{body || "（空白）"}{/if}{/snippet}

<div bind:this={root} class="preview-swap" class:compact class:wide class:picture={kind === "image" && !item?.action}>
  {#if !item}
    <div class="empty-preview">
      <strong>{panel.query ? `没找到“${panel.query}”` : "还没复制过东西"}</strong>
      <p>{panel.query ? "换个短点的词试试。按 Esc 回到全部。".replace("Esc", keyLabel("Esc")) : "复制点什么，它就出现在这里。"}</p>
    </div>
  {:else}
    {#if item.favorite && item.note}<p class="favorite-note">{item.note}</p>{/if}
    {#if item.action}
      <p class="preview-text">{PANEL_ACTION_COPY[item.action].body.replace("↵", keyLabel("↵"))}</p>
    {:else if kind === "image"}
      <div class="image-stage" class:original={!fit} bind:this={stage} use:measure use:pan role="img" aria-label={item.preview || "图片记录"}>
        {#if image}
          <img src={image.url} alt="" draggable="false" style={fit ? `width:${image.width * scale}px;height:${image.height * scale}px` : `width:${image.width}px;height:${image.height}px`} />
        {:else if imageFailed}
          <span class="image-missing">这张图片没法显示</span>
        {/if}
      </div>
    {:else if kind === "color" && color}
      <div class="color-block" role="img" style={`background-color: ${color.hex}`} aria-label={`颜色 ${color.value}`}></div>
      <div class="color-channels">HEX　{color.hex}<br>RGB　{color.rgb.join(", ")}<br>HSL　{color.hsl[0]}°, {color.hsl[1]}%, {color.hsl[2]}%</div>
    {:else if kind === "file"}
      <ul class="file-list">
        {#if paths}
          {#each paths as entry}
            <li class={entry.state}>
              {#if entry.state === "missing"}<b class="file-state" aria-label="不在了">✕</b>{:else if entry.state === "unknown"}<b class="file-state" aria-label="连不上">?</b>{:else}<svg viewBox="0 0 20 20" fill="none" aria-hidden="true"><path d="M5 2.5h6l4 4v11H5v-15Z M11 2.5v4h4" stroke="currentColor"/></svg>{/if}
              <span class="file-copy"><span>{fileName(entry.path)}</span><code>{entry.path}</code></span>
              {#if entry.state === "missing"}<small>不在了</small>{:else if entry.state === "unknown"}<small>连不上</small>{/if}
            </li>
          {/each}
        {:else}
          {#each item.file_names as name}
            <li><svg viewBox="0 0 20 20" fill="none" aria-hidden="true"><path d="M5 2.5h6l4 4v11H5v-15Z M11 2.5v4h4" stroke="currentColor"/></svg><span>{name}</span></li>
          {:else}
            <li><span>文件名称不可用</span></li>
          {/each}
        {/if}
      </ul>
      {#if mark?.state === "missing"}
        <p class="file-note">原文件不在了，贴不了</p>
      {:else if mark?.state === "partial"}
        <p class="file-note">有 {mark.missing} 个不在了，只贴剩下的 {mark.total - mark.missing} 个</p>
      {:else if mark?.state === "unknown"}
        <p class="file-note neutral">网络位置连不上，暂时不知道还在不在</p>
      {:else}
        <p class="preview-note">只记文件在哪，不存文件本身</p>
      {/if}
    {:else}
      <p class="preview-text" class:mono={isMono(item.preview ?? "", kind)} class:selectable={wide}>{@render content()}</p>
      {#if full && full.shown < full.total}
        <div class="cut" use:loadRest>先显示 {count(full.shown)} 字，往下滚看剩下的 {count(full.total - full.shown)} 字</div>
      {/if}
      {#if rich}<p class="preview-note">这里只显示文字，不显示原来的格式</p>{/if}
    {/if}
    {#if item.partial}<p class="partial">有些格式没记下，这里只显示记下的部分</p>{/if}
  {/if}
</div>

<style>
  .preview-swap { position: relative; min-height: 100%; }
  .picture { height: 100%; display: flex; flex-direction: column; }
  .favorite-note { margin: 0 0 12px; padding-left: 10px; border-left: 2px solid var(--line); color: var(--muted); font-size: 12px; line-height: 1.6; white-space: pre-wrap; }
  .picture .favorite-note { margin: 10px 16px; }
  .preview-text { margin: 0; color: var(--text); font-size: 14px; line-height: 1.75; overflow-wrap: anywhere; white-space: pre-wrap; }
  .preview-text.mono { font: 13px/1.65 var(--font-mono); }
  .preview-note { margin: var(--space-4) 0 0; color: var(--muted); font-size: 12px; line-height: 1.75; }
  mark { padding: 0 1px; border-radius: 2px; background: var(--hand-mark); box-shadow: inset 0 -1.5px 0 var(--hand-line-strong); color: inherit; }
  .image-stage { flex: 1; min-height: 0; display: grid; place-items: center; overflow: hidden; background: repeating-conic-gradient(color-mix(in srgb, var(--line) 22%, transparent) 0 25%, transparent 0 50%) 0 0 / 16px 16px; }
  .image-stage img { display: block; max-width: none; user-select: none; }
  /* 原尺寸：可以拖动或用方向键平移，不显示滚动条。 */
  .image-stage.original { display: block; overflow: auto; cursor: grab; scrollbar-width: none; }
  .image-stage.original::-webkit-scrollbar { display: none; }
  .image-stage.original:active { cursor: grabbing; }
  .image-missing { color: var(--faint); font-size: 12px; }
  .selectable { user-select: text; cursor: text; }
  .selectable::selection, .selectable *::selection { background: color-mix(in srgb, var(--accent) 30%, transparent); }
  .cut { display: flex; align-items: center; gap: 10px; margin: 14px 0 0; color: var(--faint); font-size: 12px; white-space: nowrap; }
  .cut::before, .cut::after { content: ""; flex: 1; height: 1px; background: repeating-linear-gradient(90deg, var(--line) 0 4px, transparent 4px 8px); }
  .color-block { height: 120px; border-radius: 8px; box-shadow: inset 0 0 0 1px var(--line); }
  .color-channels { margin-top: 14px; color: var(--text); font: 13px/1.9 var(--font-mono); }
  .file-list { margin: 0; padding: 0; list-style: none; }
  .file-list li { display: flex; align-items: flex-start; gap: 8px; padding: 10px 0; border-bottom: 1px solid var(--line-soft); font-size: 13px; overflow-wrap: anywhere; }
  .file-list li:first-child { padding-top: 0; }
  .file-list svg { width: 18px; height: 18px; flex: none; }
  .file-state { width: 18px; flex: none; text-align: center; font: 600 12px/18px var(--font-mono); }
  .file-list li.missing .file-state, .file-list li.missing small { color: var(--state-caution); }
  .file-list li.unknown .file-state, .file-list li.unknown small { color: var(--faint); }
  .file-list li.missing .file-copy > span { color: var(--muted); }
  .file-copy { min-width: 0; flex: 1; display: grid; gap: 3px; }
  .file-copy code { color: var(--faint); font: 12px/1.5 var(--font-mono); overflow-wrap: anywhere; }
  .file-list small { flex: none; font-size: 12px; line-height: 18px; }
  .file-note { margin: var(--space-4) 0 0; padding: 8px 10px; border-left: 2px solid var(--state-caution); background: color-mix(in srgb, var(--state-caution) 8%, transparent); color: var(--muted); font-size: 12px; line-height: 1.7; }
  .file-note.neutral { border-left-color: var(--line); background: color-mix(in srgb, var(--line) 12%, transparent); }
  .partial { margin: var(--space-4) 0 0; color: var(--state-caution); font-size: 12px; line-height: 1.6; }
  .picture .partial { margin: 8px 16px; }
  .empty-preview { color: var(--muted); line-height: 1.8; }
  .empty-preview strong { color: var(--text); font-size: 15px; }
  .empty-preview p { margin: var(--space-2) 0 0; font-size: 12px; }
  .compact .image-stage { height: 82px; flex: none; }
  .compact .color-block { height: 52px; }
</style>
