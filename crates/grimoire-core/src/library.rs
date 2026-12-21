//! The library: cards the user owns, real or proxy (LIB-01..05).
//!
//! Ownership counts per card (Oracle id), whatever the printing: a deck that
//! asks for a particular printing is covered by any copy of the card. Nothing
//! is reserved: one copy covers every deck that uses the card, and
//! [`total_needs`] says when the decks together need more than you own.
//! Basic lands are never counted as missing.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::deck::{CardFacts, Deck, Zone};

/// A real card or a proxy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "lowercase")]
pub enum CopyKind {
    Real,
    Proxy,
}

impl CopyKind {
    pub fn as_str(self) -> &'static str {
        match self {
            CopyKind::Real => "real",
            CopyKind::Proxy => "proxy",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "real" => Some(CopyKind::Real),
            "proxy" => Some(CopyKind::Proxy),
            _ => None,
        }
    }
}

/// A card's finish.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize,
)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "lowercase")]
pub enum Finish {
    #[default]
    Nonfoil,
    Foil,
    Etched,
}

impl Finish {
    pub fn as_str(self) -> &'static str {
        match self {
            Finish::Nonfoil => "nonfoil",
            Finish::Foil => "foil",
            Finish::Etched => "etched",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "nonfoil" => Some(Finish::Nonfoil),
            "foil" => Some(Finish::Foil),
            "etched" => Some(Finish::Etched),
            _ => None,
        }
    }
}

/// A physical card's condition, as card shops grade it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum Condition {
    /// Near mint.
    NM,
    /// Lightly played.
    LP,
    /// Moderately played.
    MP,
    /// Heavily played.
    HP,
    /// Damaged.
    DMG,
}

impl Condition {
    pub const ALL: [Condition; 5] = [
        Condition::NM,
        Condition::LP,
        Condition::MP,
        Condition::HP,
        Condition::DMG,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Condition::NM => "NM",
            Condition::LP => "LP",
            Condition::MP => "MP",
            Condition::HP => "HP",
            Condition::DMG => "DMG",
        }
    }

    /// Parses the short codes and the common spelled-out names other tools
    /// export ("Near Mint", "lightly_played", "Played", "Poor").
    pub fn parse(s: &str) -> Option<Self> {
        let norm: String = s
            .trim()
            .to_ascii_lowercase()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect();
        Some(match norm.as_str() {
            "nm" | "nearmint" | "mint" | "m" => Condition::NM,
            "lp" | "lightlyplayed" | "lightplayed" | "excellent" | "ex" | "slightlyplayed"
            | "sp" => Condition::LP,
            "mp" | "moderatelyplayed" | "played" | "pl" | "good" | "gd" => Condition::MP,
            "hp" | "heavilyplayed" => Condition::HP,
            "dmg" | "damaged" | "poor" | "po" | "d" => Condition::DMG,
            _ => return None,
        })
    }
}

/// One line of the library: some copies of a card that share every detail.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct LibraryItem {
    pub oracle_id: String,
    /// The card's name when it was added, shown if the card data lacks it.
    pub name: String,
    /// Scryfall id of the printing; `None` means "any printing".
    pub printing_id: Option<String>,
    pub kind: CopyKind,
    pub finish: Finish,
    /// Language code as Scryfall writes it (`en`, `ja`, …).
    pub language: String,
    pub condition: Option<Condition>,
    pub quantity: u32,
    pub note: String,
}

impl LibraryItem {
    /// Real, nonfoil, English, any printing, no condition or note.
    pub fn new(oracle_id: &str, name: &str, quantity: u32) -> Self {
        LibraryItem {
            oracle_id: oracle_id.to_owned(),
            name: name.to_owned(),
            printing_id: None,
            kind: CopyKind::Real,
            finish: Finish::Nonfoil,
            language: "en".to_owned(),
            condition: None,
            quantity,
            note: String::new(),
        }
    }

    /// What makes two lines the same line: everything but the quantity and note.
    pub fn identity(&self) -> ItemIdentity {
        ItemIdentity {
            oracle_id: self.oracle_id.clone(),
            printing_id: self.printing_id.clone(),
            kind: self.kind,
            finish: self.finish,
            language: self.language.clone(),
            condition: self.condition,
        }
    }
}

/// The fields that tell library lines apart.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ItemIdentity {
    pub oracle_id: String,
    pub printing_id: Option<String>,
    pub kind: CopyKind,
    pub finish: Finish,
    pub language: String,
    pub condition: Option<Condition>,
}

/// Copies of one card owned, by kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Owned {
    pub real: u32,
    pub proxy: u32,
}

impl Owned {
    pub fn total(self) -> u32 {
        self.real.saturating_add(self.proxy)
    }
}

/// Copies owned per Oracle id.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Holdings {
    by_card: HashMap<String, Owned>,
}

impl Holdings {
    /// Adds up library lines per card.
    pub fn from_items<'a>(items: impl IntoIterator<Item = &'a LibraryItem>) -> Self {
        let mut by_card: HashMap<String, Owned> = HashMap::new();
        for item in items {
            let o = by_card.entry(item.oracle_id.clone()).or_default();
            match item.kind {
                CopyKind::Real => o.real = o.real.saturating_add(item.quantity),
                CopyKind::Proxy => o.proxy = o.proxy.saturating_add(item.quantity),
            }
        }
        Holdings { by_card }
    }

    /// From counts already added up (as the database returns them).
    pub fn from_counts(counts: impl IntoIterator<Item = (String, Owned)>) -> Self {
        Holdings {
            by_card: counts.into_iter().collect(),
        }
    }

    pub fn get(&self, oracle_id: &str) -> Owned {
        self.by_card.get(oracle_id).copied().unwrap_or_default()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, Owned)> {
        self.by_card.iter().map(|(k, v)| (k.as_str(), *v))
    }

    pub fn is_empty(&self) -> bool {
        self.by_card.is_empty()
    }
}

/// How well the library covers a card a deck needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Coverage {
    /// Enough real copies.
    Owned,
    /// Enough copies only when proxies count.
    Proxy,
    /// Some copies, not enough.
    Partial,
    /// No copies.
    Missing,
    /// A basic land: never counted as missing.
    Basic,
}

/// One card of a deck against the library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CardCoverage {
    pub oracle_id: String,
    pub name: String,
    /// Copies the deck uses, over every counted zone.
    pub need: u32,
    pub real: u32,
    pub proxy: u32,
    /// Copies still needed (0 when covered).
    pub missing: u32,
    pub coverage: Coverage,
}

/// Zones whose cards the user needs to own: everything but the maybeboard.
pub fn counts_for_ownership(zone: Zone) -> bool {
    zone != Zone::Maybeboard
}

fn is_basic_land(facts: Option<&CardFacts>) -> bool {
    facts.is_some_and(|f| {
        let front = f.type_line.split(" // ").next().unwrap_or(&f.type_line);
        front.contains("Basic") && front.contains("Land")
    })
}

/// Copies of each card a deck uses (main, sideboard, commander, companion),
/// with its name, in the deck's order.
fn deck_needs(deck: &Deck) -> Vec<(String, String, u32)> {
    let mut out: Vec<(String, String, u32)> = Vec::new();
    for e in deck.entries.iter().filter(|e| counts_for_ownership(e.zone)) {
        match out.iter_mut().find(|(id, _, _)| *id == e.oracle_id) {
            Some(slot) => slot.2 = slot.2.saturating_add(e.quantity),
            None => out.push((e.oracle_id.clone(), e.name.clone(), e.quantity)),
        }
    }
    out
}

/// Each card a deck uses against the library, in the deck's order (LIB-04).
pub fn deck_coverage(
    deck: &Deck,
    holdings: &Holdings,
    facts: &HashMap<String, CardFacts>,
) -> Vec<CardCoverage> {
    deck_needs(deck)
        .into_iter()
        .map(|(oracle_id, name, need)| {
            let owned = holdings.get(&oracle_id);
            let basic = is_basic_land(facts.get(&oracle_id));
            let missing = if basic {
                0
            } else {
                need.saturating_sub(owned.total())
            };
            let coverage = if basic {
                Coverage::Basic
            } else if owned.real >= need {
                Coverage::Owned
            } else if owned.total() >= need {
                Coverage::Proxy
            } else if owned.total() > 0 {
                Coverage::Partial
            } else {
                Coverage::Missing
            };
            let name = facts.get(&oracle_id).map_or(name, |f| f.name.clone());
            CardCoverage {
                oracle_id,
                name,
                need,
                real: owned.real,
                proxy: owned.proxy,
                missing,
                coverage,
            }
        })
        .collect()
}

/// The cards a deck still needs, sorted by name (LIB-05).
pub fn missing_cards(coverage: &[CardCoverage]) -> Vec<&CardCoverage> {
    let mut out: Vec<&CardCoverage> = coverage.iter().filter(|c| c.missing > 0).collect();
    out.sort_by_key(|c| c.name.to_lowercase());
    out
}

/// A missing-cards list as plain text, one `<count> <name>` line each, ready
/// to paste into a store or another deck tool.
pub fn missing_text(missing: &[&CardCoverage]) -> String {
    missing
        .iter()
        .map(|c| format!("{} {}\n", c.missing, c.name))
        .collect()
}

/// Copies of each card all the given decks use together (LIB-05): when this
/// is more than you own, playing every deck at once needs more copies.
pub fn total_needs<'a>(decks: impl IntoIterator<Item = &'a Deck>) -> HashMap<String, u32> {
    let mut out: HashMap<String, u32> = HashMap::new();
    for deck in decks {
        for (oracle_id, _, need) in deck_needs(deck) {
            let n = out.entry(oracle_id).or_default();
            *n = n.saturating_add(need);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deck::{DeckFormat, Entry};

    fn facts(id: &str, name: &str, type_line: &str) -> (String, CardFacts) {
        (
            id.to_owned(),
            CardFacts {
                oracle_id: id.to_owned(),
                name: name.to_owned(),
                type_line: type_line.to_owned(),
                ..CardFacts::default()
            },
        )
    }

    fn item(id: &str, kind: CopyKind, quantity: u32) -> LibraryItem {
        LibraryItem {
            kind,
            ..LibraryItem::new(id, id, quantity)
        }
    }

    fn deck(entries: &[(Zone, &str, u32)]) -> Deck {
        let mut d = Deck::new("Test", DeckFormat::Commander);
        d.entries = entries
            .iter()
            .map(|(z, id, q)| Entry::new(*z, id, id, *q))
            .collect();
        d
    }

    fn all_facts() -> HashMap<String, CardFacts> {
        [
            facts("bolt", "Lightning Bolt", "Instant"),
            facts("ring", "Sol Ring", "Artifact"),
            facts(
                "cmdr",
                "Meren of Clan Nel Toth",
                "Legendary Creature — Human Shaman",
            ),
            facts("isl", "Island", "Basic Land — Island"),
            facts("snow", "Snow-Covered Forest", "Basic Snow Land — Forest"),
            facts("wastes", "Wastes", "Basic Land"),
            facts("tower", "Command Tower", "Land"),
        ]
        .into_iter()
        .collect()
    }

    fn find<'a>(c: &'a [CardCoverage], id: &str) -> &'a CardCoverage {
        c.iter().find(|x| x.oracle_id == id).unwrap()
    }

    #[test]
    fn holdings_add_up_lines_by_kind() {
        let mut foil = item("bolt", CopyKind::Real, 1);
        foil.finish = Finish::Foil;
        let h = Holdings::from_items(&[
            item("bolt", CopyKind::Real, 2),
            foil,
            item("bolt", CopyKind::Proxy, 1),
        ]);
        assert_eq!(h.get("bolt"), Owned { real: 3, proxy: 1 });
        assert_eq!(h.get("ring"), Owned::default());
    }

    #[test]
    fn coverage_by_kind() {
        let d = deck(&[
            (Zone::Commander, "cmdr", 1),
            (Zone::Main, "ring", 1),
            (Zone::Main, "bolt", 4),
            (Zone::Main, "tower", 1),
        ]);
        let h = Holdings::from_items(&[
            item("cmdr", CopyKind::Real, 1),
            item("ring", CopyKind::Proxy, 1),
            item("bolt", CopyKind::Real, 1),
            item("bolt", CopyKind::Proxy, 1),
        ]);
        let c = deck_coverage(&d, &h, &all_facts());
        assert_eq!(find(&c, "cmdr").coverage, Coverage::Owned);
        assert_eq!(find(&c, "ring").coverage, Coverage::Proxy);
        let bolt = find(&c, "bolt");
        assert_eq!((bolt.coverage, bolt.missing), (Coverage::Partial, 2));
        let tower = find(&c, "tower");
        assert_eq!((tower.coverage, tower.missing), (Coverage::Missing, 1));
    }

    #[test]
    fn real_copies_beyond_need_still_count_as_owned() {
        let d = deck(&[(Zone::Main, "bolt", 2)]);
        let h = Holdings::from_items(&[item("bolt", CopyKind::Real, 4)]);
        let c = deck_coverage(&d, &h, &all_facts());
        assert_eq!(find(&c, "bolt").coverage, Coverage::Owned);
    }

    #[test]
    fn sideboard_adds_to_need_and_maybeboard_does_not() {
        let d = deck(&[
            (Zone::Main, "bolt", 2),
            (Zone::Sideboard, "bolt", 1),
            (Zone::Maybeboard, "bolt", 4),
            (Zone::Maybeboard, "ring", 1),
        ]);
        let c = deck_coverage(&d, &Holdings::default(), &all_facts());
        assert_eq!(c.len(), 1);
        assert_eq!((c[0].need, c[0].missing), (3, 3));
    }

    #[test]
    fn basic_lands_are_never_missing() {
        let d = deck(&[
            (Zone::Main, "isl", 30),
            (Zone::Main, "snow", 2),
            (Zone::Main, "wastes", 1),
        ]);
        let c = deck_coverage(&d, &Holdings::default(), &all_facts());
        assert!(
            c.iter()
                .all(|x| x.coverage == Coverage::Basic && x.missing == 0)
        );
    }

    #[test]
    fn card_missing_from_card_data_keeps_its_saved_name() {
        let d = deck(&[(Zone::Main, "gone", 1)]);
        let c = deck_coverage(&d, &Holdings::default(), &all_facts());
        assert_eq!((c[0].name.as_str(), c[0].missing), ("gone", 1));
    }

    #[test]
    fn missing_list_sorted_by_name_as_text() {
        let d = deck(&[
            (Zone::Main, "tower", 1),
            (Zone::Main, "bolt", 4),
            (Zone::Main, "ring", 1),
        ]);
        let h = Holdings::from_items(&[
            item("ring", CopyKind::Real, 1),
            item("bolt", CopyKind::Real, 1),
        ]);
        let c = deck_coverage(&d, &h, &all_facts());
        let m = missing_cards(&c);
        assert_eq!(missing_text(&m), "1 Command Tower\n3 Lightning Bolt\n");
    }

    #[test]
    fn total_needs_add_up_across_decks() {
        let a = deck(&[(Zone::Main, "ring", 1), (Zone::Main, "bolt", 1)]);
        let b = deck(&[(Zone::Main, "ring", 1), (Zone::Maybeboard, "bolt", 1)]);
        let t = total_needs([&a, &b]);
        assert_eq!(t.get("ring"), Some(&2));
        assert_eq!(t.get("bolt"), Some(&1));
    }

    #[test]
    fn conditions_parse_from_other_tools() {
        assert_eq!(Condition::parse("Near Mint"), Some(Condition::NM));
        assert_eq!(Condition::parse("near_mint"), Some(Condition::NM));
        assert_eq!(Condition::parse("Lightly Played"), Some(Condition::LP));
        assert_eq!(Condition::parse("Played"), Some(Condition::MP));
        assert_eq!(Condition::parse("heavily_played"), Some(Condition::HP));
        assert_eq!(Condition::parse("Poor"), Some(Condition::DMG));
        assert_eq!(Condition::parse("shiny"), None);
        for c in Condition::ALL {
            assert_eq!(Condition::parse(c.as_str()), Some(c));
        }
    }

    #[test]
    fn identity_ignores_quantity_and_note() {
        let a = LibraryItem::new("bolt", "Lightning Bolt", 1);
        let mut b = a.clone();
        b.quantity = 3;
        b.note = "binder".into();
        assert_eq!(a.identity(), b.identity());
        b.finish = Finish::Foil;
        assert_ne!(a.identity(), b.identity());
    }
}
