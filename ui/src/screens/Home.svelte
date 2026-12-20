<script lang="ts">
  import { cardData } from "../lib/cardData.svelte";
  import DataProgress from "../lib/DataProgress.svelte";
  import ErrorBanner from "../lib/ErrorBanner.svelte";
  import { formatCount, formatDate } from "../lib/format";

  const installed = $derived(cardData.installed);
  const job = $derived(cardData.job);
</script>

<section aria-labelledby="home-title">
  <h1 id="home-title">Grimoire</h1>

  {#if installed}
    <dl class="stats">
      <div>
        <dt>Cards</dt>
        <dd>{formatCount(installed.cards)}</dd>
      </div>
      <div>
        <dt>Printings</dt>
        <dd>{formatCount(installed.printings)}</dd>
      </div>
      <div>
        <dt>Sets</dt>
        <dd>{formatCount(installed.sets)}</dd>
      </div>
      <div>
        <dt>Card data from</dt>
        <dd>{formatDate(installed.provenance?.updated_at)}</dd>
      </div>
    </dl>
    <p class="muted">Search and deck building arrive in the next milestones.</p>
  {/if}

  {#if job.kind === "running"}
    <DataProgress />
  {:else if job.kind === "failed"}
    <ErrorBanner error={job.error} />
  {:else if cardData.updateAvailable}
    <div class="update" role="status">
      <span>New card data is available.</span>
      <button class="primary" onclick={() => cardData.start()}>Update now</button>
    </div>
  {/if}
</section>

<style>
  section {
    display: grid;
    gap: 1rem;
    max-width: 48rem;
  }
  .stats {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(9rem, 1fr));
    gap: 1rem;
    margin: 0;
  }
  .stats div {
    padding: 0.75rem 1rem;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--surface);
  }
  dt {
    color: var(--muted);
    font-size: 0.85rem;
  }
  dd {
    margin: 0;
    font-size: 1.4rem;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .muted {
    color: var(--muted);
    margin: 0;
  }
  .update {
    display: flex;
    gap: 1rem;
    align-items: center;
  }
</style>
