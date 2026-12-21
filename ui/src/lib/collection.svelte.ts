// Library state (LIB-01..03): the cards the user owns. Called "collection" in
// code because "library" already names the list of decks; the UI says Library.
import {
  commands,
  type AppError,
  type CollectionChoices,
  type CollectionView_Serialize as CollectionView,
  type Condition,
  type CopyKind,
  type Coverage,
  type Finish,
  type LibraryItem_Deserialize as LibraryItem,
} from "./bindings";
import { describeError, unwrap } from "./api";
import { deck } from "./deck.svelte";
import { search } from "./search.svelte";
import { shell } from "./shell.svelte";

export const KIND_LABELS: Record<CopyKind, string> = { real: "Real", proxy: "Proxy" };

export const FINISH_LABELS: Record<Finish, string> = {
  nonfoil: "Nonfoil",
  foil: "Foil",
  etched: "Etched",
};

export const CONDITION_LABELS: Record<Condition, string> = {
  NM: "Near mint",
  LP: "Lightly played",
  MP: "Moderately played",
  HP: "Heavily played",
  DMG: "Damaged",
};

/** Deck marks (LIB-04): an icon and words, never color alone. */
export const COVERAGE_MARKS: Record<Coverage, { icon: string; label: string }> = {
  owned: { icon: "✓", label: "Owned" },
  proxy: { icon: "◐", label: "Proxy" },
  partial: { icon: "◔", label: "Some owned" },
  missing: { icon: "✗", label: "Missing" },
  basic: { icon: "·", label: "Basic land" },
};

/** A new library line for a card, with the defaults (LIB-03). */
export function newItem(
  card: { oracle_id: string; name: string },
  kind: CopyKind = "real",
  printingId: string | null = null,
): LibraryItem {
  return {
    oracle_id: card.oracle_id,
    name: card.name,
    printing_id: printingId,
    kind,
    finish: "nonfoil",
    language: "en",
    condition: null,
    quantity: 1,
    note: "",
  };
}

export function usd(n: number | null): string {
  return n == null ? "—" : `$${n.toFixed(2)}`;
}

class Collection {
  view = $state<CollectionView | null>(null);
  query = $state("");
  error = $state<AppError | null>(null);
  loading = $state(false);
  choices = $state<CollectionChoices | null>(null);
  #seq = 0;

  async #run(call: () => ReturnType<typeof commands.collectionList>): Promise<boolean> {
    const seq = ++this.#seq;
    this.loading = true;
    try {
      const v = await unwrap(call());
      if (seq === this.#seq) {
        this.view = v;
        this.error = null;
      }
      return true;
    } catch (e) {
      if (seq === this.#seq) this.error = describeError(e);
      return false;
    } finally {
      if (seq === this.#seq) this.loading = false;
    }
  }

  /** Deck marks and library-aware searches follow a change (LIB-04, LIB-06). */
  #changed() {
    if (deck.view) void deck.open(deck.view.id);
    search.libraryChanged();
  }

  async load() {
    if (!this.choices) this.choices = await commands.collectionChoices();
    await this.#run(() => commands.collectionList(this.query));
  }

  setQuery(q: string) {
    this.query = q;
    void this.load();
  }

  /** Adds copies; announces it for screen readers (LIB-03, NFR-05). */
  async add(items: LibraryItem[]) {
    if (!items.length) return;
    const ok = await this.#run(() => commands.collectionAdd(items, this.query));
    if (!ok) return;
    this.#changed();
    const copies = items.reduce((n, i) => n + i.quantity, 0);
    const what = items.length === 1 ? (items[0]?.name ?? "") : `${items.length} cards`;
    const proxies = items.every((i) => i.kind === "proxy");
    shell.announce(
      `Added ${copies} ${proxies ? (copies === 1 ? "proxy" : "proxies") : copies === 1 ? "copy" : "copies"} of ${what} to your library`,
    );
  }

  async update(id: number, item: LibraryItem) {
    if (await this.#run(() => commands.collectionUpdate(id, item, this.query))) this.#changed();
  }

  async remove(ids: number[], name: string) {
    if (!ids.length) return;
    const ok = await this.#run(() => commands.collectionRemove(ids, this.query));
    if (!ok) return;
    this.#changed();
    shell.announce(`Removed ${name} from your library`);
  }

  async undo() {
    if (!this.view?.can_undo) return;
    if (!(await this.#run(() => commands.collectionUndo(this.query)))) return;
    this.#changed();
    shell.announce("Undone");
  }

  async redo() {
    if (!this.view?.can_redo) return;
    if (!(await this.#run(() => commands.collectionRedo(this.query)))) return;
    this.#changed();
    shell.announce("Redone");
  }
}

export const collection = new Collection();
