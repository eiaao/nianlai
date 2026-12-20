<script lang="ts">
  // “数据与备份”分区（M2-3 / M2-D）：占用 → 垃圾清理 → 回收站 → 快照 → 备份。
  // 回收站、全部快照、手动挑选截图是这一页的子页面，由 view 切换；面板里的回收站入口直接跳到 trash。
  import { onDestroy } from "svelte";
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

  const TITLES: Record<StorageView, string> = { main: "", trash: "回收站", snapshots: "全部存档", images: "截图类图片", export: "导出备份", import: "导入备份" };
  // 占比色只用现有的强调色和状态色。
  const SEGMENTS = [
    { key: "文本", label: "文字", tone: "text" },
    { key: "富文本", label: "带格式的文字", tone: "rich" },
    { key: "图片", label: "图片", tone: "image" },
    { key: "文件", label: "文件（只存路径）", tone: "file" },
  ];

  const kinds = $derived.by(() => {
    const all = overview?.kinds ?? [];
    const known = SEGMENTS.map((segment) => {
      const found = all.find((kind) => kind.kind === segment.key);
      return { ...segment, count: found?.count ?? 0, bytes: found?.bytes ?? 0 };
    });
    const other = all.filter((kind) => !SEGMENTS.some((segment) => segment.key === kind.kind));
    if (other.length) {
      known.push({ key: "其他", label: "其他", tone: "rich", count: other.reduce((s, k) => s + k.count, 0), bytes: other.reduce((s, k) => s + k.bytes, 0) });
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
      <button type="button" class="back" onclick={() => { view = "main"; }}>‹ 数据与备份</button>
      <h2>{TITLES[view]}</h2>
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
    <div><h2>数据与备份</h2><p class="page-intro">东西都存在这台电脑上。除非打开下面的自动清理，这里不会自己删东西。文件只记在哪，不存文件本身；截图和浏览器里复制的图片存在拈来里。</p></div>

    {#if snapshots?.restored}
      {#if snapshots.restored.error}
        <p class="banner error">{snapshots.restored.kind === "import" ? "上次用备份覆盖没有成功" : "上次没回去成"}，东西都还在。</p>
      {:else}
        <p class="banner">{snapshots.restored.kind === "import" ? "已换成备份里的内容。" : "已回到所选存档。"}回去之前的内容另存成了“回去之前”存档{restoredItem ? `（${time(restoredItem.created_ms)}）` : ""}，需要时可以在“全部存档”里再回去。</p>
      {/if}
    {/if}
    {#if loadError}<p class="banner error">{loadError}</p>{/if}

    <div class="group"><span class="group-title split">占用{#if overview?.free_bytes != null}<em>所在磁盘剩余 {size(overview.free_bytes)}</em>{/if}</span><div class="card usage">
      {#if !overview}
        <p class="note">正在统计…</p>
      {:else}
        <div class="usage-top"><strong>{size(total)}</strong><span>存东西的文件 {size(overview.database_bytes)}{overview.image_files.bytes ? ` · 图片 ${size(overview.image_files.bytes)}` : ""} · 存档 {size(overview.snapshots.bytes)}{overview.exports.bytes + overview.leftovers.bytes ? ` · 临时文件 ${size(overview.exports.bytes + overview.leftovers.bytes)}` : ""}</span></div>
        <div class="meter" aria-hidden="true">{#each parts as part}{#if part.bytes}<i class={part.tone} style={`width:${(part.bytes / partsTotal) * 100}%`}></i>{/if}{/each}</div>
        <div class="legend">
          {#each kinds as kind}
            <div><i class={kind.tone}></i><b>{kind.label}</b><small>{count(kind.count)} 条 · {size(kind.bytes)}</small></div>
          {/each}
          <div><i class="trash"></i><b>回收站</b><small>{count(overview.trashed.count)} 条 · {size(overview.trashed.bytes)}</small></div>
          <div><i class="snap"></i><b>存档</b><small>{snapshots?.items.length ?? 0} 份 · {size(overview.snapshots.bytes)}</small></div>
          <div><i class="temp"></i><b>临时文件</b><small>{count(overview.exports.count + overview.leftovers.count)} 个 · {size(overview.exports.bytes + overview.leftovers.bytes)}</small></div>
        </div>
      {/if}
    </div></div>

    <div class="group"><span class="group-title split">整理空间<em>清掉的先进回收站，7 天内能拿回来；收藏不会被清</em></span><div class="card">
      <div class="setting">
        <span class="setting-copy"><strong>原文件已经不在的</strong><small>文件被挪走或删了，这些贴不出去。{overview?.files.checked_ms ? `上次检查：${shortTime(overview.files.checked_ms)}` : "还没检查过"}{overview?.files.partial ? `；另有 ${overview.files.partial} 张部分失效，其余文件还能用，不清` : ""}</small>
          {#if notices.missing}<small class="ok">{notices.missing}</small>{/if}{#if errors.missing}<small class="error">{errors.missing}</small>{/if}</span>
        <span class="num"><RollingNumber value={overview?.files.missing ?? 0} /> 条</span>
        <button type="button" class="ghost" disabled={!!busy || disabled || !overview} onclick={() => act("missing", async () => { await ipc.checkFiles(); return "检查完了"; })}>{busy === "missing" ? "正在检查…" : "重新检查"}</button>
        <ConfirmButton label="清理" confirmLabel={`确认清理 ${overview?.files.missing ?? 0} 条`} disabled={!!busy || disabled || !overview?.files.missing}
          action={() => ipc.cleanMissing()} flyTo={() => trashTarget} onlanded={landed} />
      </div>

      <div class="setting">
        <span class="setting-copy"><strong>截图类图片</strong><small>没有原文件、存在拈来里的图片，共 {count(overview?.images.all.count ?? 0)} 张 · {size(overview?.images.all.bytes ?? 0)}</small>
          {#if notices.images}<small class="ok">{notices.images}</small>{/if}{#if errors.images}<small class="error">{errors.images}</small>{/if}</span>
        <select bind:value={imageRange} disabled={!overview}>
          <option value="30">30 天前的（{count(overview?.images.older_30.count ?? 0)} 张 · {size(overview?.images.older_30.bytes ?? 0)}）</option>
          <option value="90">90 天前的（{count(overview?.images.older_90.count ?? 0)} 张 · {size(overview?.images.older_90.bytes ?? 0)}）</option>
          <option value="all">全部（{count(overview?.images.all.count ?? 0)} 张 · {size(overview?.images.all.bytes ?? 0)}）</option>
        </select>
        <button type="button" class="ghost" disabled={!overview?.images.all.count} onclick={() => { view = "images"; }}>手动挑选</button>
        <ConfirmButton label="清理" confirmLabel={`确认清理 ${imageChoice?.count ?? 0} 张`} disabled={!!busy || disabled || !imageChoice?.count}
          action={() => ipc.cleanImages(imageRange === "all" ? null : Number(imageRange))} flyTo={() => trashTarget} onlanded={landed} />
      </div>

      <div class="setting">
        <span class="setting-copy"><strong>临时导出的图片</strong><small>“粘贴为文件”时临时生成的 PNG，粘贴完就没用了。直接删除，不进回收站；10 分钟内生成的先留着</small>
          {#if notices.exports}<small class="ok">{notices.exports}</small>{/if}{#if errors.exports}<small class="error">{errors.exports}</small>{/if}</span>
        <span class="num">{count(overview?.exports.count ?? 0)} 个<small>{size(overview?.exports.bytes ?? 0)}</small></span>
        <button type="button" disabled={!!busy || disabled || !overview?.exports.count} onclick={() => act("exports", async () => { const removed = await ipc.cleanExports(); return `已删除 ${removed.count} 个 · ${size(removed.bytes)}`; })}>删除</button>
      </div>

      {#if overview?.leftovers.count}
        <div class="setting">
          <span class="setting-copy"><strong>恢复时留下的旧副本</strong><small>回到某天的存档时，原来的内容另存了一份；确认现在的内容没问题就可以删除</small>
            {#if errors.leftovers}<small class="error">{errors.leftovers}</small>{/if}</span>
          <span class="num">{count(overview.leftovers.count)} 个<small>{size(overview.leftovers.bytes)}</small></span>
          <button type="button" disabled={!!busy || disabled} onclick={() => act("leftovers", async () => { const removed = await ipc.cleanLeftovers(); return `已删除 ${removed.count} 个`; })}>删除</button>
        </div>
      {/if}

      <div class="setting">
        <span class="setting-copy"><strong>把空出来的地方还给磁盘</strong><small>{compactBlocked ? `磁盘剩余空间不够：需要约 ${size(compactNeeds)}` : `删过的东西还占着地方。需要约 ${size(compactNeeds)} 剩余空间，要几秒，这几秒复制的不记`}</small>
          {#if notices.compact}<small class="ok">{notices.compact}</small>{/if}{#if errors.compact}<small class="error">{errors.compact}</small>{/if}</span>
        <span class="num">约 {size(overview?.reclaimable_bytes ?? 0)}<small>可还给磁盘</small></span>
        <button type="button" disabled={!!busy || disabled || !overview || compactBlocked} onclick={() => act("compact", async () => `已收拾好，省下 ${size(await ipc.compactHistory())}`)}>{busy === "compact" ? "正在收拾…" : "收拾"}</button>
      </div>
    </div></div>

    <CleanupSection {cleanup} {disabled} onsave={async (update, note) => { const saved = await onsave(update, note); await load(); void trashFan?.reload(); return saved; }} />

    <div class="group"><span class="group-title split">回收站<em>恢复单条 · 保留 7 天</em></span><div class="card trash-card-wrap">
      <div class="setting trash-summary">
        <span class="setting-copy"><strong><span class="trash-count" bind:this={trashTarget}><RollingNumber bind:this={trashNumber} value={overview?.trashed.count ?? 0} /></span> 张</strong><small>完整列表里也能拿回；彻底删除和清空只在那里做。</small></span>
      </div>
      <TrashFan bind:this={trashFan} {disabled} onchange={() => load(true)} onviewall={() => { view = "trash"; }} />
    </div></div>

    <div class="group"><span class="group-title split">每天自动存档<em>回到某天 · 留最近 {snapshots?.keep ?? 7} 份 · 最多 {limitLabel(maxMb)}</em></span><div class="card">
      <div class="setting">
        <span class="setting-copy"><strong>{latestSnapshot ? `最近一份：${shortTime(latestSnapshot.created_ms)}` : "还没有存档"}</strong><small>{snapshots?.items.length ?? 0} 份，共 {size(overview?.snapshots.bytes ?? 0)}。出了问题，可以回到其中任何一天</small></span>
        <button type="button" onclick={() => { view = "snapshots"; }}>查看存档</button>
      </div>
    </div></div>

    <div class="group"><span class="group-title split">备份<em>换电脑前导出一份</em></span><div class="card">
      <div class="setting">
        <span class="setting-copy"><strong>导出 / 导入备份</strong><small>文件没加密，里面有你复制过的东西，放在自己信得过的地方。导入时会先检查，有问题就什么都不动。</small></span>
        <button type="button" onclick={() => { view = "export"; }}>导出…</button><button type="button" onclick={() => { view = "import"; }}>导入…</button>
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
  .setting select { min-width: 0; max-width: 220px; }
  button { min-height: 28px; flex: none; padding: 3px 12px; border: 1px solid var(--settings-line); border-radius: var(--radius-sm); background: var(--settings-selected); font-size: 12px; white-space: nowrap; }
  button.ghost { background: transparent; }
  button:disabled { opacity: .6; }
  .trash-count { display: inline-block; }
</style>
