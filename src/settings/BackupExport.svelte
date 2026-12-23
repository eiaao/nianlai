<script lang="ts">
  // 导出备份（M2-4 / B07）：先说清楚包含什么、多大、不加密；保存位置用系统的“另存为”，默认文件名带日期。
  // 导出完成后按钮变 ✓，并能显示保存的文件。
  import { onMount } from "svelte";
  import { t } from "../lib/i18n.svelte";
  import Rich from "../lib/Rich.svelte";
  import * as ipc from "../lib/ipc";
  import { isMac } from "../lib/platform";
  import type { BackupExported, BackupSummary } from "../lib/ipc";
  import { count, message, size } from "./format";

  let { disabled }: { disabled: boolean } = $props();

  let summary = $state<BackupSummary | null>(null);
  let path = $state<string | null>(null);
  let phase = $state<"idle" | "choosing" | "working" | "done">("idle");
  let result = $state<BackupExported | null>(null);
  let error = $state("");

  onMount(async () => {
    try {
      summary = await ipc.backupSummary();
    } catch (value) {
      error = message(value);
    }
  });

  async function choose() {
    if (!summary) return null;
    phase = "choosing"; error = "";
    try {
      const chosen = await ipc.chooseBackupSave(summary.default_name);
      if (chosen) { path = chosen; result = null; }
      return chosen;
    } catch (value) {
      error = message(value);
      return null;
    } finally {
      if (phase === "choosing") phase = "idle";
    }
  }

  async function run() {
    const target = path ?? await choose();
    if (!target) return;
    phase = "working"; error = "";
    try {
      result = await ipc.exportBackup(target);
      phase = "done";
    } catch (value) {
      error = message(value);
      phase = "idle";
    }
  }

  const contents = (from: { items: number; favorites: number; icons: number }) => [
    t("common.items", { count: from.items }),
    t("backup.favorites_count", { count: from.favorites }),
    t("backup.icons_count", { count: from.icons }),
  ].join(" · ");
</script>

<p class="page-intro"><Rich text={t("backup.export_intro")} /></p>

<div class="card">
  <div class="setting">
    <span class="setting-copy">
      {#if summary}
        <strong>{contents(summary)}</strong>
        <small>{t("backup.export_note")}</small>
      {:else if !error}
        <strong>{t("storage.counting")}</strong>
      {/if}
    </span>
    {#if summary}<span class="num" title={t("backup.compressed_tip")}>≤ {size(summary.bytes)}</span>{/if}
  </div>
  <div class="setting">
    <span class="setting-copy"><strong>{t("backup.save_to")}</strong><small class="path" title={path ?? ""}>{path ?? t("backup.choose_on_export")}</small></span>
    <button type="button" class="ghost" disabled={disabled || !summary || phase === "working" || phase === "choosing"} onclick={choose}>{path ? t("common.change") : t("common.choose")}</button>
    <button type="button" class="primary" class:done={phase === "done"} disabled={disabled || !summary || phase === "working" || phase === "choosing"} onclick={run}>
      {#if phase === "working"}<span class="spinner" aria-hidden="true"></span>{t("backup.exporting")}{:else if phase === "done"}<svg viewBox="0 0 16 16" aria-hidden="true"><path class="tick" d="M3.5 8.5l3 3 6-7" /></svg>{t("backup.exported")}{:else}{t("backup.export")}{/if}
    </button>
  </div>
  {#if result}
    <div class="setting result" role="status">
      <span class="setting-copy"><strong>{t("backup.exported")} · {size(result.bytes)}</strong><small>{contents(result)}{#if result.missing_images}<br />{t("backup.images_lost", { count: result.missing_images })}{/if}</small></span>
      <button type="button" class="link" onclick={() => result && ipc.revealInExplorer(result.path).catch((value) => { error = message(value); })}>{isMac ? t("backup.reveal_mac") : t("backup.reveal")}</button>
    </div>
  {/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
</div>

<style>
  .page-intro :global(b) { color: var(--settings-text); font-weight: 600; }
  .num { color: var(--settings-text); font: 600 13px var(--font-mono); white-space: nowrap; }
  .path { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; font-family: var(--font-mono); }
  button { min-height: 28px; flex: none; display: inline-flex; align-items: center; gap: 6px; padding: 3px 12px; border: 1px solid var(--settings-line); border-radius: var(--radius-sm); background: var(--settings-selected); font-size: 12px; white-space: nowrap; }
  button.ghost { background: transparent; }
  button.primary { border-color: var(--settings-accent); color: var(--settings-accent); font-weight: 600; }
  button.primary.done { background: var(--settings-accent); color: var(--settings-card); }
  button.link { border: 0; background: transparent; color: var(--settings-accent); text-decoration: underline; text-underline-offset: 2px; }
  button:disabled { opacity: .6; }
  button.primary.done:disabled { opacity: 1; }
  svg { width: 12px; height: 12px; fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; }
  /* 对勾、转圈和 rise/draw/spin 关键帧在 settings.css；这里只改时长。 */
  .tick { animation-duration: 360ms; animation-delay: 60ms; }
  .result { animation: rise 260ms ease-out; }
  .error { margin: 0; padding: 10px 16px; color: var(--state-critical); font-size: 12px; }
  :global(html[data-motion="none"]) .result, :global(html[data-reduce-motion="true"]) .result { animation: none; }
</style>
