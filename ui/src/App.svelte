<script lang="ts">
  import { onMount } from "svelte";
  import { commands, type AppInfo } from "./lib/bindings";
  import { describeError, unwrap } from "./lib/api";
  import About from "./screens/About.svelte";
  import Home from "./screens/Home.svelte";
  import Search from "./screens/Search.svelte";
  import Decks from "./screens/Decks.svelte";
  import Glossary from "./screens/Glossary.svelte";
  import NavIcon from "./lib/NavIcon.svelte";
  import Library from "./screens/Library.svelte";
  import { collection } from "./lib/collection.svelte";
  import DeckEditor from "./screens/DeckEditor.svelte";
  import AskDialog from "./lib/AskDialog.svelte";
  import ImportDialog from "./lib/ImportDialog.svelte";
  import ExportDialog from "./lib/ExportDialog.svelte";
  import { deck, library } from "./lib/deck.svelte";
  import { importer } from "./lib/importer.svelte";
  import Settings from "./screens/Settings.svelte";
  import ErrorBanner from "./lib/ErrorBanner.svelte";
  import FirstRun from "./screens/FirstRun.svelte";
  import { cardData } from "./lib/cardData.svelte";
  import type { AppError } from "./lib/bindings";
  import CommandPalette from "./lib/CommandPalette.svelte";
  import ShortcutHelp from "./lib/ShortcutHelp.svelte";
  import { actions, eventKeys, openDeck } from "./lib/actions.svelte";
  import { applyTheme, settingsChanged } from "./lib/settings.svelte";
  import { isMac, shell, type Screen } from "./lib/shell.svelte";

  let info = $state<AppInfo | null>(null);
  let error = $state<AppError | null>(null);

  // After an import, show the deck it went into.
  importer.onsaved = (id) => {
    if (shell.deckId === id && shell.screen === "decks") void deck.open(id);
    else shell.openDeck(id);
    void library.refresh();
  };
  // After adding a list to the library, show it there.
  importer.onlibrary = () => {
    if (shell.screen === "library") void collection.load();
    else shell.go("library");
    if (deck.view) void deck.open(deck.view.id);
  };

  function typing(t: EventTarget | null): boolean {
    const el = t as HTMLElement | null;
    return !!el && (!!el.closest("input, textarea, select") || el.isContentEditable);
  }

  /** App-wide shortcuts (NFR-04). Dialogs keep the keyboard to themselves. */
  function onKeydown(e: KeyboardEvent) {
    if (e.defaultPrevented || e.isComposing) return;
    const keys = eventKeys(e, isMac);
    const modal = document.querySelector("dialog[open]");
    if (modal && !(keys === "Mod+K" && shell.paletteOpen)) return;
    const action = actions().find((a) => a.keys === keys);
    if (!action || (typing(e.target) && !action.inFields)) return;
    e.preventDefault();
    void action.run();
  }

  /** Pasting a list outside a text field offers to import it (IO-09). */
  function onPaste(e: ClipboardEvent) {
    const t = e.target as HTMLElement | null;
    if (t && (t.closest("input, textarea, select") || t.isContentEditable)) return;
    const text = e.clipboardData?.getData("text") ?? "";
    void importer.offerPaste(text);
  }

  onMount(async () => {
    try {
      info = await commands.appInfo();
      applyTheme((await unwrap(commands.getSettings())).theme);
      await cardData.init();
    } catch (e) {
      error = describeError(e);
    }
    await commands.appReady();
  });

  const nav: { id: Screen; label: string }[] = [
    { id: "search", label: "Search" },
    { id: "decks", label: "Decks" },
    { id: "library", label: "Library" },
    { id: "glossary", label: "Glossary" },
    { id: "home", label: "Card data" },
    { id: "settings", label: "Settings" },
    { id: "about", label: "About" },
  ];
</script>

<svelte:window onpaste={onPaste} onkeydown={onKeydown} />

<div class="shell">
  <nav aria-label="Main">
    {#each nav as item (item.id)}
      <button
        aria-current={shell.screen === item.id ? "page" : undefined}
        onclick={() => {
          if (item.id === "decks" && shell.screen === "decks") deck.close();
          shell.go(item.id);
        }}
      >
        <NavIcon screen={item.id} />
        {item.label}
        {#if item.id === "home" && cardData.updateAvailable}
          <span class="badge">Update</span>
        {/if}
      </button>
    {/each}
    <button
      class="shortcuts"
      title="Keyboard shortcuts (?)"
      onclick={() => (shell.helpOpen = true)}
    >
      <NavIcon screen="shortcuts" />
      Shortcuts
      <kbd aria-hidden="true">?</kbd>
    </button>
  </nav>
  <main>
    {#if error}
      <ErrorBanner {error} />
    {/if}
    {#if info}
      {#if (shell.screen === "home" || shell.screen === "search" || (shell.screen === "decks" && shell.deckId != null)) && cardData.status && !cardData.installed}
        <FirstRun />
      {:else if shell.screen === "search"}
        {#if cardData.status}
          <Search />
        {/if}
      {:else if shell.screen === "decks"}
        {#if shell.deckId != null}
          {#key shell.deckId}
            <DeckEditor
              id={shell.deckId}
              onback={() => {
                shell.deckId = null;
                deck.close();
              }}
            />
          {/key}
        {:else}
          <Decks onopen={(id) => shell.openDeck(id)} />
        {/if}
      {:else if shell.screen === "library"}
        <Library />
      {:else if shell.screen === "glossary"}
        <Glossary />
      {:else if shell.screen === "home"}
        {#if cardData.status}
          <Home />
        {/if}
      {:else if shell.screen === "settings"}
        <Settings {info} onchange={(s) => void settingsChanged(s)} />
      {:else}
        <About {info} />
      {/if}
    {/if}
  </main>
</div>
<AskDialog />
<CommandPalette />
<ShortcutHelp />
<div class="sr-only" aria-live="polite" aria-atomic="true">{shell.announcement}</div>
<ImportDialog />
<ExportDialog />
{#if collection.added && !importer.offer}
  <!-- Screen readers get the announcement above. -->
  <div class="offer">
    <span>✓ {collection.added}</span>
    <button onclick={() => collection.undo()}>Undo</button>
  </div>
{/if}
{#if importer.offer}
  <div class="offer" role="alert">
    <span>
      {shell.screen === "library"
        ? "Add this list to your library?"
        : "This looks like a deck list."}
    </span>
    <button
      class="primary"
      onclick={() => {
        const text = importer.offer ?? "";
        importer.offer = null;
        if (shell.screen === "library") void importer.start(text, null, null, true);
        else void importer.start(text, openDeck());
      }}
    >
      Import it
    </button>
    <button onclick={() => (importer.offer = null)}>Dismiss</button>
  </div>
{/if}

<style>
  .offer {
    position: fixed;
    left: 50%;
    bottom: 1.25rem;
    transform: translateX(-50%);
    display: flex;
    gap: 0.6rem;
    align-items: center;
    padding: 0.6rem 0.9rem;
    border: 1px solid var(--border);
    border-radius: 10px;
    background: var(--surface);
    box-shadow: 0 6px 24px rgb(0 0 0 / 0.25);
    z-index: 20;
  }
  .shell {
    display: grid;
    grid-template-columns: 11rem 1fr;
    min-height: 100vh;
  }
  nav {
    /* Stays in view while a long page scrolls. */
    position: sticky;
    top: 0;
    height: 100vh;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
    padding: 1rem 0.75rem;
    border-right: 1px solid var(--border);
    background: var(--surface);
  }
  nav button {
    display: flex;
    align-items: center;
    gap: 0.6rem;
    text-align: left;
    border-color: transparent;
    background: transparent;
  }
  .shortcuts {
    margin-top: auto;
    color: var(--muted);
  }
  .shortcuts kbd {
    margin-left: auto;
    padding: 0 0.4rem;
    border: 1px solid var(--border);
    border-radius: 4px;
    font: inherit;
    font-size: 0.8rem;
  }
  nav button:hover {
    background: var(--hover);
  }
  nav button[aria-current="page"] {
    background: var(--accent);
    color: var(--accent-text);
  }
  .badge {
    margin-left: auto;
    padding: 0 0.4rem;
    border-radius: 999px;
    font-size: 0.75rem;
    background: var(--accent);
    color: var(--accent-text);
  }
  nav button[aria-current="page"] .badge {
    background: var(--accent-text);
    color: var(--accent);
  }
  main {
    padding: 1.25rem 1.5rem;
    min-width: 0;
  }
</style>
