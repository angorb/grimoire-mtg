<script lang="ts">
  import type { EntryOwnership } from "./bindings";
  import { COVERAGE_MARKS } from "./collection.svelte";

  // A deck card against the library (LIB-04): an icon and a word, so it never
  // depends on color. Nothing for basic lands.
  let { own, compact = false }: { own: EntryOwnership; compact?: boolean } = $props();

  const mark = $derived(COVERAGE_MARKS[own.coverage]);
  const word = $derived(
    own.coverage === "partial" ? `${own.real + own.proxy} of ${own.need}` : mark.label,
  );
  const details = $derived.by(() => {
    const parts = [
      `${mark.label}: you have ${own.real} real` +
        (own.proxy ? ` and ${own.proxy} ${own.proxy === 1 ? "proxy" : "proxies"}` : "") +
        `, this deck uses ${own.need}.`,
    ];
    if (own.other_decks.length) parts.push(`Also in ${own.other_decks.join(", ")}.`);
    const have = own.real + own.proxy;
    if (own.other_decks.length && own.all_decks_need > have)
      parts.push(`All your decks together use ${own.all_decks_need}.`);
    return parts.join(" ");
  });
</script>

{#if own.coverage !== "basic"}
  <span
    class={["own", `own-${own.coverage}`, { compact }]}
    role="img"
    title={details}
    aria-label={details}
  >
    <span aria-hidden="true">{mark.icon}</span>{#if !compact}<span class="word" aria-hidden="true">
        {word}
      </span>{/if}{#if own.other_decks.length && !compact}<span class="also" aria-hidden="true">
        +{own.other_decks.length}
      </span>{/if}
  </span>
{/if}

<style>
  .own {
    display: inline-flex;
    align-items: center;
    gap: 0.2rem;
    font-size: 0.78rem;
    white-space: nowrap;
    color: var(--muted);
  }
  .own-missing,
  .own-partial {
    color: var(--danger);
  }
  .word {
    font-weight: 600;
  }
  .also {
    padding: 0 0.3rem;
    border-radius: 999px;
    border: 1px solid var(--border);
  }
  .compact {
    justify-content: center;
    min-width: 1.4rem;
    min-height: 1.4rem;
    border-radius: 999px;
    background: var(--surface);
    color: var(--text);
    font-size: 0.85rem;
  }
</style>
