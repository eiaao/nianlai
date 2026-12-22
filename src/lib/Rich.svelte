<script lang="ts">
  // 文案里的 **加粗**：按成对的星号切开。tag 可以换成 kbd，用来标按键。
  let { text, tag = "b" }: { text: string; tag?: "b" | "kbd" } = $props();
</script>

{#each text.split("**") as part, index}{#if index % 2}<svelte:element this={tag}>{part}</svelte:element>{:else}{part}{/if}{/each}
