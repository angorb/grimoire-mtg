<script lang="ts">
  import type { SynergyGroupView, SuggestionView } from "./bindings";
  import ManaCost from "./ManaCost.svelte";

  // Groups of cards that pair with a card or a deck theme (SYN-03, SYN-04).
  let {
    groups,
    onadd = null,
    onshowall = null,
  }: {
    groups: SynergyGroupView[];
    /** Adds a card to the open deck; Shift adds it to the sideboard. */
    onadd?: ((card: SuggestionView, side: boolean) => void) | null;
    onshowall?: ((query: string) => void) | null;
  } = $props();

  function onDragStart(e: DragEvent, card: SuggestionView) {
    if (!onadd || !e.dataTransfer) return;
    e.dataTransfer.effectAllowed = "copy";
    e.dataTransfer.setData(
      "application/x-grimoire-card",
      JSON.stringify({ oracle_id: card.oracle_id, name: card.name, printing_id: null }),
    );
    e.dataTransfer.setData("text/plain", card.name);
  }
</script>

{#each groups as g, gi (gi)}
  <section class="group" aria-label="{g.theme}: {g.labels.join(' or ')}">
    <h4>
      {g.theme}
      <span class="side">· {g.labels.join(" or ")}</span>
    </h4>
    <ul>
      {#each g.cards as card (card.oracle_id)}
        <li
          draggable={onadd ? "true" : undefined}
          ondragstart={(e) => onDragStart(e, card)}
          aria-label="{card.name}. {card.reason}"
        >
          <div class="line">
            <span class="name">{card.name}</span>
            <ManaCost cost={card.mana_cost ?? null} />
            {#if onadd}
              <button
                class="add"
                aria-label="Add {card.name} to the deck"
                title="Add to deck (Shift+click: sideboard)"
                onclick={(e) => onadd(card, e.shiftKey)}
              >
                +
              </button>
            {/if}
          </div>
          <div class="reason">{card.reason}</div>
        </li>
      {/each}
    </ul>
    {#if onshowall && g.total > g.cards.length}
      <button class="link-button" onclick={() => onshowall(g.query)}>
        Show all {g.total}
      </button>
    {/if}
  </section>
{/each}

<style>
  .group {
    display: grid;
    gap: 0.3rem;
    margin-bottom: 0.75rem;
  }
  h4 {
    margin: 0;
    font-size: 0.9rem;
  }
  .side {
    font-weight: normal;
    color: var(--muted);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 0.2rem;
  }
  li {
    padding: 0.25rem 0.4rem;
    border-radius: 6px;
  }
  li[draggable="true"] {
    cursor: grab;
  }
  li:hover {
    background: var(--surface);
  }
  .line {
    display: flex;
    align-items: center;
    gap: 0.4rem;
  }
  .name {
    font-weight: 600;
    flex: 1;
    min-width: 0;
  }
  .reason {
    font-size: 0.82rem;
    color: var(--muted);
  }
  .add {
    padding: 0 0.45rem;
    line-height: 1.4;
  }
</style>
