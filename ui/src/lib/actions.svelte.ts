// Everything the keyboard and the command palette can do (NFR-04).

import type { GuidanceLevel, Theme } from "./bindings";
import { cardData } from "./cardData.svelte";
import { collection } from "./collection.svelte";
import { deck, library } from "./deck.svelte";
import { exporter } from "./exporter.svelte";
import { importer } from "./importer.svelte";
import { search } from "./search.svelte";
import { updateSettings } from "./settings.svelte";
import { shell, type DeckTab, type Screen } from "./shell.svelte";

export type Action = {
  id: string;
  label: string;
  group: string;
  /** Shortcut, e.g. "Mod+K", "Shift+Mod+Z", "Alt+1", "/". */
  keys?: string;
  /** The shortcut also works while typing in a field. */
  inFields?: boolean;
  run: () => unknown;
};

/** The deck open in the editor, if any. */
export function openDeck(): { id: number; name: string } | null {
  return shell.screen === "decks" && shell.deckId != null && deck.view?.id === shell.deckId
    ? { id: deck.view.id, name: deck.view.name }
    : null;
}

/** Shows card search: the deck editor's when a deck is open, else the Search screen. */
export function showSearch() {
  if (!openDeck()) shell.screen = "search";
  shell.focusSearch = true;
}

const SCREENS: [Screen, string][] = [
  ["search", "Search"],
  ["decks", "Decks"],
  ["library", "Library"],
  ["glossary", "Glossary"],
  ["home", "Card data"],
  ["settings", "Settings"],
  ["about", "About"],
];

const TABS: [DeckTab, string][] = [
  ["cards", "Cards"],
  ["stats", "Stats"],
  ["synergy", "Synergy"],
  ["missing", "Missing cards"],
  ["notes", "Description"],
];

const THEMES: [Theme, string][] = [
  ["system", "Match system"],
  ["light", "Light"],
  ["dark", "Dark"],
];

const LEVELS: [GuidanceLevel, string][] = [
  ["off", "Off"],
  ["light", "Light: short hints"],
  ["detailed", "Detailed"],
];

/** The actions available right now. */
export function actions(): Action[] {
  const open = openDeck();
  const out: Action[] = [
    {
      id: "palette",
      label: "Command palette",
      group: "Help",
      keys: "Mod+K",
      inFields: true,
      run: () => (shell.paletteOpen = !shell.paletteOpen),
    },
    {
      id: "help",
      label: "Keyboard shortcuts",
      group: "Help",
      keys: "?",
      run: () => (shell.helpOpen = true),
    },
    {
      id: "syntax",
      label: "Search syntax help",
      group: "Help",
      keys: "Mod+/",
      inFields: true,
      run: () => {
        // From a screen without a search box, always show it.
        const visible = shell.screen === "search" || openDeck() !== null;
        showSearch();
        shell.syntaxOpen = !(visible && shell.syntaxOpen);
      },
    },
    {
      id: "find",
      label: "Search cards",
      group: "Cards",
      keys: "Mod+F",
      inFields: true,
      run: showSearch,
    },
    { id: "find-slash", label: "Search cards", group: "Cards", keys: "/", run: showSearch },
    ...SCREENS.map(([screen, label], i): Action => ({
      id: `go-${screen}`,
      label: `Go to ${label}`,
      group: "Go to",
      keys: `Mod+${i + 1}`,
      inFields: true,
      run: () => shell.go(screen),
    })),
    {
      id: "settings",
      label: "Open Settings",
      group: "Go to",
      keys: "Mod+,",
      inFields: true,
      run: () => shell.go("settings"),
    },
    {
      id: "new-deck",
      label: "New deck",
      group: "Deck",
      keys: "Mod+N",
      inFields: true,
      run: () => {
        shell.deckId = null;
        shell.screen = "decks";
        shell.newDeck = true;
      },
    },
    {
      id: "import",
      label: open ? `Import a list into ${open.name}` : "Import a list",
      group: "Deck",
      keys: "Mod+O",
      inFields: true,
      run: () => importer.start("", open),
    },
    {
      id: "add-list-to-library",
      label: "Add a list of cards to my library",
      group: "Library",
      run: () => importer.start("", null, null, true),
    },
    {
      id: "check-updates",
      label: "Check for new card data",
      group: "Card data",
      run: () => {
        shell.screen = "home";
        void cardData.checkNow();
      },
    },
    ...THEMES.map(([theme, label]): Action => ({
      id: `theme-${theme}`,
      label: `Theme: ${label}`,
      group: "Settings",
      run: () => updateSettings({ theme }),
    })),
    ...LEVELS.map(([level, label]): Action => ({
      id: `guidance-${level}`,
      label: `Hints and keyword help: ${label}`,
      group: "Settings",
      run: () => updateSettings({ guidance_level: level }),
    })),
  ];

  if (shell.screen === "library") {
    out.push(
      {
        id: "undo",
        label: "Undo library change",
        group: "Library",
        keys: "Mod+Z",
        run: () => collection.undo(),
      },
      {
        id: "redo",
        label: "Redo library change",
        group: "Library",
        keys: "Shift+Mod+Z",
        run: () => collection.redo(),
      },
    );
  }

  if (open) {
    out.push(
      {
        id: "export",
        label: `Export ${open.name}`,
        group: "Deck",
        keys: "Mod+E",
        inFields: true,
        run: () => exporter.show(open.id, open.name),
      },
      {
        id: "undo",
        label: "Undo",
        group: "Deck",
        keys: "Mod+Z",
        run: async () => {
          if (!deck.view?.can_undo) return;
          await deck.undo();
          shell.announce("Undone");
        },
      },
      {
        id: "redo",
        label: "Redo",
        group: "Deck",
        keys: "Shift+Mod+Z",
        run: async () => {
          if (!deck.view?.can_redo) return;
          await deck.redo();
          shell.announce("Redone");
        },
      },
      ...TABS.map(([tab, label], i): Action => ({
        id: `tab-${tab}`,
        label: `Deck tab: ${label}`,
        group: "Deck",
        keys: `Alt+${i + 1}`,
        inFields: true,
        run: () => (shell.deckTab = tab),
      })),
      {
        id: "close-deck",
        label: "Back to all decks",
        group: "Deck",
        run: () => {
          shell.deckId = null;
          deck.close();
        },
      },
    );
  }

  // Most recently edited decks first.
  const recent = library.decks
    .filter((d) => !d.trashed && d.id !== open?.id)
    .sort((a, b) => b.updated_at.localeCompare(a.updated_at))
    .slice(0, 20);
  for (const d of recent) {
    out.push({
      id: `deck-${d.id}`,
      label: `Open deck: ${d.name}`,
      group: "Open deck",
      run: () => {
        if (deck.id !== d.id) deck.close();
        shell.openDeck(d.id);
      },
    });
  }
  return out;
}

/** "Search cards for …", offered when the palette's text isn't a command. */
export function searchFor(query: string): Action {
  return {
    id: "search-for",
    label: `Search cards for “${query}”`,
    group: "Cards",
    run: () => {
      showSearch();
      search.setQuery(query);
    },
  };
}

/** The shortcut an event stands for, in `Action.keys` form. */
export function eventKeys(e: KeyboardEvent, isMac: boolean): string {
  const mod = isMac ? e.metaKey : e.ctrlKey;
  let key = e.key.length === 1 ? e.key.toUpperCase() : e.key;
  // Digits and the comma by position, since Alt and Shift change e.key.
  if (e.code.startsWith("Digit")) key = e.code.slice(5);
  else if (e.code === "Comma") key = ",";
  const shift = e.shiftKey && (mod || e.altKey) ? "Shift+" : "";
  return `${shift}${mod ? "Mod+" : ""}${e.altKey ? "Alt+" : ""}${key}`;
}

/** Subsequence match score: lower is better; null when it doesn't match. */
export function matchScore(label: string, query: string): number | null {
  const l = label.toLowerCase();
  const q = query.toLowerCase().trim();
  if (!q) return 0;
  const at = l.indexOf(q);
  if (at >= 0) return at === 0 || l[at - 1] === " " ? 0 : 1;
  let pos = -1;
  let gaps = 0;
  for (const ch of q) {
    if (ch === " ") continue;
    const next = l.indexOf(ch, pos + 1);
    if (next < 0) return null;
    if (pos >= 0 && next > pos + 1) gaps++;
    pos = next;
  }
  return 2 + gaps;
}
