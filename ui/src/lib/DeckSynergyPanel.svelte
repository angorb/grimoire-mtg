<script lang="ts">
  import {
    commands,
    type AppError,
    type DeckSynergyView,
    type DeckView_Serialize as DeckView,
    type SuggestionView,
  } from "./bindings";
  import { describeError, unwrap } from "./api";
  import { deck } from "./deck.svelte";
  import ErrorBanner from "./ErrorBanner.svelte";
  import { search } from "./search.svelte";
  import SynergyGroups from "./SynergyGroups.svelte";

  // The deck's themes and suggestions for the strongest (SYN-04).
  let { view }: { view: DeckView } = $props();

  let synergy = $state<DeckSynergyView | null>(null);
  let error = $state<AppError | null>(null);
  let loading = $state(false);

  // Recomputed after every edit (the view changes with each one).
  $effect(() => {
    const id = view.id;
    void view.entries;
    let current = true;
    loading = true;
    void (async () => {
      try {
        const next = await unwrap(commands.deckSynergy(id));
        if (current) {
          synergy = next;
          error = null;
        }
      } catch (e) {
        if (current) error = describeError(e);
      } finally {
        if (current) loading = false;
      }
    })();
    return () => {
      current = false;
    };
  });

  function add(card: SuggestionView, side: boolean) {
    void deck.add({ oracle_id: card.oracle_id, name: card.name }, side ? "side" : "main", 1);
  }
</script>

<section class="synergy" aria-label="Deck synergy" aria-busy={loading}>
  {#if error}
    <ErrorBanner {error} />
  {/if}
  {#if synergy}
    {#if synergy.themes.length === 0}
      <p class="muted">
        No themes yet. A theme needs a card that enables it (say, one that makes tokens) and one
        that pays it off (one that sacrifices them).
      </p>
    {:else}
      <h3>Themes</h3>
      <ol class="themes">
        {#each synergy.themes as t (t.theme)}
          <li>
            <strong>{t.theme}</strong>, {t.cards}
            {t.cards === 1 ? "card" : "cards"}
            <span class="muted">
              ({t.enablers}
              {t.enabler_labels.join(" or ").toLowerCase()}, {t.payoffs}
              {t.payoff_labels.join(" or ").toLowerCase()})
            </span>
          </li>
        {/each}
      </ol>
      {#if synergy.suggestions.some((g) => g.cards.length > 0)}
        <h3>Suggestions</h3>
        <p class="muted small">
          For your strongest themes, filling the thinner side first. Click + to add (Shift+click for
          the sideboard), or drag a card onto the deck.
        </p>
        <SynergyGroups
          groups={synergy.suggestions.filter((g) => g.cards.length > 0)}
          onadd={add}
          onshowall={(q) => search.setQuery(q)}
        />
      {/if}
    {/if}
  {/if}
</section>

<style>
  .synergy {
    display: grid;
    gap: 0.4rem;
  }
  h3 {
    font-size: 0.95rem;
    margin: 0.4rem 0 0;
  }
  .themes {
    margin: 0;
    padding-left: 1.25rem;
    display: grid;
    gap: 0.2rem;
  }
  .muted {
    color: var(--muted);
  }
  .small {
    font-size: 0.82rem;
    margin: 0;
  }
</style>
