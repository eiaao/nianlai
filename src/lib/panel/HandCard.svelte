<script lang="ts">
  import { t } from "../i18n.svelte";
  import { keyLabel } from "../platform";
  // 一张牌 = 列表里的一行。行高固定，位置由 HandPanel 算好传进来；全文和大图在右边的预览里看。
  import * as ipc from "../ipc";
  import type { HistoryItem, ImageView } from "../ipc";
  import type { PanelState } from "../state.svelte";
  import { type Box, type CardKind, briefOf, colorValue, fileExt, firstLine, hitStart, imageSize, kindName, linkParts, middleCut, ROW_UNITS } from "../cards";
  import { sourceIcon } from "../icons";
  import { panelActionCopy } from "../panelActions";

  let { panel, item, index, kind, box, selected, keycap, clip, duration, inside }: {
    panel: PanelState; item: HistoryItem; index: number; kind: CardKind; box: Box; selected: boolean;
    /** 键帽文字："1"…"7"、"↵" 或空。已选的换成第几个选的。 */
    keycap: string; clip: string; duration: number;
    /** 松手位置是否还在列表里（在里面算取消、弹回）。 */
    inside: (x: number, y: number) => boolean;
  } = $props();

  const text = $derived(briefOf(item));
  const action = $derived(item.action ? panelActionCopy(item.action) : null);
  const color = $derived(kind === "color" ? colorValue(text) : null);
  const icon = $derived(kind === "image" || kind === "color" || action ? null : sourceIcon(item));
  let iconFailed = $state(false);
  $effect(() => { void icon; iconFailed = false; });
  const flat = $derived(text.split("\n").map((line) => line.trim()).filter(Boolean).join("　"));
  const cut = $derived(panel.hitWords.length ? null : middleCut(text));
  // 搜索结果：命中在后半句时从命中前面一点开始显示；网址始终保留开头的域名。
  const host = $derived(kind === "link" && panel.hitWords.length ? linkParts(text)?.host ?? "" : "");
  const shown = $derived.by(() => { const link = host ? linkParts(text) : null; return link ? link.prefix + link.tail : flat; });
  const from = $derived(hitStart(shown, panel.hitWords, ROW_UNITS - host.length));
  const order = $derived(panel.stack.findIndex((entry) => entry.id === item.id) + 1);
  const taken = $derived(order > 0);
  const favorite = $derived(item.favorite);
  // 收藏列表里每张都是收藏，印记省掉；只在最近、搜索混排里出现。
  const showSeal = $derived(favorite && !(panel.handList === "favorites" && !panel.searching));
  const holding = $derived(panel.holdDelete?.id === item.id && panel.holdDelete.phase === "holding" ? panel.holdDelete : null);

  let image = $state<ImageView | null>(null);
  let imageFor = -1;
  $effect(() => {
    const id = kind === "image" ? item.id : -1;
    if (id === imageFor) return;
    imageFor = id;
    image = null;
    if (id < 0) return;
    void ipc.getImage(id, 320).then((result) => { if (imageFor === id) image = result; }).catch(() => {});
  });

  // ---------- 拖出去 ----------
  // 暂时关闭：牌拖出 960×540 窗口会被裁掉，方案（系统拖放 / 默认铺满工作区 / 拖动时临时扩窗）待定，
  // 见 internal 项目看板“待办候选”。关闭后单击照常粘贴，拖动不起作用。
  const DRAG_OUT = false;
  let drag = $state<{ x: number; y: number; out: boolean } | null>(null);
  let press: { x: number; y: number; id: number } | null = null;
  let dragged = false;
  function reset() {
    press = null; drag = null;
    panel.dragging = false;
  }
  function pointerDown(event: PointerEvent) {
    // 新的按下重新获得点击资格；上一次拖动即使没有补 click 也不会误吞这一次。
    dragged = false;
    if (event.button === 2) event.preventDefault();
    if (event.button !== 0 || taken || panel.busy) return;
    event.preventDefault();
    if (!DRAG_OUT) return;
    press ={ x: event.clientX, y: event.clientY, id: event.pointerId };
    (event.currentTarget as HTMLElement).setPointerCapture?.(event.pointerId);
  }
  function pointerMove(event: PointerEvent) {
    if (!press || event.pointerId !== press.id) return;
    const x = event.clientX - press.x, y = event.clientY - press.y;
    if (!drag && Math.hypot(x, y) < 6) return;
    // 拖动开始：命中区域扩到整个窗口（Panel 负责上报），牌不会被窗口区域裁掉。
    if (!drag) panel.dragging = true;
    drag = { x, y, out: !inside(event.clientX, event.clientY) };
  }
  function pointerUp(event: PointerEvent) {
    if (!press || event.pointerId !== press.id) return;
    const wasDrag = !!drag;
    const out = wasDrag && !inside(event.clientX, event.clientY);
    reset();
    // 拖动过就吞掉随后的 click：同一次按下只取用一次。
    dragged = wasDrag;
    // 松在列表以外才粘贴；后端目前只能粘贴到原光标处。松回里面算取消，牌弹回原位。
    if (out) panel.chooseByMouse(index, event);
  }
  function click(event: MouseEvent) {
    if (dragged) { dragged = false; event.preventDefault(); return; }
    panel.chooseByMouse(index, event);
  }

  const style = $derived.by(() => {
    const x = box.x + (drag?.x ?? 0), y = box.y + (drag?.y ?? 0);
    return `translate:${x}px ${y}px;width:${box.w}px;height:${box.h}px;--d:${duration}ms;${clip && !drag ? `clip-path:${clip};` : ""}`;
  });
  // 命中区域上报用的目标矩形：过渡期间与当前位置取并集。
  const target = $derived(`${box.x},${box.y},${box.x + box.w},${box.y + box.h}`);
</script>

{#snippet marked(value: string)}
  {#each panel.highlights(value) as part}{#if part.hit}<mark>{part.text}</mark>{:else}{part.text}{/if}{/each}
{/snippet}

<div
  class="card k-{kind}"
  class:on={selected} class:taken class:dragging={!!drag} class:favorite
  data-card-id={item.id}
  {style}
  data-hit
  data-hit-target={target}
  role="option"
  aria-selected={selected}
  aria-label={`${(!taken && keyLabel(keycap)) || index + 1}, ${item.title || firstLine(text) || kindName(kind)}${taken ? `, ${t("stack.order", { order })}` : ""}`}
  tabindex="-1"
  oncontextmenu={(event) => {
    event.preventDefault();
    if (!panel.interactive || panel.busy || action || taken || panel.imeActive || panel.searchPending || panel.editing) return;
    panel.selected = index;
    panel.filterOpen = false;
    panel.menu = { id: item.id, x: Math.min(event.clientX, 680), y: Math.min(event.clientY, 195) };
  }}
  onpointermove={pointerMove}
  onpointerdown={pointerDown}
  onpointerup={pointerUp}
  onpointercancel={reset}
  onlostpointercapture={() => { if (press) { dragged = !!drag; reset(); } }}
  onclick={click}
  onkeydown={(event) => { if (event.key === "Enter" && !taken) { event.stopPropagation(); void panel.choose(index, "paste", event); } }}
  onauxclick={(event) => { if (event.button === 1 && !taken) { event.preventDefault(); panel.chooseByMouse(index, event); } }}
>
  <div class="face">
    <span class="kc" class:pick={taken}>{taken ? order : keyLabel(keycap)}</span>
    {#if action}
      <span class="tm t-action"><svg width="18" height="18" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="3"/><path d="M12 2v3M12 19v3M2 12h3M19 12h3M4.9 4.9l2.1 2.1M17 17l2.1 2.1M4.9 19.1L7 17M17 7l2.1-2.1"/></svg></span>
    {:else if kind === "image"}
      <span class="tm thumb">{#if image}<img src={image.url} alt="" draggable="false" />{/if}</span>
    {:else if kind === "color" && color}
      <span class="tm swatch" style={`background:${color.hex}`}></span>
    {:else if icon && !iconFailed}
      <span class="tm app"><img src={icon} alt="" draggable="false" onerror={() => { iconFailed = true; }} /></span>
    {:else if kind === "file"}
      <span class="tm t-file"><svg viewBox="0 0 36 26" aria-hidden="true"><path d="M1.5 1.5h27l6 6v17h-33z"/><path d="M28.5 1.5v6h6"/></svg><span>{fileExt(item.file_names[0] ?? "")}</span></span>
    {:else if kind === "long"}
      <span class="tm t-long"><svg width="20" height="16" viewBox="0 0 20 16" aria-hidden="true"><path d="M3 3.5h14M3 8h14M3 12.5h8"/></svg></span>
    {:else if kind === "link"}
      <span class="tm t-link"><svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true"><path d="M4.5 11.5l7-7M6 4.5h5.5V10"/></svg></span>
    {:else if kind === "mail"}
      <span class="tm t-mail"><svg width="22" height="15" viewBox="0 0 26 18" aria-hidden="true"><rect x="1" y="1" width="24" height="16" rx="2"/><path d="M2 2.5l11 8 11-8"/></svg></span>
    {:else}
      <span class="tm t-{kind}">{kind === "short" ? "Aa" : kind === "code" ? "{ }" : "#"}</span>
    {/if}
    <div class="r1" class:mono={kind === "code"} class:mid={!!cut && !item.title}>
      {#if action}{action.title}<span class="dim">　{action.body.replace("↵", keyLabel("↵"))}</span>
      {:else if kind === "image"}{#if item.title}{@render marked(item.title)}{:else}{t("kind.image")}{/if}<span class="dim">　{imageSize(item)}</span>
      {:else if kind === "file"}{#if item.title}{@render marked(item.title)}　{/if}{@render marked(item.file_names[0] ?? t("kind.file"))}{#if item.file_names.length > 1}<span class="dim">　{t("panel.file_count", { count: item.file_names.length })}</span>{/if}
      {:else if item.title}{@render marked(item.title)}<span class="dim">　{@render marked(flat)}</span>
      {:else if cut}<span class="head">{cut.head}</span><span class="tail">{cut.tail}</span>
      {:else}{@render marked(host)}{from ? host ? "/…" : "…" : ""}{@render marked(shown.slice(from) || (host ? "" : t("panel.blank")))}{/if}
    </div>
    {#if item.file_state?.state === "missing"}<span class="missing">{t("file.missing")}</span>{/if}
    {#if showSeal}<i class="sl">{t("panel.seal")}</i>{/if}
    {#if holding}<i class="hold" style={`animation-duration:${holding.duration}ms`}></i>{/if}
  </div>
  {#if drag}<span class="drop">{drag.out ? t("drag.paste") : t("drag.back")}</span>{/if}
</div>

<style>
  .card { position: absolute; left: 0; top: 0; cursor: pointer; user-select: none; transition: translate var(--d) cubic-bezier(.2,.8,.2,1); }
  .card.dragging { transition: none; cursor: grabbing; }
  /* 平时只是一行字，只有选中的那条有底色和描边。 */
  .face { position: absolute; inset: 0; overflow: hidden; display: flex; align-items: center; gap: 10px; padding: 0 10px 0 8px; border-radius: 8px; }
  .on .face { background: var(--hand-card); box-shadow: inset 0 0 0 1px var(--hand-line-strong); }
  .dragging .face { box-shadow: var(--hand-selected-shadow); }

  .kc { flex: none; min-width: 22px; height: 22px; padding: 0 4px; border-radius: 5px; background: var(--hand-key); color: var(--hand-ink-2); box-shadow: inset 0 0 0 1px var(--hand-key-line); font: 600 13px/22px var(--font-ui); text-align: center; white-space: nowrap; font-variant-numeric: tabular-nums; }
  .kc:empty { visibility: hidden; }
  /* 已选的：圆形，写着第几个选的。 */
  .kc.pick { border-radius: 11px; background: var(--hand-ink); color: var(--hand-paper); box-shadow: none; }
  .on .kc { background: var(--hand-seal); color: var(--hand-on-seal); box-shadow: none; }

  .tm { position: relative; flex: none; width: 32px; height: 26px; display: grid; place-items: center; overflow: hidden; border-radius: 5px; color: var(--hand-ink-2); font: 600 12px/1 var(--font-mono); }
  .app img { width: 20px; height: 20px; }
  .t-action { background: var(--hand-card-back); color: var(--hand-seal); }
  .tm svg { display: block; fill: none; stroke: currentColor; stroke-width: 1.5; stroke-linecap: round; stroke-linejoin: round; }
  .t-short { background: var(--hand-card-back); box-shadow: inset 0 0 0 1px var(--hand-line); font: 600 13px/1 var(--font-ui); }
  .t-long { background: var(--hand-card-back); box-shadow: inset 0 0 0 1px var(--hand-line); }
  .t-link { border-radius: 13px; box-shadow: inset 0 0 0 1.5px var(--hand-ink-2); }
  .t-code { background: var(--hand-ink-2); color: var(--hand-card); }
  .t-file { overflow: visible; border-radius: 0; font-size: 10px; }
  .t-file svg { position: absolute; inset: 0; width: 32px; height: 26px; }
  .t-file span { position: relative; top: 1px; }
  .t-number { border-radius: 0; box-shadow: inset 0 -1.5px 0 var(--hand-ink-2); font-size: 13px; }
  .swatch, .thumb { box-shadow: 0 0 0 1px var(--hand-line-strong); }
  .thumb img { width: 100%; height: 100%; display: block; object-fit: cover; }

  .r1 { flex: 1; min-width: 0; overflow: hidden; color: var(--hand-ink); font-size: 14px; line-height: 24px; text-overflow: ellipsis; white-space: nowrap; }
  .r1.mono { font-family: var(--font-mono); font-size: 13px; }
  /* 网址、路径：中间省略，头尾都留着。 */
  .r1.mid { display: flex; }
  .head { min-width: 0; overflow: hidden; text-overflow: ellipsis; }
  .tail { flex: none; }
  .dim { color: var(--hand-ink-3); }
  .sl { width: 18px; height: 18px; flex: none; border-radius: 4px; background: var(--hand-seal); color: var(--hand-on-seal); font: 600 12px/18px var(--font-display); font-style: normal; text-align: center; }
  .missing { flex: none; padding: 0 6px; border-radius: 3px; background: var(--state-critical-bg); color: var(--state-critical); font-size: 12px; line-height: 18px; }
  .drop { position: absolute; z-index: 8; left: 50%; bottom: -30px; translate: -50% 0; padding: 0 10px; border-radius: 12px; background: var(--hand-paper); box-shadow: var(--hand-pop); color: var(--hand-ink-2); font-size: 12px; line-height: 24px; white-space: nowrap; }
  .hold { position: absolute; z-index: 6; left: 0; right: 0; bottom: 0; height: 3px; background: var(--state-critical); transform-origin: left; animation: hold linear forwards; }
  @keyframes hold { from { transform: scaleX(0); } to { transform: scaleX(1); } }
  mark { padding: 0 1px; border-radius: 2px; background: var(--hand-mark); box-shadow: inset 0 -1.5px 0 var(--hand-line-strong); color: inherit; }
  /* 减少动画：位置直接到位。 */
  :global(html[data-motion="none"]) .card, :global(html[data-reduce-motion="true"]) .card { transition-duration: 0ms; }
</style>
