<script lang="ts">
  // 全部存档：列表、立即存一份、回到这天、占用上限。恢复 IPC 和重启行为不变。
  import { t } from "../lib/i18n.svelte";
  import * as ipc from "../lib/ipc";
  import type { AppSettings, SettingsUpdate, SnapshotInfo, SnapshotReason, SnapshotState } from "../lib/ipc";
  import { limitLabel, message, size, time } from "./format";

  let { snapshots, maxMb, disabled, onsave, onchange }: {
    snapshots: SnapshotState | null;
    maxMb: number;
    disabled: boolean;
    onsave: (update: SettingsUpdate, message: string) => Promise<AppSettings | null>;
    onchange: () => Promise<void>;
  } = $props();

  let actionError = $state("");
  let busy = $state<"" | "create" | "restore">("");
  let confirming = $state<string | null>(null);
  const reasons = $derived<Record<SnapshotReason, string>>({
    daily: t("snapshot.reason_daily"),
    upgrade: t("snapshot.reason_upgrade"),
    manual: t("snapshot.reason_manual"),
    before_restore: t("snapshot.reason_before"),
  });
  const LIMITS = [256, 512, 1024, 2048, 5120];
  const total = $derived((snapshots?.items ?? []).reduce((sum, item) => sum + item.bytes, 0));

  async function create() {
    busy = "create"; actionError = "";
    try {
      await ipc.createSnapshot();
      await onchange();
    } catch (error) {
      actionError = message(error);
    } finally {
      busy = "";
    }
  }
  async function restore(item: SnapshotInfo) {
    busy = "restore"; actionError = "";
    try {
      // 成功时拈来会退出并重启，这个窗口随之关闭。
      await ipc.restoreSnapshot(item.name);
    } catch (error) {
      actionError = message(error);
      busy = "";
      confirming = null;
    }
  }
</script>

<div><p class="page-intro">{t("snapshot.intro", { keep: snapshots?.keep ?? 7 })}</p></div>

<div class="group"><span class="group-title">{t("storage.snapshots")}</span><div class="card">
  {#if !snapshots}
    <p class="note">{t("common.reading")}</p>
  {:else}
    <ul class="list" aria-label={t("storage.snapshots")}>
      {#each snapshots.items as item (item.name)}
        <li>
          <div class="row">
            <span class="when">{time(item.created_ms)}</span>
            <span class="tags"><span class="tag">{item.reason ? reasons[item.reason] : t("snapshot.reason_auto")}</span>
            {#if item.version !== null && item.version < snapshots.current_version}<span class="tag" title={`v${item.version} → v${snapshots.current_version}`}>{t("snapshot.old_version")}</span>{/if}</span>
            <span class="bytes">{size(item.bytes)}</span>
            <button type="button" disabled={!!busy || disabled} onclick={() => { confirming = confirming === item.name ? null : item.name; actionError = ""; }}>{t("snapshot.go_back")}</button>
          </div>
          {#if confirming === item.name}
            <div class="confirm" role="alert">
              <p>{t("snapshot.confirm", { time: time(item.created_ms) })} {snapshots.relaunch ? t("snapshot.will_relaunch") : t("snapshot.will_quit")}</p>
              <div>
                <button type="button" class="danger" disabled={!!busy} onclick={() => restore(item)}>{busy === "restore" ? t("snapshot.checking") : t("snapshot.confirm_action")}</button>
                <button type="button" disabled={!!busy} onclick={() => { confirming = null; }}>{t("common.cancel")}</button>
              </div>
            </div>
          {/if}
        </li>
      {:else}
        <li class="empty">{t("snapshot.empty")}</li>
      {/each}
    </ul>
    <div class="foot">
      <small>{t("storage.snapshot_count", { count: snapshots.items.length })} · {size(total)}</small>
      <button type="button" disabled={!!busy || disabled} onclick={create}>{busy === "create" ? t("snapshot.creating") : t("snapshot.create")}</button>
    </div>
  {/if}
  {#if actionError}<p class="note error" role="alert">{actionError}</p>{/if}
</div></div>

<div class="group"><span class="group-title">{t("snapshot.space")}</span><div class="card">
  <label class="setting">
    <span class="setting-copy"><strong>{t("snapshot.max_size")}</strong><small>{t("snapshot.max_size_hint")}</small></span>
    <select value={String(maxMb)} {disabled} onchange={(event) => onsave({ snapshots: { max_mb: Number(event.currentTarget.value) } }, t("snapshot.max_saved"))}>
      {#each LIMITS as mb}<option value={String(mb)}>{limitLabel(mb)}{mb === 1024 ? ` ${t("common.default_mark")}` : ""}</option>{/each}
      {#if !LIMITS.includes(maxMb)}<option value={String(maxMb)}>{limitLabel(maxMb)}</option>{/if}
    </select>
  </label>
</div></div>

<style>
  .note { margin: 0; padding: 12px 16px; color: var(--hand-ink-2); font-size: 12px; line-height: 1.6; }
  .note.error { color: var(--state-critical); }
  .list { margin: 0; padding: 0; list-style: none; }
  .list li { border-bottom: 1px solid var(--hand-line); }
  .list li.empty { padding: 16px; color: var(--hand-ink-2); font-size: 12px; }
  .row { display: grid; grid-template-columns: minmax(0, 1fr) auto 72px auto; align-items: center; gap: 12px; min-height: 48px; padding: 8px 16px; }
  .when { font: 12px var(--font-mono); }
  .tags { display: flex; align-items: center; gap: 8px; }
  .tag { padding: 4px 8px; border: 1px solid var(--hand-line-strong); border-radius: 4px; color: var(--hand-ink-2); font-size: 12px; }
  .bytes { color: var(--hand-ink-2); font: 12px var(--font-mono); text-align: right; }
  button { min-height: 32px; padding: 4px 12px; border: 1px solid var(--hand-line-strong); border-radius: 4px; background: var(--hand-card-back); font-size: 12px; }
  button.danger { border-color: var(--state-critical); color: var(--state-critical); }
  button:disabled { opacity: .6; }
  .confirm { display: grid; gap: 8px; padding: 0 16px 12px; }
  .confirm p { margin: 0; color: var(--hand-ink-2); font-size: 12px; line-height: 1.6; }
  .confirm div { display: flex; gap: 8px; }
  .foot { display: flex; align-items: center; justify-content: space-between; gap: 12px; padding: 12px 16px; }
  .foot small { color: var(--hand-ink-2); font-size: 12px; }
</style>
