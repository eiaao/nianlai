<script lang="ts">
  // 可选接管 Win+V（默认关，只在 Windows 上）。开关保存 win_v；生效状态以后端为准：
  // 资源管理器还占着 Win+V 时，要重启资源管理器（或重新登录）才生效，这里给出按钮。
  import { onMount } from "svelte";
  import * as ipc from "../lib/ipc";
  import SaveMark, { type SaveMarkState } from "./SaveMark.svelte";
  import type { AppSettings, SettingsUpdate, WinVStatus } from "../lib/ipc";

  let { enabled, disabled, onsave, saveState }: {
    enabled: boolean;
    disabled: boolean;
    onsave: (update: SettingsUpdate, message: string) => Promise<AppSettings | null>;
    saveState: SaveMarkState;
  } = $props();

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
    await onsave({ win_v: on }, on ? "已打开，用 Win+V 打开拈来" : "已关闭，Win+V 还给系统");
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
      case "active": return "已接管：按 Win+V 打开拈来。关掉就还给系统剪贴板历史";
      case "needs_restart": return "还差一步：系统还占着 Win+V，重启资源管理器或重新登录后生效";
      case "restore_pending": return "已还给系统：重启资源管理器或重新登录后，Win+V 才重新打开系统剪贴板历史";
      case "failed": return `没接管成${runtime?.error ? `：${runtime.error}` : ""}`;
      default: return enabled ? "正在接管…" : "关着时 Win+V 还是系统剪贴板历史。打开后会改一项系统设置，关掉时还原";
    }
  });
</script>

<div class="card setting" data-save-row="general.win-v">
  <span class="setting-copy"><strong>用 Win+V 打开拈来</strong><small data-win-v-status={status}>{hint}</small>
    {#if confirming}<small>重启资源管理器时任务栏会闪一下，开着的文件夹窗口会关掉。再点一次确认</small>{/if}
    {#if error}<small class="error">{error}</small>{/if}</span>
  <SaveMark state={saveState} />
  {#if needsRestart}
    <button type="button" data-action="restart-explorer" disabled={disabled || restarting} onclick={restart}>{restarting ? "正在重启…" : confirming ? "确认重启" : "重启资源管理器"}</button>
  {/if}
  <input class="switch" type="checkbox" role="switch" data-setting="win-v" aria-label="用 Win+V 打开拈来" checked={enabled} {disabled}
    onchange={(event) => { void toggle(event.currentTarget.checked); }} />
</div>
