// Deck library and editor state (DECK-01..10). Module-level so the open deck
// survives switching screens.
import {
  commands,
  type AppError,
  type DeckEdit_Deserialize as DeckEdit,
  type DeckFormat,
  type DeckInfo,
  type DeckView_Serialize as DeckView,
  type EntryView_Serialize as EntryView,
  type FolderInfo,
  type FormatInfo,
  type Format,
  type TargetZone,
  type Zone,
} from "./bindings";
import { describeError, unwrap } from "./api";
import type { CardLike } from "./images";
import { shell } from "./shell.svelte";

export type Grouping = "type" | "category" | "mana_value" | "color";
export type Layout = "list" | "stacks";
export type EntrySort = "name" | "mana_value";
/** How large cards are in the stacks layout. */
export type StackSize = "small" | "medium" | "large";

export type ViewPrefs = {
  group: Grouping;
  layout: Layout;
  sort: EntrySort;
  stackSize: StackSize;
};

const DEFAULT_PREFS: ViewPrefs = {
  group: "type",
  layout: "list",
  sort: "mana_value",
  stackSize: "medium",
};

export const ZONE_LABELS: Record<Zone, string> = {
  commander: "Commander",
  companion: "Companion",
  main: "Main deck",
  side: "Sideboard",
  maybe: "Maybeboard",
};

export const GROUP_LABELS: Record<Grouping, string> = {
  type: "Type",
  category: "Category",
  mana_value: "Mana value",
  color: "Color",
};

export const STACK_SIZE_LABELS: Record<StackSize, string> = {
  small: "Small",
  medium: "Medium",
  large: "Large",
};

/** The Scryfall legality list a deck format checks, for the search filter (SRCH-09). */
export function legalityFormat(f: DeckFormat): Format | null {
  return f === "limited" || f === "casual" ? null : f;
}

/** A deck entry as something CardImage can draw. */
export function entryCard(e: EntryView): CardLike {
  return {
    printing_id: e.printing?.printing_id ?? "",
    name: e.name,
    mana_cost: e.mana_cost,
    type_line: e.type_line,
    oracle_text: e.oracle_text,
    power: e.power,
    toughness: e.toughness,
    loyalty: e.loyalty,
    image_faces: e.printing?.image_faces ?? 0,
  };
}

function parsePrefs(json: string): ViewPrefs {
  try {
    return { ...DEFAULT_PREFS, ...(JSON.parse(json) as Partial<ViewPrefs>) };
  } catch {
    return { ...DEFAULT_PREFS };
  }
}

class Library {
  folders = $state<FolderInfo[]>([]);
  decks = $state<DeckInfo[]>([]);
  formats = $state<FormatInfo[]>([]);
  error = $state<AppError | null>(null);
  loaded = $state(false);

  async refresh() {
    try {
      if (this.formats.length === 0) this.formats = await commands.deckFormats();
      const lib = await unwrap(commands.listLibrary());
      this.folders = lib.folders;
      this.decks = lib.decks;
      this.error = null;
      this.loaded = true;
    } catch (e) {
      this.error = describeError(e);
    }
  }

  /** Runs a library command, then reloads the library. */
  async act<T>(run: () => Promise<T>): Promise<T | undefined> {
    try {
      const out = await run();
      await this.refresh();
      return out;
    } catch (e) {
      this.error = describeError(e);
      return undefined;
    }
  }

  formatLabel(f: DeckFormat): string {
    return this.formats.find((x) => x.format === f)?.label ?? f;
  }
}

class OpenDeck {
  view = $state<DeckView | null>(null);
  prefs = $state<ViewPrefs>({ ...DEFAULT_PREFS });
  error = $state<AppError | null>(null);
  /** Last quick-add problem, shown next to the box. */
  addError = $state<string | null>(null);
  #queue: Promise<unknown> = Promise.resolve();

  get id(): number | null {
    return this.view?.id ?? null;
  }

  /** Edits run one at a time, in order, so fast clicks can't race. */
  #run(task: () => Promise<DeckView>): Promise<void> {
    const next = this.#queue.then(async () => {
      try {
        this.view = await task();
        this.error = null;
      } catch (e) {
        this.error = describeError(e);
      }
    });
    this.#queue = next;
    return next;
  }

  async open(id: number) {
    await this.#run(() => unwrap(commands.openDeck(id)));
    if (this.view) this.prefs = parsePrefs(this.view.view);
  }

  close() {
    this.view = null;
    this.error = null;
    this.addError = null;
  }

  edit(edit: DeckEdit) {
    const id = this.id;
    if (id == null) return Promise.resolve();
    return this.#run(() => unwrap(commands.editDeck(id, edit)));
  }

  undo() {
    const id = this.id;
    if (id == null || !this.view?.can_undo) return Promise.resolve();
    return this.#run(() => unwrap(commands.undoDeck(id)));
  }

  redo() {
    const id = this.id;
    if (id == null || !this.view?.can_redo) return Promise.resolve();
    return this.#run(() => unwrap(commands.redoDeck(id)));
  }

  /** Hides a hint for this deck for good (HELP-02, HELP-07). */
  dismissHint(hintId: string) {
    const id = this.id;
    if (id == null) return Promise.resolve();
    shell.announce("Hint dismissed");
    return this.#run(() => unwrap(commands.dismissHint(id, hintId)));
  }

  /** Rebuilds the view, e.g. after the guidance level changed. */
  refresh() {
    const id = this.id;
    if (id == null) return Promise.resolve();
    return this.#run(() => unwrap(commands.openDeck(id)));
  }

  /** Adds copies of a card (from search or drag and drop). */
  add(
    card: { oracle_id: string; name: string; printing_id?: string | null },
    zone: Zone,
    count = 1,
  ) {
    shell.announce(`Added ${card.name} to ${ZONE_LABELS[zone].toLowerCase()}`);
    return this.edit({
      kind: "add",
      zone,
      oracle_id: card.oracle_id,
      name: card.name,
      count,
      printing_id: card.printing_id ?? null,
    });
  }

  /** Adds the card a typed line names; returns whether it worked. */
  async quickAdd(line: string, zone: TargetZone): Promise<boolean> {
    const id = this.id;
    if (id == null) return false;
    let ok = false;
    await this.#run(async () => {
      try {
        const v = await unwrap(commands.quickAdd(id, line, zone));
        this.addError = null;
        ok = true;
        return v;
      } catch (e) {
        this.addError = describeError(e).message;
        return this.view as DeckView;
      }
    });
    return ok;
  }

  async savePrefs(prefs: Partial<ViewPrefs>) {
    this.prefs = { ...this.prefs, ...prefs };
    const id = this.id;
    if (id == null) return;
    try {
      await unwrap(commands.setDeckView(id, JSON.stringify(this.prefs)));
    } catch (e) {
      this.error = describeError(e);
    }
  }
}

export const library = new Library();
export const deck = new OpenDeck();
