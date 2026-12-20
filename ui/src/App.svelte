<script lang="ts">
  import { onMount } from "svelte";
  import { commands, type AppInfo, type Theme } from "./lib/bindings";
  import { describeError, unwrap } from "./lib/api";
  import About from "./screens/About.svelte";
  import Home from "./screens/Home.svelte";
  import Search from "./screens/Search.svelte";
  import Decks from "./screens/Decks.svelte";
  import DeckEditor from "./screens/DeckEditor.svelte";
  import AskDialog from "./lib/AskDialog.svelte";
  import { deck } from "./lib/deck.svelte";
  import Settings from "./screens/Settings.svelte";
  import ErrorBanner from "./lib/ErrorBanner.svelte";
  import FirstRun from "./screens/FirstRun.svelte";
  import { cardData } from "./lib/cardData.svelte";
  import type { AppError } from "./lib/bindings";

  type Screen = "search" | "decks" | "home" | "settings" | "about";

  let screen = $state<Screen>("search");
  let info = $state<AppInfo | null>(null);
  /** The deck open in the editor, when the Decks screen shows one. */
  let deckId = $state<number | null>(null);
  let error = $state<AppError | null>(null);

  function applyTheme(theme: Theme) {
    if (theme === "system") delete document.documentElement.dataset.theme;
    else document.documentElement.dataset.theme = theme;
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
    { id: "home", label: "Card data" },
    { id: "settings", label: "Settings" },
    { id: "about", label: "About" },
  ];
</script>

<div class="shell">
  <nav aria-label="Main">
    {#each nav as item (item.id)}
      <button
        aria-current={screen === item.id ? "page" : undefined}
        onclick={() => {
          // Clicking "Decks" again goes back to the library.
          if (item.id === "decks" && screen === "decks") deckId = null;
          screen = item.id;
        }}
      >
        {item.label}
        {#if item.id === "home" && cardData.updateAvailable}
          <span class="badge">Update</span>
        {/if}
      </button>
    {/each}
  </nav>
  <main>
    {#if error}
      <ErrorBanner {error} />
    {/if}
    {#if info}
      {#if (screen === "home" || screen === "search" || (screen === "decks" && deckId != null)) && cardData.status && !cardData.installed}
        <FirstRun />
      {:else if screen === "search"}
        {#if cardData.status}
          <Search />
        {/if}
      {:else if screen === "decks"}
        {#if deckId != null}
          {#key deckId}
            <DeckEditor
              id={deckId}
              onback={() => {
                deckId = null;
                deck.close();
              }}
            />
          {/key}
        {:else}
          <Decks onopen={(id) => (deckId = id)} />
        {/if}
      {:else if screen === "home"}
        {#if cardData.status}
          <Home />
        {/if}
      {:else if screen === "settings"}
        <Settings {info} onchange={(s) => applyTheme(s.theme)} />
      {:else}
        <About {info} />
      {/if}
    {/if}
  </main>
</div>
<AskDialog />

<style>
  .shell {
    display: grid;
    grid-template-columns: 11rem 1fr;
    min-height: 100vh;
  }
  nav {
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
    padding: 1rem 0.75rem;
    border-right: 1px solid var(--border);
    background: var(--surface);
  }
  nav button {
    text-align: left;
    border-color: transparent;
    background: transparent;
  }
  nav button[aria-current="page"] {
    background: var(--accent);
    color: var(--accent-text);
  }
  .badge {
    margin-left: 0.4rem;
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
