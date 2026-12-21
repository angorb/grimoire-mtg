<script lang="ts">
  import { symbolUrl } from "./images";
  import { symbolWords, textParts } from "./symbols";

  // Card text with mana and other symbols as icons (NFR-05, IMG-07). Each icon
  // reads as words ("{T}" → "tap"); a symbol without a cached image falls
  // back to its text.
  let { text }: { text: string } = $props();
  const parts = $derived(textParts(text));
  let broken = $state<Record<string, boolean>>({});
</script>

<!-- No whitespace between tags: callers show text with white-space: pre-line. -->
<!-- prettier-ignore -->
{#each parts as part, i (i)}{#if part.symbol && !broken[part.symbol]}<img class="symbol" src={symbolUrl(part.symbol)} alt={symbolWords(part.symbol)} title={part.symbol} onerror={() => (broken[part.symbol!] = true)} />{:else if part.symbol}{part.symbol}{:else}{part.text}{/if}{/each}

<style>
  .symbol {
    display: inline-block;
    width: 1em;
    height: 1em;
    margin: 0 0.04em;
    vertical-align: -0.14em;
  }
</style>
