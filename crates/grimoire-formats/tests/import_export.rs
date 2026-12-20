//! Every format over the fixture card data: the decklist fixtures import as
//! expected (IO-01..08), and import → export → import gives the same deck
//! (IO-10, M4 exit).
#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use grimoire_core::CancelFlag;
use grimoire_core::deck::{Deck, DeckFormat, Entry, Zone};
use grimoire_db::{CardDb, CardStore};
use grimoire_formats::{
    ListFormat, MatchKind, ResolvedList, build_entries, detect, parse_list, prepare_export,
    resolve_list, write_list,
};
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

fn import_text(db: &CardDb, text: &str) -> ResolvedList {
    let format = detect(text);
    resolve_list(db, parse_list(text, format, None).unwrap()).unwrap()
}

fn import_file(db: &CardDb, name: &str) -> ResolvedList {
    let text = std::fs::read_to_string(fixture(&format!("decklists/{name}"))).unwrap();
    import_text(db, &text)
}

/// Card counts per zone, by card name.
fn zones(list: &ResolvedList) -> BTreeMap<Zone, BTreeMap<String, u32>> {
    let mut out: BTreeMap<Zone, BTreeMap<String, u32>> = BTreeMap::new();
    for e in build_entries(list, &HashMap::new()) {
        *out.entry(e.zone)
            .or_default()
            .entry(e.name.clone())
            .or_default() += e.quantity;
    }
    out
}

fn total(list: &ResolvedList, zone: Zone) -> u32 {
    zones(list)
        .get(&zone)
        .map_or(0, |cards| cards.values().sum())
}

fn names(list: &ResolvedList, zone: Zone) -> Vec<String> {
    zones(list)
        .get(&zone)
        .map(|cards| cards.keys().cloned().collect())
        .unwrap_or_default()
}

fn assert_all_matched(list: &ResolvedList) {
    let missing: Vec<_> = list
        .lines
        .iter()
        .filter(|l| l.found.is_none())
        .map(|l| &l.line.text)
        .collect();
    assert!(missing.is_empty(), "unmatched: {missing:?}");
}

const PARTNERS: [&str; 2] = ["Thrasios, Triton Hero", "Tymna the Weaver"];

#[test]
fn detects_every_fixture() {
    let cases = [
        ("arena-companion.txt", ListFormat::Arena),
        ("mtgo-commander.txt", ListFormat::PlainText),
        ("mtgo-modern.dek", ListFormat::MtgoDek),
        ("moxfield-commander.txt", ListFormat::PlainText),
        ("moxfield.csv", ListFormat::Csv),
        ("archidekt-commander.txt", ListFormat::Archidekt),
        ("archidekt.csv", ListFormat::Csv),
        ("generic.csv", ListFormat::Csv),
        ("grimoire.json", ListFormat::GrimoireJson),
    ];
    for (file, want) in cases {
        let text = std::fs::read_to_string(fixture(&format!("decklists/{file}"))).unwrap();
        assert_eq!(detect(&text), want, "{file}");
        assert!(grimoire_formats::looks_like_list(&text), "{file}");
    }
}

#[test]
fn arena_list() {
    let list = import_file(&db(), "arena-companion.txt");
    assert_all_matched(&list);
    assert_eq!(list.name.as_deref(), Some("Gruul Elves"));
    assert_eq!(names(&list, Zone::Companion), ["Jegantha, the Wellspring"]);
    assert_eq!(total(&list, Zone::Main), 60);
    // Arena lists the companion in the sideboard as well.
    assert_eq!(total(&list, Zone::Sideboard), 6);
    let giant = list
        .lines
        .iter()
        .find(|l| l.line.name == "Bonecrusher Giant")
        .unwrap();
    assert_eq!(
        giant.found.as_ref().unwrap().name,
        "Bonecrusher Giant // Stomp"
    );
    assert!(giant.printing_id.is_some());
    assert!(list.deck_format_guessed);
    assert!(
        !list.lines.iter().any(|l| l.needs_review()),
        "every printing belongs to its card"
    );
}

#[test]
fn mtgo_commander_text() {
    let list = import_file(&db(), "mtgo-commander.txt");
    assert_all_matched(&list);
    assert!(list.commanders_guessed);
    assert!(!list.sideboard_guessed);
    assert_eq!(names(&list, Zone::Commander), PARTNERS);
    assert_eq!(total(&list, Zone::Main), 98);
    assert_eq!(list.deck_format, DeckFormat::Commander);
}

#[test]
fn mtgo_dek() {
    let list = import_file(&db(), "mtgo-modern.dek");
    assert_all_matched(&list);
    assert_eq!(total(&list, Zone::Main), 60);
    assert_eq!(total(&list, Zone::Sideboard), 15);
    // Known only by its CatID.
    let fow = list.lines.iter().find(|l| l.line.name.is_empty()).unwrap();
    let found = fow.found.as_ref().unwrap();
    assert_eq!(
        (found.name.as_str(), found.how),
        ("Force of Will", MatchKind::ById)
    );
    assert!(names(&list, Zone::Sideboard).contains(&"Fire // Ice".to_owned()));
    assert!(
        names(&list, Zone::Main).contains(&"Delver of Secrets // Insectile Aberration".to_owned())
    );
}

#[test]
fn moxfield_text() {
    let list = import_file(&db(), "moxfield-commander.txt");
    assert_all_matched(&list);
    assert!(
        list.commanders_guessed,
        "commanders come first, before a blank line"
    );
    assert_eq!(names(&list, Zone::Commander), PARTNERS);
    assert_eq!(total(&list, Zone::Main), 98);
    assert_eq!(names(&list, Zone::Sideboard), ["Lightning Bolt"]);
    let sol = list
        .lines
        .iter()
        .find(|l| l.line.name == "Sol Ring")
        .unwrap();
    assert!(sol.printing_id.is_some());
    assert!(list.lines.iter().filter(|l| l.line.foil).count() == 2);
}

#[test]
fn moxfield_csv() {
    let list = import_file(&db(), "moxfield.csv");
    assert_all_matched(&list);
    assert_eq!(total(&list, Zone::Main), 60);
    let entries = build_entries(&list, &HashMap::new());
    let bolt = entries.iter().find(|e| e.name == "Lightning Bolt").unwrap();
    assert_eq!(bolt.tags, ["Burn"]);
    assert!(bolt.printing_id.is_some());
    assert!(list.lines.iter().any(|l| l.line.foil));
}

#[test]
fn archidekt_text_and_csv() {
    let db = db();
    for file in ["archidekt-commander.txt", "archidekt.csv"] {
        let list = import_file(&db, file);
        assert_all_matched(&list);
        assert_eq!(names(&list, Zone::Commander), PARTNERS, "{file}");
        assert_eq!(total(&list, Zone::Main), 98, "{file}");
        assert!(!list.commanders_guessed, "{file}: categories say so");
        assert_eq!(list.deck_format, DeckFormat::Commander, "{file}");
        let entries = build_entries(&list, &HashMap::new());
        let deluge = entries.iter().find(|e| e.name == "Toxic Deluge").unwrap();
        assert_eq!(deluge.tags, ["Removal"], "{file}");
        let island = entries.iter().find(|e| e.name == "Island").unwrap();
        assert_eq!(island.tags, ["Land"], "{file}");
    }
    let list = import_file(&db, "archidekt-commander.txt");
    assert_eq!(names(&list, Zone::Maybeboard), ["Lightning Bolt"]);
}

#[test]
fn generic_csv_with_loose_names_and_a_typo() {
    let list = import_file(&db(), "generic.csv");
    assert_all_matched(&list);
    let how = |name: &str| {
        list.lines
            .iter()
            .find(|l| l.line.name == name)
            .and_then(|l| l.found.as_ref())
            .map(|m| (m.name.clone(), m.how))
            .unwrap()
    };
    assert_eq!(how("lightning greaves").0, "Lightning Greaves");
    assert_eq!(
        how("Fire / Ice"),
        ("Fire // Ice".to_owned(), MatchKind::Loose)
    );
    assert_eq!(
        how("Lightnig Blot"),
        ("Lightning Bolt".to_owned(), MatchKind::Fuzzy)
    );
    let review: Vec<_> = list
        .lines
        .iter()
        .filter(|l| l.needs_review())
        .map(|l| l.line.name.as_str())
        .collect();
    assert_eq!(review, ["Lightnig Blot"]);
    let entries = build_entries(&list, &HashMap::new());
    let bolt = entries
        .iter()
        .find(|e| e.name == "Lightning Bolt" && e.zone == Zone::Main)
        .unwrap();
    assert_eq!(bolt.note, "Burn; face or creatures");
    assert_eq!(names(&list, Zone::Sideboard), ["Fire // Ice"]);
}

#[test]
fn grimoire_json() {
    let list = import_file(&db(), "grimoire.json");
    assert_all_matched(&list);
    assert!(!list.deck_format_guessed);
    assert_eq!(list.description.as_deref(), Some("Bears and **giants**."));
    assert_eq!(
        names(&list, Zone::Commander),
        ["Raised by Giants", "Wilson, Refined Grizzly"]
    );
    let entries = build_entries(&list, &HashMap::new());
    let sol = entries.iter().find(|e| e.name == "Sol Ring").unwrap();
    assert_eq!(
        sol.printing_id.as_deref(),
        Some("0afa0e33-4804-4b00-b625-c2d6b61090fc")
    );
    assert_eq!(sol.tags, ["Ramp", "Artifact"]);
    assert_eq!(sol.note, "Always keep.");
    assert_eq!(names(&list, Zone::Maybeboard), ["Beast Within"]);
}

#[test]
fn unknown_cards_and_bad_lines_are_kept() {
    let list = import_text(
        &db(),
        "4 Lightning Bolt\n1 Totally Made Up Card\n0 Forest\n2 Lightning Bolt (SLD) 999\n",
    );
    let unknown = list
        .lines
        .iter()
        .find(|l| l.line.name == "Totally Made Up Card")
        .unwrap();
    assert!(unknown.found.is_none() && unknown.needs_review());
    assert_eq!(list.issues.len(), 1, "the 0 count line");
    let bad_printing = list.lines.iter().find(|l| l.line.line_no == 4).unwrap();
    assert!(bad_printing.printing_ignored && bad_printing.needs_review());
}

// ---- round trips (IO-10) ----

fn card(db: &CardDb, name: &str) -> (String, String) {
    let c = db.find_card_by_name(name).unwrap().unwrap();
    (c.oracle_id, c.name)
}

fn entry(db: &CardDb, zone: Zone, name: &str, quantity: u32) -> Entry {
    let (id, full) = card(db, name);
    Entry::new(zone, &id, &full, quantity)
}

fn commander_deck(db: &CardDb) -> Deck {
    let mut deck = import_deck(db, "mtgo-commander.txt", "Partners", DeckFormat::Commander);
    deck.description = "Thrasios and *Tymna*.".into();
    for e in &mut deck.entries {
        if e.name == "Sol Ring" {
            e.printing_id = db
                .printing_by_number("khc", "104")
                .unwrap()
                .map(|p| p.printing_id);
            e.tags = vec!["Ramp".into(), "Artifact".into()];
            e.note = "Turn one, ideally.\n\nOr later.".into();
        }
    }
    deck.entries
        .push(entry(db, Zone::Maybeboard, "Fire // Ice", 1));
    deck
}

fn constructed_deck(db: &CardDb) -> Deck {
    let mut deck = Deck::new("Gruul, \"quoted\" & <odd>", DeckFormat::Modern);
    deck.entries = vec![
        entry(db, Zone::Companion, "Jegantha, the Wellspring", 1),
        entry(db, Zone::Main, "Lightning Bolt", 4),
        entry(db, Zone::Main, "Bonecrusher Giant", 4),
        entry(db, Zone::Main, "Delver of Secrets", 4),
        entry(db, Zone::Main, "Ashnod's Altar", 1),
        entry(db, Zone::Main, "Forest", 47),
        entry(db, Zone::Sideboard, "Fire // Ice", 2),
        entry(db, Zone::Sideboard, "Wear // Tear", 3),
        entry(db, Zone::Maybeboard, "Llanowar Elves", 4),
    ];
    deck.entries[1].printing_id = db
        .printing_by_number("fdc", "163")
        .unwrap()
        .map(|p| p.printing_id);
    deck.entries[1].tags = vec!["Burn".into()];
    deck
}

fn import_deck(db: &CardDb, file: &str, name: &str, format: DeckFormat) -> Deck {
    let list = import_file(db, file);
    let mut deck = Deck::new(name, format);
    deck.entries = build_entries(&list, &HashMap::new());
    deck
}

/// What a format can carry, for comparing a deck before and after.
#[derive(Clone, Copy)]
struct Carries {
    printing: bool,
    tags_and_notes: bool,
    maybeboard: bool,
    /// MTGO keeps the companion in the sideboard.
    companion_zone: bool,
}

type Key = (Zone, String, u32, Option<String>, Vec<String>, String);

fn comparable(deck: &Deck, c: Carries) -> Vec<Key> {
    let mut out: Vec<Key> = deck
        .entries
        .iter()
        .filter(|e| c.maybeboard || e.zone != Zone::Maybeboard)
        .map(|e| {
            let zone = if !c.companion_zone && e.zone == Zone::Companion {
                Zone::Sideboard
            } else {
                e.zone
            };
            (
                zone,
                e.oracle_id.clone(),
                e.quantity,
                e.printing_id.clone().filter(|_| c.printing),
                if c.tags_and_notes {
                    e.tags.clone()
                } else {
                    vec![]
                },
                if c.tags_and_notes {
                    e.note.clone()
                } else {
                    String::new()
                },
            )
        })
        .collect();
    out.sort();
    out
}

fn round_trip(db: &CardDb, deck: &Deck, format: ListFormat) -> (Deck, ResolvedList) {
    let export = prepare_export(
        db,
        deck,
        Some("2026-12-19".into()),
        "2026-12-21T10:00:00Z".into(),
    )
    .unwrap();
    let text = write_list(&export, format).unwrap();
    let read_as = detect(&text);
    let expected = match format {
        ListFormat::MtgoText => ListFormat::PlainText,
        f => f,
    };
    assert_eq!(read_as, expected, "{format:?} detects as itself:\n{text}");
    let list = resolve_list(db, parse_list(&text, read_as, None).unwrap()).unwrap();
    assert!(
        list.lines.iter().all(|l| !l.needs_review()) && list.issues.is_empty(),
        "{format:?} re-imports cleanly:\n{text}"
    );
    let mut back = Deck::new(list.name.as_deref().unwrap_or(""), list.deck_format);
    back.description = list.description.clone().unwrap_or_default();
    back.entries = build_entries(&list, &HashMap::new());
    (back, list)
}

#[test]
fn every_format_round_trips() {
    let db = db();
    let all = Carries {
        printing: true,
        tags_and_notes: true,
        maybeboard: true,
        companion_zone: true,
    };
    let cases = [
        (ListFormat::GrimoireJson, all),
        (ListFormat::Csv, all),
        (
            ListFormat::PlainText,
            Carries {
                tags_and_notes: false,
                ..all
            },
        ),
        (
            ListFormat::Arena,
            Carries {
                tags_and_notes: false,
                maybeboard: false,
                ..all
            },
        ),
        (
            ListFormat::MtgoText,
            Carries {
                printing: false,
                tags_and_notes: false,
                maybeboard: false,
                companion_zone: false,
            },
        ),
        (
            ListFormat::MtgoDek,
            Carries {
                printing: false,
                tags_and_notes: false,
                maybeboard: false,
                companion_zone: false,
            },
        ),
    ];
    for deck in [commander_deck(&db), constructed_deck(&db)] {
        for (format, carries) in cases {
            let (back, list) = round_trip(&db, &deck, format);
            assert_eq!(
                comparable(&back, carries),
                comparable(&deck, carries),
                "{format:?} round trip of {}",
                deck.name
            );
            // Names travel in the formats that have a place for them.
            if !matches!(
                format,
                ListFormat::MtgoText | ListFormat::MtgoDek | ListFormat::Csv
            ) {
                assert_eq!(back.name, deck.name, "{format:?}");
            }
            if format == ListFormat::GrimoireJson {
                assert_eq!(back.description, deck.description);
                assert_eq!(back.format, deck.format);
                assert!(!list.deck_format_guessed);
            }
            if deck.format == DeckFormat::Commander {
                assert_eq!(back.format, DeckFormat::Commander, "{format:?}");
            }
        }
    }
}
