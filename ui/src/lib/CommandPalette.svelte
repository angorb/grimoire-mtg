<script lang="ts">
  import { tick } from "svelte";
  import { actions, matchScore, searchFor, type Action } from "./actions.svelte";
  import { keyLabel, shell } from "./shell.svelte";

  // Command palette (NFR-04): one field, a list of matching actions, recent
  // decks and screens; Enter runs the highlighted one.

  let dialog = $state<HTMLDialogElement | null>(null);
  let query = $state("");
  let active = $state(0);
  let returnFocus: HTMLElement | null = null;

  const matches = $derived.by(() => {
    const scored = actions()
      .filter((a) => a.id !== "palette" && a.id !== "find-slash")
      .map((a) => ({ a, score: matchScore(a.label, query) }))
      .filter((x): x is { a: Action; score: number } => x.score !== null)
      .sort((x, y) => x.score - y.score)
      .map((x) => x.a)
      .slice(0, 50);
    const q = query.trim();
    return q ? [...scored, searchFor(q)] : scored;
  });

  $effect(() => {
    if (!dialog) return;
    if (shell.paletteOpen && !dialog.open) {
      returnFocus = document.activeElement as HTMLElement | null;
      query = "";
      active = 0;
      dialog.showModal();
    } else if (!shell.paletteOpen && dialog.open) {
      dialog.close();
    }
  });

  function onClose() {
    shell.paletteOpen = false;
    returnFocus?.focus();
    returnFocus = null;
  }

  async function run(a: Action) {
    // Focus goes wherever the action sends it, not back to where it was.
    returnFocus = null;
    shell.paletteOpen = false;
    await tick();
    void a.run();
  }

  async function onKeydown(e: KeyboardEvent) {
    const n = matches.length;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (n === 0) return;
      active = (active + (e.key === "ArrowDown" ? 1 : -1) + n) % n;
      await tick();
      document.getElementById(`palette-${active}`)?.scrollIntoView({ block: "nearest" });
    } else if (e.key === "Enter") {
      e.preventDefault();
      const a = matches[active];
      if (a) await run(a);
    }
  }
</script>

<dialog bind:this={dialog} class="palette" aria-label="Command palette" onclose={onClose}>
  <input
    type="text"
    role="combobox"
    aria-label="Type a command, a deck name or a card search"
    aria-expanded="true"
    aria-controls="palette-list"
    aria-autocomplete="list"
    aria-activedescendant={matches.length ? `palette-${active}` : undefined}
    placeholder="Type a command, a deck or a card search…"
    bind:value={query}
    oninput={() => (active = 0)}
    onkeydown={onKeydown}
  />
  <ul id="palette-list" role="listbox" aria-label="Commands">
    {#each matches as a, i (a.id)}
      <!-- Options are picked with the arrow keys from the field (combobox pattern). -->
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <li
        id="palette-{i}"
        role="option"
        aria-selected={i === active}
        onclick={() => run(a)}
        onmousemove={() => (active = i)}
      >
        <span class="label">{a.label}</span>
        <span class="group">{a.group}</span>
        {#if a.keys}<kbd>{keyLabel(a.keys)}</kbd>{/if}
      </li>
    {:else}
      <li class="none" role="option" aria-selected="false" aria-disabled="true">No matches</li>
    {/each}
  </ul>
</dialog>

<style>
  .palette {
    width: min(36rem, 90vw);
    margin-top: 12vh;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: 10px;
    background: var(--surface);
    color: var(--text);
    box-shadow: 0 12px 40px rgb(0 0 0 / 0.35);
  }
  .palette::backdrop {
    background: rgb(0 0 0 / 0.35);
  }
  input {
    width: 100%;
    padding: 0.75rem 1rem;
    border: 0;
    border-bottom: 1px solid var(--border);
    background: transparent;
    color: inherit;
    font: inherit;
    font-size: 1.05rem;
  }
  input:focus-visible {
    outline: none;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0.35rem;
    max-height: min(24rem, 60vh);
    overflow-y: auto;
  }
  li {
    display: flex;
    gap: 0.6rem;
    align-items: baseline;
    padding: 0.4rem 0.65rem;
    border-radius: 6px;
    cursor: pointer;
  }
  li[aria-selected="true"] {
    background: var(--accent);
    color: var(--accent-text);
  }
  .label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .group {
    font-size: 0.8rem;
    color: var(--muted);
  }
  li[aria-selected="true"] .group {
    color: inherit;
  }
  kbd {
    font: inherit;
    font-size: 0.8rem;
  }
  .none {
    color: var(--muted);
    cursor: default;
  }
</style>
