<script lang="ts">
  import { symbolUrl } from "./images";
  import { costWords, manaParts } from "./symbols";

  // Renders a mana cost with Scryfall's symbol images. Screen readers hear it
  // in words ("2 generic, black, green"); the symbol text shows on hover.
  let { cost, size = "1em" }: { cost: string | null; size?: string } = $props();
  const parts = $derived(manaParts(cost ?? ""));
  const words = $derived(costWords(cost ?? ""));
  let broken = $state<Record<string, boolean>>({});
</script>

<span
  class="cost"
  style:--size={size}
  role={words ? "img" : undefined}
  aria-label={words || undefined}
>
  {#each parts as part, i (i)}
    {#if part.symbol && !broken[part.symbol]}
      <img
        src={symbolUrl(part.symbol)}
        alt=""
        title={part.symbol}
        onerror={() => (broken[part.symbol!] = true)}
      />
    {:else if part.symbol}
      <span class="fallback">{part.symbol}</span>
    {:else}
      <span class="sep">{part.text}</span>
    {/if}
  {/each}
</span>

<style>
  .cost {
    display: inline-flex;
    align-items: center;
    gap: 0.08em;
    vertical-align: middle;
    white-space: nowrap;
  }
  img {
    width: var(--size);
    height: var(--size);
  }
  .fallback {
    font-family: ui-monospace, monospace;
    font-size: 0.85em;
  }
  .sep {
    white-space: pre;
    color: var(--muted);
  }
</style>
