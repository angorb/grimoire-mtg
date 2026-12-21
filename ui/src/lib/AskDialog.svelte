<script lang="ts">
  import { ask } from "./ask.svelte";

  let dialog = $state<HTMLDialogElement | null>(null);
  let value = $state("");

  $effect(() => {
    const p = ask.pending;
    if (!dialog) return;
    if (p && !dialog.open) {
      value = p.value;
      dialog.showModal();
    } else if (!p && dialog.open) {
      dialog.close();
    }
  });

  function submit(e: SubmitEvent) {
    e.preventDefault();
    ask.answer(ask.pending?.kind === "prompt" ? value : "yes");
  }
</script>

<dialog bind:this={dialog} oncancel={() => ask.answer(null)} aria-labelledby="ask-message">
  {#if ask.pending}
    <form onsubmit={submit}>
      <p id="ask-message">{ask.pending.message}</p>
      {#if ask.pending.kind === "prompt"}
        <!-- svelte-ignore a11y_autofocus -->
        <input bind:value aria-labelledby="ask-message" autofocus />
      {/if}
      <div class="buttons">
        <button type="button" onclick={() => ask.answer(null)}>Cancel</button>
        <button class="primary" type="submit">{ask.pending.confirmLabel}</button>
      </div>
    </form>
  {/if}
</dialog>

<style>
  dialog {
    border: 1px solid var(--border);
    border-radius: 10px;
    background: var(--surface);
    color: var(--text);
    padding: 1rem 1.25rem;
    min-width: 22rem;
    max-width: 32rem;
  }
  dialog::backdrop {
    background: rgb(0 0 0 / 0.35);
  }
  p {
    margin: 0 0 0.75rem;
  }
  input {
    width: 100%;
    font: inherit;
    padding: 0.35rem 0.5rem;
    border: 1px solid var(--control-border);
    border-radius: 6px;
    background: var(--bg);
    color: var(--text);
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: 0.5rem;
    margin-top: 1rem;
  }
</style>
