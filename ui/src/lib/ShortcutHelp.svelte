<script lang="ts">
  import { actions } from "./actions.svelte";
  import { keyLabel, shell } from "./shell.svelte";

  // The list of keyboard shortcuts (NFR-04), opened with "?".

  let dialog = $state<HTMLDialogElement | null>(null);
  let returnFocus: HTMLElement | null = null;

  /** Keys that work in one place rather than everywhere. */
  const LOCAL: [string, string][] = [
    ["↑ ↓ ← →", "Move through search results"],
    ["Enter or A", "In a deck: add the result to the deck"],
    ["Shift+Enter or Shift+A", "In a deck: add it to the sideboard"],
    ["C", "In a Commander deck: make the result a commander"],
    ["L", "Add the result to your library"],
    ["Shift+L", "Add it to your library as a proxy"],
    ["Esc", "Close syntax help, card details, a dialog or the palette"],
  ];

  const groups = $derived.by(() => {
    const out: { group: string; rows: [string, string][] }[] = [];
    for (const a of actions()) {
      if (!a.keys || a.id === "find-slash") continue;
      let g = out.find((x) => x.group === a.group);
      if (!g) out.push((g = { group: a.group, rows: [] }));
      const keys = a.id === "find" ? `${keyLabel(a.keys)} or /` : keyLabel(a.keys);
      g.rows.push([keys, a.label]);
    }
    out.push({ group: "In lists", rows: LOCAL });
    return out;
  });

  $effect(() => {
    if (!dialog) return;
    if (shell.helpOpen && !dialog.open) {
      returnFocus = document.activeElement as HTMLElement | null;
      dialog.showModal();
    } else if (!shell.helpOpen && dialog.open) {
      dialog.close();
    }
  });
</script>

<dialog
  bind:this={dialog}
  aria-labelledby="shortcuts-title"
  onclose={() => {
    shell.helpOpen = false;
    returnFocus?.focus();
  }}
>
  <h2 id="shortcuts-title">Keyboard shortcuts</h2>
  <p class="muted">Most actions without a shortcut are in the command palette.</p>
  <div class="groups">
    {#each groups as g (g.group)}
      <section>
        <h3>{g.group}</h3>
        <dl>
          {#each g.rows as [keys, label] (label + keys)}
            <dt><kbd>{keys}</kbd></dt>
            <dd>{label}</dd>
          {/each}
        </dl>
      </section>
    {/each}
  </div>
  <form method="dialog">
    <button class="primary">Close</button>
  </form>
</dialog>

<style>
  dialog {
    width: min(44rem, 92vw);
    max-height: 85vh;
    border: 1px solid var(--border);
    border-radius: 10px;
    background: var(--surface);
    color: var(--text);
  }
  dialog::backdrop {
    background: rgb(0 0 0 / 0.35);
  }
  h2 {
    margin-top: 0;
  }
  h3 {
    margin: 0 0 0.3rem;
    font-size: 0.85rem;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--muted);
  }
  .muted {
    color: var(--muted);
  }
  .groups {
    columns: 2 18rem;
    column-gap: 2rem;
  }
  section {
    break-inside: avoid;
    margin-bottom: 1rem;
  }
  dl {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 0.2rem 0.8rem;
    margin: 0;
  }
  dd {
    margin: 0;
  }
  kbd {
    font: inherit;
    font-size: 0.85rem;
    white-space: nowrap;
  }
  form {
    display: flex;
    justify-content: flex-end;
  }
</style>
