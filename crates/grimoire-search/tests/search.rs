//! Search over the fixture card database (SRCH-01..09). Commander-heavy.
#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use grimoire_core::{CancelFlag, ColorSet, Format};
use grimoire_db::{CardDb, CardStore};
use grimoire_scryfall::ingest::{IngestFiles, IngestMeta, ingest_files};
use grimoire_search::{
    DeckRestriction, FacetKind, ResultMode, SearchRequest, SearchResponse, Searcher, SortKey,
    toggle,
};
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

/// One fixture database for the whole file (ingest takes ~0.3 s).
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

fn open() -> (CardDb, Searcher) {
    let db = world().store.open_current().unwrap().unwrap();
    let searcher = Searcher::load(&db).unwrap();
    (db, searcher)
}

fn run(req: SearchRequest) -> SearchResponse {
    let (db, s) = open();
    s.search(&db, &req).unwrap()
}

fn req(q: &str) -> SearchRequest {
    SearchRequest {
        query: q.into(),
        sort: SortKey::Name,
        limit: 500,
        ..Default::default()
    }
}

/// Card names matching `q`, sorted by name.
fn names(q: &str) -> Vec<String> {
    let r = run(req(q));
    assert!(r.problems.is_empty(), "{q}: {:?}", r.problems);
    r.items.into_iter().map(|i| i.name).collect()
}

fn has(q: &str, name: &str) -> bool {
    names(q).iter().any(|n| n == name)
}

#[track_caller]
fn assert_has(q: &str, expected: &[&str]) {
    let got = names(q);
    for e in expected {
        assert!(got.iter().any(|n| n == e), "{q}: missing {e}; got {got:?}");
    }
}

#[track_caller]
fn assert_lacks(q: &str, unexpected: &[&str]) {
    let got = names(q);
    for e in unexpected {
        assert!(!got.iter().any(|n| n == e), "{q}: unexpected {e}");
    }
}

#[track_caller]
fn assert_exactly(q: &str, expected: &[&str]) {
    let mut want: Vec<String> = expected.iter().map(|s| s.to_string()).collect();
    want.sort_by_key(|s| s.to_lowercase());
    assert_eq!(names(q), want, "{q}");
}

#[test]
fn plain_words_match_name_type_and_text() {
    assert_has("bolt", &["Lightning Bolt"]);
    assert_has("lightning", &["Lightning Bolt", "Lightning Greaves"]);
    // Prefix on the last word.
    assert_has("sol ri", &["Sol Ring"]);
    // Type line and Oracle text too (SRCH-01).
    assert_has("vampire", &["Blood Artist", "Edgar Markov", "Viscera Seer"]);
    assert_has("treasure", &["Dockside Extortionist", "Smothering Tithe"]);
    // Diacritics and case do not matter.
    assert_has("SOL RING", &["Sol Ring"]);
    // Quoted phrase.
    assert_has("\"lightning bolt\"", &["Lightning Bolt"]);
    assert_lacks("\"lightning bolt\"", &["Lightning Greaves"]);
}

#[test]
fn relevance_puts_name_matches_first() {
    let r = run(SearchRequest {
        query: "ring".into(),
        sort: SortKey::Relevance,
        limit: 5,
        ..Default::default()
    });
    assert_eq!(
        r.items[0].name,
        "Sol Ring",
        "{:?}",
        r.items.iter().map(|i| &i.name).collect::<Vec<_>>()
    );
}

#[test]
fn type_and_oracle() {
    assert_has(
        "t:legendary t:creature",
        &["Thrasios, Triton Hero", "Atraxa, Praetors' Voice"],
    );
    assert_lacks("t:legendary t:creature", &["Sol Ring", "Llanowar Elves"]);
    assert_has("t:elf", &["Llanowar Elves"]);
    assert_has("t:background", &["Candlekeep Sage", "Raised by Giants"]);
    assert_has("o:\"draw a card\"", &["Rhystic Study"]);
    assert_has("o:dies t:vampire", &["Blood Artist"]);
    // `~` is the card's own name.
    assert_has("o:\"~ deals 3 damage\"", &["Lightning Bolt"]);
    assert_lacks("o:\"~ deals 3 damage\"", &["Fireball"]);
    // DFC text lives on faces.
    assert_has(
        "o:transform",
        &["Delver of Secrets // Insectile Aberration"],
    );
}

#[test]
fn colors_and_identity() {
    assert_exactly("c=gu t:legendary t:creature", &["Thrasios, Triton Hero"]);
    assert_has(
        "c:g t:creature",
        &["Llanowar Elves", "Thrasios, Triton Hero"],
    );
    assert_lacks("c:g t:creature", &["Hedron Crab"]);
    // id: means "fits in this identity" (Commander deck building).
    assert_has(
        "id:simic",
        &[
            "Thrasios, Triton Hero",
            "Llanowar Elves",
            "Hedron Crab",
            "Sol Ring",
        ],
    );
    assert_lacks("id:simic", &["Atraxa, Praetors' Voice", "Lightning Bolt"]);
    assert_has("id>=wubg", &["Atraxa, Praetors' Voice", "The Ur-Dragon"]);
    assert_has("c:c t:artifact", &["Sol Ring", "Mana Crypt"]);
    assert_lacks("c:c", &["Lightning Bolt"]);
    assert_has("c:m", &["Atraxa, Praetors' Voice", "Kitchen Finks"]);
    assert_lacks("c:m", &["Lightning Bolt", "Sol Ring"]);
    assert_has("id:c t:land", &["Command Tower", "Reliquary Tower"]);
    assert_has("c<g t:creature", &["Labro Bot"]);
}

#[test]
fn numbers() {
    assert_has(
        "mv=0 t:artifact",
        &["Mana Crypt", "Black Lotus", "Jeweled Lotus"],
    );
    assert_lacks("mv=0 t:artifact", &["Sol Ring"]);
    assert_has(
        "cmc>=9",
        &["Blasphemous Act", "Kozilek, Butcher of Truth", "Gleemax"],
    );
    assert_has("pow>=5 t:creature c:g", &["Craterhoof Behemoth"]);
    // `*` power is not a number: neither pow>=0 nor -pow>=0 excludes it wrongly.
    assert_lacks("pow>=0", &["Tarmogoyf"]);
    assert_has("loy>=5", &["Nissa, Who Shakes the World"]);
    assert_has(
        "pow>tou t:creature",
        &["Bonecrusher Giant // Stomp", "Hullbreacher"],
    );
    assert_lacks("pow>tou t:creature", &["Thrasios, Triton Hero"]);
    assert_has("mv=0.5", &["Little Girl"]);
}

#[test]
fn mana_costs() {
    assert_has("m:{G}{G}{G}", &["Craterhoof Behemoth"]);
    assert_lacks("m:{G}{G}{G}", &["Avenger of Zendikar"]);
    assert_has("m:GG", &["Avenger of Zendikar", "Craterhoof Behemoth"]);
    assert_exactly("m=GU", &["Thrasios, Triton Hero"]);
    assert_has("m:{W/B}", &["Lurrus of the Dream-Den"]);
    assert_has("m:{B/W}", &["Lurrus of the Dream-Den"]);
    assert_has("m:{G/P}", &["Birthing Pod"]);
    assert_has("m:X t:sorcery", &["Fireball"]);
}

#[test]
fn printing_level_terms() {
    // Sol Ring has several printings; a set filter keeps the card once.
    let sol = run(req("\"sol ring\""));
    assert_eq!(sol.items.len(), 1);
    assert!(sol.items[0].matching_printings >= 2);
    let set = sol.items[0].set_code.clone();
    let in_set = run(req(&format!("\"sol ring\" s:{set}")));
    assert_eq!(in_set.items.len(), 1);
    assert_eq!(in_set.items[0].set_code, set);
    assert_has("r:mythic", &["Craterhoof Behemoth"]);
    assert_has("r>=rare t:land", &["Gaea's Cradle"]);
    assert_has("a:guay", &["Little Girl"]);
    assert_lacks("a:guay", &["Sol Ring"]);
}

#[test]
fn prints_mode_lists_every_printing() {
    let cards = run(req("\"sol ring\""));
    let prints = run(SearchRequest {
        mode: ResultMode::Prints,
        ..req("\"sol ring\"")
    });
    assert_eq!(prints.card_total, 1);
    assert_eq!(prints.total, cards.items[0].matching_printings);
    assert!(prints.items.iter().all(|i| i.name == "Sol Ring"));
    let ids: std::collections::HashSet<_> = prints.items.iter().map(|i| &i.printing_id).collect();
    assert_eq!(ids.len(), prints.items.len());
}

#[test]
fn legality_keywords_is() {
    assert_lacks(
        "f:commander",
        &["Mana Crypt", "Jeweled Lotus", "Dockside Extortionist"],
    );
    assert_has("f:commander", &["Sol Ring", "Thrasios, Triton Hero"]);
    assert_has("banned:commander", &["Mana Crypt", "Jeweled Lotus"]);
    assert_has("f:vintage", &["Ancestral Recall"]); // restricted counts as playable
    assert_has(
        "kw:partner",
        &[
            "Thrasios, Triton Hero",
            "Tymna the Weaver",
            "Kraum, Ludevic's Opus",
        ],
    );
    assert_has("kw:flying t:creature", &["Birds of Paradise"]);
    assert_has(
        "is:commander",
        &["Thrasios, Triton Hero", "Atraxa, Praetors' Voice"],
    );
    assert_lacks(
        "is:commander",
        &["Raised by Giants", "Candlekeep Sage", "Sol Ring"],
    );
    assert_has(
        "is:partner",
        &["Thrasios, Triton Hero", "Pir, Imaginative Rascal"],
    );
    assert_has("is:background", &["Raised by Giants"]);
    assert_has(
        "is:companion",
        &["Lurrus of the Dream-Den", "Jegantha, the Wellspring"],
    );
    assert_has("is:gamechanger", &["Rhystic Study"]);
    assert_has("is:split", &["Fire // Ice"]);
    assert_has("is:mdfc", &["Valakut Awakening // Valakut Stoneforge"]);
    assert_has(
        "is:transform",
        &["Delver of Secrets // Insectile Aberration"],
    );
    assert_has(
        "is:dfc",
        &[
            "Valakut Awakening // Valakut Stoneforge",
            "Delver of Secrets // Insectile Aberration",
        ],
    );
    assert_has("is:adventure", &["Bonecrusher Giant // Stomp"]);
    assert_has("is:flip", &["Akki Lavarunner // Tok-Tok, Volcano Born"]);
    assert_has("is:meld", &["Bruna, the Fading Light"]);
    assert_has("is:reserved", &["Gaea's Cradle"]);
}

#[test]
fn price() {
    let cheap = names("usd<1");
    let pricey = names("usd>=50");
    assert!(!cheap.is_empty() && !pricey.is_empty());
    assert!(pricey.iter().any(|n| n == "Black Lotus"));
    assert!(!cheap.iter().any(|n| n == "Black Lotus"));
}

#[test]
fn boolean_logic() {
    assert_has("t:elf or t:goblin", &["Llanowar Elves", "Krenko, Mob Boss"]);
    assert_exactly(
        "(t:elf or t:merfolk) t:legendary",
        &["Thrasios, Triton Hero"],
    );
    assert_lacks("t:creature -c:g", &["Llanowar Elves"]);
    assert_has("t:creature -c:g", &["Blood Artist"]);
    assert_has(
        "-(c:g or c:u) t:legendary t:creature",
        &["Krenko, Mob Boss"],
    );
    assert_lacks(
        "-(c:g or c:u) t:legendary t:creature",
        &["Thrasios, Triton Hero"],
    );
}

#[test]
fn extras_are_hidden_unless_asked_for() {
    let all = names("");
    assert!(all.iter().all(|n| n != "Airbending"), "helper cards");
    assert!(!all.is_empty());
    let tokens = names("is:token");
    assert!(!tokens.is_empty());
    assert!(has("t:token", tokens[0].as_str()) || !names("t:token").is_empty());
}

#[test]
fn errors_instead_of_empty_results() {
    for q in [
        "foo:bar",
        "c:purple",
        "t:elf (",
        "mv:",
        "s:notaset",
        "is:blue",
    ] {
        let r = run(req(q));
        assert!(!r.problems.is_empty(), "{q}");
        assert!(r.items.is_empty());
    }
    let r = run(req("t:elf s:zzz"));
    assert_eq!(r.problems.len(), 1);
    assert!(r.problems[0].message.contains("zzz"));
    assert_eq!((r.problems[0].start, r.problems[0].end), (8, 11));
}

#[test]
fn sorting() {
    let by = |sort, descending| -> Vec<SearchResponse> {
        vec![run(SearchRequest {
            query: "t:legendary t:creature".into(),
            sort,
            descending,
            limit: 500,
            ..Default::default()
        })]
    };
    let mv = &by(SortKey::ManaValue, false)[0].items;
    assert!(mv.windows(2).all(|w| w[0].cmc <= w[1].cmc));
    let mv_desc = &by(SortKey::ManaValue, true)[0].items;
    assert!(mv_desc.windows(2).all(|w| w[0].cmc >= w[1].cmc));
    let name = &by(SortKey::Name, false)[0].items;
    assert!(
        name.windows(2)
            .all(|w| w[0].name.to_lowercase() <= w[1].name.to_lowercase())
    );
    let price = &by(SortKey::Price, false)[0].items;
    let priced: Vec<f64> = price.iter().filter_map(|i| i.price_usd).collect();
    assert!(!priced.is_empty());
    // Items without a price come last.
    let first_none = price.iter().position(|i| i.price_usd.is_none());
    if let Some(i) = first_none {
        assert!(price[i..].iter().all(|x| x.price_usd.is_none()));
    }
    let pop = &by(SortKey::Popularity, false)[0].items;
    assert!(!pop.is_empty());
}

#[test]
fn paging_uses_the_same_order() {
    let (db, s) = open();
    let full = s.search(&db, &req("t:creature")).unwrap();
    let page = |offset| {
        s.search(
            &db,
            &SearchRequest {
                offset,
                limit: 10,
                ..req("t:creature")
            },
        )
        .unwrap()
    };
    let p1 = page(0);
    let p2 = page(10);
    assert_eq!(p1.total, full.total);
    assert_eq!(p2.offset, 10);
    let joined: Vec<_> = p1.items.iter().chain(&p2.items).map(|i| &i.name).collect();
    let expected: Vec<_> = full.items.iter().take(20).map(|i| &i.name).collect();
    assert_eq!(joined, expected);
    let past_end = page(100_000);
    assert!(past_end.items.is_empty());
}

#[test]
fn deck_restriction() {
    let r = run(SearchRequest {
        restrict: Some(DeckRestriction {
            format: Some(Format::Commander),
            identity: Some("GU".parse::<ColorSet>().unwrap()),
        }),
        ..req("t:creature")
    });
    let got: Vec<_> = r.items.iter().map(|i| i.name.as_str()).collect();
    assert!(got.contains(&"Thrasios, Triton Hero"));
    assert!(got.contains(&"Llanowar Elves"));
    assert!(!got.contains(&"Krenko, Mob Boss"));
    assert!(!got.contains(&"Dockside Extortionist")); // banned
}

/// Facet counts equal brute-force counts over the results (SRCH-04).
#[test]
fn facet_counts_match_results() {
    let q = "t:creature";
    let r = run(req(q));
    let facet = |kind: FacetKind, value: &str| -> u32 {
        r.facets
            .iter()
            .find(|g| g.kind == kind)
            .and_then(|g| g.values.iter().find(|v| v.value == value))
            .map_or(0, |v| v.count)
    };
    for (kind, value, term) in [
        (FacetKind::Color, "G", "c:g"),
        (FacetKind::Color, "C", "c:c"),
        (FacetKind::Color, "M", "c:m"),
        (FacetKind::Identity, "W", "id>=w"),
        (FacetKind::Type, "legendary", "t:legendary"),
        (FacetKind::Subtype, "human", "t:human"),
        (FacetKind::ManaValue, "2", "mv=2"),
        (FacetKind::ManaValue, "7+", "mv>=7"),
        (FacetKind::Rarity, "rare", "r:rare"),
        (FacetKind::Format, "commander", "f:commander"),
        (FacetKind::Keyword, "flying", "kw:flying"),
        (FacetKind::Price, "0", "usd<1"),
        (FacetKind::Price, "1", "usd>=1 usd<5"),
    ] {
        let narrowed = run(req(&format!("{q} {term}")));
        assert_eq!(
            facet(kind, value),
            narrowed.card_total,
            "{kind:?} {value}: facet count vs results of `{q} {term}`"
        );
    }
}

/// Clicking a facet adds exactly its term, and the facet shows as selected (SRCH-05).
#[test]
fn facets_and_query_stay_in_sync() {
    let r = run(req("t:creature"));
    let green = r
        .facets
        .iter()
        .find(|g| g.kind == FacetKind::Color)
        .unwrap()
        .values
        .iter()
        .find(|v| v.value == "G")
        .unwrap()
        .clone();
    assert!(!green.selected);
    let next = toggle("t:creature", &green.term);
    assert_eq!(next, "t:creature c:g");
    let r2 = run(req(&next));
    let green2 = r2
        .facets
        .iter()
        .find(|g| g.kind == FacetKind::Color)
        .unwrap()
        .values
        .iter()
        .find(|v| v.value == "G")
        .unwrap();
    assert!(green2.selected);
    assert_eq!(green2.count, r2.card_total);
    assert_eq!(toggle(&next, &green.term), "t:creature");
    // Typing the alias by hand selects the facet too.
    let r3 = run(req("t:creature color:G"));
    assert!(
        r3.facets
            .iter()
            .find(|g| g.kind == FacetKind::Color)
            .unwrap()
            .values
            .iter()
            .any(|v| v.value == "G" && v.selected)
    );
}

#[test]
fn every_set_facet_term_is_valid() {
    let r = run(req(""));
    let sets = r.facets.iter().find(|g| g.kind == FacetKind::Set).unwrap();
    assert!(!sets.values.is_empty());
    for v in sets.values.iter().take(20) {
        let narrowed = run(req(&v.term));
        assert!(narrowed.problems.is_empty(), "{}", v.term);
        assert_eq!(narrowed.card_total, v.count, "{}", v.term);
    }
}

#[test]
fn tag_key_and_facet() {
    // SYN-01: mechanic tags are searchable and shown as a facet.
    assert_has("tag:ramp", &["Sol Ring", "Cultivate"]);
    assert_lacks("tag:ramp", &["Lightning Bolt"]);
    assert_has("tag:sacrifice_outlet", &["Viscera Seer"]);
    assert_has("tag:\"card draw\"", &["Rhystic Study"]);
    assert_has("tag:tribal:goblin", &["Krenko, Mob Boss"]);
    let resp = run(req("tag:ramp"));
    let group = resp
        .facets
        .iter()
        .find(|g| g.kind == FacetKind::Tag)
        .unwrap();
    let ramp = group.values.iter().find(|v| v.value == "ramp").unwrap();
    assert_eq!(ramp.label, "Ramp");
    assert_eq!(ramp.term, "tag:ramp");
    assert!(ramp.selected);
}

/// Oracle id of a card by exact name.
fn oracle_id(db: &CardDb, s: &Searcher, name: &str) -> String {
    let r = s.search(db, &req(&format!("!\"{name}\""))).unwrap();
    r.items[0].oracle_id.clone()
}

fn names_with(db: &CardDb, s: &Searcher, q: &str) -> Vec<String> {
    let r = s.search(db, &req(q)).unwrap();
    assert!(r.problems.is_empty(), "{q}: {:?}", r.problems);
    r.items.into_iter().map(|i| i.name).collect()
}

#[test]
fn library_keys() {
    let (db, s) = open();
    let ring = oracle_id(&db, &s, "Sol Ring");
    let bolt = oracle_id(&db, &s, "Lightning Bolt");
    let elves = oracle_id(&db, &s, "Llanowar Elves");
    assert!(names_with(&db, &s, "is:owned").is_empty());

    s.set_library(HashMap::from([
        (ring.clone(), (1, 0)),
        (bolt.clone(), (2, 1)),
        (elves.clone(), (0, 1)),
    ]));
    assert_eq!(
        names_with(&db, &s, "is:owned"),
        ["Lightning Bolt", "Llanowar Elves", "Sol Ring"]
    );
    assert_eq!(
        names_with(&db, &s, "is:proxy"),
        ["Lightning Bolt", "Llanowar Elves"]
    );
    assert_eq!(names_with(&db, &s, "own>=2"), ["Lightning Bolt"]);
    assert_eq!(
        names_with(&db, &s, "owned=1"),
        ["Llanowar Elves", "Sol Ring"]
    );
    assert_eq!(names_with(&db, &s, "is:owned t:artifact"), ["Sol Ring"]);
    let not_owned = names_with(&db, &s, "-is:owned t:artifact");
    assert!(!not_owned.iter().any(|n| n == "Sol Ring"));
    assert!(
        names_with(&db, &s, "own=0")
            .iter()
            .any(|n| n == "Command Tower")
    );

    let only = s
        .search(
            &db,
            &SearchRequest {
                owned_only: true,
                ..req("t:artifact")
            },
        )
        .unwrap();
    let only: Vec<_> = only.items.into_iter().map(|i| i.name).collect();
    assert_eq!(only, ["Sol Ring"]);

    // A library change is seen by the next search, not hidden by the cache.
    s.set_library(HashMap::new());
    assert!(names_with(&db, &s, "is:owned").is_empty());
}

#[test]
fn missing_needs_an_open_deck() {
    let (db, s) = open();
    let r = s.search(&db, &req("t:land is:missing")).unwrap();
    assert_eq!(r.problems.len(), 1);
    assert_eq!(
        (r.problems[0].start, r.problems[0].end),
        (7, 17),
        "underlines the is:missing term"
    );

    let tower = oracle_id(&db, &s, "Command Tower");
    s.set_missing(Some(HashSet::from([tower])));
    assert_eq!(names_with(&db, &s, "is:missing"), ["Command Tower"]);
    s.set_missing(Some(HashSet::new()));
    assert!(names_with(&db, &s, "is:missing").is_empty());
}

#[test]
fn own_needs_a_number() {
    let r = run(req("own>=lots"));
    assert_eq!(r.problems.len(), 1);
    assert!(r.problems[0].message.contains("own needs a number"));
}

#[test]
fn matching_cards_for_filtering_lists() {
    let (db, s) = open();
    let ring = oracle_id(&db, &s, "Sol Ring");
    let found = s
        .matching_cards(&db, "t:artifact mv=1")
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(found.contains(&ring));
    assert!(s.matching_cards(&db, "").unwrap().unwrap().is_none());
    assert_eq!(
        s.matching_cards(&db, "tpye:elf")
            .unwrap()
            .unwrap_err()
            .len(),
        1
    );
}
