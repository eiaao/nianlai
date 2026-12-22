<script lang="ts">
  // 编辑框：盖在列表上。焦点由搜索模式提供，按键由 PanelState.editorKeydown 处理（Ctrl+Enter、Ctrl+S、Esc）。
  import { tick } from "svelte";
  import * as ipc from "../ipc";
  import type { TextTransform } from "../ipc";
  import { keyLabel } from "../platform";
  import type { PanelState } from "../state.svelte";

  let { panel }: { panel: PanelState } = $props();
  const editing = $derived(panel.editing);
  const dirty = $derived(!!editing && editing.text !== editing.original);
  const TOOLS: { transform: TextTransform; label: string }[] = [
    { transform: "flat", label: "去换行" }, { transform: "trim", label: "去首尾空格" },
    { transform: "upper", label: "大写" }, { transform: "lower", label: "小写" },
  ];
  let area = $state<HTMLTextAreaElement>();
  $effect(() => {
    if (editing && !editing.loading) void tick().then(() => { area?.focus({ preventScroll: true }); area?.setSelectionRange(0, 0); });
  });

  // 选中了一段就只处理那段，否则处理全文。走 insertText，编辑框自己的 Ctrl+Z 能退回。
  async function transform(kind: TextTransform) {
    const box = area, target = editing;
    if (!box || !target || target.busy) return;
    const whole = box.selectionStart === box.selectionEnd;
    const start = whole ? 0 : box.selectionStart, end = whole ? box.value.length : box.selectionEnd;
    const before = box.value;
    try {
      const result = await ipc.transformText(before.slice(start, end), kind);
      // 等待期间又改过字：不覆盖。
      if (panel.editing !== target || box.value !== before) return;
      box.focus({ preventScroll: true });
      if (result === before.slice(start, end)) return;
      box.setSelectionRange(start, end);
      if (!document.execCommand("insertText", false, result)) {
        box.setRangeText(result, start, end, "end");
        target.text = box.value;
      }
    } catch { target.error = "没处理成，再试一次"; }
  }
  const keep = (event: PointerEvent) => event.preventDefault();
</script>

{#if editing}
  <div class="backdrop" aria-hidden="true" onpointerdown={keep}></div>
  <div class="editor" data-hit role="dialog" tabindex="-1" aria-label="编辑">
    <header>
      <span class="title">编辑</span>
      {#each TOOLS as tool}
        <button type="button" tabindex="-1" disabled={editing.loading || editing.busy} title="选中一段就只处理那段" onpointerdown={keep} onclick={() => void transform(tool.transform)}>{tool.label}</button>
      {/each}
    </header>
    <textarea bind:this={area} bind:value={editing.text} readonly={editing.loading || editing.busy} spellcheck="false" aria-label="正文"
      oninput={() => { editing.leaving = false; editing.error = ""; }}></textarea>
    {#if editing.error}<p class="note" role="status">{editing.error}</p>
    {:else if editing.rich}<p class="note">保存后只留文字，原来的字体、颜色等格式会去掉。</p>{/if}
    <footer>
      <button type="button" tabindex="-1" onpointerdown={keep} onclick={panel.cancelEdit}>{editing.leaving ? "放弃修改" : "取消"} <kbd>{keyLabel("Esc")}</kbd></button>
      <span></span>
      <button type="button" tabindex="-1" disabled={editing.loading || editing.busy || !dirty} onpointerdown={keep} onclick={() => void panel.saveEdit(false)}>保存 <kbd>{keyLabel("Ctrl+S")}</kbd></button>
      {#if panel.interaction !== "activated"}
        <button type="button" class="main" tabindex="-1" disabled={editing.loading || editing.busy} onpointerdown={keep} onclick={(event) => void panel.saveEdit(true, event)}>{dirty ? "保存并" : ""}{panel.manualPaste ? "复制" : "粘贴"} <kbd>{keyLabel("Ctrl+↵")}</kbd></button>
      {/if}
    </footer>
  </div>
{/if}

<style>
  .backdrop { position: absolute; inset: 0; z-index: 205; pointer-events: auto; }
  /* 和看全同一个位置和尺寸。 */
  .editor { position: absolute; z-index: 210; left: 420px; top: 23px; width: 480px; height: 440px; display: flex; flex-direction: column; transform: translateX(-50%); overflow: hidden; border-radius: 12px; background: var(--hand-card); color: var(--hand-ink); box-shadow: var(--hand-lift); }
  header, footer { flex: none; display: flex; align-items: center; gap: 6px; padding: 8px 12px; }
  header { border-bottom: 1px solid var(--hand-line); }
  footer { border-top: 1px solid var(--hand-line); }
  footer span { flex: 1; }
  .title { flex: 1; padding-left: 4px; color: var(--hand-ink-3); font-size: 12px; }
  textarea { flex: 1; min-height: 0; margin: 0; padding: 14px 18px; border: 0; outline: 0; resize: none; background: transparent; color: var(--hand-ink); caret-color: var(--hand-ink); font: inherit; font-size: 14px; line-height: 1.7; user-select: text; scrollbar-width: thin; scrollbar-color: var(--hand-line) transparent; }
  .note { flex: none; margin: 0; padding: 6px 18px; color: var(--hand-ink-2); font-size: 12px; }
  button { height: 28px; padding: 0 10px; border: 0; border-radius: 6px; background: transparent; box-shadow: inset 0 0 0 1px var(--hand-line); color: var(--hand-ink-2); font-size: 12px; white-space: nowrap; }
  button:hover:not(:disabled) { background: var(--hand-card-back); }
  button:disabled { opacity: .5; }
  .main { background: var(--hand-seal); color: var(--hand-on-seal); box-shadow: none; }
  .main:hover:not(:disabled) { background: var(--hand-seal); }
  kbd { margin-left: 3px; opacity: .7; font: inherit; font-size: 11px; }
</style>
