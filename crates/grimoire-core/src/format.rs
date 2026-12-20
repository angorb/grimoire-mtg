//! Formats, legality, rarity and card layouts as Scryfall names them.

use serde::{Deserialize, Serialize};

/// A play format with a Scryfall legality key.
///
/// Commander and Brawl come first: they are Grimoire's priority formats (§13 Q3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Commander,
    Brawl,
    #[serde(rename = "standardbrawl")]
    StandardBrawl,
    Standard,
    Pioneer,
    Modern,
    Legacy,
    Vintage,
    Pauper,
    #[serde(rename = "paupercommander")]
    PauperCommander,
    Oathbreaker,
    Historic,
    Timeless,
    Alchemy,
    Explorer,
    Gladiator,
    Penny,
    Duel,
    #[serde(rename = "oldschool")]
    OldSchool,
    Premodern,
    Predh,
    Future,
}

impl Format {
    /// Every format Grimoire knows, in display order.
    pub const ALL: [Format; 22] = [
        Format::Commander,
        Format::Brawl,
        Format::StandardBrawl,
        Format::Standard,
        Format::Pioneer,
        Format::Modern,
        Format::Legacy,
        Format::Vintage,
        Format::Pauper,
        Format::PauperCommander,
        Format::Oathbreaker,
        Format::Historic,
        Format::Timeless,
        Format::Alchemy,
        Format::Explorer,
        Format::Gladiator,
        Format::Penny,
        Format::Duel,
        Format::OldSchool,
        Format::Premodern,
        Format::Predh,
        Format::Future,
    ];

    /// The key Scryfall uses in a card's `legalities` object.
    pub fn scryfall_key(self) -> &'static str {
        match self {
            Format::Commander => "commander",
            Format::Brawl => "brawl",
            Format::StandardBrawl => "standardbrawl",
            Format::Standard => "standard",
            Format::Pioneer => "pioneer",
            Format::Modern => "modern",
            Format::Legacy => "legacy",
            Format::Vintage => "vintage",
            Format::Pauper => "pauper",
            Format::PauperCommander => "paupercommander",
            Format::Oathbreaker => "oathbreaker",
            Format::Historic => "historic",
            Format::Timeless => "timeless",
            Format::Alchemy => "alchemy",
            Format::Explorer => "explorer",
            Format::Gladiator => "gladiator",
            Format::Penny => "penny",
            Format::Duel => "duel",
            Format::OldSchool => "oldschool",
            Format::Premodern => "premodern",
            Format::Predh => "predh",
            Format::Future => "future",
        }
    }

    /// Looks a format up by its Scryfall key.
    pub fn from_scryfall_key(key: &str) -> Option<Self> {
        Format::ALL.into_iter().find(|f| f.scryfall_key() == key)
    }
}

/// A card's status in a format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Legality {
    Legal,
    NotLegal,
    Restricted,
    Banned,
}

impl Legality {
    /// Parses Scryfall's legality string.
    pub fn from_scryfall(s: &str) -> Option<Self> {
        match s {
            "legal" => Some(Legality::Legal),
            "not_legal" => Some(Legality::NotLegal),
            "restricted" => Some(Legality::Restricted),
            "banned" => Some(Legality::Banned),
            _ => None,
        }
    }

    /// Scryfall's legality string.
    pub fn as_str(self) -> &'static str {
        match self {
            Legality::Legal => "legal",
            Legality::NotLegal => "not_legal",
            Legality::Restricted => "restricted",
            Legality::Banned => "banned",
        }
    }
}

/// Printing rarity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "lowercase")]
pub enum Rarity {
    Common,
    Uncommon,
    Rare,
    Mythic,
    Special,
    Bonus,
}

impl Rarity {
    /// Parses Scryfall's rarity string.
    pub fn from_scryfall(s: &str) -> Option<Self> {
        match s {
            "common" => Some(Rarity::Common),
            "uncommon" => Some(Rarity::Uncommon),
            "rare" => Some(Rarity::Rare),
            "mythic" => Some(Rarity::Mythic),
            "special" => Some(Rarity::Special),
            "bonus" => Some(Rarity::Bonus),
            _ => None,
        }
    }
}

/// Card layout. Unknown future layouts are kept as [`Layout::Other`] so ingest
/// never fails on new Scryfall data.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Layout {
    Normal,
    Split,
    Flip,
    Transform,
    ModalDfc,
    Meld,
    Leveler,
    Class,
    Case,
    Saga,
    Adventure,
    Mutate,
    Prototype,
    Battle,
    Planar,
    Scheme,
    Vanguard,
    Token,
    DoubleFacedToken,
    Emblem,
    Augment,
    Host,
    ArtSeries,
    ReversibleCard,
    Other(String),
}

impl Layout {
    const KNOWN: [(&'static str, Layout); 24] = [
        ("normal", Layout::Normal),
        ("split", Layout::Split),
        ("flip", Layout::Flip),
        ("transform", Layout::Transform),
        ("modal_dfc", Layout::ModalDfc),
        ("meld", Layout::Meld),
        ("leveler", Layout::Leveler),
        ("class", Layout::Class),
        ("case", Layout::Case),
        ("saga", Layout::Saga),
        ("adventure", Layout::Adventure),
        ("mutate", Layout::Mutate),
        ("prototype", Layout::Prototype),
        ("battle", Layout::Battle),
        ("planar", Layout::Planar),
        ("scheme", Layout::Scheme),
        ("vanguard", Layout::Vanguard),
        ("token", Layout::Token),
        ("double_faced_token", Layout::DoubleFacedToken),
        ("emblem", Layout::Emblem),
        ("augment", Layout::Augment),
        ("host", Layout::Host),
        ("art_series", Layout::ArtSeries),
        ("reversible_card", Layout::ReversibleCard),
    ];

    /// Parses Scryfall's layout string.
    pub fn from_scryfall(s: &str) -> Self {
        Layout::KNOWN
            .iter()
            .find(|(k, _)| *k == s)
            .map(|(_, l)| l.clone())
            .unwrap_or_else(|| Layout::Other(s.to_owned()))
    }

    /// Scryfall's layout string.
    pub fn as_str(&self) -> &str {
        match self {
            Layout::Other(s) => s,
            known => Layout::KNOWN
                .iter()
                .find(|(_, l)| l == known)
                .map(|(k, _)| *k)
                .unwrap_or("normal"),
        }
    }

    /// Whether the printed card has two physical faces (`is:dfc`).
    pub fn is_double_faced(&self) -> bool {
        matches!(
            self,
            Layout::Transform
                | Layout::ModalDfc
                | Layout::Meld
                | Layout::DoubleFacedToken
                | Layout::ReversibleCard
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_keys_round_trip() {
        for f in Format::ALL {
            assert_eq!(Format::from_scryfall_key(f.scryfall_key()), Some(f));
            let json = serde_json::to_string(&f).unwrap();
            assert_eq!(json, format!("\"{}\"", f.scryfall_key()));
        }
    }

    #[test]
    fn layout_round_trip_and_unknown() {
        for (key, layout) in Layout::KNOWN.iter() {
            assert_eq!(&Layout::from_scryfall(key), layout);
            assert_eq!(layout.as_str(), *key);
        }
        let future = Layout::from_scryfall("hologram");
        assert_eq!(future, Layout::Other("hologram".into()));
        assert_eq!(future.as_str(), "hologram");
    }

    #[test]
    fn legality_and_rarity_parse() {
        assert_eq!(
            Legality::from_scryfall("not_legal"),
            Some(Legality::NotLegal)
        );
        assert_eq!(Legality::Banned.as_str(), "banned");
        assert_eq!(Rarity::from_scryfall("mythic"), Some(Rarity::Mythic));
        assert_eq!(Rarity::from_scryfall("nope"), None);
    }

    #[test]
    fn dfc_layouts() {
        assert!(Layout::ModalDfc.is_double_faced());
        assert!(!Layout::Split.is_double_faced());
    }
}
