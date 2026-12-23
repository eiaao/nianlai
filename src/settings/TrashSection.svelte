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
  import { lazyThumb } from "./thumbs";
  import { trashTimeLeft } from "./trashFormat";

  let { disabled }: { disabled: boolean } = $props();

  let items = $state<TrashItem[] | null>(null);
  let error = $state("");
  let busy = $state(false);
  let notice = $state("");
  let thumbs = $state<Record<number, string | null>>({});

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
  const recover = (id: number) => run(async () => await ipc.restoreItem(id) !== null, t("trash.recovered"));

  // action 返回 false：这一条在别处已经处理掉了，只重读列表，不说成功。
  async function run(action: () => Promise<unknown>, done: string) {
    if (busy || disabled) return;
    busy = true; error = ""; notice = "";
    try {
      const gone = await action() === false;
      if (!gone) notice = done;
      await load();
      if (gone && !error) error = t("trash.gone");
    } catch (value) {
      error = message(value);
    } finally {
      busy = false;
    }
  }
</script>

<p class="page-intro">{t("trash.intro", { key: keyLabel("Ctrl+Z") })}</p>
<div class="card">
  {#if error}<p class="note error" role="alert">{error}</p>{/if}
  {#if items === null}
    {#if !error}<p class="note">{t("common.reading")}</p>{/if}
  {:else}
    <ul class="list" aria-label={t("trash.title")} data-settings-scroll>
      {#each items as item (item.id)}
        <li>
          {#if item.kind.includes("图片") /* i18n:allow 存在库里的类型代号 */}
            <span class="thumb" aria-hidden="true" use:lazyThumb={{ id: item.id, done: (url) => { thumbs[item.id] = url; } }}>{#if thumbs[item.id]}<img src={thumbs[item.id]} alt="" />{/if}</span>
          {/if}
          <span class="text" title={label(item)}>{#if item.favorite}<span class="star" aria-label={t("panel.favorites")}>{t("panel.seal")}</span>{/if}{label(item)}</span>
          <span class="meta">{typeName(item.kind)} · {t("trash.deleted_at", { time: when(item.deleted_ms) })} · {left(item.deleted_ms)}</span>
          <span class="actions">
            <button type="button" class="btn" disabled={busy || disabled} onclick={() => recover(item.id)}>{t("trash.recover")}</button>
            <button type="button" class="btn danger" disabled={busy || disabled} onclick={() => run(() => ipc.purgeItems([item.id]), t("trash.purged"))}>{t("trash.purge")}</button>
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
</div>

<style>
  .note { margin: 0; padding: 12px 16px; border-bottom: 1px solid var(--hand-line); color: var(--hand-ink-2); font-size: 12px; line-height: 1.6; }
  .note.error { color: var(--state-critical); }
  .list { max-height: max(240px, calc(100vh - 250px)); margin: 0; padding: 0; overflow: auto; list-style: none; }
  .list li { display: grid; grid-template-columns: auto minmax(0, 1fr) auto; grid-template-rows: auto auto; row-gap: 2px; align-items: center; padding: 8px 16px; border-bottom: 1px solid var(--hand-line); }
  .list li.empty { display: block; color: var(--hand-ink-2); font-size: 12px; }
  .thumb { grid-row: 1 / span 2; margin-right: 12px; width: 52px; height: 36px; overflow: hidden; border-radius: 4px; background: var(--hand-card-back); }
  .thumb img { width: 100%; height: 100%; display: block; object-fit: cover; }
  .text { grid-column: 2; min-width: 0; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; font-size: 13px; }
  .star { margin-right: 4px; color: var(--hand-seal); }
  .meta { grid-row: 2; grid-column: 2; color: var(--hand-ink-2); font-size: 12px; }
  .actions { grid-row: 1 / span 2; grid-column: 3; margin-left: 12px; display: flex; gap: 8px; }
  .foot { display: flex; align-items: center; justify-content: space-between; gap: 12px; padding: 12px 16px; }
  .foot small { color: var(--hand-ink-2); font-size: 12px; }
  [data-empty-trash] :global(.confirm-button) { color: var(--state-critical); }
</style>
