<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import type { ResultItem_Serialize as ResultItem, Zone } from "../lib/bindings";
  import DeckPanel from "../lib/DeckPanel.svelte";
  import ErrorBanner from "../lib/ErrorBanner.svelte";
  import { deck, legalityFormat, library } from "../lib/deck.svelte";
  import { search } from "../lib/search.svelte";
  import Search from "./Search.svelte";

  // Deck editor: search on the left, the deck on the right (DECK-04).
  let { id, onback }: { id: number; onback: () => void } = $props();

  let fit = $state(false);

  onMount(async () => {
    if (library.formats.length === 0) await library.refresh();
    if (deck.id !== id) await deck.open(id);
  });

  onDestroy(() => {
    if (search.restrict) {
      search.restrict = null;
      void search.run();
    }
  });

  const hasCommander = $derived(
    library.formats.find((f) => f.format === deck.view?.format)?.has_commander ?? false,
  );

  // Deck-aware search (SRCH-09): legal in the format and inside the
  // commanders' color identity.
  $effect(() => {
    const v = deck.view;
    const next =
      fit && v
        ? { format: legalityFormat(v.format), identity: hasCommander ? v.identity : null }
        : null;
    if (JSON.stringify(next) !== JSON.stringify(search.restrict)) {
      search.restrict = next;
      if (search.started) void search.run();
    }
  });

  function add(card: ResultItem, zone: Zone, count: number) {
    void deck.add(
      {
        oracle_id: card.oracle_id,
        name: card.name,
        printing_id: search.mode === "prints" ? card.printing_id : null,
      },
      zone,
      count,
    );
  }

  function findCommander() {
    const v = deck.view;
    const format = v ? legalityFormat(v.format) : null;
    search.setQuery(`is:commander${format ? ` f:${format}` : ""}`);
  }

  /** Undo/redo shortcuts, unless the user is typing in a field (DECK-10, NFR-04). */
  function onKeydown(e: KeyboardEvent) {
    if (!(e.metaKey || e.ctrlKey) || e.key.toLowerCase() !== "z") return;
    const t = e.target as HTMLElement | null;
    if (t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.isContentEditable)) return;
    e.preventDefault();
    void (e.shiftKey ? deck.redo() : deck.undo());
  }
</script>

<svelte:window onkeydown={onKeydown} />

<div class="editor">
  <div class="top">
    <button class="link-button" onclick={onback}>← All decks</button>
  </div>
  {#if deck.error && !deck.view}
    <ErrorBanner error={deck.error} />
  {/if}
  {#if deck.view && deck.view.id === id}
    <div class="panes">
      <div class="search-pane">
        <Search
          deckMode={{ onadd: add, hasCommander, fit, onfit: (v: boolean) => (fit = v), deckId: id }}
        />
      </div>
      <div class="deck-pane">
        <DeckPanel view={deck.view} onfindcommander={findCommander} />
      </div>
    </div>
  {/if}
</div>

<style>
  .editor {
    display: grid;
    gap: 0.5rem;
  }
  .panes {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(22rem, 30rem);
    gap: 1.25rem;
    align-items: start;
  }
  .deck-pane {
    position: sticky;
    top: 1rem;
    max-height: calc(100vh - 2rem);
    overflow-y: auto;
    padding: 0.75rem;
    border: 1px solid var(--border);
    border-radius: 10px;
    background: color-mix(in srgb, var(--surface) 60%, var(--bg));
  }
</style>
