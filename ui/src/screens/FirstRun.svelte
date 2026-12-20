<script lang="ts">
  import { onMount } from "svelte";
  import { cardData } from "../lib/cardData.svelte";
  import DataProgress from "../lib/DataProgress.svelte";
  import ErrorBanner from "../lib/ErrorBanner.svelte";

  const job = $derived(cardData.job);

  // DATA-01: first run starts the download straight away; it can be cancelled
  // and resumed, and nothing already downloaded is lost.
  onMount(() => {
    if (cardData.job.kind === "idle") void cardData.start();
  });
</script>

<section aria-labelledby="first-run-title">
  {#if cardData.status?.rebuild_needed}
    <h1 id="first-run-title">Updating your card data</h1>
    <p>
      This version of Grimoire stores card data in a new format. It is rebuilding it now, reusing
      the files it already downloaded when they are still current.
    </p>
  {:else}
    <h1 id="first-run-title">Setting up Grimoire</h1>
    <p>
      Grimoire works offline from Scryfall's card data. It downloads it once now (about 60 MB) and
      keeps it up to date when you choose.
    </p>
  {/if}

  {#if job.kind === "running"}
    <DataProgress />
  {:else if job.kind === "cancelled"}
    <p>Download paused. What's already downloaded is kept.</p>
    <button class="primary" onclick={() => cardData.start()}>Resume</button>
  {:else if job.kind === "failed"}
    <ErrorBanner error={job.error} />
    <p><button class="primary" onclick={() => cardData.start()}>Try again</button></p>
  {/if}
</section>

<style>
  section {
    max-width: 40rem;
    display: grid;
    gap: 0.75rem;
  }
  p {
    margin: 0;
  }
  button.primary {
    justify-self: start;
  }
</style>
