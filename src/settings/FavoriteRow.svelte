<script lang="ts">
  import { onDestroy, tick, untrack } from "svelte";
  import { t } from "../lib/i18n.svelte";
  import * as ipc from "../lib/ipc";
  import type { HistoryItem } from "../lib/ipc";
  import { kindName, cardKind, imageSize } from "../lib/cards";
  import { message } from "./format";
  import { lazyThumb } from "./thumbs";
  import SaveMark, { type SaveMarkState } from "./SaveMark.svelte";

  const TITLE_MAX = 200;
  const NOTE_MAX = 2000;
  const IDLE: SaveMarkState = { phase: "idle", message: "", error: "" };

  let { item, index, disabled = false, dragging = false, busy = false, structureDisabled = false, onsaved = () => {}, onremove = () => {}, onopen = () => {}, onfrontkey = () => {}, onstartdrag = () => {} }: {
    item: HistoryItem;
    index: number;
    disabled?: boolean;
    dragging?: boolean;
    busy?: boolean;
    structureDisabled?: boolean;
    onsaved?: (item: HistoryItem) => void;
    onremove?: (id: number) => void;
    onopen?: (id: number, open: boolean) => void;
    onfrontkey?: (event: KeyboardEvent, id: number) => void;
    onstartdrag?: (event: PointerEvent, id: number) => void;
  } = $props();

  // 展开后在这一行下面写标题和备注。
  let editing = $state(false);
  let draft = $state(untrack(() => ({ title: item.title ?? "", note: item.note ?? "" })));
  let saveState = $state<SaveMarkState>({ ...IDLE });
  let frontButton = $state<HTMLButtonElement>();
  let titleInput = $state<HTMLInputElement>();
  let timer: ReturnType<typeof setTimeout> | undefined;
  let savedTimer: ReturnType<typeof setTimeout> | undefined;
  let revision = 0;
  let writeRevision = 0;
  let chain: Promise<void> = Promise.resolve();
  let destroyed = false;

  const kind = $derived(cardKind(item));
  // 父列表按 item.id 复用行。小图与面板共用同一尺寸的内存及磁盘缓存。
  let thumb = $state<string | null>();
  const loadThumb = async (id: number) => (await ipc.getImage(id, 320))?.url ?? null;
  const original = $derived.by(() => {
    if (kind === "image") return `${t("kind.image")}${imageSize(item) ? ` · ${imageSize(item)}` : ""}`;
    if (kind === "file") return item.file_names.join(", ") || item.preview || t("kind.file");
    return item.preview || t("panel.blank");
  });

  function clearTimer() {
    if (timer !== undefined) clearTimeout(timer);
    timer = undefined;
  }
  function clearSavedTimer() {
    if (savedTimer !== undefined) clearTimeout(savedTimer);
    savedTimer = undefined;
  }
  function showSaved() {
    clearSavedTimer();
    saveState = { phase: "saved", message: t("favorites.label_saved"), error: "" };
    savedTimer = setTimeout(() => {
      if (saveState.phase === "saved") saveState = { ...IDLE };
      savedTimer = undefined;
    }, 1500);
  }

  // 同一条只有一个 IPC 队列。真正出队时才捕获 revision 与完整快照：A 在途、B/C 排队时，
  // B 发送最新的 C 并记 C 为已写版本，后续同 revision 调用直接合并，不重复写也不制造假失败。
  // destroyed 只禁止 UI 更新；导航销毁前未写的快照仍必须进入真实 IPC。
  function queueSave(): Promise<boolean> {
    clearTimer();
    const id = item.id;
    const attempt = chain.then(async () => {
      if (revision === writeRevision) return true;
      const revisionAtStart = revision;
      const snapshot = { title: draft.title, note: draft.note };
      if (!destroyed) saveState = { phase: "saving", message: t("favorites.label_saved"), error: "" };
      try {
        const updated = await ipc.setFavoriteLabel(id, snapshot.title, snapshot.note);
        writeRevision = revisionAtStart;
        if (destroyed) return true;
        onsaved(updated);
        if (revision === revisionAtStart) {
          // 后端会清理首尾空白；没有更新输入时才把清理后的值映回控件。
          draft = { title: updated.title ?? "", note: updated.note ?? "" };
          showSaved();
        } else {
          saveState = { ...IDLE };
        }
        return true;
      } catch (value) {
        if (!destroyed) saveState = {
          phase: "failed", message: "",
          error: `${t("editor.save_failed")} · ${message(value)}`,
        };
        return false;
      }
    });
    chain = attempt.then(() => undefined);
    return attempt;
  }

  function schedule() {
    clearSavedTimer();
    saveState = { ...IDLE };
    clearTimer();
    timer = setTimeout(() => { timer = undefined; void queueSave(); }, 500);
  }

  function edit(field: "title" | "note", value: string) {
    if (disabled || busy) return;
    // 程序化赋值也遵守实际上限；正常键入同时受原生 maxlength 约束。
    draft[field] = Array.from(value).slice(0, field === "title" ? TITLE_MAX : NOTE_MAX).join("");
    revision += 1;
    schedule();
  }

  export function flush(): Promise<boolean> {
    return queueSave().then(async (saved) => saved && (await chain, true));
  }

  export async function open() {
    if (editing || disabled || busy) return;
    editing = true;
    onopen(item.id, true);
    await tick();
    titleInput?.focus({ preventScroll: true });
    titleInput?.closest("[data-favorite-row]")?.scrollIntoView({ block: "nearest" });
  }

  export async function close(): Promise<boolean> {
    if (!editing) return true;
    const saved = await flush();
    if (!saved) {
      titleInput?.focus({ preventScroll: true });
      return false;
    }
    editing = false;
    onopen(item.id, false);
    await tick();
    frontButton?.focus({ preventScroll: true });
    return true;
  }

  export function toggle() { return editing ? close() : open(); }
  export function isOpen() { return editing; }

  function frontKey(event: KeyboardEvent) {
    onfrontkey(event, item.id);
    if (event.defaultPrevented) return;
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      void toggle();
    }
  }
  function editorKey(event: KeyboardEvent) {
    if (event.key !== "Escape") return;
    event.preventDefault();
    void close();
  }

  onDestroy(() => {
    clearTimer();
    clearSavedTimer();
    // DOM 移除不会补发 focusout。同步把最新 revision 挂到既有队列，销毁后仍完成真实写入。
    if (revision !== writeRevision) void queueSave();
    destroyed = true;
  });
</script>

<div class="line">
  <button
    type="button"
    class="front"
    data-favorite-front
    bind:this={frontButton}
    disabled={disabled || busy}
    aria-expanded={editing}
    aria-label={`${index + 1}, ${item.title || original}, ${kindName(kind)}, ${t("favorites.label_title")}`}
    aria-grabbed={dragging ? "true" : "false"}
    onpointerdown={(event) => onstartdrag(event, item.id)}
    onkeydown={frontKey}
    onclick={(event) => { if (event.detail === 0) void toggle(); }}
  >
    <span class="grip" aria-hidden="true"></span>
    <span class="position">{index + 1}</span>
    {#if kind === "image"}
      <span class="thumb" aria-hidden="true" use:lazyThumb={{ id: item.id, load: loadThumb, done: (url) => { thumb = url; } }}>
        {#if thumb}<img src={thumb} alt="" draggable="false" onerror={() => { thumb = null; }} />
        {:else if thumb === null}<span title={t("images.no_preview")}>—</span>{/if}
      </span>
    {/if}
    <span class="copy">
      <strong class:untitled={!item.title}>{item.title || t("favorites.untitled")}</strong>
      <span class="content">{original}</span>
      {#if item.note && !editing}<span class="content note">{item.note}</span>{/if}
    </span>
    <span class="kind">{kindName(kind)}</span>
  </button>
  <span class="btns" class:shown={editing}>
    {#if !editing}<button type="button" class="btn" data-action="edit-label" disabled={disabled || busy} onclick={() => void open()}>{t("favorites.label_title")}</button>{/if}
    <button type="button" class="btn danger" data-action="remove-favorite" disabled={disabled || busy || structureDisabled} onclick={() => onremove(item.id)}>{t("favorites.remove")}</button>
  </span>
</div>

{#if editing}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <section class="editor" data-favorite-editor aria-busy={busy} aria-label={`${item.title || original}: ${t("favorites.label_title")}`} onkeydown={editorKey}>
    <label><span>{t("favorites.name")}</span><input bind:this={titleInput} data-favorite-field="title" type="text" value={draft.title} maxlength={TITLE_MAX}
      placeholder={t("favorites.name_example")} disabled={disabled || busy} oninput={(event) => edit("title", event.currentTarget.value)}
      onfocusout={() => { void queueSave(); }} /></label>
    <label><span>{t("favorites.note")}</span><textarea data-favorite-field="note" rows="2" value={draft.note} maxlength={NOTE_MAX}
      placeholder={t("favorites.note_example")} disabled={disabled || busy} oninput={(event) => edit("note", event.currentTarget.value)}
      onfocusout={() => { void queueSave(); }}></textarea></label>
    <div class="editor-foot">
      <SaveMark state={saveState} />
      {#if saveState.phase === "failed"}
        <button type="button" class="btn" data-action="retry-label" disabled={disabled || busy} onclick={() => void queueSave()}>{t("common.retry")}</button>
      {/if}
      <button type="button" class="btn" data-action="close-label" disabled={disabled || busy} onclick={() => void close()}>{t("common.done")}</button>
    </div>
  </section>
{/if}

<style>
  .line { --row: var(--hand-card); position: relative; display: flex; align-items: center; background: var(--row); }
  .front { min-width: 0; min-height: 52px; flex: 1; display: flex; align-items: center; gap: 12px; padding: 8px 16px; border: 0; background: transparent; color: var(--hand-ink); text-align: left; cursor: grab; touch-action: none; }
  .front:active { cursor: grabbing; }
  .front:disabled { opacity: .6; cursor: default; }
  .front:focus-visible { outline-offset: -3px; border-radius: 8px; }
  .line:hover { --row: color-mix(in srgb, var(--hand-card-back) 30%, var(--hand-card)); }
  .grip { width: 6px; height: 14px; flex: none; background: radial-gradient(circle, var(--hand-ink-3) 1px, transparent 1.2px) 0 0 / 4px 5px; opacity: .7; }
  .position { min-width: 22px; height: 22px; flex: none; padding: 0 4px; border: 1px solid var(--hand-key-line); border-radius: 4px; background: var(--hand-key); font: 600 12px/20px var(--font-ui); text-align: center; font-variant-numeric: tabular-nums; }
  .copy { min-width: 0; flex: 1; display: grid; gap: 2px; }
  .thumb { width: 52px; height: 36px; flex: none; display: grid; place-items: center; overflow: hidden; border-radius: 4px; background: var(--hand-card-back); color: var(--hand-ink-3); }
  .thumb img { width: 52px; height: 36px; object-fit: contain; }
  .copy strong, .content { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .copy strong { font-size: 13px; font-weight: 500; line-height: 1.5; }
  .copy strong.untitled { color: var(--hand-ink-3); font-weight: 400; }
  .content { color: var(--hand-ink-3); font-size: 12px; line-height: 1.5; }
  .note { color: var(--hand-ink-2); }
  .kind { flex: none; color: var(--hand-ink-3); font-size: 12px; }
  /* 按钮平时收着，指到这一行或用键盘走到这一行才出现，盖住右边的类型名。 */
  .btns { position: absolute; right: 16px; top: 50%; flex-wrap: nowrap; padding-left: 12px; transform: translateY(-50%); background: var(--row); box-shadow: -12px 0 12px var(--row); opacity: 0; }
  .line:hover .btns, .line:focus-within .btns, .btns.shown { opacity: 1; }
  @media (hover: none) { .btns { position: static; transform: none; margin-right: 16px; opacity: 1; box-shadow: none; } }

  .editor { display: grid; gap: 10px; padding: 4px 16px 14px 68px; }
  .editor label { display: grid; grid-template-columns: 64px minmax(0, 1fr); align-items: start; gap: 8px; color: var(--hand-ink-2); font-size: 13px; line-height: 32px; }
  .editor input, .editor textarea { width: 100%; min-width: 0; margin: 0; padding: 5px 10px; border: 1px solid var(--hand-line-strong); border-radius: 6px; background: var(--hand-paper); color: var(--hand-ink); font: 13px/20px var(--font-ui); resize: none; }
  .editor textarea { height: 52px; }
  .editor-foot { display: flex; align-items: center; justify-content: flex-end; gap: 12px; }
  .editor-foot :global(.save-mark) { min-width: 0; margin-right: auto; padding-left: 72px; }
  @media (forced-colors: active) {
    .position, .editor input, .editor textarea { border-color: CanvasText; }
  }
</style>
