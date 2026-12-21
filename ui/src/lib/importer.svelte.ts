// Import flow state (IO-08, IO-09): paste or open a list, review what was
// matched, then save it as a new deck, into the open one or into the library.

import {
  commands,
  type CandidateView,
  type CopyKind,
  type DeckFormat,
  type ImportChoice,
  type ImportTarget_Deserialize as ImportTarget,
  type ImportPreview_Serialize as ImportPreview,
} from "./bindings";
import { describeError, unwrap } from "./api";
import type { AppError } from "./bindings";
import { shell } from "./shell.svelte";

/** What the user decided for a line, by line index. */
type Pick = { kind: "skip" } | { kind: "card"; card: CandidateView };

class Importer {
  /** The dialog is showing. */
  open = $state(false);
  text = $state("");
  fileName = $state<string | null>(null);
  preview = $state<ImportPreview | null>(null);
  picks = $state<Record<number, Pick>>({});
  /** Save into this deck instead of creating one. */
  intoDeck = $state<{ id: number; name: string } | null>(null);
  /** "into" adds to `intoDeck`; "new" creates a deck; "library" adds to
   * the library (LIB-03). */
  target = $state<"new" | "into" | "library">("new");
  /** For the library: real copies or proxies. */
  copies = $state<CopyKind>("real");
  name = $state("");
  format = $state<DeckFormat>("commander");
  busy = $state(false);
  error = $state<AppError | null>(null);
  /** Text pasted outside a field that looks like a list, waiting for a yes. */
  offer = $state<string | null>(null);
  /** Opens a deck after a save; set by the app shell. */
  onsaved: ((id: number) => void) | null = null;
  /** Called after cards go into the library; set by the app shell. */
  onlibrary: (() => void) | null = null;

  /** Opens the dialog, empty or with text to read at once. */
  async start(
    text = "",
    into: { id: number; name: string } | null = null,
    fileName: string | null = null,
    toLibrary = false,
  ) {
    this.reset();
    this.open = true;
    this.intoDeck = into;
    this.target = toLibrary ? "library" : into ? "into" : "new";
    this.copies = "real";
    this.text = text;
    this.fileName = fileName;
    if (text.trim()) await this.read();
  }

  reset() {
    this.text = "";
    this.fileName = null;
    this.preview = null;
    this.picks = {};
    this.error = null;
    this.busy = false;
  }

  close() {
    this.open = false;
    this.reset();
    this.intoDeck = null;
  }

  async openFile() {
    try {
      const file = await unwrap(commands.openImportFile());
      if (!file) return;
      this.text = file.text;
      this.fileName = file.name;
      await this.read();
    } catch (e) {
      this.error = describeError(e);
    }
  }

  /** Reads the text, optionally as a given format or with given CSV columns. */
  async read(format: string | null = null, csvColumns: string[] | null = null) {
    if (!this.text.trim()) return;
    this.busy = true;
    try {
      const p = await unwrap(commands.previewImport(this.text, format, csvColumns, this.fileName));
      this.preview = p;
      this.picks = {};
      this.name = p.name;
      this.format = p.deck_format;
      this.error = null;
    } catch (e) {
      this.error = describeError(e);
    } finally {
      this.busy = false;
    }
  }

  skip(index: number) {
    this.picks = { ...this.picks, [index]: { kind: "skip" } };
  }

  use(index: number, card: CandidateView) {
    this.picks = { ...this.picks, [index]: { kind: "card", card } };
  }

  /** Back to what the import matched by itself. */
  undoPick(index: number) {
    const rest = { ...this.picks };
    delete rest[index];
    this.picks = rest;
  }

  /** The card a line will import as, or null when it will be skipped. */
  cardFor(index: number): CandidateView | null {
    const pick = this.picks[index];
    if (pick?.kind === "skip") return null;
    if (pick?.kind === "card") return pick.card;
    return this.preview?.lines[index]?.found ?? null;
  }

  /** Copies that will be imported, with the user's picks. */
  get cards(): number {
    return (this.preview?.lines ?? []).reduce(
      (n, l) => n + (this.cardFor(l.index) ? l.count : 0),
      0,
    );
  }

  async save() {
    const p = this.preview;
    if (!p) return;
    const choices: ImportChoice[] = Object.entries(this.picks).map(([i, pick]) =>
      pick.kind === "skip"
        ? { kind: "skip", index: Number(i) }
        : {
            kind: "card",
            index: Number(i),
            oracle_id: pick.card.oracle_id,
            name: pick.card.name,
          },
    );
    const target: ImportTarget =
      this.target === "library"
        ? { kind: "library", copies: this.copies }
        : this.target === "into" && this.intoDeck
          ? { kind: "into", deck_id: this.intoDeck.id }
          : {
              kind: "new",
              name: this.name.trim() || "Imported deck",
              format: this.format,
              folder_id: null,
            };
    this.busy = true;
    try {
      const cards = this.cards;
      const id = await unwrap(commands.finishImport(p.token, choices, target));
      shell.announce(
        target.kind === "library"
          ? `Added ${cards} ${target.copies === "proxy" ? "proxies" : "cards"} to your library`
          : target.kind === "into"
            ? `Imported into ${this.intoDeck?.name ?? "the deck"}`
            : `Created ${target.name}`,
      );
      this.close();
      if (id == null) this.onlibrary?.();
      else this.onsaved?.(id);
    } catch (e) {
      this.error = describeError(e);
    } finally {
      this.busy = false;
    }
  }

  /** Called on paste outside text fields: offers to import a deck list (IO-09). */
  async offerPaste(text: string) {
    if (this.open || !text.trim()) return;
    if (await commands.looksLikeList(text)) this.offer = text;
  }
}

export const importer = new Importer();
