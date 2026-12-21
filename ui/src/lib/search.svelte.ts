// Search screen state (SRCH-01..07). Module-level so the query, results and
// scroll position survive switching screens.
import {
  commands,
  type AppError,
  type DeckRestriction_Deserialize as DeckRestriction,
  type FacetGroup,
  type QueryProblem,
  type ResultItem_Serialize as ResultItem,
  type ResultMode,
  type SortKey,
} from "./bindings";
import { describeError, unwrap } from "./api";
import { shell } from "./shell.svelte";

export type View = "grid" | "list";

const PAGE = 60;
const DEBOUNCE_MS = 180;

export const SORT_LABELS: Record<SortKey, string> = {
  relevance: "Relevance",
  name: "Name",
  mana_value: "Mana value",
  color: "Color",
  rarity: "Rarity",
  released: "Release date",
  price: "Price",
  popularity: "Popularity (EDHREC)",
};

/** Sample queries for the empty state (HELP-05). */
export const SAMPLE_QUERIES: { query: string; what: string }[] = [
  { query: "is:commander id:simic", what: "Commanders that fit a green-blue deck" },
  { query: "t:legendary t:creature c:r", what: "Red legendary creatures" },
  { query: 'o:"draw a card" mv<=2', what: "Cheap card draw" },
  { query: "f:commander id<=bg o:sacrifice", what: "Sacrifice cards for a Golgari deck" },
  { query: "t:instant o:counter usd<1", what: "Counterspells under $1" },
  { query: "kw:partner", what: "Partner commanders" },
  { query: 't:land o:"any color" -t:basic', what: "Lands that tap for any color" },
  { query: "(t:elf or t:goblin) pow>=3", what: "Big elves and goblins" },
];

class SearchState {
  query = $state("");
  mode = $state<ResultMode>("cards");
  sort = $state<SortKey>("relevance");
  descending = $state(false);
  view = $state<View>("grid");
  /** Deck-aware filter (SRCH-09): only cards that fit the open deck. */
  restrict = $state<DeckRestriction | null>(null);
  /** "Only cards I own" (LIB-06). */
  ownedOnly = $state(false);

  items = $state<ResultItem[]>([]);
  total = $state(0);
  cardTotal = $state(0);
  facets = $state<FacetGroup[]>([]);
  problems = $state<QueryProblem[]>([]);
  error = $state<AppError | null>(null);
  loading = $state(false);
  loadingMore = $state(false);
  elapsedMs = $state<number | null>(null);
  started = false;

  #seq = 0;
  #timer: ReturnType<typeof setTimeout> | null = null;

  get hasMore() {
    return this.items.length < this.total;
  }

  #request(offset: number) {
    return {
      query: this.query,
      mode: this.mode,
      sort: this.sort,
      descending: this.descending,
      offset,
      limit: PAGE,
      restrict: this.restrict,
      owned_only: this.ownedOnly,
      // The open deck, for is:missing (LIB-06).
      deck_id: shell.screen === "decks" ? shell.deckId : null,
    };
  }

  /** Runs the search now (dropping any pending debounced run). */
  async run() {
    if (this.#timer) clearTimeout(this.#timer);
    this.#timer = null;
    this.started = true;
    const seq = ++this.#seq;
    this.loading = true;
    try {
      const r = await unwrap(commands.search(this.#request(0)));
      if (seq !== this.#seq) return; // a newer search started
      this.error = null;
      this.problems = r.problems;
      if (r.problems.length === 0) {
        this.items = r.items;
        this.total = r.total;
        this.cardTotal = r.card_total;
        this.facets = r.facets;
        this.elapsedMs = r.elapsed_ms;
      }
    } catch (e) {
      if (seq === this.#seq) this.error = describeError(e);
    } finally {
      if (seq === this.#seq) this.loading = false;
    }
  }

  /** Runs the search after a short pause in typing. */
  schedule() {
    if (this.#timer) clearTimeout(this.#timer);
    this.#timer = setTimeout(() => void this.run(), DEBOUNCE_MS);
  }

  /** Appends the next page of the current results. */
  async more() {
    if (this.loadingMore || this.loading || !this.hasMore) return;
    const seq = this.#seq;
    this.loadingMore = true;
    try {
      const r = await unwrap(commands.search(this.#request(this.items.length)));
      if (seq !== this.#seq) return;
      this.items = [...this.items, ...r.items];
    } catch (e) {
      this.error = describeError(e);
    } finally {
      this.loadingMore = false;
    }
  }

  /** Clicking a facet value adds or removes its term in the query (SRCH-05). */
  async toggle(term: string) {
    this.query = await commands.toggleFacet(this.query, term);
    await this.run();
  }

  /** Runs again when the library changed and the results depend on it. */
  libraryChanged() {
    if (!this.started) return;
    if (this.ownedOnly || /\b(is:(owned|proxy|missing)|own(ed)?[<>=:])/i.test(this.query))
      void this.run();
  }

  setQuery(q: string) {
    this.query = q;
    void this.run();
  }
}

export const search = new SearchState();
