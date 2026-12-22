<script lang="ts">
  import { displayHotkey as display, keyLabel } from "../lib/platform";
  // 呼出快捷键：点一下录制框，直接按下想要的组合键；校验通过即保存并即时生效，Esc 取消。
  // 录制期间请后端暂时注销当前呼出键，否则按到同一组合会被系统拦走去呼出面板。
  import { onMount } from "svelte";
  import { t } from "../lib/i18n.svelte";
  import * as ipc from "../lib/ipc";
  import SaveMark, { type SaveMarkState } from "./SaveMark.svelte";
  import type { AppSettings, HotkeyStatus, SettingsUpdate } from "../lib/ipc";

  let { hotkey, disabled, onsave, saveState = { phase: "idle", message: "", error: "" } }: {
    hotkey: string;
    disabled: boolean;
    onsave: (update: SettingsUpdate, message: string) => Promise<AppSettings | null>;
    saveState?: SaveMarkState;
  } = $props();

  let recording = $state(false);
  let held = $state<string[]>([]);
  let error = $state("");
  let warning = $state<string | null>(null);
  let busy = $state(false);
  let runtime = $state<HotkeyStatus | null>(null);
  let runtimeError = $state("");
  let guideRequest: string | null = null;
  let operation = 0;
  let disposed = false;
  let statusRequest = 0;

  const MODIFIER_CODES = /^(Control|Shift|Alt|Meta|OS)(Left|Right)?$/;
  const MODIFIER_KEYCODES = new Set([16, 17, 18, 91, 92, 93]);
  const NAMED_KEYCODES: Record<number, string> = {
    8: "Backspace", 9: "Tab", 13: "Enter", 19: "Pause", 20: "CapsLock", 27: "Escape", 32: "Space",
    33: "PageUp", 34: "PageDown", 35: "End", 36: "Home", 37: "ArrowLeft", 38: "ArrowUp", 39: "ArrowRight", 40: "ArrowDown",
    44: "PrintScreen", 45: "Insert", 46: "Delete", 106: "NumpadMultiply", 107: "NumpadAdd", 109: "NumpadSubtract",
    110: "NumpadDecimal", 111: "NumpadDivide", 144: "NumLock", 145: "ScrollLock", 186: "Semicolon", 187: "Equal",
    188: "Comma", 189: "Minus", 190: "Period", 191: "Slash", 192: "Backquote", 219: "BracketLeft", 220: "Backslash",
    221: "BracketRight", 222: "Quote",
  };
  // 没有扫描码的输入（远程桌面、改键工具、SendInput 只填虚拟键）code 为空，按 keyCode 补出同名 code。
  const keyCodeName = (event: KeyboardEvent) => {
    const code = event.keyCode;
    if (code >= 65 && code <= 90) return `Key${String.fromCharCode(code)}`;
    if (code >= 48 && code <= 57) return `Digit${code - 48}`;
    if (code >= 96 && code <= 105) return `Numpad${code - 96}`;
    if (code >= 112 && code <= 135) return `F${code - 111}`;
    return NAMED_KEYCODES[code] ?? "";
  };
  const errorMessage = (value: unknown, fallback: string) => value instanceof Error ? value.message : typeof value === "string" ? value : fallback;
  const modifiersOf = (event: KeyboardEvent) => [
    ...(event.ctrlKey ? ["Ctrl"] : []), ...(event.altKey ? ["Alt"] : []),
    ...(event.shiftKey ? ["Shift"] : []), ...(event.metaKey ? ["Super"] : []),
  ];

  async function refreshRuntime() {
    const request = ++statusRequest;
    try {
      const value = await ipc.getHotkeyStatus();
      if (!disposed && request === statusRequest) { runtime = value; runtimeError = ""; }
    } catch (failure) {
      if (!disposed && request === statusRequest) runtimeError = errorMessage(failure, t("hotkey.status_failed"));
    }
  }

  async function start(fromGuide = false, request?: string) {
    if (disabled || (!fromGuide && (recording || busy))) return;
    // 每个新深链都开启新代际；即使旧 validate/save 还在途，也立即允许本次独立录制。
    ++operation;
    guideRequest = fromGuide ? request ?? null : null;
    recording = true; held = []; error = ""; warning = null; busy = false;
    try { await ipc.pauseHotkey(true); } catch { /* 暂停失败也能录，只是按到当前组合会呼出面板 */ }
  }
  export async function startFromGuide(request?: string) { await start(true, request); }

  async function stop(): Promise<number> {
    const stopped = ++operation;
    const wasRecording = recording;
    guideRequest = null;
    recording = false; held = []; busy = false;
    if (wasRecording) {
      try { await ipc.pauseHotkey(false); } catch { /* 后端 30 秒后会自动恢复 */ }
      await refreshRuntime();
    }
    return stopped;
  }

  async function capture(event: KeyboardEvent) {
    if (!recording) return;
    event.preventDefault();
    event.stopPropagation();
    if (event.repeat || busy) return;
    const modifiers = modifiersOf(event);
    if (MODIFIER_CODES.test(event.code) || MODIFIER_KEYCODES.has(event.keyCode)) { held = modifiers; return; }
    const code = event.code || keyCodeName(event);
    if (!code) { error = t("hotkey.bad_key_short"); return; }
    if (code === "Escape" && !modifiers.length) { error = ""; await stop(); return; }
    if (!modifiers.length) { error = t("hotkey.add_modifier", { ctrl: keyLabel("Ctrl", true), alt: keyLabel("Alt", true), shift: keyLabel("Shift", true), win: keyLabel("Win", true) }); return; }
    const value = [...modifiers, code].join("+");
    const generation = operation;
    const request = guideRequest;
    busy = true;
    try {
      const checked = await ipc.validateHotkey(value);
      if (disposed || generation !== operation) return;
      error = "";
      warning = checked.warning ?? null;
      if (checked.hotkey !== hotkey) {
        const saved = await onsave({ hotkey: checked.hotkey }, t("hotkey.saved", { hotkey: display(checked.hotkey) }));
        if (disposed || generation !== operation) return;
        if (!saved) { error = t("hotkey.not_saved"); return; }
      }
      const stopped = await stop();
      // stop 之后的 pause/refresh 也可能与下一次深链交错；只有仍是本次停止代际才通知。
      if (request && stopped === operation && !disposed) {
        try { await ipc.notifyGuideHotkeySaved(request); }
        catch { if (stopped === operation && !disposed) runtimeError = t("hotkey.panel_open"); }
      }
    } catch (failure) {
      if (disposed || generation !== operation) return;
      // 系统保留或无效：留在录制状态，直接再按一个。
      error = errorMessage(failure, t("hotkey.unusable"));
      held = [];
    } finally {
      if (generation === operation) busy = false;
    }
  }

  function release(event: KeyboardEvent) {
    if (!recording) return;
    event.preventDefault();
    held = modifiersOf(event);
  }

  onMount(() => {
    void refreshRuntime();
    let unlisten: ipc.UnlistenFn | undefined;
    void ipc.onSettingsChanged(() => { void refreshRuntime(); }).then((stopListening) => {
      if (disposed) stopListening(); else unlisten = stopListening;
    }).catch(() => {});
    const onBlur = () => { void stop(); };
    window.addEventListener("blur", onBlur);
    return () => {
      disposed = true; operation += 1; guideRequest = null; unlisten?.();
      window.removeEventListener("blur", onBlur);
      if (recording) void ipc.pauseHotkey(false).catch(() => {});
    };
  });
</script>

<svelte:window onkeydown={capture} onkeyup={release} />

<section class="hotkey-group" aria-labelledby="hotkey-title">
  <h3 id="hotkey-title">{t("tips.hotkey")}</h3>
  <div class="hotkey-card">
    <div class="recorder-row">
      <button
        type="button"
        class="recorder"
        class:recording
        disabled={disabled && !recording}
        aria-describedby="hotkey-help"
        onclick={() => { if (recording) void stop(); else void start(); }}
      >
        {#if recording}
          <span class="live">{held.length ? `${held.map(display).join(" + ")} + …` : t("hotkey.press")}</span>
        {:else}
          <kbd>{display(hotkey)}</kbd>
        {/if}
      </button>
      <span id="hotkey-help" class="help">{recording ? t("hotkey.cancel", { key: keyLabel("Esc") }) : t("hotkey.click_then_press")}</span>
      <SaveMark state={saveState} />
    </div>
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    {#if warning && !recording}<p class="hint">{warning}</p>{/if}
    {#if runtimeError}<p class="error">{runtimeError}</p>{/if}
    {#if runtime && !recording}
      {#if runtime.error}
        <p class="error">{runtime.error}{#if runtime.detail} ({runtime.detail}){/if}</p>
      {/if}
      {#if runtime.overridden}<p class="hint">NIANLAI_HOTKEY = {display(runtime.requested)}</p>{/if}
      {#if runtime.disabled}<p class="hint">NIANLAI_G0_AUTOCYCLE</p>{/if}
    {/if}
  </div>
</section>

<style>
  .hotkey-group { display: grid; gap: 8px; }
  h3 { margin: 0; color: var(--hand-ink-2); font-size: 12px; font-weight: 600; letter-spacing: .04em; }
  .hotkey-card { display: grid; gap: 8px; padding: 16px; border: 1px solid var(--hand-line-strong); border-radius: 4px; background: var(--hand-card); }
  .recorder-row { display: flex; align-items: center; gap: 12px; }
  .recorder { min-width: 216px; min-height: 40px; display: flex; align-items: center; justify-content: center; padding: 8px 16px; border: 1px solid var(--hand-key-line); border-radius: 4px; background: var(--hand-key); color: var(--hand-ink); font-size: 12px; cursor: pointer; }
  .recorder:hover:not(:disabled) { border-color: var(--hand-seal); }
  .recorder.recording { border-color: var(--hand-seal); background: var(--hand-card-back); }
  .recorder:focus-visible { outline: 2px solid var(--hand-seal); outline-offset: 2px; }
  .recorder:disabled { opacity: .65; cursor: default; }
  .recorder-row :global([data-save-mark]) { margin-left: auto; }
  kbd { font: 600 12px var(--font-mono); }
  .live { color: var(--hand-ink-2); font: 12px var(--font-mono); }
  .help { color: var(--hand-ink-2); font-size: 12px; }
  p { margin: 0; font-size: 12px; line-height: 1.6; overflow-wrap: anywhere; }
  .hint { color: var(--hand-ink-2); }
  .error { color: var(--state-critical); }
</style>
