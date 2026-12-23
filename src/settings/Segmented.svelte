<script lang="ts" generics="T extends string">
  // 两三个选项里选一个，全部摆出来；给了 art 就在每个名字上面画一张小图。方向键切换由原生单选框负责。
  import type { Snippet } from "svelte";

  let { label, setting, options, value, disabled = false, onchange, art }: {
    label: string;
    setting: string;
    options: { id: T; label: string; hint?: string }[];
    value: T;
    disabled?: boolean;
    onchange: (id: T) => void;
    art?: Snippet<[T]>;
  } = $props();
  const name = $props.id();
</script>

<div class="segmented" class:pictures={!!art} role="radiogroup" aria-label={label} data-setting={setting} data-value={value}>
  {#each options as option (option.id)}
    <label class:on={value === option.id} class:disabled title={option.hint} data-value={option.id}>
      <input type="radio" {name} value={option.id} checked={value === option.id} {disabled} onchange={() => onchange(option.id)} />
      {#if art}{@render art(option.id)}{/if}
      <span>{option.label}</span>
    </label>
  {/each}
</div>

<style>
  .segmented { display: flex; max-width: 100%; padding: 2px; border-radius: 7px; background: var(--hand-card-back); }
  label { position: relative; min-height: 28px; display: flex; align-items: center; justify-content: center; padding: 2px 14px; border-radius: 5px; color: var(--hand-ink-2); text-align: center; cursor: pointer; }
  label:hover:not(.disabled) { color: var(--hand-ink); }
  label.on { background: var(--hand-card); color: var(--hand-ink); font-weight: 600; box-shadow: var(--hand-row-shadow); }
  label.disabled { opacity: .6; cursor: default; }
  input { position: absolute; inset: 0; width: 100%; height: 100%; margin: 0; opacity: 0; cursor: inherit; }
  label:has(input:focus-visible) { outline: 2px solid var(--hand-seal); outline-offset: 2px; }

  .pictures { gap: 10px; padding: 0; border-radius: 0; background: none; }
  .pictures label { width: 104px; flex-direction: column; justify-content: flex-start; gap: 5px; padding: 0; font-size: 12px; line-height: 1.4; }
  .pictures label.on { background: none; box-shadow: none; }
  .pictures :global(svg) { width: 104px; height: 64px; display: block; flex: none; border: 1px solid var(--hand-line-strong); border-radius: 6px; background: var(--hand-paper); }
  .pictures label:hover:not(.disabled) :global(svg) { border-color: var(--hand-ink-3); }
  .pictures label.on :global(svg) { border-color: var(--hand-seal); box-shadow: 0 0 0 1px var(--hand-seal); }

  @media (forced-colors: active) {
    label.on { outline: 2px solid Highlight; outline-offset: -2px; }
    .pictures label.on { outline-offset: 2px; }
  }
</style>
