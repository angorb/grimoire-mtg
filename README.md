# Grimoire

A cross-platform desktop deck builder for Magic: The Gathering. Works offline from Scryfall's bulk data. Rust + Tauri 2, Svelte 5 frontend.

The spec is [`requirements.md`](requirements.md); milestone plans live in [`docs/plans/`](docs/plans) and small decisions in [`docs/decisions.md`](docs/decisions.md).

## Install

Installers are built by the CI workflow (run it from the Actions tab) and attached to the run as artifacts:

| OS | Files | Notes |
|---|---|---|
| macOS 11+ (Apple Silicon and Intel) | `.dmg` | Open the disk image and drag Grimoire to Applications. |
| Windows 10/11 | `-setup.exe` or `.msi` | Uses the WebView2 runtime that ships with Windows; the installer fetches it if it's missing. |
| Linux | `.deb`, `.rpm`, `.AppImage` | Needs WebKitGTK 4.1 (pulled in by the `.deb`/`.rpm`). The AppImage runs after `chmod +x`. |

The builds aren't code-signed yet, so the first launch needs one extra step:

- **macOS:** opening it shows "Apple could not verify Grimoire". Click Done, then go to System Settings → Privacy & Security, find the message about Grimoire, and click **Open Anyway**.
- **Windows:** SmartScreen shows "Windows protected your PC". Click **More info**, then **Run anyway**.

On first launch Grimoire downloads Scryfall's card data (about 60 MB) once; after that it works offline. Press Ctrl+K (⌘K on a Mac) for the command palette, or `?` for the list of keyboard shortcuts.

## Layout

| Path | What |
|---|---|
| `crates/grimoire-core` | Domain types, settings, app directories |
| `crates/grimoire-scryfall` | HTTP client, rate limiter, bulk download, streaming ingest |
| `crates/grimoire-db` | SQLite schema, migrations, queries, FTS |
| `crates/grimoire-search` | Query parser, SQL generation, facets |
| `crates/grimoire-synergy` | Tag rules and synergy suggestions |
| `crates/grimoire-formats` | Deck list and library import/export |
| `crates/grimoire-images` | Image cache |
| `src-tauri/` | Tauri app (thin glue) |
| `ui/` | Svelte 5 + TypeScript frontend |

## Develop

Prerequisites: Rust (stable), Node 22+, and the [Tauri system dependencies](https://tauri.app/start/prerequisites/) for your OS.

```bash
npm install
npm run dev          # run the app with hot reload
npm run build        # build installers
```

Quality bar (what CI runs):

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm run ui:lint && npm run ui:check && npm run ui:test && npm run ui:contrast
cargo deny check
```

How synergies are found, and how accurate that is, is explained in [`docs/synergy.md`](docs/synergy.md).

Performance budgets and how to measure them are in [`docs/performance.md`](docs/performance.md).

`cargo test` regenerates `ui/src/lib/bindings.ts` from the Rust command signatures; commit it with any command change.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.

Grimoire is unofficial Fan Content permitted under the Fan Content Policy. Not approved/endorsed by Wizards. Portions of the materials used are property of Wizards of the Coast. ©Wizards of the Coast LLC. Card data is provided by [Scryfall](https://scryfall.com); Grimoire is not affiliated with Scryfall.
