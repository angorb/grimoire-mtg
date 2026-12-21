// App-wide UI state: the screen, the open deck, requests that shortcuts and
// the command palette send to screens, and screen-reader announcements
// (NFR-04, NFR-05). Has no imports, so any module can use it.

export type Screen = "search" | "decks" | "library" | "glossary" | "home" | "settings" | "about";
export type DeckTab = "cards" | "stats" | "synergy" | "missing" | "notes";

export const isMac = typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform);

/** A shortcut as shown to the user, e.g. "⌘K" on macOS and "Ctrl+K" elsewhere. */
export function keyLabel(keys: string): string {
  if (!isMac) return keys.replace("Mod", "Ctrl");
  return keys
    .replace("Shift+Mod+", "⇧⌘")
    .replace("Mod+", "⌘")
    .replace("Alt+", "⌥")
    .replace("Shift+", "⇧");
}

class Shell {
  screen = $state<Screen>("search");
  /** The deck open in the editor, when the Decks screen shows one. */
  deckId = $state<number | null>(null);
  /** Asks the visible card search box to take focus; it clears this. */
  focusSearch = $state(false);
  /** Asks the Decks screen to show its new-deck form; it clears this. */
  newDeck = $state(false);
  /** Bumped when settings change outside the Settings screen. */
  settingsVersion = $state(0);
  /** A deck tab to switch to; the deck panel clears it. */
  deckTab = $state<DeckTab | null>(null);
  paletteOpen = $state(false);
  helpOpen = $state(false);
  /** The search syntax help beside the card search box (HELP-09). */
  syntaxOpen = $state(false);
  /** The latest polite announcement for screen readers. */
  announcement = $state("");
  #clear: ReturnType<typeof setTimeout> | null = null;

  go(screen: Screen) {
    // Going to Decks from Decks goes back to the library.
    if (screen === "decks" && this.screen === "decks") this.deckId = null;
    this.screen = screen;
  }

  openDeck(id: number) {
    this.screen = "decks";
    this.deckId = id;
  }

  /** Says something to screen-reader users without moving focus. */
  announce(text: string) {
    // Clearing first makes a repeat of the same text be read again.
    this.announcement = "";
    if (this.#clear) clearTimeout(this.#clear);
    setTimeout(() => (this.announcement = text), 50);
    this.#clear = setTimeout(() => (this.announcement = ""), 5000);
  }
}

export const shell = new Shell();
