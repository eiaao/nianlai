<script lang="ts">
  import { keyLabel } from "../lib/platform";
  // 完整回收站：拿回和单项彻底删除保持原 IPC；彻底清空复用四秒原地确认按钮。
  import { onMount } from "svelte";
  import { t } from "../lib/i18n.svelte";
  import * as ipc from "../lib/ipc";
  import type { TrashItem } from "../lib/ipc";
  import ConfirmButton from "./ConfirmButton.svelte";
  import { typeName } from "../lib/cards";
  import { message, shortTime } from "./format";
  import { trashTimeLeft } from "./trashFormat";

  let { disabled }: { disabled: boolean } = $props();

  let items = $state<TrashItem[] | null>(null);
  let error = $state("");
  let busy = $state(false);
  let notice = $state("");

  function when(ms: number) {
    return shortTime(ms);
  }
  function left(ms: number) {
    return trashTimeLeft(ms);
  }
  function label(item: TrashItem) {
    const text = (item.preview || item.file_names[0] || "").replace(/\s+/g, " ").trim();
    return text || typeName(item.kind);
  }
  async function load() {
    try {
      items = await ipc.getTrash();
      error = "";
    } catch (value) {
      error = message(value);
    }
  }
  onMount(() => { void load(); });

  async function run(action: () => Promise<unknown>, done: string) {
    if (busy || disabled) return;
    busy = true; error = ""; notice = "";
    try {
      await action();
      notice = done;
      await load();
    } catch (value) {
      error = message(value);
    } finally {
      busy = false;
    }
  }
</script>

<div class="group"><div class="card">
  <p class="note">{t("trash.intro", { key: keyLabel("Ctrl+Z") })}</p>
  {#if error}<p class="note error" role="alert">{error}</p>{/if}
  {#if items === null}
    {#if !error}<p class="note">{t("common.reading")}</p>{/if}
  {:else}
    <ul class="list" aria-label={t("trash.title")} data-settings-scroll>
      {#each items as item (item.id)}
        <li>
          <span class="text" title={label(item)}>{#if item.favorite}<span class="star" aria-label={t("panel.favorites")}>{t("panel.seal")}</span>{/if}{label(item)}</span>
          <span class="meta">{typeName(item.kind)} · {t("trash.deleted_at", { time: when(item.deleted_ms) })} · {left(item.deleted_ms)}</span>
          <span class="actions">
            <button type="button" disabled={busy || disabled} onclick={() => run(() => ipc.restoreItem(item.id), t("trash.recovered"))}>{t("trash.recover")}</button>
            <button type="button" class="danger" disabled={busy || disabled} onclick={() => run(() => ipc.purgeItems([item.id]), t("trash.purged"))}>{t("trash.purge")}</button>
          </span>
        </li>
      {:else}
        <li class="empty">{t("trash.empty")}</li>
      {/each}
    </ul>
    {#if items.length}
      <div class="foot">
        <small>{t("common.items", { count: items.length })}{notice ? ` · ${notice}` : ""} · {t("trash.purge_warning")}</small>
        <span data-empty-trash>
          <ConfirmButton label={t("trash.empty_action")} confirmLabel={t("trash.empty_confirm")} doneLabel={t("trash.emptied")} danger
            disabled={busy || disabled || !items.length}
            action={() => ipc.purgeItems(null)}
            onpending={(pending) => { busy = pending; if (pending) { error = ""; notice = ""; } }}
            onlanded={async () => { notice = t("trash.emptied"); await load(); }} />
        </span>
      </div>
    {:else if notice}
      <p class="note">{notice}</p>
    {/if}
  {/if}
</div></div>

<style>
  .note { margin: 0; padding: 12px 16px; border-bottom: 1px solid var(--hand-line); color: var(--hand-ink-2); font-size: 12px; line-height: 1.6; }
  .note.error { color: var(--state-critical); }
  .list { max-height: 320px; margin: 0; padding: 0; overflow: auto; list-style: none; }
  .list li { display: grid; grid-template-columns: minmax(0, 1fr) auto; grid-template-rows: auto auto; column-gap: 12px; row-gap: 4px; align-items: center; padding: 8px 16px; border-bottom: 1px solid var(--hand-line); }
  .list li.empty { display: block; color: var(--hand-ink-2); font-size: 12px; }
  .text { min-width: 0; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; font-size: 13px; }
  .star { margin-right: 4px; color: var(--hand-seal); }
  .meta { grid-row: 2; color: var(--hand-ink-2); font-size: 12px; }
  .actions { grid-row: 1 / span 2; grid-column: 2; display: flex; gap: 8px; }
  .foot { display: flex; align-items: center; justify-content: space-between; gap: 12px; padding: 12px 16px; }
  .foot small { color: var(--hand-ink-2); font-size: 12px; }
  button { min-height: 32px; padding: 4px 12px; border: 1px solid var(--hand-line-strong); border-radius: 4px; background: var(--hand-card-back); font-size: 12px; }
  button.danger { color: var(--state-critical); }
  button:disabled { opacity: .6; }
  [data-empty-trash] :global(.confirm-button) { color: var(--state-critical); }
</style>
