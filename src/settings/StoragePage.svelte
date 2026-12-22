<script lang="ts">
  // “数据与备份”分区（M2-3 / M2-D）：占用 → 垃圾清理 → 回收站 → 快照 → 备份。
  // 回收站、全部快照、手动挑选截图是这一页的子页面，由 view 切换；面板里的回收站入口直接跳到 trash。
  import { onDestroy } from "svelte";
  import { t } from "../lib/i18n.svelte";
  import * as ipc from "../lib/ipc";
  import TrashSection from "./TrashSection.svelte";
  import TrashFan from "./TrashFan.svelte";
  import SnapshotSection from "./SnapshotSection.svelte";
  import CleanupSection from "./CleanupSection.svelte";
  import ImagePicker from "./ImagePicker.svelte";
  import BackupExport from "./BackupExport.svelte";
  import BackupImport from "./BackupImport.svelte";
  import ConfirmButton from "./ConfirmButton.svelte";
  import RollingNumber from "./RollingNumber.svelte";
  import type { AppSettings, CleanupSettings, SettingsUpdate, SnapshotState, StorageOverview } from "../lib/ipc";
  import { count, limitLabel, message, shortTime, size, time } from "./format";

  type StorageView = "main" | "trash" | "snapshots" | "images" | "export" | "import";

  let { maxMb, cleanup, disabled, onsave, view = $bindable("main") }: {
    maxMb: number;
    cleanup: CleanupSettings;
    disabled: boolean;
    onsave: (update: SettingsUpdate, message: string) => Promise<AppSettings | null>;
    view?: StorageView;
  } = $props();

  let overview = $state<StorageOverview | null>(null);
  let snapshots = $state<SnapshotState | null>(null);
  let loadError = $state("");
  let loadGeneration = 0;
  let disposed = false;
  let busy = $state("");
  // 清理后“+N”飞向回收站那一行；落下时回收站的数字弹一下，再刷新数字让它们滚过去。
  let trashTarget = $state<HTMLElement>();
  let trashNumber = $state<ReturnType<typeof RollingNumber>>();
  let trashFan = $state<ReturnType<typeof TrashFan>>();
  function landed() {
    trashNumber?.bump();
    void load();
    void trashFan?.reload();
  }
  let imageRange = $state<"30" | "90" | "all">("30");
  let notices = $state<Record<string, string>>({});
  let errors = $state<Record<string, string>>({});

  // 数字单独滚动，前后的字按语言来。
  const trashCount = $derived(t("trash.count", { n: "|" }).split("|"));
  const title = $derived.by(() => {
    switch (view) {
      case "main": return "";
      case "trash": return t("trash.title");
      case "snapshots": return t("storage.all_snapshots");
      case "images": return t("storage.images");
      case "export": return t("backup.export_title");
      case "import": return t("storage.import_title");
    }
  });
  // 占比色只用现有的强调色和状态色。
  const SEGMENTS = [
    { key: "文本", label: t("kind.short"), tone: "text" },
    { key: "富文本", label: t("kind.formatted"), tone: "rich" },
    { key: "图片", label: t("type.image"), tone: "image" },
    { key: "文件", label: t("storage.files_paths"), tone: "file" },
  ];

  const kinds = $derived.by(() => {
    const all = overview?.kinds ?? [];
    const known = SEGMENTS.map((segment) => {
      const found = all.find((kind) => kind.kind === segment.key);
      return { ...segment, count: found?.count ?? 0, bytes: found?.bytes ?? 0 };
    });
    const other = all.filter((kind) => !SEGMENTS.some((segment) => segment.key === kind.kind));
    if (other.length) {
      known.push({ key: "other", label: t("storage.other"), tone: "rich", count: other.reduce((s, k) => s + k.count, 0), bytes: other.reduce((s, k) => s + k.bytes, 0) });
    }
    return known;
  });
  const parts = $derived(overview ? [
    ...kinds.map((kind) => ({ tone: kind.tone, bytes: kind.bytes })),
    { tone: "trash", bytes: overview.trashed.bytes },
    { tone: "snap", bytes: overview.snapshots.bytes },
    { tone: "temp", bytes: overview.exports.bytes + overview.leftovers.bytes },
  ] : []);
  const total = $derived(overview ? overview.database_bytes + overview.image_files.bytes + overview.snapshots.bytes + overview.exports.bytes + overview.leftovers.bytes : 0);
  const partsTotal = $derived(parts.reduce((sum, part) => sum + part.bytes, 0) || 1);
  const imageChoice = $derived(overview ? (imageRange === "30" ? overview.images.older_30 : imageRange === "90" ? overview.images.older_90 : overview.images.all) : null);
  const latestSnapshot = $derived(snapshots?.items[0] ?? null);
  const restoredItem = $derived(snapshots?.restored ? snapshots.items.find((item) => item.reason === "before_restore") : undefined);
  const compactNeeds = $derived(overview ? overview.database_bytes + overview.database_bytes / 10 + 16 * 1024 * 1024 : 0);
  const compactBlocked = $derived(!!overview && overview.free_bytes !== null && overview.free_bytes < compactNeeds);

  // 初始 view effect、清理、恢复和各子页刷新共用代次；旧请求的任一半都不能提交。
  async function load(propagateError = false) {
    const request = ++loadGeneration;
    try {
      const [nextOverview, nextSnapshots] = await Promise.all([ipc.getStorage(), ipc.getSnapshots()]);
      if (disposed || request !== loadGeneration) return;
      overview = nextOverview;
      snapshots = nextSnapshots;
      loadError = "";
    } catch (error) {
      // 过期的 load(true) 也按成功结束，调用方不能据此显示过期的“占用没刷新”。
      if (disposed || request !== loadGeneration) return;
      loadError = message(error);
      if (propagateError) throw error;
    }
  }
  onDestroy(() => { disposed = true; loadGeneration += 1; });
  // 打开时和从子页面回来时刷新数字。
  $effect(() => { if (view === "main") void load(); });

  async function act(key: string, action: () => Promise<string>) {
    busy = key; errors = { ...errors, [key]: "" }; notices = { ...notices, [key]: "" };
    try {
      notices = { ...notices, [key]: await action() };
      await load();
    } catch (error) {
      errors = { ...errors, [key]: message(error) };
    } finally {
      busy = "";
    }
  }
</script>

<section class="page">
  {#if view !== "main"}
    <div class="crumb">
      <button type="button" class="back" onclick={() => { view = "main"; }}>‹ {t("settings.data")}</button>
      <h2>{title}</h2>
    </div>
    {#if view === "trash"}
      <TrashSection {disabled} />
    {:else if view === "snapshots"}
      <SnapshotSection {snapshots} {maxMb} {disabled} {onsave} onchange={load} />
    {:else if view === "export"}
      <BackupExport {disabled} />
    {:else if view === "import"}
      <BackupImport {disabled} onchange={() => { void load(); }} />
    {:else}
      <ImagePicker {disabled} onchange={() => { void load(); }} />
    {/if}
  {:else}
    <div><h2>{t("settings.data")}</h2><p class="page-intro">{t("storage.intro")}</p></div>

    {#if snapshots?.restored}
      {#if snapshots.restored.error}
        <p class="banner error">{snapshots.restored.kind === "import" ? t("storage.overwrite_failed") : t("storage.restore_failed")}</p>
      {:else}
        <p class="banner">{snapshots.restored.kind === "import" ? t("storage.overwritten") : t("storage.restored")} {t("storage.restored_undo")}{restoredItem ? ` (${time(restoredItem.created_ms)})` : ""}</p>
      {/if}
    {/if}
    {#if loadError}<p class="banner error">{loadError}</p>{/if}

    <div class="group"><span class="group-title split">{t("storage.usage")}{#if overview?.free_bytes != null}<em>{t("storage.free", { size: size(overview.free_bytes) })}</em>{/if}</span><div class="card usage">
      {#if !overview}
        <p class="note">{t("storage.counting")}</p>
      {:else}
        <div class="usage-top"><strong>{size(total)}</strong><span>{t("storage.database")} {size(overview.database_bytes)}{overview.image_files.bytes ? ` · ${t("type.image")} ${size(overview.image_files.bytes)}` : ""} · {t("storage.snapshots")} {size(overview.snapshots.bytes)}{overview.exports.bytes + overview.leftovers.bytes ? ` · ${t("storage.temporary")} ${size(overview.exports.bytes + overview.leftovers.bytes)}` : ""}</span></div>
        <div class="meter" aria-hidden="true">{#each parts as part}{#if part.bytes}<i class={part.tone} style={`width:${(part.bytes / partsTotal) * 100}%`}></i>{/if}{/each}</div>
        <div class="legend">
          {#each kinds as kind}
            <div><i class={kind.tone}></i><b>{kind.label}</b><small>{t("common.items", { count: kind.count })} · {size(kind.bytes)}</small></div>
          {/each}
          <div><i class="trash"></i><b>{t("trash.title")}</b><small>{t("common.items", { count: overview.trashed.count })} · {size(overview.trashed.bytes)}</small></div>
          <div><i class="snap"></i><b>{t("storage.snapshots")}</b><small>{t("storage.snapshot_count", { count: snapshots?.items.length ?? 0 })} · {size(overview.snapshots.bytes)}</small></div>
          <div><i class="temp"></i><b>{t("storage.temporary")}</b><small>{t("preview.files", { count: overview.exports.count + overview.leftovers.count })} · {size(overview.exports.bytes + overview.leftovers.bytes)}</small></div>
        </div>
      {/if}
    </div></div>

    <div class="group"><span class="group-title split">{t("storage.tidy")}<em>{t("storage.tidy_summary")}</em></span><div class="card">
      <div class="setting">
        <span class="setting-copy"><strong>{t("storage.missing")}</strong><small>{t("storage.missing_hint")} {overview?.files.checked_ms ? t("storage.last_check", { time: shortTime(overview.files.checked_ms) }) : t("common.never_checked")}{overview?.files.partial ? ` · ${t("storage.partial", { count: overview.files.partial })}` : ""}</small>
          {#if notices.missing}<small class="ok">{notices.missing}</small>{/if}{#if errors.missing}<small class="error">{errors.missing}</small>{/if}</span>
        <span class="num"><RollingNumber value={overview?.files.missing ?? 0} /></span>
        <button type="button" class="ghost" disabled={!!busy || disabled || !overview} onclick={() => act("missing", async () => { await ipc.checkFiles(); return t("storage.checked"); })}>{busy === "missing" ? t("common.checking") : t("storage.recheck")}</button>
        <ConfirmButton label={t("storage.clean")} confirmLabel={t("storage.clean_items", { count: overview?.files.missing ?? 0 })} disabled={!!busy || disabled || !overview?.files.missing}
          action={() => ipc.cleanMissing()} flyTo={() => trashTarget} onlanded={landed} />
      </div>

      <div class="setting">
        <span class="setting-copy"><strong>{t("storage.images")}</strong><small>{t("storage.images_hint")} · {t("storage.image_count", { count: overview?.images.all.count ?? 0 })} · {size(overview?.images.all.bytes ?? 0)}</small>
          {#if notices.images}<small class="ok">{notices.images}</small>{/if}{#if errors.images}<small class="error">{errors.images}</small>{/if}</span>
        <select bind:value={imageRange} disabled={!overview}>
          <option value="30">{t("storage.older", { count: 30 })} ({overview?.images.older_30.count ?? 0} · {size(overview?.images.older_30.bytes ?? 0)})</option>
          <option value="90">{t("storage.older", { count: 90 })} ({overview?.images.older_90.count ?? 0} · {size(overview?.images.older_90.bytes ?? 0)})</option>
          <option value="all">{t("common.all")} ({overview?.images.all.count ?? 0} · {size(overview?.images.all.bytes ?? 0)})</option>
        </select>
        <button type="button" class="ghost" disabled={!overview?.images.all.count} onclick={() => { view = "images"; }}>{t("storage.pick")}</button>
        <ConfirmButton label={t("storage.clean")} confirmLabel={t("storage.clean_images", { count: imageChoice?.count ?? 0 })} disabled={!!busy || disabled || !imageChoice?.count}
          action={() => ipc.cleanImages(imageRange === "all" ? null : Number(imageRange))} flyTo={() => trashTarget} onlanded={landed} />
      </div>

      <div class="setting">
        <span class="setting-copy"><strong>{t("storage.exports")}</strong><small>{t("storage.exports_hint")}</small>
          {#if notices.exports}<small class="ok">{notices.exports}</small>{/if}{#if errors.exports}<small class="error">{errors.exports}</small>{/if}</span>
        <span class="num">{t("preview.files", { count: overview?.exports.count ?? 0 })}<small>{size(overview?.exports.bytes ?? 0)}</small></span>
        <button type="button" disabled={!!busy || disabled || !overview?.exports.count} onclick={() => act("exports", async () => { const removed = await ipc.cleanExports(); return `${t("storage.deleted", { count: removed.count })} · ${size(removed.bytes)}`; })}>{t("common.delete")}</button>
      </div>

      {#if overview?.leftovers.count}
        <div class="setting">
          <span class="setting-copy"><strong>{t("storage.leftovers")}</strong><small>{t("storage.leftovers_hint")}</small>
            {#if errors.leftovers}<small class="error">{errors.leftovers}</small>{/if}</span>
          <span class="num">{t("preview.files", { count: overview.leftovers.count })}<small>{size(overview.leftovers.bytes)}</small></span>
          <button type="button" disabled={!!busy || disabled} onclick={() => act("leftovers", async () => { const removed = await ipc.cleanLeftovers(); return t("storage.deleted", { count: removed.count }); })}>{t("common.delete")}</button>
        </div>
      {/if}

      <div class="setting">
        <span class="setting-copy"><strong>{t("storage.compact")}</strong><small>{compactBlocked ? t("storage.compact_blocked", { size: size(compactNeeds) }) : t("storage.compact_hint", { size: size(compactNeeds) })}</small>
          {#if notices.compact}<small class="ok">{notices.compact}</small>{/if}{#if errors.compact}<small class="error">{errors.compact}</small>{/if}</span>
        <span class="num">{size(overview?.reclaimable_bytes ?? 0)}<small>{t("storage.reclaimable")}</small></span>
        <button type="button" disabled={!!busy || disabled || !overview || compactBlocked} onclick={() => act("compact", async () => t("storage.compacted", { size: size(await ipc.compactHistory()) }))}>{busy === "compact" ? t("storage.compacting") : t("storage.compact_action")}</button>
      </div>
    </div></div>

    <CleanupSection {cleanup} {disabled} onsave={async (update, note) => { const saved = await onsave(update, note); await load(); void trashFan?.reload(); return saved; }} />

    <div class="group"><span class="group-title split">{t("trash.title")}<em>{t("trash.summary")}</em></span><div class="card trash-card-wrap">
      <div class="setting trash-summary">
        <span class="setting-copy"><strong>{trashCount[0]}<span class="trash-count" bind:this={trashTarget}><RollingNumber bind:this={trashNumber} value={overview?.trashed.count ?? 0} /></span>{trashCount[1]}</strong><small>{t("trash.full_list")}</small></span>
      </div>
      <TrashFan bind:this={trashFan} {disabled} onchange={() => load(true)} onviewall={() => { view = "trash"; }} />
    </div></div>

    <div class="group"><span class="group-title split">{t("snapshot.daily_title")}<em>{t("snapshot.daily_summary", { keep: snapshots?.keep ?? 7, size: limitLabel(maxMb) })}</em></span><div class="card">
      <div class="setting">
        <span class="setting-copy"><strong>{latestSnapshot ? t("snapshot.latest", { time: shortTime(latestSnapshot.created_ms) }) : t("snapshot.none")}</strong><small>{t("storage.snapshot_count", { count: snapshots?.items.length ?? 0 })} · {size(overview?.snapshots.bytes ?? 0)} · {t("snapshot.any_day")}</small></span>
        <button type="button" onclick={() => { view = "snapshots"; }}>{t("snapshot.view")}</button>
      </div>
    </div></div>

    <div class="group"><span class="group-title split">{t("backup.title")}<em>{t("backup.summary")}</em></span><div class="card">
      <div class="setting">
        <span class="setting-copy"><strong>{t("backup.export_import")}</strong><small>{t("backup.hint")}</small></span>
        <button type="button" onclick={() => { view = "export"; }}>{t("backup.export_action")}</button><button type="button" onclick={() => { view = "import"; }}>{t("backup.import_action")}</button>
      </div>
    </div></div>
  {/if}
</section>

<style>
  .crumb { display: grid; gap: 4px; }
  .crumb h2 { margin: 0; }
  .back { justify-self: start; min-height: 0; padding: 0; border: 0; background: transparent; color: var(--settings-accent); font-size: 12px; }
  .banner { margin: 0; padding: 10px 14px; border: 1px solid var(--settings-accent); border-radius: var(--radius-sm); background: var(--settings-selected); font-size: 12px; line-height: 1.6; }
  .banner.error { border-color: var(--state-critical); color: var(--state-critical); }
  .split { display: flex; justify-content: space-between; gap: 12px; }
  .split em { font-style: normal; font-weight: 400; font-size: 12px; letter-spacing: 0; }
  .note { margin: 0; color: var(--settings-muted); font-size: 12px; }
  .usage { display: grid; gap: 12px; padding: 16px; }
  .usage-top { display: flex; align-items: baseline; justify-content: space-between; gap: 12px; }
  .usage-top strong { font: 600 20px var(--font-ui); }
  .usage-top span { color: var(--settings-muted); font-size: 12px; text-align: right; }
  .meter { height: 10px; display: flex; overflow: hidden; border-radius: var(--radius-sm); background: var(--settings-selected); }
  .meter i { display: block; height: 100%; min-width: 2px; }
  .legend { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 8px 14px; font-size: 12px; }
  .legend div { display: grid; grid-template-columns: 10px minmax(0, 1fr); column-gap: 7px; align-items: center; }
  .legend i { width: 10px; height: 10px; border-radius: var(--radius-sm); }
  .legend b { font-weight: 600; }
  .legend small { grid-column: 2; color: var(--settings-muted); font-size: 12px; }
  .text { background: var(--settings-accent); }
  .rich { background: color-mix(in srgb, var(--settings-accent) 55%, var(--settings-card)); }
  .image { background: var(--state-caution); }
  .file { background: var(--settings-muted); }
  .trash { background: color-mix(in srgb, var(--state-caution) 45%, var(--settings-card)); }
  .snap { background: color-mix(in srgb, var(--settings-muted) 45%, var(--settings-card)); }
  .temp { background: var(--state-critical); }
  .num { min-width: 70px; color: var(--settings-text); font: 600 13px var(--font-mono); text-align: right; white-space: nowrap; }
  .num small { display: block; color: var(--settings-muted); font: 12px var(--font-ui); }
  .setting-copy small.ok { color: var(--settings-accent); }
  .setting-copy small.error { color: var(--state-critical); }
  .setting select { min-width: 0; max-width: 260px; }
  button { min-height: 28px; flex: none; padding: 3px 12px; border: 1px solid var(--settings-line); border-radius: var(--radius-sm); background: var(--settings-selected); font-size: 12px; white-space: nowrap; }
  button.ghost { background: transparent; }
  button:disabled { opacity: .6; }
  .trash-count { display: inline-block; }
</style>
