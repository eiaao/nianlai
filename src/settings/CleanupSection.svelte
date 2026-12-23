<script lang="ts">
  // “数据与备份”里的自动清理（默认关）：超期、超条数、超空间的旧记录定时移进回收站，收藏不动。
  import type { AppSettings, CleanupSettings, SettingsUpdate } from "../lib/ipc";
  import { t } from "../lib/i18n.svelte";
  import { limitLabel } from "./format";

  let { cleanup, disabled, onsave }: {
    cleanup: CleanupSettings;
    disabled: boolean;
    onsave: (update: SettingsUpdate, message: string) => Promise<AppSettings | null>;
  } = $props();

  // 0 表示不限；列表里没有的值（手改设置文件）也照样显示出来。
  const DAYS = [0, 30, 90, 180, 365];
  const ITEMS = [0, 1000, 5000, 10000, 50000];
  const SIZES = [0, 512, 1024, 2048, 5120];
  const dayLabel = (days: number) => days === 0 ? t("common.no_limit") : days === 365 ? t("cleanup.year") : t("cleanup.days", { count: days });
  const itemLabel = (items: number) => items === 0 ? t("common.no_limit") : t("common.items", { count: items });
  const sizeLabel = (mb: number) => mb === 0 ? t("common.no_limit") : limitLabel(mb);
  const anyLimit = $derived(cleanup.days > 0 || cleanup.max_items > 0 || cleanup.max_mb > 0);

  function save(change: Partial<CleanupSettings>, message: string) {
    void onsave({ history: { cleanup: change } }, message);
  }
</script>

<div class="group"><span class="group-title split">{t("cleanup.title")}<em>{t("cleanup.summary")}</em></span><div class="card">
  <label class="setting">
    <span class="setting-copy"><strong>{t("cleanup.enable")}</strong><small>{cleanup.enabled ? (anyLimit ? t("cleanup.active") : t("cleanup.no_limits")) : t("cleanup.inactive")}</small></span>
    <input class="switch" type="checkbox" role="switch" data-setting="cleanup-enabled" aria-label={t("cleanup.enable")} checked={cleanup.enabled} {disabled}
      onchange={(event) => save({ enabled: event.currentTarget.checked }, event.currentTarget.checked ? t("cleanup.turned_on") : t("cleanup.turned_off"))} />
  </label>
  {#if cleanup.enabled}
    <label class="setting">
      <span class="setting-copy"><strong>{t("cleanup.age")}</strong><small>{t("cleanup.age_hint")}</small></span>
      <select data-setting="cleanup-days" value={String(cleanup.days)} {disabled} onchange={(event) => save({ days: Number(event.currentTarget.value) }, t("cleanup.saved"))}>
        {#each DAYS as days}<option value={String(days)}>{dayLabel(days)}{days === 90 ? ` ${t("common.default_mark")}` : ""}</option>{/each}
        {#if !DAYS.includes(cleanup.days)}<option value={String(cleanup.days)}>{dayLabel(cleanup.days)}</option>{/if}
      </select>
    </label>
    <label class="setting">
      <span class="setting-copy"><strong>{t("cleanup.max_items")}</strong><small>{t("cleanup.max_items_hint")}</small></span>
      <select data-setting="cleanup-items" value={String(cleanup.max_items)} {disabled} onchange={(event) => save({ max_items: Number(event.currentTarget.value) }, t("cleanup.saved"))}>
        {#each ITEMS as items}<option value={String(items)}>{itemLabel(items)}{items === 0 ? ` ${t("common.default_mark")}` : ""}</option>{/each}
        {#if !ITEMS.includes(cleanup.max_items)}<option value={String(cleanup.max_items)}>{itemLabel(cleanup.max_items)}</option>{/if}
      </select>
    </label>
    <label class="setting">
      <span class="setting-copy"><strong>{t("cleanup.max_size")}</strong><small>{t("cleanup.max_size_hint")}</small></span>
      <select data-setting="cleanup-size" value={String(cleanup.max_mb)} {disabled} onchange={(event) => save({ max_mb: Number(event.currentTarget.value) }, t("cleanup.saved"))}>
        {#each SIZES as mb}<option value={String(mb)}>{sizeLabel(mb)}{mb === 0 ? ` ${t("common.default_mark")}` : ""}</option>{/each}
        {#if !SIZES.includes(cleanup.max_mb)}<option value={String(cleanup.max_mb)}>{sizeLabel(cleanup.max_mb)}</option>{/if}
      </select>
    </label>
  {/if}
</div></div>

<style>
  .split { display: flex; justify-content: space-between; gap: 12px; }
  .split em { font-style: normal; font-weight: 400; font-size: 12px; letter-spacing: 0; }
</style>
