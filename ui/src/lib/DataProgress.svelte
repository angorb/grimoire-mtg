<script lang="ts">
  import { cardData, STEP_LABELS } from "./cardData.svelte";
  import { formatBytes, formatCount } from "./format";

  const job = $derived(cardData.job);
  const percent = $derived(Math.round(cardData.fraction * 100));
</script>

{#if job.kind === "running"}
  <div class="progress">
    <div class="row">
      <span>{STEP_LABELS[job.step]}…</span>
      <span class="detail">
        {#if job.step.startsWith("downloading") && job.done != null}
          {formatBytes(job.done)}{job.total ? ` of ${formatBytes(job.total)}` : ""}
        {:else if job.records}
          {formatCount(job.records)} cards
        {/if}
      </span>
    </div>
    <progress max="100" value={percent} aria-label="Card data progress">{percent}%</progress>
    <button onclick={() => cardData.cancel()}>Cancel</button>
  </div>
{/if}

<style>
  .progress {
    display: grid;
    gap: 0.5rem;
    max-width: 32rem;
  }
  .row {
    display: flex;
    justify-content: space-between;
    gap: 1rem;
  }
  .detail {
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  progress {
    width: 100%;
    height: 0.75rem;
    accent-color: var(--accent);
  }
  button {
    justify-self: start;
  }
</style>
