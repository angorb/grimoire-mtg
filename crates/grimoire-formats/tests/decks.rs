//! Decks over the fixture card data: name lookup, quick-add lines, and
//! validation of real Commander and 60-card decks (DECK-04, DECK-07, M3 exit).
#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use grimoire_core::CancelFlag;
use grimoire_core::deck::{Deck, DeckFormat, DeckStats, Entry, ProblemCode, Zone, validate};
use grimoire_db::{CardDb, CardStore};
use grimoire_formats::{parse_line, resolve_line};
use grimoire_scryfall::ingest::{IngestFiles, IngestMeta, ingest_files};
use time::macros::datetime;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name)
}

struct World {
    _dir: tempfile::TempDir,
    store: CardStore,
}

fn world() -> &'static World {
    static WORLD: OnceLock<World> = OnceLock::new();
    WORLD.get_or_init(|| {
        let dir = tempfile::tempdir().unwrap();
        let store = CardStore::new(dir.path()).unwrap();
        ingest_files(
            &store,
            IngestFiles {
                cards: &fixture("bulk-sample.json"),
                rulings: None,
                sets: Some(&fixture("sets-sample.json")),
                symbols: None,
            },
            &IngestMeta {
                bulk_type: "default_cards".into(),
                updated_at: datetime!(2026-12-19 22:06:40 UTC),
                rulings_updated_at: None,
            },
            &mut |_| {},
            &CancelFlag::new(),
        )
        .unwrap();
        World { _dir: dir, store }
    })
}

fn db() -> CardDb {
    world().store.open_current().unwrap().unwrap()
}

fn name_of(db: &CardDb, typed: &str) -> Option<String> {
    db.find_card_by_name(typed).unwrap().map(|c| c.name)
}

#[test]
fn finds_cards_by_typed_name() {
    let db = db();
    assert_eq!(name_of(&db, "sol ring").as_deref(), Some("Sol Ring"));
    assert_eq!(
        name_of(&db, "Brazen Borrower").as_deref(),
        Some("Brazen Borrower // Petty Theft"),
        "front face name"
    );
    assert_eq!(
        name_of(&db, "petty theft").as_deref(),
        Some("Brazen Borrower // Petty Theft"),
        "any face name"
    );
    assert_eq!(
        name_of(&db, "Atraxa, Praetors Voice").as_deref(),
        Some("Atraxa, Praetors' Voice"),
        "loose match"
    );
    assert_eq!(name_of(&db, "Not A Real Card"), None);
}

#[test]
fn resolves_quick_add_lines() {
    let db = db();
    let r = resolve_line(&db, &parse_line("3 lightning bolt").unwrap()).unwrap();
    assert_eq!(
        (r.name.as_str(), r.count, r.printing_id),
        ("Lightning Bolt", 3, None)
    );

    let r = resolve_line(&db, &parse_line("1 Counterspell (DMR) 45").unwrap()).unwrap();
    assert_eq!(r.name, "Counterspell");
    assert!(r.printing_id.is_some(), "printing from (SET) number");

    // A printing of another card is ignored; the name wins.
    let r = resolve_line(&db, &parse_line("1 Lightning Bolt (DMR) 45").unwrap()).unwrap();
    assert_eq!((r.name.as_str(), r.printing_id), ("Lightning Bolt", None));

    let err = resolve_line(&db, &parse_line("2 Lightnig Blot").unwrap()).unwrap_err();
    assert_eq!(
        err.to_string(),
        "No card named \"Lightnig Blot\". Did you mean \"Lightning Bolt\"?"
    );
}

/// Builds a deck from lines like "1 Thrasios, Triton Hero *CMDR*".
fn build(db: &CardDb, format: DeckFormat, lines: &[&str]) -> Deck {
    let mut deck = Deck::new("Test", format);
    for text in lines {
        let r =
            resolve_line(db, &parse_line(text).unwrap()).unwrap_or_else(|e| panic!("{text}: {e}"));
        let mut e = Entry::new(r.zone.unwrap_or(Zone::Main), &r.oracle_id, &r.name, r.count);
        e.printing_id = r.printing_id;
        deck.entries.push(e);
    }
    deck
}

fn problems(db: &CardDb, deck: &Deck) -> Vec<ProblemCode> {
    let cards = db.card_facts(deck.oracle_ids()).unwrap();
    let mut codes: Vec<ProblemCode> = validate(deck, &cards).iter().map(|p| p.code).collect();
    codes.sort();
    codes
}

#[test]
fn commander_pairs_with_real_cards() {
    let db = db();
    let cases: [(&str, &str, &str, Vec<ProblemCode>); 6] = [
        (
            "Thrasios, Triton Hero",
            "Tymna the Weaver",
            "48 Island",
            vec![],
        ),
        (
            "Pir, Imaginative Rascal",
            "Toothy, Imaginary Friend",
            "48 Island",
            vec![],
        ),
        (
            "Wilson, Refined Grizzly",
            "Raised by Giants",
            "48 Forest",
            vec![],
        ),
        (
            "Wilson, Refined Grizzly",
            "Candlekeep Sage",
            "48 Island",
            vec![],
        ),
        (
            "Tymna the Weaver",
            "Raised by Giants",
            "48 Swamp",
            vec![ProblemCode::InvalidPair, ProblemCode::OutsideIdentity],
        ),
        (
            "Krenko, Mob Boss",
            "Kraum, Ludevic's Opus",
            "48 Mountain",
            vec![ProblemCode::InvalidPair],
        ),
    ];
    for (a, b, lands, want) in cases {
        let deck = build(
            &db,
            DeckFormat::Commander,
            &[
                &format!("1 {a} *CMDR*"),
                &format!("1 {b} *CMDR*"),
                "50 Forest",
                lands,
            ],
        );
        // Only the pairing is under test here; the lands may sit outside the identity.
        let cards = db.card_facts(deck.oracle_ids()).unwrap();
        let pair_codes: Vec<ProblemCode> = validate(&deck, &cards)
            .iter()
            .map(|p| p.code)
            .filter(|c| matches!(c, ProblemCode::InvalidPair | ProblemCode::NotACommander))
            .collect();
        let want_pair: Vec<ProblemCode> = want
            .iter()
            .copied()
            .filter(|c| matches!(c, ProblemCode::InvalidPair | ProblemCode::NotACommander))
            .collect();
        assert_eq!(pair_codes, want_pair, "{a} + {b}");
    }
}

#[test]
fn a_full_commander_deck_validates_clean_and_has_stats() {
    let db = db();
    let deck = build(
        &db,
        DeckFormat::Commander,
        &[
            "1 Thrasios, Triton Hero *CMDR*",
            "1 Tymna the Weaver *CMDR*",
            "1 Sol Ring",
            "1 Counterspell",
            "1 Kodama's Reach",
            "1 Command Tower",
            "1 Relentless Rats",
            "30 Island",
            "30 Forest",
            "33 Plains",
        ],
    );
    let cards = db.card_facts(deck.oracle_ids()).unwrap();
    let found = validate(&deck, &cards);
    assert!(found.is_empty(), "{found:#?}");

    let stats = DeckStats::compute(&deck, &cards, |_| Some(1.0));
    assert_eq!(stats.cards, 100);
    assert_eq!(stats.lands, 94);
    let blue = &stats.colors[1];
    assert!(blue.pips >= 3, "Counterspell UU + Thrasios U");
    assert!(blue.land_sources >= 31, "Islands and Command Tower");
    assert_eq!(blue.other_sources, 0, "Sol Ring makes only colorless");
}

#[test]
fn commander_identity_banned_and_singleton() {
    let db = db();
    let deck = build(
        &db,
        DeckFormat::Commander,
        &[
            "1 Krenko, Mob Boss *CMDR*",
            "1 Counterspell",
            "2 Sol Ring",
            "1 Golos, Tireless Pilgrim",
            "95 Mountain",
        ],
    );
    assert_eq!(
        problems(&db, &deck),
        vec![
            ProblemCode::TooManyCopies,
            ProblemCode::Banned,
            ProblemCode::OutsideIdentity,
        ]
    );
}

#[test]
fn colorless_commander_and_brawl_planeswalker() {
    let db = db();
    let kozilek = build(
        &db,
        DeckFormat::Commander,
        &[
            "1 Kozilek, Butcher of Truth *CMDR*",
            "1 Sol Ring",
            "98 Wastes",
        ],
    );
    assert_eq!(problems(&db, &kozilek), vec![]);

    let nissa = build(
        &db,
        DeckFormat::Brawl,
        &["1 Nissa, Who Shakes the World *CMDR*", "99 Forest"],
    );
    assert_eq!(problems(&db, &nissa), vec![]);
    let mut as_commander = nissa.clone();
    as_commander.format = DeckFormat::Commander;
    assert_eq!(
        problems(&db, &as_commander),
        vec![ProblemCode::NotACommander]
    );
}

#[test]
fn a_60_card_deck_validates() {
    let db = db();
    let ok = build(
        &db,
        DeckFormat::Modern,
        &[
            "4 Lightning Bolt",
            "20 Relentless Rats",
            "4 Counterspell",
            "16 Swamp",
            "16 Island",
            "SB: 7 Seven Dwarves",
            "SB: 4 Lightning Bolt",
        ],
    );
    assert_eq!(
        problems(&db, &ok),
        vec![ProblemCode::TooManyCopies],
        "8 Bolts"
    );

    let mut fixed = ok.clone();
    fixed
        .entries
        .retain(|e| !(e.zone == Zone::Sideboard && e.name == "Lightning Bolt"));
    assert_eq!(problems(&db, &fixed), vec![]);

    let mut bad = fixed.clone();
    bad.entries.push(Entry::new(
        Zone::Main,
        &db.find_card_by_name("Sol Ring").unwrap().unwrap().oracle_id,
        "Sol Ring",
        1,
    ));
    bad.entries.retain(|e| e.name != "Island");
    assert_eq!(
        problems(&db, &bad),
        vec![ProblemCode::TooFewCards, ProblemCode::NotLegal]
    );
}
