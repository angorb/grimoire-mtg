# Grimoire

A cross-platform desktop deck builder for Magic: The Gathering. Works offline from Scryfall's bulk data. Rust + Tauri 2, Svelte 5 frontend.

The spec is [`requirements.md`](requirements.md); milestone plans live in [`docs/plans/`](docs/plans) and small decisions in [`docs/decisions.md`](docs/decisions.md).

## Layout

| Path | What |
|---|---|
| `crates/grimoire-core` | Domain types, settings, app directories |
| `crates/grimoire-scryfall` | HTTP client, rate limiter, bulk download, streaming ingest |
| `crates/grimoire-db` | SQLite schema, migrations, queries, FTS |
| `crates/grimoire-search` | Query parser, SQL generation, facets |
| `crates/grimoire-synergy` | Tag rules and synergy suggestions |
| `crates/grimoire-formats` | Deck list import/export |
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
npm run ui:lint && npm run ui:check
cargo deny check
```

`cargo test` regenerates `ui/src/lib/bindings.ts` from the Rust command signatures; commit it with any command change.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.

Grimoire is unofficial Fan Content permitted under the Fan Content Policy. Not approved/endorsed by Wizards. Portions of the materials used are property of Wizards of the Coast. ©Wizards of the Coast LLC. Card data is provided by [Scryfall](https://scryfall.com); Grimoire is not affiliated with Scryfall.
