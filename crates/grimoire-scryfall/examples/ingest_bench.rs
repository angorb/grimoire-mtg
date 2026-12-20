//! Measures ingest time and database size on real bulk files (DATA-03, NFR-02).
//!
//! ```text
//! cargo run --release -p grimoire-scryfall --example ingest_bench -- \
//!     CARDS.jsonl.gz RULINGS.jsonl.gz SETS.json OUT_DIR [SYMBOLOGY.json]
//! ```
//! Measure peak memory with `/usr/bin/time -l` (macOS) or `/usr/bin/time -v` (Linux).

use std::path::PathBuf;
use std::time::Instant;

use grimoire_core::CancelFlag;
use grimoire_db::CardStore;
use grimoire_scryfall::ingest::{IngestFiles, IngestMeta, ingest_files};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let (cards, rulings, sets, out, symbols) = match args.as_slice() {
        [c, r, s, o] => (c, r, s, o, None),
        [c, r, s, o, y] => (c, r, s, o, Some(y.as_path())),
        _ => return Err("usage: ingest_bench CARDS RULINGS SETS OUT_DIR [SYMBOLOGY]".into()),
    };
    let store = CardStore::new(out)?;
    let started = Instant::now();
    let mut stage_started = Instant::now();
    let mut stage = None;
    let provenance = ingest_files(
        &store,
        IngestFiles {
            cards,
            rulings: Some(rulings),
            sets: Some(sets),
            symbols,
        },
        &IngestMeta {
            bulk_type: "default_cards".into(),
            updated_at: time::OffsetDateTime::now_utc(),
            rulings_updated_at: None,
        },
        &mut |p| {
            if stage != Some(p.stage) {
                if let Some(s) = stage {
                    eprintln!("{s:?}: {:.1}s", stage_started.elapsed().as_secs_f64());
                }
                stage = Some(p.stage);
                stage_started = Instant::now();
            }
        },
        &CancelFlag::new(),
    )?;
    if let Some(s) = stage {
        eprintln!("{s:?}: {:.1}s", stage_started.elapsed().as_secs_f64());
    }
    let elapsed = started.elapsed();
    let path = store.current_path()?.ok_or("no database")?;
    let size = std::fs::metadata(&path)?.len();
    println!(
        "ingested {} cards, {} printings, {} sets, {} rulings in {:.1}s; database {:.0} MB",
        provenance.card_count,
        provenance.printing_count,
        provenance.set_count,
        provenance.ruling_count,
        elapsed.as_secs_f64(),
        size as f64 / 1e6
    );
    Ok(())
}
