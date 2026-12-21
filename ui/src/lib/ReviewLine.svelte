<script lang="ts">
  import {
    commands,
    type CandidateView,
    type ImportLineView_Serialize as ImportLine,
  } from "./bindings";
  import { unwrap } from "./api";
  import { importer } from "./importer.svelte";

  // One line the user should check before saving an import (IO-08): a guess,
  // a miss, or a printing that didn't fit.
  let { line }: { line: ImportLine } = $props();

  let query = $state("");
  let results = $state<CandidateView[]>([]);
  let timer: ReturnType<typeof setTimeout> | undefined;

  const pick = $derived(importer.picks[line.index]);
  const card = $derived(importer.cardFor(line.index));
  const choices = $derived(
    (results.length > 0 ? results : line.candidates)
      .filter((c) => c.oracle_id !== card?.oracle_id)
      .slice(0, 5),
  );

  function search() {
    clearTimeout(timer);
    const q = query;
    timer = setTimeout(async () => {
      try {
        results = q.trim().length < 2 ? [] : await unwrap(commands.cardCandidates(q));
      } catch {
        results = [];
      }
    }, 200);
  }
</script>

<li class={["line", { skipped: !card }]}>
  <div class="source">
    <span class="no">Line {line.line_no}</span>
    <code>{line.text}</code>
  </div>
  <div class="status">
    {#if pick?.kind === "skip"}
      Will be skipped.
    {:else if pick?.kind === "card"}
      Will import as <strong>{pick.card.name}</strong>.
    {:else if line.how === "fuzzy" && line.found}
      Guessed <strong>{line.found.name}</strong> ({line.found.score}% match). Check it, or pick
      another card.
    {:else if !line.found}
      No card has this name. Pick one, or it will be skipped.
    {:else}
      Matched <strong>{line.found.name}</strong>.
    {/if}
    {#if line.printing_ignored && !pick}
      <br /><span class="muted">
        The set and number in this line aren't a printing of this card, so the default printing is
        used.
      </span>
    {/if}
  </div>
  <div class="picker">
    {#each choices as c (c.oracle_id)}
      <button class="choice" onclick={() => importer.use(line.index, c)}>
        {c.name}{#if c.score < 100}<span class="score">{c.score}%</span>{/if}
      </button>
    {/each}
    <input
      bind:value={query}
      oninput={search}
      placeholder="Find another card…"
      aria-label="Find a card for line {line.line_no}"
      spellcheck="false"
    />
    {#if pick}
      <button onclick={() => importer.undoPick(line.index)}>Undo</button>
    {/if}
    {#if card}
      <button onclick={() => importer.skip(line.index)}>Skip line</button>
    {/if}
  </div>
</li>

<style>
  .line {
    display: grid;
    gap: 0.3rem;
    padding: 0.5rem 0.6rem;
    border: 1px solid var(--border);
    border-radius: 8px;
  }
  .line.skipped {
    opacity: 0.7;
  }
  .source {
    display: flex;
    gap: 0.5rem;
    align-items: baseline;
    min-width: 0;
  }
  .no {
    color: var(--muted);
    font-size: 0.8rem;
    white-space: nowrap;
  }
  code {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .picker {
    display: flex;
    flex-wrap: wrap;
    gap: 0.3rem;
    align-items: center;
  }
  .choice {
    font-size: 0.85rem;
  }
  .score {
    margin-left: 0.3rem;
    color: var(--muted);
    font-size: 0.75rem;
  }
  input {
    font: inherit;
    font-size: 0.85rem;
    padding: 0.2rem 0.45rem;
    border: 1px solid var(--control-border);
    border-radius: 6px;
    background: var(--bg);
    color: var(--text);
    min-width: 10rem;
  }
  .muted {
    color: var(--muted);
    font-size: 0.85rem;
  }
</style>
