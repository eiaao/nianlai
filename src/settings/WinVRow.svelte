<script lang="ts">
  // 可选接管 Win+V（默认关，只在 Windows 上）。开关保存 win_v；生效状态以后端为准：
  // 资源管理器还占着 Win+V 时，要重启资源管理器（或重新登录）才生效，这里给出按钮。
  import { onMount } from "svelte";
  import { t } from "../lib/i18n.svelte";
  import * as ipc from "../lib/ipc";
  import SaveMark, { type SaveMarkState } from "./SaveMark.svelte";
  import type { AppSettings, SettingsUpdate, WinVStatus } from "../lib/ipc";

  let { enabled, disabled, onsave, saveState }: {
    enabled: boolean;
    disabled: boolean;
    onsave: (update: SettingsUpdate, message: string) => Promise<AppSettings | null>;
    saveState: SaveMarkState;
  } = $props();

  // 行里有时还有一个按钮；写明 id，点名字才总是切换开关。
  const id = $props.id();
  let runtime = $state<WinVStatus | null>(null);
  let restarting = $state(false);
  let confirming = $state(false);
  let error = $state("");

  async function refresh() {
    try { runtime = await ipc.getWinVStatus(); } catch { runtime = null; }
  }
  onMount(() => { void refresh(); });

  async function toggle(on: boolean) {
    error = "";
    await onsave({ win_v: on }, on ? t("winv.on") : t("winv.off"));
    await refresh();
  }

  async function restart() {
    if (!confirming) { confirming = true; return; }
    confirming = false; restarting = true; error = "";
    try { runtime = await ipc.restartExplorer(); }
    catch (failure) { error = failure instanceof Error ? failure.message : String(failure); }
    finally { restarting = false; }
  }

  const status = $derived(runtime?.status ?? "off");
  const needsRestart = $derived(status === "needs_restart" || status === "restore_pending");
  const hint = $derived.by(() => {
    switch (status) {
      case "active": return t("winv.active");
      case "needs_restart": return t("winv.needs_restart");
      case "restore_pending": return t("winv.restore_pending");
      case "failed": return runtime?.error ? t("winv.not_taken_reason", { error: runtime.error }) : t("winv.not_taken");
      default: return enabled ? t("winv.taking") : t("winv.hint");
    }
  });
</script>

<label class="setting" for={id} data-save-row="open.win-v">
  <span class="setting-copy"><strong>{t("winv.title")}</strong><small data-win-v-status={status}>{hint}</small>
    {#if confirming}<small>{t("winv.confirm_hint")}</small>{/if}
    {#if error}<small class="error">{error}</small>{/if}</span>
  <SaveMark state={saveState} />
  {#if needsRestart}
    <button type="button" class="btn" data-action="restart-explorer" disabled={disabled || restarting} onclick={restart}>{restarting ? t("winv.restarting") : confirming ? t("winv.confirm") : t("winv.restart")}</button>
  {/if}
  <input {id} class="switch" type="checkbox" role="switch" data-setting="win-v" aria-label={t("winv.title")} checked={enabled} {disabled}
    onchange={(event) => { void toggle(event.currentTarget.checked); }} />
</label>
