//! Search latency on a real card database (SRCH-08: results + facets < 150 ms).
//!
//! ```text
//! cargo run --release -p grimoire-scryfall --example ingest_bench -- \
//!     CARDS RULINGS SETS OUT_DIR SYMBOLOGY
//! cargo run --release -p grimoire-search --example search_bench -- OUT_DIR
//! ```

use std::path::PathBuf;
use std::time::Instant;

use grimoire_db::CardStore;
use grimoire_search::{ResultMode, SearchRequest, Searcher, SortKey};

const QUERIES: &[&str] = &[
    "",
    "bolt",
    "lightning bolt",
    "sol ring",
    "dragon",
    "draw",
    "t:creature",
    "t:legendary t:creature",
    "is:commander",
    "is:commander id:simic",
    "id:esper t:creature",
    "id<=bg f:commander",
    "c:g t:elf",
    "c=gu",
    "c:m",
    "c:c t:artifact",
    "mv<=2 t:instant",
    "mv>=7",
    "pow>=5 c:g",
    "pow>tou",
    "o:\"draw a card\"",
    "o:\"create a treasure\"",
    "o:\"~ deals\"",
    "o:sacrifice t:creature c:b",
    "m:{G}{G}",
    "m:2WW",
    "r:mythic",
    "r>=rare t:land",
    "s:mh3",
    "a:guay",
    "f:commander",
    "banned:commander",
    "kw:flying",
    "kw:partner",
    "is:gamechanger",
    "is:mdfc",
    "usd<1 t:creature",
    "usd>=20",
    "t:elf or t:goblin",
    "(t:elf or t:goblin) -c:g",
    "-t:creature -t:land",
    "f:brawl c:r",
];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir: PathBuf = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .ok_or("usage: search_bench CARD_DB_DIR")?;
    let store = CardStore::new(&dir)?;
    let db = store.open_current()?.ok_or("no current card database")?;
    let started = Instant::now();
    let searcher = Searcher::load(&db)?;
    println!(
        "index load: {:.0} ms",
        started.elapsed().as_secs_f64() * 1000.0
    );

    let mut times = Vec::new();
    for mode in [ResultMode::Cards, ResultMode::Prints] {
        for sort in [SortKey::Relevance, SortKey::Price] {
            for q in QUERIES {
                let req = SearchRequest {
                    query: (*q).to_owned(),
                    mode,
                    sort,
                    limit: 60,
                    ..Default::default()
                };
                // A different request each time, so nothing comes from the cache.
                let t = Instant::now();
                let r = searcher.search(&db, &req)?;
                let ms = t.elapsed().as_secs_f64() * 1000.0;
                if !r.problems.is_empty() {
                    return Err(format!("{q}: {:?}", r.problems).into());
                }
                if mode == ResultMode::Cards && sort == SortKey::Relevance {
                    println!("{ms:7.1} ms  {:>6} cards  {q}", r.card_total);
                }
                times.push((ms, *q, mode, sort));
            }
        }
    }

    // Paging a cached result.
    let req = SearchRequest {
        query: "t:creature".into(),
        ..Default::default()
    };
    searcher.search(&db, &req)?;
    let t = Instant::now();
    searcher.search(&db, &SearchRequest { offset: 60, ..req })?;
    println!(
        "next page (cached): {:.2} ms",
        t.elapsed().as_secs_f64() * 1000.0
    );

    times.sort_by(|a, b| a.0.total_cmp(&b.0));
    let at = |p: f64| {
        let i = ((times.len() as f64 - 1.0) * p).round() as usize;
        times.get(i).map_or(0.0, |t| t.0)
    };
    let worst = times.last().ok_or("no timings")?;
    println!(
        "{} searches: p50 {:.1} ms, p95 {:.1} ms, max {:.1} ms ({:?}, {:?}, {:?})",
        times.len(),
        at(0.5),
        at(0.95),
        worst.0,
        worst.1,
        worst.2,
        worst.3
    );
    Ok(())
}
