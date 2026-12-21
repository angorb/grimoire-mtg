//! Library files over the fixture card data (LIB-07): each tool's export
//! reads as the same library, and writing then reading gives it back.
#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use grimoire_core::CancelFlag;
use grimoire_core::library::{Condition, CopyKind, Finish, LibraryItem};
use grimoire_db::{CardDb, CardStore};
use grimoire_formats::collection::{
    CollectionFormat, CollectionRow, FileStamp, build_library_items, write_collection,
};
use grimoire_formats::{detect, parse_list, resolve_list};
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

fn read(db: &CardDb, text: &str) -> Vec<LibraryItem> {
    let list = resolve_list(db, parse_list(text, detect(text), None).unwrap()).unwrap();
    assert!(list.issues.is_empty(), "{:?}", list.issues);
    let mut items = build_library_items(&list, &HashMap::new(), CopyKind::Real);
    items.sort_by(|a, b| a.name.cmp(&b.name));
    items
}

/// (name, copies, set, number, finish, condition, language, kind)
type Summary = (
    String,
    u32,
    String,
    String,
    Finish,
    Option<Condition>,
    String,
    CopyKind,
);

fn summary(db: &CardDb, items: &[LibraryItem]) -> Vec<Summary> {
    items
        .iter()
        .map(|i| {
            let printing = i
                .printing_id
                .as_deref()
                .and_then(|id| db.printing_by_id(id).unwrap());
            (
                i.name.clone(),
                i.quantity,
                printing
                    .as_ref()
                    .map(|p| p.set_code.clone())
                    .unwrap_or_default(),
                printing
                    .as_ref()
                    .map(|p| p.collector_number.clone())
                    .unwrap_or_default(),
                i.finish,
                i.condition,
                i.language.clone(),
                i.kind,
            )
        })
        .collect()
}

fn expected(with_proxy: bool) -> Vec<Summary> {
    let s = |name: &str, n, set: &str, cn: &str, f, c, lang: &str, k| {
        (
            name.to_owned(),
            n,
            set.to_owned(),
            cn.to_owned(),
            f,
            c,
            lang.to_owned(),
            k,
        )
    };
    let mut out = vec![
        s(
            "Counterspell",
            2,
            "dmr",
            "45",
            Finish::Nonfoil,
            Some(Condition::MP),
            "en",
            CopyKind::Real,
        ),
        s(
            "Lightning Bolt",
            4,
            "fdc",
            "163",
            Finish::Nonfoil,
            Some(Condition::NM),
            "en",
            CopyKind::Real,
        ),
        s(
            "Llanowar Elves",
            1,
            "m12",
            "182",
            Finish::Foil,
            Some(Condition::LP),
            "ja",
            CopyKind::Real,
        ),
    ];
    if with_proxy {
        out.push(s(
            "Sol Ring",
            1,
            "",
            "",
            Finish::Nonfoil,
            None,
            "en",
            CopyKind::Proxy,
        ));
    }
    out
}

fn read_fixture(db: &CardDb, name: &str) -> Vec<LibraryItem> {
    let text = std::fs::read_to_string(fixture(&format!("collections/{name}"))).unwrap();
    read(db, &text)
}

#[test]
fn each_tool_reads_as_the_same_library() {
    let db = db();
    for (file, with_proxy) in [
        ("moxfield.csv", true),
        ("archidekt.csv", false),
        ("manabox.csv", false),
        ("generic.csv", true),
    ] {
        let mut got = summary(&db, &read_fixture(&db, file));
        // Moxfield always writes a condition; the proxy's is near mint.
        if file == "moxfield.csv" {
            for g in &mut got {
                if g.7 == CopyKind::Proxy {
                    g.5 = None;
                }
            }
        }
        assert_eq!(got, expected(with_proxy), "{file}");
    }
}

fn rows(db: &CardDb, items: &[LibraryItem]) -> Vec<CollectionRow> {
    items
        .iter()
        .map(|i| {
            let p = i
                .printing_id
                .as_deref()
                .and_then(|id| db.printing_by_id(id).unwrap());
            CollectionRow {
                item: i.clone(),
                set_code: p.as_ref().map(|p| p.set_code.clone()),
                set_name: p.as_ref().map(|p| p.set_name.clone()),
                collector_number: p.as_ref().map(|p| p.collector_number.clone()),
            }
        })
        .collect()
}

#[test]
fn written_files_read_back_the_same() {
    let db = db();
    let library = read_fixture(&db, "generic.csv");
    let rows = rows(&db, &library);
    for format in CollectionFormat::ALL {
        let out = write_collection(&rows, format, &FileStamp::default());
        let mut again = read(&db, &out.text);
        let mut want = library.clone();
        if !format.has_proxies() {
            want.retain(|i| i.kind == CopyKind::Real);
            assert_eq!(out.proxies_left_out, 1, "{format:?}");
        }
        let grimoire = matches!(
            format,
            CollectionFormat::Grimoire | CollectionFormat::GrimoireJson
        );
        // Tools that always write a condition give the proxy near mint.
        for i in &mut again {
            if i.kind == CopyKind::Proxy && !grimoire {
                i.condition = None;
            }
            // Only Grimoire's files keep notes.
            if !grimoire {
                i.note.clear();
            }
        }
        if !grimoire {
            for i in &mut want {
                i.note.clear();
            }
        }
        assert_eq!(again, want, "{format:?}\n{}", out.text);
    }
}
