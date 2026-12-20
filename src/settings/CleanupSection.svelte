<script lang="ts">
  // “数据与备份”里的自动清理（默认关）：超期、超条数、超空间的旧记录定时移进回收站，收藏不动。
  import type { AppSettings, CleanupSettings, SettingsUpdate } from "../lib/ipc";
  import { count, limitLabel } from "./format";

  let { cleanup, disabled, onsave }: {
    cleanup: CleanupSettings;
    disabled: boolean;
    onsave: (update: SettingsUpdate, message: string) => Promise<AppSettings | null>;
  } = $props();

  // 0 表示不限；列表里没有的值（手改设置文件）也照样显示出来。
  const DAYS = [0, 30, 90, 180, 365];
  const ITEMS = [0, 1000, 5000, 10000, 50000];
  const SIZES = [0, 512, 1024, 2048, 5120];
  const dayLabel = (days: number) => days === 0 ? "不限" : days === 365 ? "一年" : `${days} 天`;
  const itemLabel = (items: number) => items === 0 ? "不限" : `${count(items)} 条`;
  const sizeLabel = (mb: number) => mb === 0 ? "不限" : limitLabel(mb);
  const anyLimit = $derived(cleanup.days > 0 || cleanup.max_items > 0 || cleanup.max_mb > 0);

  function save(change: Partial<CleanupSettings>, message: string) {
    void onsave({ history: { cleanup: change } }, message);
  }
</script>

<div class="group"><span class="group-title split">自动清理<em>默认关 · 清掉的先进回收站，7 天内能拿回；收藏不会被清</em></span><div class="card">
  <label class="setting">
    <span class="setting-copy"><strong>自动清理旧记录</strong><small>{cleanup.enabled ? (anyLimit ? "每小时检查一次，超出下面任一条件的从最旧的开始清" : "三项都是“不限”，不会清任何东西") : "关着时什么都不会自动删"}</small></span>
    <input class="switch" type="checkbox" role="switch" data-setting="cleanup-enabled" aria-label="自动清理旧记录" checked={cleanup.enabled} {disabled}
      onchange={(event) => save({ enabled: event.currentTarget.checked }, event.currentTarget.checked ? "已打开自动清理，已按现在的条件清了一次" : "已关闭自动清理")} />
  </label>
  {#if cleanup.enabled}
    <label class="setting">
      <span class="setting-copy"><strong>超过多久的</strong><small>按最近一次复制的时间算</small></span>
      <select data-setting="cleanup-days" value={String(cleanup.days)} {disabled} onchange={(event) => save({ days: Number(event.currentTarget.value) }, "已保存，已按新条件清了一次")}>
        {#each DAYS as days}<option value={String(days)}>{dayLabel(days)}{days === 90 ? "（默认）" : ""}</option>{/each}
        {#if !DAYS.includes(cleanup.days)}<option value={String(cleanup.days)}>{dayLabel(cleanup.days)}</option>{/if}
      </select>
    </label>
    <label class="setting">
      <span class="setting-copy"><strong>最多留多少条</strong><small>收藏不算在内</small></span>
      <select data-setting="cleanup-items" value={String(cleanup.max_items)} {disabled} onchange={(event) => save({ max_items: Number(event.currentTarget.value) }, "已保存，已按新条件清了一次")}>
        {#each ITEMS as items}<option value={String(items)}>{itemLabel(items)}{items === 0 ? "（默认）" : ""}</option>{/each}
        {#if !ITEMS.includes(cleanup.max_items)}<option value={String(cleanup.max_items)}>{itemLabel(cleanup.max_items)}</option>{/if}
      </select>
    </label>
    <label class="setting">
      <span class="setting-copy"><strong>最多占多大</strong><small>按记录本身的大小算，收藏不算在内</small></span>
      <select data-setting="cleanup-size" value={String(cleanup.max_mb)} {disabled} onchange={(event) => save({ max_mb: Number(event.currentTarget.value) }, "已保存，已按新条件清了一次")}>
        {#each SIZES as mb}<option value={String(mb)}>{sizeLabel(mb)}{mb === 0 ? "（默认）" : ""}</option>{/each}
        {#if !SIZES.includes(cleanup.max_mb)}<option value={String(cleanup.max_mb)}>{sizeLabel(cleanup.max_mb)}</option>{/if}
      </select>
    </label>
  {/if}
</div></div>
