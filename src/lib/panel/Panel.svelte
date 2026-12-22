<script lang="ts">
  import { t } from "../i18n.svelte";
  import { isMac, keyLabel } from "../platform";
  import Rich from "../Rich.svelte";
  import { onMount } from "svelte";
  import { PanelState } from "../state.svelte";
  import HandPanel from "./HandPanel.svelte";

  const panel = new PanelState();
  panel.watch();
  onMount(panel.connect);
  let stage: HTMLDivElement;

  // 原生命中区域（SetWindowRgn）也是可见区域：外扩要盖住阴影，否则阴影被裁掉。
  const SHADOW_PAD = 16;
  let lastReport = "";
  // 避让外形只在变化时发（它固定不变）；换会话后重发一次。
  let lastAvoid: { session: number; key: string } | null = null;
  type Rect = { left: number; top: number; right: number; bottom: number };
  const union = (a: Rect, b: Rect): Rect => ({ left: Math.min(a.left, b.left), top: Math.min(a.top, b.top), right: Math.max(a.right, b.right), bottom: Math.max(a.bottom, b.bottom) });

  /**
   * 读所有 [data-hit] 的当前矩形；带 data-hit-target 的（牌）再并上目标矩形。DOM 刚更新、过渡还没开始时读，
   * 得到的正好是“新旧位置的并集”；过渡结束（transitionend）后再读一次就收紧到新位置。
   */
  function syncHitRegions() {
    if (!stage) return;
    const armed = panel.visible || !!panel.queue;
    let regions: Rect[] = [];
    if (armed && panel.dragging) {
      // 拖动一张牌时整个窗口都可见、可点，松手后恢复。
      regions = [{ left: 0, top: 0, right: window.innerWidth, bottom: window.innerHeight }];
    } else if (armed) {
      for (const element of stage.querySelectorAll<HTMLElement>("[data-hit]")) {
        const rect = element.getBoundingClientRect();
        let box: Rect | null = rect.width > 0 && rect.height > 0 ? { left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom } : null;
        const target = element.dataset.hitTarget?.split(",").map(Number);
        if (target?.length === 4 && target.every(Number.isFinite)) {
          const next = { left: target[0], top: target[1], right: target[2], bottom: target[3] };
          box = box ? union(box, next) : next;
        }
        if (box) regions.push({ left: box.left - SHADOW_PAD, top: box.top - SHADOW_PAD, right: box.right + SHADOW_PAD, bottom: box.bottom + SHADOW_PAD + 8 });
      }
    }
    const scale = window.devicePixelRatio || 1;
    const outline = panel.avoidOutline;
    const avoidKey = outline === undefined ? "" : JSON.stringify(outline);
    const avoid = outline === undefined || (lastAvoid?.session === panel.session && lastAvoid.key === avoidKey) ? undefined : outline;
    const key = `${panel.session}:${armed}|${avoidKey || "keep"}|${scale}|${regions.map((r) => `${Math.round(r.left)},${Math.round(r.top)},${Math.round(r.right)},${Math.round(r.bottom)}`).join(";")}`;
    if (key === lastReport) return;
    lastReport = key;
    if (avoid !== undefined) lastAvoid = { session: panel.session, key: avoidKey };
    panel.reportHitRegions(regions, scale, armed, avoid);
  }

  // DOM 一变就同步重报（微任务里、绘制之前）；过渡 / 动画结束、窗口缩放、DPI 变化也重报。
  let queued = false;
  const schedule = () => { if (queued) return; queued = true; queueMicrotask(() => { queued = false; syncHitRegions(); }); };
  let frame = 0;
  const settle = () => { cancelAnimationFrame(frame); frame = requestAnimationFrame(() => syncHitRegions()); };
  onMount(() => {
    panel.rowVisible = (id) => {
      const row = stage.querySelector<HTMLElement>(`[data-card-id="${id}"]`);
      if (!row || !row.getClientRects().length || row.hidden) return false;
      if (row.checkVisibility && !row.checkVisibility({ opacityProperty: true, visibilityProperty: true })) return false;
      const style = getComputedStyle(row);
      return style.visibility === "visible" && style.opacity !== "0";
    };
    const mutations = new MutationObserver(schedule);
    mutations.observe(stage, { subtree: true, childList: true, attributes: true, characterData: true });
    const resize = new ResizeObserver(schedule);
    resize.observe(stage);
    let media: MediaQueryList | null = null;
    const watchResolution = () => {
      media?.removeEventListener("change", onResolution);
      media = matchMedia(`(resolution: ${window.devicePixelRatio || 1}dppx)`);
      media.addEventListener("change", onResolution);
    };
    function onResolution() { watchResolution(); lastReport = ""; schedule(); }
    watchResolution();
    stage.addEventListener("transitionend", settle);
    stage.addEventListener("animationend", settle);
    window.addEventListener("resize", schedule);
    return () => {
      mutations.disconnect(); resize.disconnect(); media?.removeEventListener("change", onResolution);
      stage.removeEventListener("transitionend", settle); stage.removeEventListener("animationend", settle);
      window.removeEventListener("resize", schedule); cancelAnimationFrame(frame);
    };
  });

  // 状态变化本身（显示 / 隐藏、拖动开始结束、新会话）也重报；会话变了强制重报。
  $effect(() => {
    panel.visible; panel.queue; panel.dragging; panel.interaction; panel.avoidOutline;
    panel.session;
    schedule();
  });
</script>

<svelte:window onkeydown={panel.keydown} onkeyup={panel.keyup} onblur={panel.windowBlur} onfocus={panel.windowFocus} oncontextmenu={(event) => event.preventDefault()} />

<div bind:this={stage} class="panel-shell" class:warming={panel.warming && !panel.visible} data-mode={panel.mode} data-list={panel.handList} role="dialog" tabindex="-1" aria-label={t("app.name")}>
  {#if panel.queue && !panel.visible}
    <div class="queue-pill" data-hit role="status" aria-live="polite">
      <span class="queue-count">{panel.queue.error ? "!" : panel.queue.remaining}</span>
      {#if panel.queue.error}
        <span class="queue-error">{panel.queue.error}</span>
      {:else if panel.queue.automatic}
        <span><Rich text={t("queue.pasting", { count: panel.queue.remaining })} /></span>
      {:else if !isMac}
        <span><Rich text={t("queue.next", { count: panel.queue.remaining })} /></span>
      {/if}
      {#if panel.queue.skipped && !panel.queue.error}<span>{t("queue.skipped", { count: panel.queue.skipped })}</span>{/if}
      {#if !panel.queue.error}<small>{keyLabel("Esc")} {t("common.cancel")}</small>{/if}<button type="button" tabindex="-1" aria-label={t("common.cancel")} onclick={panel.cancelQueue}>×</button>
    </div>
  {:else if !panel.visible && !panel.warming}
    <!-- 隐藏期不保留旧会话手牌。 -->
  {:else if panel.interaction === "close_only"}
    <section class="terminal-feedback" class:compact={panel.manualHint} data-hit>
      {#if !panel.manualHint}<span class="terminal-mark" aria-hidden="true">△</span>{/if}
      <p role="status">{panel.feedback?.accessibility ? `${panel.feedback.title} · ${panel.feedback.detail}` : panel.message || t("paste.failed")}</p>
      {#if panel.feedback?.accessibility}<button type="button" onpointerdown={(event) => event.preventDefault()} onclick={panel.openAccessibilitySettings}>{t("feedback.open_settings")}</button>{/if}
      <button type="button" onclick={panel.close}>{panel.manualHint ? t("common.got_it") : t("panel.close")}</button>
    </section>
  {:else if !panel.interactive && !panel.warming && panel.interaction !== "passive" && !panel.inputSurface}
    <section class="activation" data-hit aria-label={t("app.name")}>
      <p role="status">{panel.interaction === "activation_pending" || panel.activationRetrying ? t("common.wait") : t("activation.keys")}</p>
      {#if panel.interaction === "activation_failed"}
        <button type="button" disabled={panel.activationRetrying} onclick={(event) => panel.retryActivation(event)}>{t("activation.continue")}</button>
      {/if}
      <button type="button" onclick={panel.close}>{t("panel.close")}</button>
    </section>
  {:else}
    <!-- 手牌只有一个真实输入框：激活式（管理员前台）准备焦点、进入搜索期间也保持 HandPanel 挂载，
         不能换成另一个 SearchBox，否则拿到焦点的输入框被卸载，焦点掉到 body，打字没反应。 -->
    <HandPanel {panel} />
    {#if !panel.interactive && !panel.warming && panel.inputSurface}
      <section class="activation" data-hit aria-label={t("app.name")}>
        <p role="status">{panel.searchStartFailed ? t("err.search_start") : panel.searchStarting ? t("activation.search") : panel.domFocus === "failed" ? t("activation.typing") : t("common.wait")}</p>
        {#if panel.domFocus === "failed" && !panel.searchStarting && !panel.searchStartFailed}
          <button type="button" onclick={(event) => panel.retryDomFocus(event)}>{t("activation.continue")}</button>
        {/if}
        <button type="button" onclick={panel.close}>{t("panel.close")}</button>
      </section>
    {/if}
  {/if}
</div>

<style>
  .panel-shell { position: relative; width: 100%; height: 100%; overflow: hidden; background: transparent; }
  .panel-shell.warming { visibility: hidden; }
  .activation, .terminal-feedback { position: absolute; left: 50%; top: 50%; width: 460px; min-height: 180px; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 12px; padding: 24px; transform: translate(-50%,-50%); border: 1px solid var(--hand-line); border-radius: 12px; background: var(--hand-card); color: var(--hand-muted); box-shadow: var(--hand-pop); text-align: center; }
  .activation { z-index: 400; }
  .activation p, .terminal-feedback p { margin: 0; font-size: 13px; line-height: 1.8; }
  .activation button, .terminal-feedback button { min-height: 32px; padding: 5px 12px; border: 1px solid var(--hand-line); border-radius: 6px; background: var(--hand-paper); color: var(--hand-ink); font-size: 12px; }
  .terminal-feedback.compact { width: max-content; min-height: 0; padding: 10px 14px; gap: 18px; flex-direction: row; color: var(--hand-ink); }
  .terminal-feedback.compact button { color: var(--hand-seal); background: transparent; border: none; }
  .terminal-mark { color: var(--state-critical); font-size: 20px; }
  .queue-pill { width: 100%; height: 100%; display: flex; align-items: center; gap: 9px; padding: 0 8px 0 10px; border: 1px solid var(--hand-line); border-radius: 22px; background: var(--hand-paper); color: var(--hand-muted); box-shadow: var(--hand-pop); font-size: 12px; white-space: nowrap; }
  .queue-count { width: 24px; height: 24px; display: grid; place-items: center; flex: none; border-radius: 50%; background: var(--hand-seal); color: var(--hand-on-seal); font-weight: 700; }
  .queue-pill :global(b) { color: var(--hand-ink); }
  .queue-pill small { margin-left: auto; flex: none; color: var(--hand-muted); }
  .queue-pill > span:not(.queue-count) { min-width: 0; overflow: hidden; text-overflow: ellipsis; }
  .queue-pill button { width: 24px; height: 24px; flex: none; margin-left: auto; padding: 0; border: 0; background: transparent; color: var(--hand-muted); font-size: 20px; }
  /* 错误原因单行省略，× 永远可见可点。 */
  .queue-pill > .queue-error { min-width: 0; flex: 1; overflow: hidden; color: var(--state-critical); text-overflow: ellipsis; white-space: nowrap; }
  button:focus-visible { outline: 2px solid var(--hand-seal); outline-offset: 3px; }
</style>
