<script lang="ts">
  import type { HintView } from "./bindings";
  import { deck } from "./deck.svelte";

  // Deck hints (HELP-02): one line each, dismissible per deck for good.
  let { hints }: { hints: HintView[] } = $props();
</script>

{#if hints.length}
  <ul class="hints" aria-label="Hints">
    {#each hints as h (h.id)}
      <li>
        <div class="text">
          <p>{h.text}</p>
          {#if h.detail}<p class="detail">{h.detail}</p>{/if}
        </div>
        <button
          class="dismiss"
          aria-label="Dismiss hint: {h.text}"
          title="Don't show this hint again for this deck"
          onclick={() => deck.dismissHint(h.id)}
        >
          ×
        </button>
      </li>
    {/each}
  </ul>
{/if}

<style>
  .hints {
    list-style: none;
    margin: 0 0 0.75rem;
    padding: 0;
    display: grid;
    gap: 0.35rem;
  }
  li {
    display: flex;
    gap: 0.5rem;
    align-items: start;
    padding: 0.4rem 0.6rem;
    border-left: 3px solid var(--accent);
    border-radius: 0 6px 6px 0;
    background: var(--surface);
    font-size: 0.88rem;
  }
  .text {
    flex: 1;
  }
  p {
    margin: 0;
  }
  .detail {
    margin-top: 0.15rem;
    color: var(--muted);
  }
  .dismiss {
    padding: 0 0.4rem;
    line-height: 1.3;
  }
</style>
