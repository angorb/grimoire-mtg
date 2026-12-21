<script lang="ts">
  import { onDestroy } from "svelte";
  import { commands, type CardInLibrary, type CopyKind } from "./bindings";
  import { unwrap } from "./api";
  import { collection } from "./collection.svelte";
  import { deck } from "./deck.svelte";
  import { shell } from "./shell.svelte";

  // A card's copies in the library, buttons to add more, and the decks that
  // play it (LIB-02, LIB-03).
  let {
    oracleId,
    onadd = null,
    showDecks = false,
  }: {
    oracleId: string;
    onadd?: ((kind: CopyKind) => Promise<boolean>) | null;
    showDecks?: boolean;
  } = $props();

  let info = $state<CardInLibrary | null>(null);

  $effect(() => {
    void collection.version;
    const id = oracleId;
    let current = true;
    void unwrap(commands.cardInLibrary(id)).then(
      (v) => current && (info = v),
      () => current && (info = null),
    );
    return () => {
      current = false;
    };
  });

  /** How long a button says "Added" and ignores clicks after an add. */
  const PAUSE_MS = 1200;
  let busy = $state<CopyKind | null>(null);
  let done = $state<CopyKind | null>(null);
  let timer: ReturnType<typeof setTimeout> | null = null;
  onDestroy(() => timer && clearTimeout(timer));

  async function add(kind: CopyKind) {
    if (!onadd || busy || done === kind) return;
    busy = kind;
    const ok = await onadd(kind);
    busy = null;
    if (!ok) return;
    done = kind;
    if (timer) clearTimeout(timer);
    timer = setTimeout(() => (done = null), PAUSE_MS);
  }

  function openDeck(id: number) {
    if (deck.id !== id) deck.close();
    shell.openDeck(id);
  }

  const BUTTONS: [CopyKind, string][] = [
    ["real", "Add to library"],
    ["proxy", "Add proxy"],
  ];
</script>

<section class="in-library" aria-label="In your library">
  {#if info}
    <p class="counts">
      <span class="muted">In your library:</span>
      {#if info.real || info.proxy}
        <strong>{info.real}</strong> real ·
        <strong>{info.proxy}</strong>
        {info.proxy === 1 ? "proxy" : "proxies"}
      {:else}
        none
      {/if}
    </p>
  {/if}
  {#if onadd}
    <!-- aria-disabled, not disabled, so the button keeps keyboard focus. -->
    <div class="buttons">
      {#each BUTTONS as [kind, label] (kind)}
        <button
          class={{ done: done === kind }}
          aria-disabled={busy !== null || done === kind}
          onclick={() => add(kind)}
        >
          <!-- Both labels share a grid cell, so the width never jumps. -->
          <span class={{ hidden: done === kind }}>{label}</span>
          <span class={{ hidden: done !== kind }}>✓ Added</span>
        </button>
      {/each}
    </div>
  {/if}
  {#if showDecks && info}
    {#if info.decks.length}
      <div>
        <span class="muted">
          In {info.decks.length === 1 ? "1 deck" : `${info.decks.length} decks`}:
        </span>
        <ul>
          {#each info.decks as d (d.deck_id)}
            <li>
              <button class="link-button" onclick={() => openDeck(d.deck_id)}>{d.deck_name}</button>
              {#if d.quantity > 1}<span class="muted">×{d.quantity}</span>{/if}
            </li>
          {/each}
        </ul>
      </div>
    {:else}
      <p class="muted">Not in any deck.</p>
    {/if}
  {/if}
</section>

<style>
  .in-library {
    display: grid;
    gap: 0.4rem;
  }
  p {
    margin: 0;
  }
  .muted {
    color: var(--muted);
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 0.35rem;
  }
  .buttons button {
    display: inline-grid;
    justify-items: center;
  }
  .buttons span {
    grid-area: 1 / 1;
  }
  .hidden {
    visibility: hidden;
  }
  .buttons button.done {
    border-color: var(--ok);
    color: var(--ok);
    background: var(--surface);
    cursor: default;
  }
  ul {
    list-style: none;
    margin: 0.15rem 0 0;
    padding: 0;
    display: grid;
    gap: 0.15rem;
  }
  li .link-button {
    text-align: left;
  }
</style>
