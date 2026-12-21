<script lang="ts">
  import { onMount } from "svelte";
  import { findTerms } from "../lib/glossary";
  import { guidance } from "../lib/guidance.svelte";
  import SymbolText from "../lib/SymbolText.svelte";

  // The glossary as a reference page (HELP-08). It shows whatever the hint
  // level is; that setting only affects marks in card text.
  let query = $state("");
  let input = $state<HTMLInputElement | null>(null);
  let loaded = $state(false);

  onMount(() => {
    input?.focus();
    void guidance.load().then(() => (loaded = true));
  });

  const found = $derived(findTerms(guidance.entries, query));
</script>

<div class="glossary">
  <header>
    <h1>Glossary</h1>
    <p class="muted">
      Keywords and common terms in plain words. These are summaries, not the official rules.
    </p>
  </header>
  <div class="find">
    <label class="sr-only" for="glossary-search">Search the glossary</label>
    <input
      id="glossary-search"
      type="search"
      placeholder="Search terms and definitions"
      bind:this={input}
      bind:value={query}
      spellcheck="false"
      autocomplete="off"
    />
    {#if loaded}
      <span class="muted" role="status">
        {found.length}
        {found.length === 1 ? "term" : "terms"}
      </span>
    {/if}
  </div>
  {#if found.length}
    <dl>
      {#each found as t (t.term)}
        <div class="entry">
          <dt>
            {t.term}
            {#if t.also.length}<span class="also">also {t.also.join(", ")}</span>{/if}
          </dt>
          <dd><SymbolText text={t.text} /></dd>
        </div>
      {/each}
    </dl>
  {:else if loaded && guidance.entries.length === 0}
    <p>The glossary could not be loaded. Restart Grimoire to try again.</p>
  {:else if loaded}
    <p>No terms match “{query.trim()}”.</p>
  {/if}
</div>

<style>
  .glossary {
    display: grid;
    gap: 0.75rem;
    max-width: 48rem;
  }
  h1 {
    margin: 0;
    font-size: 1.4rem;
  }
  p {
    margin: 0;
  }
  .muted {
    color: var(--muted);
  }
  .find {
    display: flex;
    align-items: center;
    gap: 0.75rem;
  }
  input {
    font: inherit;
    flex: 1;
    max-width: 28rem;
    padding: 0.4rem 0.6rem;
    border: 1px solid var(--control-border);
    border-radius: 6px;
    background: var(--surface);
    color: var(--text);
  }
  dl {
    margin: 0;
  }
  .entry {
    padding: 0.55rem 0;
    border-bottom: 1px solid var(--border);
  }
  dt {
    font-weight: 600;
  }
  dd {
    margin: 0.1rem 0 0;
  }
  .also {
    margin-left: 0.4rem;
    color: var(--muted);
    font-weight: normal;
    font-size: 0.85rem;
  }
</style>
