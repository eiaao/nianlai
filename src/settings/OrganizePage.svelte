<script lang="ts">
  import { keyLabel, primary } from "../lib/platform";
  // 收藏：真实收藏顺序（E03）、标题和备注（E04）。读取与结构操作共用一个队列，
  // 每条的草稿由 FavoriteRow 各自串行保存；移出与撤销只调用既有收藏 IPC。
  import { onMount, tick } from "svelte";
  import { flip } from "svelte/animate";
  import { t } from "../lib/i18n.svelte";
  import * as ipc from "../lib/ipc";
  import type { HistoryItem } from "../lib/ipc";
  import { reducedMotion } from "../lib/preferences";
  import { cardKind, imageSize } from "../lib/cards";
  import { message } from "./format";
  import FavoriteRow from "./FavoriteRow.svelte";

  let { disabled }: { disabled: boolean } = $props();

  type UndoState = { item: HistoryItem; ids: number[]; error: string; busy: boolean };
  type DragState = {
    id: number; pointerId: number; startX: number; startY: number; x: number; y: number;
    scroller: HTMLElement;
    grabX: number; grabY: number; width: number; height: number; moved: boolean; before: HistoryItem[];
  };

  let items = $state<HistoryItem[] | null>(null);
  let loadError = $state("");
  let orderError = $state("");
  let orderPhase = $state<"idle" | "saving" | "saved" | "failed">("idle");
  let orderTimer: ReturnType<typeof setTimeout> | undefined;
  let undo = $state<UndoState | null>(null);
  let rows = $state<Record<number, FavoriteRow | null | undefined>>({});
  let openRows = $state<Record<number, boolean>>({});
  let busyRows = $state<Record<number, boolean>>({});
  let list = $state<HTMLOListElement>();
  let undoHover = $state(false);
  let undoFocus = $state(false);
  let undoButton = $state<HTMLButtonElement>();
  let emptyState = $state<HTMLParagraphElement>();
  let drag = $state<DragState | null>(null);
  let scrollFrame = 0;
  let lastFrame = 0;
  let memberBusy = $state(false);
  let disposed = false;
  let structural: Promise<void> = Promise.resolve();

  const liveRows = () => Object.values(rows).filter((row): row is FavoriteRow => !!row);

  function serialize(operation: () => Promise<void>) {
    const run = async () => {
      try { await operation(); }
      catch (value) {
        if (!disposed) {
          orderPhase = "failed";
          orderError = `${t("err.generic")} · ${message(value)}`;
        }
      }
    };
    const result = structural.then(run);
    structural = result.then(() => undefined);
    return result;
  }

  async function load() {
    try {
      items = await ipc.getFavorites();
      loadError = "";
    } catch (value) {
      loadError = `${t("favorites.reopen")} · ${message(value)}`;
    }
  }

  onMount(() => {
    disposed = false;
    void serialize(load);
    const refresh = () => {
      if (!drag && !liveRows().some((row) => row.isOpen())) void serialize(load);
    };
    window.addEventListener("focus", refresh);
    return () => {
      disposed = true;
      cancelAnimationFrame(scrollFrame);
      window.removeEventListener("focus", refresh);
      if (orderTimer !== undefined) clearTimeout(orderTimer);
    };
  });

  function original(item: HistoryItem) {
    const kind = cardKind(item);
    if (kind === "image") return `${t("kind.image")}${imageSize(item) ? ` · ${imageSize(item)}` : ""}`;
    if (kind === "file") return item.file_names.join(", ") || item.preview || t("kind.file");
    return item.preview || t("panel.blank");
  }

  function savedLabel(updated: HistoryItem) {
    if (items) items = items.map((entry) => entry.id === updated.id ? updated : entry);
  }

  function opened(id: number, value: boolean) {
    openRows[id] = value;
  }

  async function flushDrafts() {
    const results = await Promise.all(liveRows().map((row) => row.flush()));
    return results.every(Boolean);
  }

  function orderSaved() {
    if (orderTimer !== undefined) clearTimeout(orderTimer);
    orderPhase = "saved";
    orderError = "";
    orderTimer = setTimeout(() => {
      if (orderPhase === "saved") orderPhase = "idle";
      orderTimer = undefined;
    }, 1500);
  }

  async function reloadMembers(fallback: HistoryItem[]) {
    try { items = await ipc.getFavorites(); }
    catch { items = fallback; }
  }

  async function commitOrder(next: HistoryItem[], before: HistoryItem[], force = false) {
    const ids = next.map((item) => item.id);
    if (!force && ids.join() === before.map((item) => item.id).join()) return true;
    orderPhase = "saving";
    orderError = "";
    try {
      items = await ipc.reorderFavorites(ids);
      orderSaved();
      return true;
    } catch (value) {
      await reloadMembers(before);
      orderPhase = "failed";
      orderError = `${t("favorites.order_failed")} · ${message(value)}`;
      return false;
    }
  }

  function reordered(entries: HistoryItem[], from: number, to: number) {
    const next = [...entries];
    next.splice(to, 0, ...next.splice(from, 1));
    return next;
  }

  function move(id: number, delta: number) {
    if (drag || memberBusy) return;
    void serialize(async () => {
      if (!items || disabled || !(await flushDrafts())) return;
      const from = items.findIndex((item) => item.id === id);
      const to = from + delta;
      if (from < 0 || to < 0 || to >= items.length) return;
      const before = [...items];
      const next = reordered(items, from, to);
      items = next;
      await tick();
      list?.querySelector<HTMLElement>(`[data-id="${id}"] [data-favorite-front]`)?.focus();
      await commitOrder(next, before);
    });
  }

  function frontKey(event: KeyboardEvent, id: number) {
    if (event.altKey && !primary(event) && !event.shiftKey && (event.key === "ArrowUp" || event.key === "ArrowDown")) {
      event.preventDefault();
      move(id, event.key === "ArrowUp" ? -1 : 1);
    } else if (!event.altKey && (event.key === "ArrowUp" || event.key === "ArrowDown") && items) {
      event.preventDefault();
      const at = items.findIndex((entry) => entry.id === id) + (event.key === "ArrowUp" ? -1 : 1);
      const target = items[at];
      if (target) list?.querySelector<HTMLElement>(`[data-id="${target.id}"] [data-favorite-front]`)?.focus();
    }
  }

  function startDrag(event: PointerEvent, id: number) {
    if (event.button !== 0 || disabled || memberBusy || !items || !list || drag) return;
    event.preventDefault();
    const front = event.currentTarget as HTMLElement;
    // 换位时行会移动，捕获指针的元素必须留在原处。
    list.setPointerCapture?.(event.pointerId);
    const rect = front.getBoundingClientRect();
    drag = {
      id, pointerId: event.pointerId, scroller: list.closest<HTMLElement>("[data-settings-scroll]")!,
      startX: event.clientX, startY: event.clientY,
      x: event.clientX, y: event.clientY, grabX: event.clientX - rect.left, grabY: event.clientY - rect.top,
      width: rect.width, height: rect.height, moved: false, before: [...items],
    };
  }

  function moveDrag(event: PointerEvent) {
    if (!drag || !items || event.pointerId !== drag.pointerId) return;
    drag.x = event.clientX;
    drag.y = event.clientY;
    if (!drag.moved && Math.hypot(event.clientX - drag.startX, event.clientY - drag.startY) < 6) return;
    drag.moved = true;
    updateOrder();
    if (!scrollFrame) {
      lastFrame = performance.now();
      scrollFrame = requestAnimationFrame(scrollEdge);
    }
  }

  // 指针停住后也要按滚过来的行重新判定落点。移出热区或滚到底就不再申请下一帧。
  function scrollEdge(now: number) {
    scrollFrame = 0;
    if (!drag) return;
    const { scroller, x, y } = drag;
    const box = scroller.getBoundingClientRect();
    if (x < box.left || x >= box.right || y < box.top || y >= box.bottom) return;
    const edge = 48;
    const speed = Math.max(0, y - box.bottom + edge) - Math.max(0, box.top + edge - y);
    if (!speed) return;
    const before = scroller.scrollTop;
    const elapsed = Math.min(50, now - lastFrame);
    lastFrame = now;
    scroller.scrollTop += Math.sign(speed) * Math.max(1, Math.abs(speed) * 16 * elapsed / 1000);
    if (scroller.scrollTop === before) return;
    updateOrder();
    scrollFrame = requestAnimationFrame(scrollEdge);
  }

  function updateOrder() {
    if (!drag || !items) return;
    const target = document.elementsFromPoint(drag.x, drag.y)
      .map((node) => node.closest<HTMLElement>("[data-favorite-row][data-id]"))
      .find((node) => node && Number(node.dataset.id) !== drag!.id);
    const targetId = Number(target?.dataset.id);
    if (!targetId) return;
    const from = items.findIndex((entry) => entry.id === drag!.id);
    const to = items.findIndex((entry) => entry.id === targetId);
    if (from < 0 || to < 0 || from === to) return;
    // 换过去之后指针要落在自己这一行里才换：有的行正展开着、比别的高，否则会来回跳。
    const box = target!.getBoundingClientRect();
    const height = list?.querySelector(`[data-id="${drag.id}"]`)?.getBoundingClientRect().height ?? drag.height;
    if (from < to ? drag.y < box.bottom - height : drag.y > box.top + height) return;
    items = reordered(items, from, to);
  }

  function cancelWithEscape(event: KeyboardEvent) {
    if (!drag || event.key !== "Escape" || event.isComposing || event.defaultPrevented) return;
    event.preventDefault();
    endDrag();
  }

  function endDrag(event?: PointerEvent) {
    if (!drag || (event && event.pointerId !== drag.pointerId)) return;
    cancelAnimationFrame(scrollFrame);
    scrollFrame = 0;
    const finished = drag;
    drag = null;
    if (event?.type !== "pointerup") {
      // 取消只还原这一条的位置，保留拖动期间已保存的标题和备注。
      if (finished.moved && items) {
        const from = items.findIndex((item) => item.id === finished.id);
        const to = finished.before.findIndex((item) => item.id === finished.id);
        if (from >= 0) items = reordered(items, from, to);
      }
      return;
    }
    if (!finished.moved) {
      void rows[finished.id]?.toggle();
      return;
    }
    void serialize(async () => {
      if (!items || !(await flushDrafts())) {
        await reloadMembers(finished.before);
        return;
      }
      await commitOrder(items, finished.before);
    });
  }

  function remove(id: number) {
    if (disabled || memberBusy || busyRows[id] || !items?.some((item) => item.id === id)) return;
    if (drag) {
      orderPhase = "failed";
      orderError = t("favorites.finish_drag");
      return;
    }
    // 从点击起锁住这一条，之后 flush、reorder、setFavorite 的任何在途窗口都不接受晚到编辑。
    busyRows[id] = true;
    memberBusy = true;
    void serialize(async () => {
      let removed = false;
      try {
        if (!items || !(await flushDrafts())) return;
        const before = [...items];
        const ids = before.map((item) => item.id);
        // 即使顺序没变也先写完整列表：这是后续撤销要恢复的快照。
        if (!(await commitOrder(before, before, true))) return;
        await ipc.setFavorite(id, false);
        const item = items.find((entry) => entry.id === id);
        if (!item) throw new Error(t("err.item_gone"));
        openRows[id] = false;
        items = items.filter((entry) => entry.id !== id);
        undo = { item, ids, error: "", busy: false };
        orderPhase = "idle";
        removed = true;
        delete busyRows[id];
        memberBusy = false;
        await tick();
        const nextFront = list?.querySelector<HTMLElement>("[data-favorite-front]");
        if (nextFront) nextFront.focus();
        else if (undoButton) undoButton.focus();
        else emptyState?.focus();
      } catch (value) {
        orderPhase = "failed";
        orderError = `${t("err.favorite")} · ${message(value)}`;
      } finally {
        memberBusy = false;
        if (!removed) busyRows[id] = false;
      }
    });
  }

  // 移出提示过 8 秒自己收起；指着它、焦点在它上面、正在撤销或没撤销成时留着。
  $effect(() => {
    if (!undo) { undoHover = false; undoFocus = false; return; }
    if (undo.busy || undo.error || undoHover || undoFocus) return;
    const timer = setTimeout(() => { undo = null; }, 8000);
    return () => clearTimeout(timer);
  });

  function restore() {
    const snapshot = undo;
    if (!snapshot || snapshot.busy || memberBusy) return;
    if (drag) {
      orderPhase = "failed";
      orderError = t("favorites.finish_drag");
      return;
    }
    memberBusy = true;
    undo = { ...snapshot, busy: true, error: "" };
    void serialize(async () => {
      try {
        try {
          // 顺序不能反：先让 ID 回到收藏集合，再提交包含它的原完整列表。
          await ipc.setFavorite(snapshot.item.id, true);
        } catch (value) {
          undo = { ...snapshot, busy: false, error: `${t("err.undo")} · ${message(value)}` };
          return;
        }
        try {
          items = await ipc.reorderFavorites(snapshot.ids);
          undo = null;
          orderSaved();
          await tick();
          list?.querySelector<HTMLElement>(`[data-id="${snapshot.item.id}"] [data-favorite-front]`)?.focus();
        } catch (value) {
          // 收藏可能已经恢复、顺序可能仍在末尾；重读真实状态，不能把快照当成事实。
          await reloadMembers(items ?? []);
          undo = { ...snapshot, busy: false, error: `${t("err.undo")} · ${message(value)}` };
        }
      } finally {
        memberBusy = false;
        if (undo?.item.id === snapshot.item.id && undo.busy) undo = { ...undo, busy: false };
      }
    });
  }
</script>

<svelte:window onpointermove={moveDrag} onpointerup={endDrag} onpointercancel={endDrag} onblur={() => endDrag()}
  onkeydown={cancelWithEscape} />

<section class="page favorite-page" class:with-undo={!!undo} aria-label={t("panel.favorites")}>
  {#if loadError}<p class="load-error" role="alert">{loadError}</p>{/if}
  {#if orderError && orderPhase !== "failed"}<p class="load-error" role="alert">{orderError}</p>{/if}
  {#if items === null}
    {#if !loadError}<p class="empty">{t("common.reading")}</p>{/if}
  {:else if !items.length}
    <p class="empty" data-favorite-empty bind:this={emptyState} tabindex="-1">{t("panel.no_favorites", { key: keyLabel("Ctrl+D") })}</p>
  {:else}
    <div class="group">
      <div class="group-title">
        <h2>{t("favorites.help_drag")}</h2>
        <em class="order-status" data-order-status data-phase={orderPhase} role={orderPhase === "failed" ? "alert" : "status"}>
          {#if orderPhase === "saving"}{t("common.saving")}{:else if orderPhase === "saved"}✓ {t("common.saved")}{:else if orderPhase === "failed"}{orderError}{:else}{t("common.items", { count: items.length })}{/if}
        </em>
      </div>
      <ol class="card" data-favorite-list bind:this={list} aria-label={t("panel.favorites")} aria-busy={memberBusy} class:dragging={!!drag?.moved}>
        {#each items as item, index (item.id)}
          <li
            data-favorite-row
            data-id={item.id}
            data-kind={cardKind(item)}
            data-open={openRows[item.id] ? "true" : "false"}
            aria-posinset={index + 1}
            aria-setsize={items.length}
            class:drag-source={drag?.id === item.id && drag.moved}
            animate:flip={{ duration: drag || reducedMotion() || document.documentElement.dataset.motion === "none" ? 0 : 200 }}
          >
            <FavoriteRow
              bind:this={rows[item.id]}
              {item} {index} {disabled}
              dragging={drag?.id === item.id && drag.moved}
              busy={!!busyRows[item.id]}
              structureDisabled={!!drag || memberBusy}
              onsaved={savedLabel}
              onremove={remove}
              onopen={opened}
              onfrontkey={frontKey}
              onstartdrag={startDrag}
            />
          </li>
        {/each}
      </ol>
    </div>
    <p class="footnote">{t("favorites.intro")} {t("favorites.help_keys", { up: keyLabel("Alt+↑"), down: keyLabel("Alt+↓") })}</p>
  {/if}
</section>

{#if undo}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <div class="undo" class:failed={!!undo.error} data-favorite-undo role={undo.error ? "alert" : "status"}
    onpointerenter={() => { undoHover = true; }} onpointerleave={() => { undoHover = false; }}
    onfocusin={() => { undoFocus = true; }} onfocusout={() => { undoFocus = false; }}>
    <span class="undo-text">{undo.error || t("favorites.removed")}</span>
    {#if !undo.error}<span class="undo-name">{undo.item.title || original(undo.item)}</span>{/if}
    <button type="button" bind:this={undoButton} data-action="undo-favorite" disabled={undo.busy || memberBusy || !!drag} onclick={restore}>{t("common.undo")}</button>
  </div>
{/if}

{#if drag?.moved}
  {@const item = items?.find((entry) => entry.id === drag?.id)}
  {#if item}
    <div class="drag-ghost" aria-hidden="true" style={`transform:translate(${drag.x - drag.grabX}px,${drag.y - drag.grabY}px);width:${drag.width}px;height:${drag.height}px`}>
      <span>{(items?.findIndex((entry) => entry.id === item.id) ?? -1) + 1}</span><strong>{item.title || original(item)}</strong>
    </div>
  {/if}
{/if}

<style>
  .favorite-page { gap: 16px; }
  .order-status[data-phase="saved"] { color: var(--state-success); }
  .order-status[data-phase="failed"] { color: var(--state-critical); }
  ol { margin: 0; padding: 0; list-style: none; }
  ol.dragging { user-select: none; cursor: grabbing; overflow-anchor: none; }
  li { border-bottom: 1px solid var(--hand-line); }
  li:last-child { border-bottom: 0; }
  li.drag-source { background: var(--hand-card-back); }
  li.drag-source > :global(*) { opacity: .25; }
  .empty, .load-error { margin: 0; padding: 24px; border: 1px solid var(--hand-line); border-radius: 8px; background: var(--hand-card); color: var(--hand-ink-2); font-size: 13px; line-height: 1.7; }
  .load-error { border-color: var(--state-critical); color: var(--state-critical); }
  /* 浮在窗口底部，不挤动列表；页尾留出同样的高度，滚到底时不会被挡住。 */
  .with-undo { padding-bottom: 48px; }
  .undo { position: absolute; left: 50%; bottom: 20px; z-index: 50; display: flex; align-items: center; gap: 8px; width: max-content; max-width: min(460px, calc(100% - 40px)); min-height: 44px; padding: 6px 8px 6px 16px; border-radius: 8px; background: var(--hand-card); box-shadow: var(--hand-lift); color: var(--hand-ink); font-size: 13px; line-height: 1.5; transform: translateX(-50%); animation: undo-in 180ms ease-out; }
  .undo-text { flex: none; }
  .undo-name { min-width: 0; overflow: hidden; color: var(--hand-ink-3); text-overflow: ellipsis; white-space: nowrap; }
  .undo.failed .undo-text { min-width: 0; flex: 0 1 auto; color: var(--state-critical); overflow-wrap: anywhere; }
  .undo button { min-height: 32px; flex: none; margin-left: 8px; padding: 0 12px; border: 0; border-radius: 6px; background: transparent; color: var(--hand-seal); font-size: 13px; font-weight: 600; }
  .undo button:hover:not(:disabled) { background: var(--hand-card-back); }
  .undo button:disabled { opacity: .6; }
  @keyframes undo-in { from { opacity: 0; transform: translate(-50%, 8px); } }
  :global(html[data-motion="none"]) .undo, :global(html[data-reduce-motion="true"]) .undo { animation: none; }
  .drag-ghost { position: fixed; left: 0; top: 0; z-index: 100; display: flex; align-items: center; gap: 12px; padding: 8px 16px; border: 1px solid var(--hand-seal); border-radius: 8px; background: var(--hand-card); box-shadow: var(--hand-lift); pointer-events: none; }
  .drag-ghost > span { min-width: 22px; height: 22px; flex: none; border-radius: 4px; background: var(--hand-seal); color: var(--hand-on-seal); font: 600 12px/22px var(--font-ui); text-align: center; }
  .drag-ghost strong { overflow: hidden; font-size: 13px; font-weight: 500; text-overflow: ellipsis; white-space: nowrap; }
  @media (forced-colors: active) {
    .undo { outline: 1px solid CanvasText; }
    .drag-ghost { border-color: Highlight; }
  }
</style>
