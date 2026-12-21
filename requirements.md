# Grimoire — Requirements

**Status:** Draft v0.2 (open questions resolved) · **Last updated:** 2026-12-20

Grimoire is a cross-platform desktop app for building, annotating and managing Magic: The Gathering decks. It works offline from Scryfall's bulk data, caches every image it downloads, and helps newer players make better decks without lecturing them.

Requirement IDs (e.g. `DATA-03`) are stable so issues, commits and tests can reference them. Priority: **P0** = MVP, **P1** = first release after MVP, **P2** = later / nice to have.

Decisions made during review are recorded in §13.

---

## 1. Goals and non-goals

### Goals
- Fast, fully offline deck building once card data is downloaded.
- A search experience as capable as Scryfall's, with clickable facets for people who don't know the syntax.
- Synergy suggestions that explain *why* two cards work together.
- Deck lists people can annotate, version and move freely between other tools.
- Quiet, optional guidance for novice deck builders.
- Respectful use of Scryfall: bulk data for card information, a local cache for everything else.

### Non-goals (for now)
- Playing games online or rules enforcement / a game engine.
- Buying, selling or price tracking for trading (prices are shown for reference only).
- Accounts, cloud sync or a hosted service.
- Mobile apps.
- Importing decks by URL from deck sites (Moxfield, Archidekt, etc.); paste and file import only.
- Outside synergy data (e.g. decklist co-occurrence); synergy uses Scryfall data and local analysis only.
- Non-English card names and printings; English only (Default Cards).
- Prices other than USD.

---

## 2. Users

| Persona | Needs |
|---|---|
| **Novice** — knows the rules, has built a few decks | Finding cards without knowing search syntax; sanity checks (land count, curve, legality); learning what makes cards work together. |
| **Regular** — builds several decks a month | Speed, keyboard shortcuts, power search, import/export with Moxfield / Arena / MTGO. |
| **Commander player** *(primary focus)* | Color identity filtering, singleton checks, categories (ramp, draw, removal…), synergy with a chosen commander. |

---

## 3. Platform and tech stack

| ID | Pri | Requirement |
|---|---|---|
| TECH-01 | P0 | Runs on Windows 10+, macOS 12+ (Apple Silicon and Intel) and mainstream Linux (Ubuntu 22.04+, Fedora; AppImage and .deb at minimum). |
| TECH-02 | P0 | Built with **Tauri 2** and a Rust backend. All data access, ingest, search, synergy and import/export logic lives in Rust. |
| TECH-03 | P0 | Frontend: TypeScript with a lightweight framework. **Svelte 5 + TypeScript + Vite** (decided). |
| TECH-04 | P0 | Local store: **SQLite** (`rusqlite`, bundled) with **FTS5** for name and Oracle text search. |
| TECH-05 | P0 | Cargo workspace with UI-independent crates so core logic is testable without Tauri (see §11). |
| TECH-06 | P0 | Typed IPC between Rust and the frontend (e.g. `tauri-specta`) so command signatures are generated, not hand-written. |
| TECH-07 | P1 | Signed installers and auto-update via Tauri's updater. |
| TECH-09 | P0 | Open source, dual-licensed **MIT OR Apache-2.0**; source and installers published on **GitHub** (Releases). Every dependency must have a compatible license (checked in CI with `cargo-deny`). |
| TECH-08 | P0 | App data lives in the OS-standard data directory (`directories` crate); cache lives in the OS cache directory. Both locations are shown in Settings. |

---

## 4. Card data (Scryfall bulk data)

| ID | Pri | Requirement |
|---|---|---|
| DATA-01 | P0 | On first run, fetch `GET https://api.scryfall.com/bulk-data`, then download the **Default Cards** file (every printing, in English or the printed language when only one exists) and the **Rulings** file. Show download progress, size, and allow cancel/resume. |
| DATA-02 | P0 | Never hard-code download URLs; always read `download_uri` from the bulk-data endpoint, since its timestamped URLs change. |
| DATA-03 | P0 | Ingest by streaming the JSON array element by element (do not load the whole file into memory). Target peak RAM < 500 MB during ingest. |
| DATA-04 | P0 | Normalize into: `cards` (one row per Oracle ID: name, mana cost, mana value, type line, Oracle text, colors, color identity, keywords, legalities, power/toughness/loyalty, layout), `faces` (multi-face cards), `printings` (set, collector number, rarity, artist, image URIs, prices, released date, frame/finish flags), `sets`, `rulings`. Keep the raw JSON of each printing in a side table for fields not yet modeled. |
| DATA-05 | P0 | Ingest into a new database file and swap atomically on success, so a failed or cancelled update never breaks the existing data. |
| DATA-06 | P0 | **Update check:** on launch (at most once per 24 h) compare `updated_at` from the bulk-data endpoint with the stored version. If newer, show an unobtrusive "Card data update available" indicator; never auto-download without consent unless the user enabled it. |
| DATA-07 | P0 | Settings: update policy (manual / notify / automatic), and a "Check now" button. Default: notify, weekly. |
| DATA-08 | P0 | Record data provenance: bulk file type, `updated_at`, download date, card and printing counts. Shown in About/Settings. |
| DATA-09 | P1 | Detect new sets after an update and show "New: <set name>" in the search facets for a while. |
| DATA-11 | P1 | Deck lists survive data updates: decks reference Oracle ID plus optional printing ID; if a printing disappears, fall back to the Oracle card and flag it. |

### 4.1 Scryfall etiquette (applies to every network call)

| ID | Pri | Requirement |
|---|---|---|
| NET-01 | P0 | A single shared HTTP client (`reqwest`) with a descriptive `User-Agent` (e.g. `Grimoire/<version> (+<project URL>)`) and an `Accept` header on every request. |
| NET-02 | P0 | Calls to `api.scryfall.com` are rate limited to ≤ 10 req/s (50–100 ms spacing) via a global limiter. Handle HTTP 429 with backoff. |
| NET-03 | P0 | Image and bulk file downloads (`*.scryfall.io`) use a bounded concurrency pool (default 6) even though those hosts are not rate limited. |
| NET-04 | P0 | Normal use (search, deck building, synergy) makes **zero** API calls; everything is answered from the local database. |
| NET-05 | P0 | Fully usable offline after the first data download. Missing images show a placeholder with the card's name, cost and text. |

---

## 5. Image and asset cache

| ID | Pri | Requirement |
|---|---|---|
| IMG-01 | P0 | Images are fetched lazily on first display from the printing's `image_uris` and stored on disk keyed by printing ID + size + face. |
| IMG-02 | P0 | Frontend loads images through a custom Tauri protocol (e.g. `grimoire-img://`) served by Rust from cache; a miss triggers a download and the image appears when ready. |
| IMG-03 | P0 | Sizes used: `small` for grids/lists, `normal` for hover previews and the card detail view. `large`/`png` only on explicit request. |
| IMG-04 | P0 | Cache has a configurable size cap (default 2 GB) with LRU eviction; images for cards in saved decks are pinned and not evicted. |
| IMG-05 | P1 | "Download images for this deck" and "Download all images for set X" for offline use, with progress and cancel. |
| IMG-06 | P1 | When card data updates and a printing's image URL changes (rescans), invalidate the stored image. |
| IMG-07 | P0 | Set symbols (SVG from the sets data) and mana/cost symbols are cached locally the same way. Mana symbols may be bundled from Scryfall's symbology endpoint at first run. |
| IMG-08 | P0 | Images are shown unaltered: no cropping of artist/copyright lines, no stretching, filters, or watermarks. If `art_crop` is ever used, artist and copyright are shown nearby. |

---

## 6. Search

| ID | Pri | Requirement |
|---|---|---|
| SRCH-01 | P0 | One search box that accepts plain words (matches name, then type and Oracle text) **and** a Scryfall-style query syntax. |
| SRCH-02 | P0 | Supported syntax (MVP subset): `t:` type, `o:` Oracle text (with quotes and `~` for card name), `c:`/`id:` color and color identity with `=`, `<=`, `>=`, `m:` mana cost, `mv:`/`cmc:` with comparisons, `pow:`/`tou:`/`loy:`, `r:` rarity, `s:`/`e:` set, `f:`/`legal:`/`banned:` format, `kw:` keyword, `a:` artist, `is:` (e.g. `is:commander`, `is:dfc`, `is:split`), `usd<`/`usd>` price, boolean `AND`/`OR`/`-`/parentheses. |
| SRCH-03 | P0 | Parser is its own crate with exhaustive unit tests; unknown keys produce a friendly inline error, not an empty result. |
| SRCH-04 | P0 | **Facet panel** beside results: Color, Color identity, Card type, Subtype (top N + search), Mana value (histogram), Rarity, Set (searchable), Format legality, Keyword, Price range (USD). Each facet value shows a live count for the current query. |
| SRCH-05 | P0 | Facets and the text query stay in sync: clicking a facet adds the equivalent syntax to the query box (so users learn the syntax by watching), and editing the query updates facet selections. |
| SRCH-06 | P0 | Results in grid (images) or list (name, cost, type, set, price) view; sort by name, mana value, color, rarity, release date, price, and relevance. |
| SRCH-07 | P0 | Default result grouping is one result per Oracle card; a toggle shows every printing. |
| SRCH-08 | P0 | Performance: results and facet counts in < 150 ms for typical queries on a mid-range laptop. |
| SRCH-09 | P0 | Deck-aware filtering: when a deck is open, one toggle restricts results to that deck's format and (for Commander) color identity. |
| SRCH-10 | P1 | Saved searches, and search history (last 50). |
| SRCH-11 | P1 | Typo-tolerant name matching (e.g. "lightening bolt" finds Lightning Bolt). |
| SRCH-12 | P1 | Card detail view: all faces, Oracle text, rulings, legalities, all printings with prices, and "Add to deck" with printing choice. |

---

## 7. Synergy

Synergy runs locally from card text. Every suggestion shows a short reason so users learn rather than just copy.

| ID | Pri | Requirement |
|---|---|---|
| SYN-01 | P0 | At ingest, derive **mechanic tags** for each card from Oracle text, type line and keywords with a rule set (e.g. *makes tokens*, *sacrifice outlet*, *cares about creatures dying*, *ETB trigger*, *blink*, *+1/+1 counters*, *proliferate*, *graveyard recursion*, *self-mill*, *lifegain*, *cares about lifegain*, *ramp*, *card draw*, *removal*, *board wipe*, *counterspell*, *tribal: <type>*, *artifacts matter*, *spells matter*). Rules live in a data file, not code, so they can be tuned. |
| SYN-02 | P0 | Tags are paired as **enabler → payoff** relationships (e.g. *makes tokens* → *sacrifice outlet*; *lifegain* → *cares about lifegain*; *self-mill* → *graveyard recursion*). |
| SYN-03 | P0 | **Card synergy:** for any card, list cards that pair with it, grouped by relationship, filtered by the open deck's format and color identity. Each row shows a one-line reason ("Makes Treasure tokens — your deck has 4 cards that sacrifice artifacts"). |
| SYN-04 | P0 | **Deck synergy:** analyze the current deck's tag profile, show its main themes ("Tokens + sacrifice, 14 cards"), and suggest cards that strengthen the strongest themes. |
| SYN-05 | P1 | Flag "orphans": cards in the deck that share no theme with anything else. |
| SYN-06 | P1 | Commander mode: rank suggestions by fit with the commander's tags. |
| SYN-07 | P1 | Users can dismiss a suggestion ("not interested") and it stays hidden for that deck. |
| SYN-09 | P0 | The tagging engine has a test corpus of hand-labeled cards (≥ 200) and reports precision per tag, so rule changes can be measured. |

---

## 8. Decks

| ID | Pri | Requirement |
|---|---|---|
| DECK-01 | P0 | Create, rename, duplicate, delete (to trash, restorable) and organize decks into folders. |
| DECK-02 | P0 | Format per deck (Commander/Brawl rules, hints and validation are polished first; see §13): Standard, Pioneer, Modern, Legacy, Vintage, Pauper, Commander, Brawl/Historic Brawl, Limited (40-card), and Casual (no rules). |
| DECK-03 | P0 | Zones: Main, Sideboard, Commander(s) (incl. partners/backgrounds), Companion, and **Maybeboard** (ideas, not counted). |
| DECK-04 | P0 | Add cards by drag-and-drop from search, by keyboard (Enter adds 1, Shift+Enter adds to sideboard), or by typing a quick-add line (`3 Lightning Bolt`). |
| DECK-05 | P0 | Each entry: quantity, chosen printing (optional), and user **categories/tags** (e.g. Ramp, Removal, Win-con). Default categories auto-suggested from synergy tags. |
| DECK-06 | P0 | **Annotations:** a deck description (Markdown) and a per-card note (Markdown, short), visible on hover and in exports that support comments. |
| DECK-07 | P0 | Live legality check against the deck's format: deck size, copy limits, banned/restricted, color identity, commander eligibility. Problems appear as a small badge with details on click. |
| DECK-08 | P0 | **Stats panel:** mana curve, color pips required vs. mana sources, type breakdown, average mana value, category counts, estimated price in USD (with the date of the card data). |
| DECK-09 | P0 | Group/sort the deck view by type, category, mana value, or color; list and visual (stacked images) layouts. |
| DECK-10 | P0 | Undo/redo for all deck edits; autosave. |
| DECK-11 | P1 | **Versions:** save named snapshots ("Before FNM", "v2 cut green") and diff any two versions (adds, removes, changes). |
| DECK-12 | P1 | **Sample hand / draw test:** draw 7, mulligan, draw next card; opening-hand land statistics (probability of 2–4 lands by turn N). |
| DECK-13 | P2 | Basic collection tracking ("own / need" per card) and a "missing cards" list. **Covered by LIB-01..08 (§8.1).** |
| DECK-14 | P1 | Print/PDF proxy sheet and printable decklist (tournament registration style). |

### 8.1 Library (owned cards)

Added 2026-12-20 (M7). The **library** is the list of cards the user owns. Each copy is either **real** or a **proxy**. It is stored with the decks in the user database, so a new card-data download never changes it.

| ID | Pri | Requirement |
|---|---|---|
| LIB-01 | P1 | Record owned cards: card, optional printing ("any printing" otherwise), real or proxy, finish (nonfoil, foil, etched), quantity, optional language and condition, and a short note. |
| LIB-02 | P1 | **Library screen:** list owned cards with real and proxy counts, finish, set and price; filter with the search syntax; edit counts and details in place; undo/redo like deck edits. |
| LIB-03 | P1 | Add cards from search results and the card details view (button and keyboard), and by pasting a list, which goes through the import review screen (IO-01, IO-08). |
| LIB-04 | P1 | **On every deck:** each entry shows owned, proxy or missing (icon and words, never color alone), and where else the card is used. Owning a copy covers every deck that uses it; nothing is reserved. |
| LIB-05 | P1 | **Missing cards:** a per-deck list of cards still needed (counting real and proxy copies, and copies needed across decks), with a total USD price and copy-as-text. |
| LIB-06 | P1 | Search keys `is:owned`, `is:proxy`, `is:missing` (in the open deck) and `own>=N` (with the usual comparisons), plus an "Only cards I own" toggle on the search screen. |
| LIB-07 | P1 | Import and export the library as CSV: generic CSV with column mapping (as IO-06), and the Moxfield, Archidekt and ManaBox collection exports. Every format has round-trip tests with fixture files from the real tools (as IO-10). |
| LIB-08 | P1 | The library is included in the native Grimoire JSON backup (IO-07) and shows a total value from the card data's prices. |

---

## 9. Import / export

| ID | Pri | Requirement |
|---|---|---|
| IO-01 | P0 | **Plain text** (`4 Lightning Bolt`, `4x Lightning Bolt`, optional `(SET) 123` and `*F*` foil markers, `Sideboard`/`Commander` section headers or blank-line separation). Import and export. |
| IO-02 | P0 | **MTG Arena** format (`Deck`/`Sideboard`/`Commander`/`Companion` headers, `4 Name (SET) 123`). Import and export, including clipboard. |
| IO-03 | P0 | **MTGO** `.dek` (XML) and `.txt`. Import and export. |
| IO-04 | P0 | **Moxfield** and **Archidekt** text/CSV exports. Import (P0), export (P1). |
| IO-05 | P1 | **Cockatrice** `.cod` (XML) and **Forge** / **XMage** `.dck`. Import and export. |
| IO-06 | P0 | Generic **CSV** with column mapping (name, quantity, set, collector number, zone, notes). |
| IO-07 | P0 | Native **Grimoire JSON** format: lossless (notes, categories, versions, printings) and documented, with a schema version field. |
| IO-08 | P0 | Import resolution: exact match → normalized match (case, punctuation, "A // B", front-face-only names for DFCs, Alchemy "A-" prefixes) → fuzzy match. Show a review screen listing anything unresolved or guessed before saving; never silently drop lines. |
| IO-09 | P0 | Paste-to-import: pasting a decklist anywhere in the app offers to import it, auto-detecting the format. |
| IO-10 | P0 | Every format has round-trip tests (import → export → import yields the same deck) using fixture files from the real tools. |

---

## 10. Guidance for novices

The tone is a knowledgeable friend glancing over your shoulder: brief, specific, optional. No tutorials, wizards or pop-ups that block work.

| ID | Pri | Requirement |
|---|---|---|
| HELP-01 | P0 | **Guidance level** setting: Off / Light (default) / Detailed. "Light" shows only short, actionable hints; "Detailed" adds a sentence of explanation. |
| HELP-02 | P0 | **Deck hints** in the stats panel, one line each, dismissible per deck. Examples: "23 lands is typical for a 60-card deck with this curve — you have 19." · "Only 3 cards at 2 mana; low-curve decks usually want 8+." · "Your blue cards need UU early but only 9 sources produce blue." · "Commander decks usually run ~10 ramp and ~10 draw; you have 4 draw." |
| HELP-03 | P0 | Hints are rules in a data file with thresholds per format (Commander/Brawl first, then 60-card constructed and Limited 40) so they can be tuned without code changes. |
| HELP-04 | P0 | Hover any keyword or mechanic in Oracle text for a one-sentence definition (bundled glossary for evergreen and common keywords). |
| HELP-08 | P1 | **Glossary screen:** the bundled glossary as its own searchable page in the main navigation, matching terms, their other forms and definitions. |
| HELP-09 | P1 | **Search syntax help** beside the search box, opened by a button or shortcut without leaving the search; every example runs when clicked, and a test keeps it in step with the parser. |
| HELP-05 | P0 | Empty states teach by example: an empty search shows 3–4 clickable sample queries; an empty deck shows "Pick a format and a commander/theme, or paste a list". |
| HELP-06 | P1 | "Start from a theme": choose colors + a theme tag (e.g. tokens) to get a seeded search and synergy panel. Not an auto-builder. |
| HELP-07 | P0 | No hint repeats after it's dismissed; a "Reset hints" button exists in Settings. |

---

## 11. Architecture

```
grimoire/
├─ crates/
│  ├─ grimoire-core      # domain types: Card, Printing, Deck, Zone, Format, Legality
│  ├─ grimoire-scryfall  # HTTP client, rate limiter, bulk download, streaming ingest
│  ├─ grimoire-db        # SQLite schema, migrations, queries, FTS
│  ├─ grimoire-search    # query parser → AST → SQL; facet counting
│  ├─ grimoire-synergy   # tag rules, enabler/payoff graph, suggestions
│  ├─ grimoire-formats   # import/export for every deck format
│  └─ grimoire-images    # image cache, LRU, custom protocol handler
├─ src-tauri/            # Tauri app: commands, events, settings, updater
└─ ui/                   # frontend
```

| ID | Pri | Requirement |
|---|---|---|
| ARCH-01 | P0 | Core crates have no Tauri dependency; the Tauri layer is thin glue. |
| ARCH-02 | P0 | User data (decks, notes, settings) lives in a separate SQLite file from card data, so card data can be rebuilt or replaced freely. |
| ARCH-03 | P0 | Schema migrations are versioned and run on startup with a backup of the user database first. |
| ARCH-04 | P0 | Long tasks (download, ingest, image prefetch) run on background tasks and report progress via Tauri events; the UI never freezes. |
| ARCH-05 | P0 | Errors use `thiserror` in libraries and `anyhow` (or equivalent) at the app layer; user-facing errors are plain language with a "copy details" button. |
| ARCH-06 | P0 | Structured logging (`tracing`) to a rotating log file; "Open logs folder" in Settings. |

---

## 12. Non-functional requirements

| ID | Pri | Requirement |
|---|---|---|
| NFR-01 | P0 | Cold start to usable UI < 2 s (after first-run setup). |
| NFR-02 | P0 | First-run setup (download + ingest of Default Cards and Rulings) < 3 min on a 50 Mbps connection; ingest alone < 90 s. |
| NFR-03 | P0 | Idle memory < 300 MB. |
| NFR-04 | P0 | Keyboard-first: every primary action has a shortcut; a command palette (Ctrl/Cmd+K). |
| NFR-05 | P0 | Accessibility: full keyboard navigation, visible focus, screen-reader labels, color is never the only signal (mana colors also use symbols), WCAG AA contrast, light and dark themes. |
| NFR-06 | P0 | No telemetry by default. Any future telemetry is opt-in. |
| NFR-07 | P0 | CI on Windows, macOS and Linux: `cargo fmt`, `clippy -D warnings`, tests, frontend lint/typecheck, and build artifacts. |
| NFR-08 | P0 | Tests use a small checked-in bulk-data fixture (a few hundred cards covering every layout: split, flip, transform, MDFC, adventure, meld, saga, battle, etc.). |
| NFR-09 | P0 | Legal/attribution: About screen states that Grimoire is unofficial Fan Content permitted under the Wizards of the Coast Fan Content Policy, not endorsed by Wizards or Scryfall, and credits Scryfall as the data source. No Scryfall logos. The app is free; no paywalled Scryfall data. |

---

## 13. Decisions

Resolved 2026-12-20.

| # | Question | Decision |
|---|---|---|
| Q1 | Frontend | **Svelte 5 + TypeScript + Vite** |
| Q2 | Collection tracking | **Later (P2)**: simple own/need counts (DECK-13). *Revised 2026-12-20:* a library of real and proxy copies (LIB-01..08, P1) comes in M7. |
| Q3 | Format priority | **Commander / Brawl first.** Other formats are supported but get rule polish, hints and tuning after Commander. |
| Q4 | Synergy data sources | **Local only**: Scryfall data plus Grimoire's own analysis; no outside data |
| Q5 | Import by URL | **Out of scope**; paste and file import only |
| Q6 | License and distribution | **MIT OR Apache-2.0**, GitHub Releases |
| Q7 | Prices | **USD only**, always shown with the card data's date |
| Q8 | Languages | **English only** (Default Cards file) |

New open questions go here as they come up.

---

## 14. Milestones

| Milestone | Scope | Exit criteria |
|---|---|---|
| **M0 — Skeleton** | Workspace, Tauri shell, CI on 3 OSes, settings, logging | Empty app builds and launches on all 3 platforms from CI artifacts |
| **M1 — Data** | DATA-01..08, NET-*, fixture-based tests | First run downloads and ingests real data; update check works; atomic swap verified |
| **M2 — Search** | SRCH-01..09, IMG-01..04, IMG-07..08 | Query syntax subset passes test suite; facets with counts < 150 ms; images cached |
| **M3 — Decks** | DECK-01..10 | Build, annotate and validate a Commander deck end to end (incl. partners, backgrounds, color identity); a 60-card deck validates correctly |
| **M4 — Import/Export** | IO-01..04, IO-06..10 | Round-trip tests pass for every P0 format |
| **M5 — Synergy + Guidance** | SYN-01..04, SYN-09, HELP-01..05, HELP-07 | Tag precision report ≥ 85% on labeled corpus (corpus weighted toward Commander staples); Commander hints appear and dismiss correctly |
| **M6 — MVP polish** | Accessibility pass, performance budgets, installers | NFR-01..05 met; installers for all 3 OSes |
| **M7 — Library, symbols, thumbnails** | LIB-01..08; symbol icons in card text (NFR-05, IMG-07); grid thumbnails (NFR-03) | Image grid under 300 MB; no raw symbol codes in the UI; library round-trip tests pass for every collection format |
| **Post-MVP** | Remaining P1, then P2 | — |
