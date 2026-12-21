//! Fixture-driven ingest tests (DATA-03, DATA-04, DATA-05, NFR-08).
#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers

use std::io::Write;
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::write::GzEncoder;
use grimoire_core::{CancelFlag, ColorSet};
use grimoire_db::{CardDb, CardStore};
use grimoire_scryfall::ingest::{IngestError, IngestFiles, IngestMeta, IngestStage, ingest_files};
use rusqlite::params;
use time::macros::datetime;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name)
}

fn meta() -> IngestMeta {
    IngestMeta {
        bulk_type: "default_cards".into(),
        updated_at: datetime!(2026-12-19 22:06:40 UTC),
        rulings_updated_at: Some(datetime!(2026-12-19 22:00:32 UTC)),
    }
}

fn files() -> (PathBuf, PathBuf, PathBuf) {
    (
        fixture("bulk-sample.json"),
        fixture("rulings-sample.json"),
        fixture("sets-sample.json"),
    )
}

fn ingest_fixture(store: &CardStore) -> grimoire_core::DataProvenance {
    let (cards, rulings, sets) = files();
    ingest_files(
        store,
        IngestFiles {
            cards: &cards,
            rulings: Some(&rulings),
            sets: Some(&sets),
            symbols: Some(&fixture("symbology-sample.json")),
        },
        &meta(),
        &mut |_| {},
        &CancelFlag::new(),
    )
    .unwrap()
}

fn open(store: &CardStore) -> CardDb {
    store.open_current().unwrap().expect("card db installed")
}

fn one<T: rusqlite::types::FromSql>(db: &CardDb, sql: &str, p: impl rusqlite::Params) -> T {
    db.conn().query_row(sql, p, |r| r.get(0)).unwrap()
}

/// Rewrites a JSON array fixture as gzipped JSON Lines, the shape Scryfall serves today.
fn to_jsonl_gz(src: &Path, dest: &Path) {
    let values: Vec<serde_json::Value> =
        serde_json::from_slice(&std::fs::read(src).unwrap()).unwrap();
    let mut enc = GzEncoder::new(std::fs::File::create(dest).unwrap(), Compression::fast());
    for v in values {
        writeln!(enc, "{}", serde_json::to_string(&v).unwrap()).unwrap();
    }
    enc.finish().unwrap();
}

#[test]
fn counts_and_provenance() {
    let tmp = tempfile::tempdir().unwrap();
    let store = CardStore::new(tmp.path()).unwrap();
    let prov = ingest_fixture(&store);
    assert_eq!(prov.printing_count, 316);
    assert_eq!(prov.card_count, 229);
    assert_eq!(prov.ruling_count, 903);
    assert!(prov.set_count >= 168);
    assert_eq!(prov.bulk_type, "default_cards");

    let db = open(&store);
    assert_eq!(db.provenance().unwrap().unwrap(), prov);
    let counts = db.counts().unwrap();
    assert_eq!(counts.printings, 316);
    assert_eq!(counts.cards, 229);
    // Every printing keeps its raw JSON (DATA-04).
    let raw: i64 = one(&db, "SELECT COUNT(*) FROM printings_raw", []);
    assert_eq!(raw, 316);
    let sol_ring: String = one(
        &db,
        "SELECT p.scryfall_id FROM printings p JOIN cards c ON c.id = p.card_id
         WHERE c.name = 'Sol Ring' LIMIT 1",
        [],
    );
    let raw: serde_json::Value =
        serde_json::from_str(&db.raw_json(&sol_ring).unwrap().unwrap()).unwrap();
    assert_eq!(raw["name"], "Sol Ring");
    assert_eq!(raw["id"], sol_ring.as_str());
    assert!(db.raw_json("no-such-id").unwrap().is_none());
}

#[test]
fn every_layout_in_the_fixture_is_ingested() {
    let tmp = tempfile::tempdir().unwrap();
    let store = CardStore::new(tmp.path()).unwrap();
    ingest_fixture(&store);
    let db = open(&store);
    let mut stmt = db
        .conn()
        .prepare("SELECT DISTINCT c.layout FROM cards c")
        .unwrap();
    let layouts: Vec<String> = stmt
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    for layout in [
        "normal",
        "split",
        "flip",
        "transform",
        "modal_dfc",
        "meld",
        "leveler",
        "class",
        "case",
        "saga",
        "adventure",
        "mutate",
        "prototype",
        "planar",
        "scheme",
        "vanguard",
        "token",
        "double_faced_token",
        "emblem",
        "augment",
        "host",
        "art_series",
        "front_card",
        "prepare",
    ] {
        assert!(
            layouts.iter().any(|l| l == layout),
            "missing layout {layout}"
        );
    }
    // Battles have no layout of their own.
    let battles: i64 = one(
        &db,
        "SELECT COUNT(*) FROM cards WHERE type_line LIKE 'Battle%'",
        [],
    );
    assert!(battles >= 1);
}

#[test]
fn multi_face_cards_have_faces_and_front_face_stats() {
    let tmp = tempfile::tempdir().unwrap();
    let store = CardStore::new(tmp.path()).unwrap();
    ingest_fixture(&store);
    let db = open(&store);

    // MDFC: no top-level mana cost; the front face supplies it.
    let (cost, faces): (Option<String>, i64) = db
        .conn()
        .query_row(
            "SELECT c.mana_cost, (SELECT COUNT(*) FROM faces f WHERE f.card_id = c.id)
             FROM cards c WHERE c.name = 'Valakut Awakening // Valakut Stoneforge'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(cost.as_deref(), Some("{2}{R}"));
    assert_eq!(faces, 2);

    // Transform: back face has a color indicator, front face stats on the card.
    let (power, back_indicator): (Option<String>, Option<u8>) = db
        .conn()
        .query_row(
            "SELECT c.power, f.color_indicator FROM cards c
             JOIN faces f ON f.card_id = c.id AND f.face_index = 1
             WHERE c.name = 'Delver of Secrets // Insectile Aberration'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(power.as_deref(), Some("1"));
    assert_eq!(
        back_indicator,
        Some(ColorSet::from_letters_lossy(["U"]).bits())
    );

    // Split, adventure and flip cards: one card, two faces.
    for name in [
        "Fire // Ice",
        "Bonecrusher Giant // Stomp",
        "Akki Lavarunner // Tok-Tok, Volcano Born",
    ] {
        let n: i64 = one(
            &db,
            "SELECT COUNT(*) FROM faces f JOIN cards c ON c.id = f.card_id WHERE c.name = ?1",
            [name],
        );
        assert_eq!(n, 2, "{name}");
    }

    // Meld: three separate Oracle cards.
    let meld: i64 = one(
        &db,
        "SELECT COUNT(*) FROM cards WHERE name IN
           ('Bruna, the Fading Light', 'Gisela, the Broken Blade', 'Brisela, Voice of Nightmares')",
        [],
    );
    assert_eq!(meld, 3);
}

#[test]
fn reversible_cards_use_face_oracle_ids() {
    let tmp = tempfile::tempdir().unwrap();
    let store = CardStore::new(tmp.path()).unwrap();
    ingest_fixture(&store);
    let db = open(&store);
    // Command Tower's reversible printings share the normal card's Oracle row.
    let (cards, printings): (i64, i64) = db
        .conn()
        .query_row(
            "SELECT COUNT(DISTINCT c.id), COUNT(p.id) FROM cards c
             JOIN printings p ON p.card_id = c.id WHERE c.name = 'Command Tower'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(cards, 1);
    assert!(printings >= 3);
    // A reversible-only card is named after its face, not "X // X".
    let layout: String = one(
        &db,
        "SELECT layout FROM cards WHERE name = 'Eerie Interlude'",
        [],
    );
    assert_eq!(layout, "normal");
}

#[test]
fn colors_identity_legalities_and_odd_values() {
    let tmp = tempfile::tempdir().unwrap();
    let store = CardStore::new(tmp.path()).unwrap();
    ingest_fixture(&store);
    let db = open(&store);

    let identity: u8 = one(
        &db,
        "SELECT color_identity FROM cards WHERE name = 'Atraxa, Praetors'' Voice'",
        [],
    );
    assert_eq!(ColorSet::from_bits(identity).to_string(), "WUBG");

    let status: String = one(
        &db,
        "SELECT l.status FROM card_legalities l JOIN cards c ON c.id = l.card_id
         WHERE c.name = 'Mana Crypt' AND l.format = 'commander'",
        [],
    );
    assert_eq!(status, "banned");
    let status: String = one(
        &db,
        "SELECT l.status FROM card_legalities l JOIN cards c ON c.id = l.card_id
         WHERE c.name = 'Black Lotus' AND l.format = 'vintage'",
        [],
    );
    assert_eq!(status, "restricted");

    let cmc: f64 = one(&db, "SELECT cmc FROM cards WHERE name = 'Little Girl'", []);
    assert!((cmc - 0.5).abs() < f64::EPSILON);
    let power: String = one(&db, "SELECT power FROM cards WHERE name = 'Tarmogoyf'", []);
    assert_eq!(power, "*");
    let indicator: Option<u8> = one(
        &db,
        "SELECT color_indicator FROM cards WHERE name = 'Ancestral Vision'",
        [],
    );
    assert_eq!(indicator, Some(ColorSet::from_letters_lossy(["U"]).bits()));

    let printings: i64 = one(
        &db,
        "SELECT COUNT(*) FROM printings p JOIN cards c ON c.id = p.card_id WHERE c.name = 'Sol Ring'",
        [],
    );
    assert_eq!(printings, 8);
    let keywords: String = one(
        &db,
        "SELECT keywords FROM cards WHERE name = 'Llanowar Elves'",
        [],
    );
    assert_eq!(keywords, "[]");
}

#[test]
fn printings_have_image_uris_per_face_and_prices() {
    let tmp = tempfile::tempdir().unwrap();
    let store = CardStore::new(tmp.path()).unwrap();
    ingest_fixture(&store);
    let db = open(&store);
    let sides: String = one(
        &db,
        "SELECT p.image_sides FROM printings p JOIN cards c ON c.id = p.card_id
         WHERE c.name = 'Delver of Secrets // Insectile Aberration' LIMIT 1",
        [],
    );
    assert_eq!(sides, "front,back");
    // Every printing with images in the fixture fits the compact template, and
    // rebuilding the URL gives back exactly what Scryfall sent.
    let full: i64 = one(
        &db,
        "SELECT COUNT(*) FROM printings WHERE image_uris IS NOT NULL",
        [],
    );
    assert_eq!(full, 0);
    let (id, version): (String, String) = db
        .conn()
        .query_row(
            "SELECT p.scryfall_id, p.image_version FROM printings p
             JOIN cards c ON c.id = p.card_id WHERE c.name = 'Sol Ring' LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    let raw: serde_json::Value = serde_json::from_str(&db.raw_json(&id).unwrap().unwrap()).unwrap();
    for (key, _, _) in grimoire_scryfall::images::VARIANTS {
        assert_eq!(
            raw["image_uris"][key].as_str().unwrap(),
            grimoire_scryfall::images::url(&id, "front", &version, key).unwrap()
        );
    }
    let priced: i64 = one(
        &db,
        "SELECT COUNT(*) FROM printings WHERE price_usd IS NOT NULL",
        [],
    );
    assert!(priced > 100);
    let sets_with_icons: i64 = one(
        &db,
        "SELECT COUNT(*) FROM sets WHERE icon_svg_uri IS NOT NULL",
        [],
    );
    assert!(sets_with_icons >= 168);
}

#[test]
fn full_text_search_finds_names_types_and_oracle_text() {
    let tmp = tempfile::tempdir().unwrap();
    let store = CardStore::new(tmp.path()).unwrap();
    ingest_fixture(&store);
    let db = open(&store);
    let find = |q: &str| -> Vec<String> {
        let mut stmt = db
            .conn()
            .prepare(
                "SELECT c.name FROM card_search s JOIN cards c ON c.id = s.rowid
                 WHERE card_search MATCH ?1 ORDER BY c.name",
            )
            .unwrap();
        stmt.query_map(params![q], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    assert_eq!(find("name:(lightning bolt)"), vec!["Lightning Bolt"]);
    assert!(find("name:sol*").contains(&"Sol Ring".to_owned()));
    assert!(find("oracle_text:(\"Add {C}{C}\")").contains(&"Sol Ring".to_owned()));
    // Multi-face cards are searchable by back-face Oracle text ("Flying").
    assert!(
        find("oracle_text:flying")
            .contains(&"Delver of Secrets // Insectile Aberration".to_owned())
    );
    assert!(find("type_line:legendary").contains(&"Atraxa, Praetors' Voice".to_owned()));
    // Diacritics are folded.
    assert_eq!(find("name:(lim dul)").len(), find("name:(lim dûl)").len());
}

#[test]
fn rulings_join_by_oracle_id() {
    let tmp = tempfile::tempdir().unwrap();
    let store = CardStore::new(tmp.path()).unwrap();
    ingest_fixture(&store);
    let db = open(&store);
    let n: i64 = one(
        &db,
        "SELECT COUNT(*) FROM rulings r JOIN cards c ON c.oracle_id = r.oracle_id
         WHERE c.name = 'Doubling Season'",
        [],
    );
    assert!(n > 0);
}

#[test]
fn json_array_and_jsonl_gz_produce_identical_databases() {
    let tmp = tempfile::tempdir().unwrap();
    let (cards, rulings, sets) = files();
    let cards_gz = tmp.path().join("cards.jsonl.gz");
    let rulings_gz = tmp.path().join("rulings.jsonl.gz");
    to_jsonl_gz(&cards, &cards_gz);
    to_jsonl_gz(&rulings, &rulings_gz);

    let a = CardStore::new(&tmp.path().join("a")).unwrap();
    let b = CardStore::new(&tmp.path().join("b")).unwrap();
    ingest_fixture(&a);
    ingest_files(
        &b,
        IngestFiles {
            cards: &cards_gz,
            rulings: Some(&rulings_gz),
            sets: Some(&sets),
            symbols: Some(&fixture("symbology-sample.json")),
        },
        &meta(),
        &mut |_| {},
        &CancelFlag::new(),
    )
    .unwrap();
    let (a, b) = (open(&a), open(&b));
    assert_eq!(a.counts().unwrap(), b.counts().unwrap());
    let digest = |db: &CardDb| -> String {
        one(
            db,
            "SELECT group_concat(oracle_id || name || cmc || colors || color_identity || keywords, '|')
             FROM (SELECT * FROM cards ORDER BY oracle_id)",
            [],
        )
    };
    assert_eq!(digest(&a), digest(&b));
}

#[test]
fn corrupt_input_keeps_the_previous_database() {
    let tmp = tempfile::tempdir().unwrap();
    let store = CardStore::new(&tmp.path().join("store")).unwrap();
    ingest_fixture(&store);
    let before = store.current_path().unwrap();

    // Truncate the cards file halfway through a record.
    let bytes = std::fs::read(fixture("bulk-sample.json")).unwrap();
    let broken = tmp.path().join("broken.json");
    std::fs::write(&broken, &bytes[..bytes.len() / 2]).unwrap();
    let err = ingest_files(
        &store,
        IngestFiles {
            cards: &broken,
            rulings: None,
            sets: None,
            symbols: None,
        },
        &meta(),
        &mut |_| {},
        &CancelFlag::new(),
    )
    .unwrap_err();
    assert!(matches!(err, IngestError::Read { .. }), "{err}");
    assert_eq!(store.current_path().unwrap(), before);
    assert_eq!(open(&store).counts().unwrap().printings, 316);
    assert_eq!(store.sweep().unwrap(), 0, "no partial files left behind");
}

#[test]
fn cancel_keeps_the_previous_database() {
    let tmp = tempfile::tempdir().unwrap();
    let store = CardStore::new(tmp.path()).unwrap();
    ingest_fixture(&store);
    let before = store.current_path().unwrap();

    let cancel = CancelFlag::new();
    let (cards, _, _) = files();
    let mut stages = Vec::new();
    let err = ingest_files(
        &store,
        IngestFiles {
            cards: &cards,
            rulings: None,
            sets: None,
            symbols: None,
        },
        &meta(),
        &mut |p| {
            stages.push(p.stage);
            cancel.cancel();
        },
        &cancel,
    )
    .unwrap_err();
    assert!(matches!(err, IngestError::Cancelled));
    assert_eq!(store.current_path().unwrap(), before);
    assert!(stages.contains(&IngestStage::Cards));
}

#[test]
fn reports_progress_through_every_stage() {
    let tmp = tempfile::tempdir().unwrap();
    let store = CardStore::new(tmp.path()).unwrap();
    let (cards, rulings, sets) = files();
    let mut seen = Vec::new();
    ingest_files(
        &store,
        IngestFiles {
            cards: &cards,
            rulings: Some(&rulings),
            sets: Some(&sets),
            symbols: Some(&fixture("symbology-sample.json")),
        },
        &meta(),
        &mut |p| seen.push(p),
        &CancelFlag::new(),
    )
    .unwrap();
    let stages: Vec<_> = seen.iter().map(|p| p.stage).collect();
    for s in [
        IngestStage::Sets,
        IngestStage::Cards,
        IngestStage::Rulings,
        IngestStage::Indexing,
    ] {
        assert!(stages.contains(&s), "{s:?}");
    }
    let last_cards = seen
        .iter()
        .rev()
        .find(|p| p.stage == IngestStage::Cards)
        .unwrap();
    assert_eq!(last_cards.records, 316);
    assert_eq!(last_cards.bytes_read, last_cards.bytes_total);
}

/// Derived search columns (M2, schema v2).
#[test]
fn derived_search_columns() {
    let tmp = tempfile::tempdir().unwrap();
    let store = CardStore::new(tmp.path()).unwrap();
    ingest_fixture(&store);
    let db = open(&store);
    let card = |name: &str, col: &str| -> rusqlite::types::Value {
        one(
            &db,
            &format!("SELECT {col} FROM cards WHERE name = ?1"),
            [name],
        )
    };
    use rusqlite::types::Value::{Integer, Null, Real};

    // Numeric stats; `*` has none.
    assert_eq!(card("Tarmogoyf", "power_num"), Null);
    assert_eq!(card("Tarmogoyf", "toughness_num"), Null);
    assert_eq!(card("Thrasios, Triton Hero", "power_num"), Real(1.0));
    assert_eq!(card("Thrasios, Triton Hero", "toughness_num"), Real(3.0));

    // Commander eligibility, including a background (not a commander) and
    // text-granted eligibility.
    assert_eq!(card("Thrasios, Triton Hero", "is_commander"), Integer(1));
    assert_eq!(card("Raised by Giants", "is_commander"), Integer(0));
    assert_eq!(card("Sol Ring", "is_commander"), Integer(0));

    // Extras.
    assert_eq!(card("Sol Ring", "is_extra"), Integer(0));
    let extras: i64 = one(
        &db,
        "SELECT COUNT(*) FROM cards WHERE is_extra = 1 AND layout NOT IN
         ('token','double_faced_token','emblem','art_series','vanguard','planar','scheme')
         AND type_line <> 'Card' AND type_line NOT LIKE 'Token %'",
        [],
    );
    assert_eq!(extras, 0);
    let any_extra: i64 = one(&db, "SELECT COUNT(*) FROM cards WHERE is_extra = 1", []);
    assert!(any_extra > 0);

    // all_text falls back to faces for DFCs and feeds the FTS index.
    let dfc_text: String = one(
        &db,
        "SELECT all_text FROM cards WHERE layout = 'transform' AND oracle_text IS NULL LIMIT 1",
        [],
    );
    assert!(!dfc_text.is_empty());
    let missing: i64 = one(
        &db,
        "SELECT COUNT(*) FROM cards WHERE all_text IS NULL AND layout NOT IN ('art_series', 'token', 'double_faced_token')
         AND type_line NOT LIKE 'Basic%' AND type_line NOT LIKE '%Creature%' AND type_line NOT LIKE '%Land%'",
        [],
    );
    assert_eq!(missing, 0, "cards without any Oracle text");

    // Release date and cheapest price come from printings.
    let (first, min_usd): (String, Option<f64>) = db
        .conn()
        .query_row(
            "SELECT first_released, min_usd FROM cards WHERE name = 'Sol Ring'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    let expected_first: String = one(
        &db,
        "SELECT MIN(p.released_at) FROM printings p JOIN cards c ON c.id = p.card_id WHERE c.name = 'Sol Ring'",
        [],
    );
    assert_eq!(first, expected_first);
    assert!(min_usd.is_some());

    // Exactly one default printing per card.
    let bad: i64 = one(
        &db,
        "SELECT COUNT(*) FROM (SELECT card_id FROM printings GROUP BY card_id
                               HAVING SUM(pref = 1) <> 1)",
        [],
    );
    assert_eq!(bad, 0);
}

#[test]
fn type_words_keywords_and_symbols() {
    let tmp = tempfile::tempdir().unwrap();
    let store = CardStore::new(tmp.path()).unwrap();
    ingest_fixture(&store);
    let db = open(&store);
    let types: Vec<(i64, String)> = db
        .conn()
        .prepare(
            "SELECT t.kind, t.name FROM card_types t JOIN cards c ON c.id = t.card_id
             WHERE c.name = 'Thrasios, Triton Hero' ORDER BY t.kind, t.name",
        )
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        types,
        vec![
            (0, "Legendary".to_owned()),
            (1, "Creature".to_owned()),
            (2, "Merfolk".to_owned()),
            (2, "Wizard".to_owned()),
        ]
    );
    let partner: i64 = one(
        &db,
        "SELECT COUNT(*) FROM card_keywords k JOIN cards c ON c.id = k.card_id
         WHERE c.name = 'Thrasios, Triton Hero' AND k.keyword = 'Partner'",
        [],
    );
    assert_eq!(partner, 1);

    let symbols: i64 = one(&db, "SELECT COUNT(*) FROM symbols", []);
    assert_eq!(symbols, 84);
    let (uri, colors): (String, i64) = db
        .conn()
        .query_row(
            "SELECT svg_uri, colors FROM symbols WHERE symbol = '{W/U}'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert!(uri.starts_with("https://svgs.scryfall.io/"));
    assert_eq!(
        colors,
        i64::from(ColorSet::from_letters_lossy(["W", "U"]).bits())
    );
}

#[test]
fn image_and_symbol_urls() {
    use grimoire_scryfall::images::{printing_url, set_icon_url, symbol_url};
    let tmp = tempfile::tempdir().unwrap();
    let store = CardStore::new(tmp.path()).unwrap();
    ingest_fixture(&store);
    let db = open(&store);
    // A single-faced printing with compact URLs.
    let (id, version): (String, String) = db
        .conn()
        .query_row(
            "SELECT p.scryfall_id, p.image_version FROM printings p JOIN cards c ON c.id = p.card_id
             WHERE c.name = 'Sol Ring' AND p.image_version IS NOT NULL LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    let url = printing_url(&db, &id, "normal", 0).unwrap().unwrap();
    assert!(
        url.starts_with("https://cards.scryfall.io/normal/front/"),
        "{url}"
    );
    assert!(url.ends_with(&format!("{id}.jpg?{version}")), "{url}");
    assert_eq!(printing_url(&db, &id, "normal", 1).unwrap(), None);
    assert_eq!(printing_url(&db, "no-such-id", "normal", 0).unwrap(), None);
    // A double-faced printing has a back.
    let dfc: String = one(
        &db,
        "SELECT p.scryfall_id FROM printings p JOIN cards c ON c.id = p.card_id
         WHERE c.layout = 'transform' AND p.image_sides = 'front,back' LIMIT 1",
        [],
    );
    let back = printing_url(&db, &dfc, "large", 1).unwrap().unwrap();
    assert!(back.contains("/large/back/"), "{back}");
    // Printings whose URLs did not fit the template are stored in full.
    let full: Option<String> = db
        .conn()
        .query_row(
            "SELECT scryfall_id FROM printings WHERE image_uris IS NOT NULL LIMIT 1",
            [],
            |r| r.get(0),
        )
        .ok();
    if let Some(id) = full {
        assert!(printing_url(&db, &id, "normal", 0).unwrap().is_some());
    }

    let w = symbol_url(&db, "{W}").unwrap().unwrap();
    assert!(w.starts_with("https://svgs.scryfall.io/"), "{w}");
    assert_eq!(symbol_url(&db, "{NOPE}").unwrap(), None);
    let set: String = one(&db, "SELECT set_code FROM printings LIMIT 1", []);
    assert!(set_icon_url(&db, &set).unwrap().is_some());
}

#[test]
fn cards_are_tagged_at_ingest() {
    let tmp = tempfile::tempdir().unwrap();
    let store = CardStore::new(tmp.path()).unwrap();
    ingest_fixture(&store);
    let db = open(&store);
    let tags = |name: &str| {
        let id: String = one(&db, "SELECT oracle_id FROM cards WHERE name = ?1", [name]);
        db.card_tags(&id).unwrap()
    };
    let has = |name: &str, tag: &str| tags(name).iter().any(|t| t == tag);
    assert!(has("Sol Ring", "ramp"));
    assert!(has("Sol Ring", "artifact"));
    assert!(has("Viscera Seer", "sacrifice_outlet"));
    assert!(has("Thrasios, Triton Hero", "ramp"));
    assert!(has("Thrasios, Triton Hero", "card_draw"));
    assert!(has("Thrasios, Triton Hero", "type:merfolk"));
    assert!(has("Krenko, Mob Boss", "tribal:goblin"));
    assert!(has("Krenko, Mob Boss", "makes_tokens"));
    assert!(has("Blood Artist", "death_matters"));
    assert!(has("Cyclonic Rift", "board_wipe"));
    assert!(has("Counterspell", "counterspell"));
    assert!(!has("Lightning Bolt", "ramp"));
    // The rules used are recorded, so a changed rule set is noticed.
    assert_eq!(
        db.meta("tag_rules").unwrap().as_deref(),
        Some(grimoire_synergy::fingerprint(grimoire_synergy::BUNDLED_RULES).as_str())
    );
}

#[test]
fn cards_by_tag_respect_identity_and_format() {
    use grimoire_core::Format;
    let tmp = tempfile::tempdir().unwrap();
    let store = CardStore::new(tmp.path()).unwrap();
    ingest_fixture(&store);
    let db = open(&store);
    let ramp = ["ramp".to_owned()];
    let names = |identity, format| -> Vec<String> {
        db.tagged_cards(&ramp, identity, format)
            .unwrap()
            .into_iter()
            .map(|c| c.name)
            .collect()
    };
    let all = names(None, None);
    assert!(all.contains(&"Sol Ring".to_owned()));
    assert!(all.contains(&"Cultivate".to_owned()));
    // Colorless only: Sol Ring stays, the green Cultivate goes.
    let colorless = names(Some(ColorSet::COLORLESS), Some(Format::Commander));
    assert!(colorless.contains(&"Sol Ring".to_owned()));
    assert!(!colorless.contains(&"Cultivate".to_owned()));
    let found = db.tagged_cards(&ramp, None, None).unwrap();
    let sol = found.iter().find(|c| c.name == "Sol Ring").unwrap();
    assert!(sol.tags.contains(&"artifact".to_owned()));
    assert!(sol.edhrec_rank.is_some());
    let by_card = db.tags_for([sol.oracle_id.as_str()]).unwrap();
    assert_eq!(by_card[&sol.oracle_id], sol.tags);
}

#[test]
fn finish_prices_pick_the_finish_column() {
    use grimoire_core::library::Finish;
    let tmp = tempfile::tempdir().unwrap();
    let store = CardStore::new(tmp.path()).unwrap();
    ingest_fixture(&store);
    let db = open(&store);
    // A printing with both a nonfoil and a foil price.
    let (oracle, id, usd, foil): (String, String, f64, f64) = db
        .conn()
        .query_row(
            "SELECT c.oracle_id, p.scryfall_id, p.price_usd, p.price_usd_foil
             FROM printings p JOIN cards c ON c.id = p.card_id
             WHERE p.price_usd IS NOT NULL AND p.price_usd_foil IS NOT NULL
               AND p.price_usd <> p.price_usd_foil LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    let price = |f| db.finish_price(&oracle, Some(&id), f).unwrap();
    assert_eq!(price(Finish::Nonfoil), Some(usd));
    assert_eq!(price(Finish::Foil), Some(foil));
    // No etched price: falls back to the nonfoil one.
    let etched: Option<f64> = one(
        &db,
        "SELECT price_usd_etched FROM printings WHERE scryfall_id = ?1",
        [&id],
    );
    if etched.is_none() {
        assert_eq!(price(Finish::Etched), Some(usd));
    }
    // Any printing: the default printing's price.
    assert!(
        db.finish_price(&oracle, None, Finish::Nonfoil)
            .unwrap()
            .is_some()
    );
    assert_eq!(
        db.finish_price("no-such-card", None, Finish::Foil).unwrap(),
        None
    );
}
