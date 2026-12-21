# Performance budgets

The P0 budgets from `requirements.md` (NFR-01..03, SRCH-08), how to measure each one, and the latest numbers. Rerun the measurements after changes that could affect them: startup work, the card database or search index, image handling, or anything kept in memory.

Measured on 2026-12-21: Apple Silicon Mac (macOS 26), release build, full card data (39,415 cards, 120,313 printings).

| Budget | Requirement | Latest | How |
|---|---|---|---|
| Cold start to usable UI | < 2 s (NFR-01) | **0.26 s** median of 7 (0.31 s wall clock, including process exit) | `scripts/measure-startup.sh` |
| First-run setup at 50 Mbps | < 3 min (NFR-02) | **≈ 20 s** worked out: 62 MB download ≈ 10 s, plus 8.3 s ingest. Measured on a faster line: 10.3 s end to end. | Clean first run (below) |
| Ingest alone | < 90 s (NFR-02) | **8.3 s** | `card data ingested … elapsed_ms` in the log |
| Idle memory | < 300 MB (NFR-03) | **253 MB** after startup (Search screen with its sample results). **292 MB** with a deck open beside a 132-card image grid (M7 thumbnails; 311 MB before). **352 MB** after scrolling through all 132 images and back: over budget, see below. | `scripts/measure-memory.py` |
| Search with facet counts | < 150 ms (SRCH-08) | p95 26 ms, max 82 ms (M2) | `cargo run --release -p grimoire-search --example search_bench` |

## Cold start (NFR-01)

"Usable" means the first screen has loaded its data and accepts input. The UI then calls `app_ready`, and the app logs `frontend ready startup_ms=…`, timed from the start of `run()`.

```bash
npx tauri build --bundles app     # or any release build
scripts/measure-startup.sh        # 5 runs by default; pass a binary path and a run count to change
```

The script launches the app with `GRIMOIRE_SMOKE_TEST=1`, which exits as soon as the UI reports ready. It prints wall-clock times, which include loading the binary and exiting. The `startup_ms` lines in the log are the app's own number. The search index (0.1–0.3 s) is built in the background after the UI is up, and the first search waits for it if needed.

These are warm-cache numbers: the OS already has the binary and the card database in memory. A true cold start after a reboot is slower. The 2 s budget leaves room for that.

## First-run setup (NFR-02)

Do a real first run in a throwaway folder, so your own data isn't touched:

```bash
open -n --env GRIMOIRE_DATA_DIR=/tmp/grimoire-clean target/release/bundle/macos/Grimoire.app
```

(On Linux and Windows, set `GRIMOIRE_DATA_DIR` and run the binary.) The app starts downloading at once. Its log in `/tmp/grimoire-clean/logs/` shows when it started and when `card data ingested` was logged. The time at 50 Mbps is the size of the files in `cache/bulk/` × 8 ÷ 50,000,000 seconds, plus the ingest time.

## Idle memory (NFR-03)

"Idle memory" counts the app process plus the WebKit processes that draw its window: GPU, networking and web content. It's measured as the footprint Activity Monitor shows as "Memory", not RSS, because RSS counts shared system libraries. The test:

1. Open a 64-card Commander deck in the editor.
2. Run a search with 132 results in the image grid, and scroll to the end of it and back to the top.
3. Leave the app alone for 30 seconds, then run `python3 -I scripts/measure-memory.py`.

Measured on 2026-12-21:

| State | App | WebKit GPU | WebKit web content | Total |
|---|---|---|---|---|
| After startup, idle on Search | 60 MB | 60 MB | 129 MB | 253 MB |
| Deck open, result grid with images | 61–64 MB | 64–66 MB | 170–181 MB | 301–312 MB |
| Same, results as a list (no images) | 64 MB | 16 MB | 167 MB | 250 MB |
| Grid after scrolling 132 results and back, settled | 64 MB | 66 MB | 186 MB | 316–319 MB |

### With grid thumbnails (M7, 2026-12-20)

The grid and deck stacks now show 336 px thumbnails made from the cached "normal" images (about half the pixels). Measured with the window in front, on a copy of the app data, with the M6 build and the M7 build side by side. "Full scroll" means scrolling with the mouse wheel through all 132 results to the end and back, which reaches more images than the M6 test above.

| State | Build | App | WebKit GPU | WebKit web content | Total |
|---|---|---|---|---|---|
| Deck open, grid at top | M6 (full-size images) | 63 MB | 65 MB | 179 MB | 311 MB |
| Same | M7, thumbnails already cached | 62 MB | 67 MB | 159 MB | **292 MB** |
| Same | M7, thumbnails made on this view | 74 MB | 67 MB | 159 MB | 305 MB |
| After a full scroll, settled | M6 | 62 MB | 66 MB | 280 MB | 412 MB |
| Same | M7, thumbnails already cached | 58 MB | 67 MB | 222 MB | 352 MB |

- Thumbnails are made at most two at a time. Without that limit, a grid's worth decoded at once left the app process at 135 MB.
- After scrolling, WebKit keeps decoded images that have left the page. Dropping off-screen `<img>` elements doesn't release them, and sending `Cache-Control: no-store` made it worse (tried in the M7 spike). This is why the full-scroll numbers stay over budget.
- First-time thumbnails are made from images already on disk, so they add no downloads.

### M6 notes

The extra ~50 MB that comes with the image grid sits in WebKit's GPU process. It's released within seconds of the images leaving the page. It doesn't change with how many off-screen images are kept: loading only on-screen images measured the same. Readings also depend on whether the window is visible: WebKit drops drawing surfaces for hidden windows.

What uses memory:
- The Rust side holds about 60 MB: the in-memory search index over every printing, plus SQLite caches.
- The web content process holds the decoded card images. To keep that bounded, card images more than about two screens away are dropped and redrawn from the disk cache when they come near again.

On Windows (WebView2) and Linux (WebKitGTK), the web view's own memory is different. Measure there with the OS task manager, adding up the app and its web view processes.
