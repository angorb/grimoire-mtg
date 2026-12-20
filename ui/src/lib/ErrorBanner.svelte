<script lang="ts">
  import type { AppError } from "./bindings";

  let { error, ondismiss }: { error: AppError; ondismiss?: () => void } = $props();
  let copied = $state(false);

  async function copyDetails() {
    await navigator.clipboard.writeText(`${error.message}\n\n${error.details}`);
    copied = true;
  }
</script>

<div class="banner" role="alert">
  <p>{error.message}</p>
  <div class="actions">
    <button onclick={copyDetails}>{copied ? "Copied" : "Copy details"}</button>
    {#if ondismiss}
      <button onclick={ondismiss}>Dismiss</button>
    {/if}
  </div>
</div>

<style>
  .banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
    padding: 0.6rem 1rem;
    border: 1px solid var(--danger);
    border-radius: 8px;
    color: var(--danger);
    background: var(--surface);
  }
  p {
    margin: 0;
  }
  .actions {
    display: flex;
    gap: 0.5rem;
  }
</style>
