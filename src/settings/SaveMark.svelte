<script module lang="ts">
  export type SavePhase = "idle" | "saving" | "saved" | "failed";
  export type SaveMarkState = { phase: SavePhase; message: string; error: string };
</script>

<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  let { state = { phase: "idle", message: "", error: "" } }: { state?: SaveMarkState } = $props();
  const failureText = $derived(state.error === t("err.settings_kept") ? state.error : t("common.not_saved", { error: state.error }));
</script>

<span
  class="save-mark"
  class:saving={state.phase === "saving"}
  class:saved={state.phase === "saved"}
  class:failed={state.phase === "failed"}
  data-save-mark
  data-phase={state.phase}
  role={state.phase === "failed" ? "alert" : "status"}
  aria-live="polite"
  aria-atomic="true"
>
  {#if state.phase === "saving"}
    <span>{t("common.saving")}</span>
  {:else if state.phase === "saved"}
    <span title={state.message}>✓ {t("common.saved")}</span>
  {:else if state.phase === "failed"}
    <span>{failureText}</span>
  {/if}
</span>

<style>
  .save-mark { min-width: 72px; display: inline-flex; align-items: center; justify-content: flex-end; flex: none; color: var(--hand-ink-2); font-size: 12px; line-height: 1.5; overflow-wrap: anywhere; }
  .saved { color: var(--state-success); }
  .failed { color: var(--state-critical); text-align: left; }
  @media (forced-colors: active) { .save-mark { color: CanvasText; } }
</style>
