//! Decks: formats and their rules, zones, entries, validation, stats and edits
//! (DECK-02, DECK-03, DECK-05, DECK-07, DECK-08, DECK-10).
//!
//! Everything here is pure: the caller resolves the cards a deck refers to into
//! [`CardFacts`] (from the card DB) and passes them in.

mod commander;
mod edit;
mod format;
mod stats;
mod validate;

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::{ColorSet, Format, Legality};

pub use commander::{PairingAbility, pairing_abilities, valid_pair};
pub use edit::{DeckEdit, EditError, EntryKey, History, PlacedEntry, apply};
pub use format::{DeckFormat, DeckSize, FormatRules};
pub use stats::{
    ColorNeed, CurveBucket, DeckStats, PrimaryType, TagCount, TypeCount, primary_type,
};
pub use validate::{Problem, ProblemCode, copy_limit_for, fits_command_zone, validate};

/// Where a card sits in a deck (DECK-03).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "lowercase")]
pub enum Zone {
    Commander,
    Companion,
    Main,
    #[serde(rename = "side")]
    Sideboard,
    /// Ideas; never counted or validated.
    #[serde(rename = "maybe")]
    Maybeboard,
}

impl Zone {
    /// Every zone, in display order.
    pub const ALL: [Zone; 5] = [
        Zone::Commander,
        Zone::Companion,
        Zone::Main,
        Zone::Sideboard,
        Zone::Maybeboard,
    ];

    /// The name stored in the user DB.
    pub fn as_str(self) -> &'static str {
        match self {
            Zone::Commander => "commander",
            Zone::Companion => "companion",
            Zone::Main => "main",
            Zone::Sideboard => "side",
            Zone::Maybeboard => "maybe",
        }
    }

    /// Parses the stored name.
    pub fn parse(s: &str) -> Option<Self> {
        Zone::ALL.into_iter().find(|z| z.as_str() == s)
    }
}

/// One card in one zone (DECK-05, DECK-06).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Entry {
    pub zone: Zone,
    pub oracle_id: String,
    /// The card's name when it was added, shown if the card is missing from
    /// the current card data.
    pub name: String,
    /// Scryfall id of the chosen printing; `None` uses the default printing.
    pub printing_id: Option<String>,
    pub quantity: u32,
    pub note: String,
    pub tags: Vec<String>,
}

impl Entry {
    /// A new entry with no printing, note or tags.
    pub fn new(zone: Zone, oracle_id: &str, name: &str, quantity: u32) -> Self {
        Entry {
            zone,
            oracle_id: oracle_id.to_owned(),
            name: name.to_owned(),
            printing_id: None,
            quantity,
            note: String::new(),
            tags: Vec::new(),
        }
    }
}

/// A deck's contents and settings, without storage details.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Deck {
    pub name: String,
    pub format: DeckFormat,
    /// Markdown.
    pub description: String,
    /// In display order; at most one entry per (zone, oracle id).
    pub entries: Vec<Entry>,
}

impl Deck {
    /// An empty deck.
    pub fn new(name: &str, format: DeckFormat) -> Self {
        Deck {
            name: name.to_owned(),
            format,
            description: String::new(),
            entries: Vec::new(),
        }
    }

    /// The entry for a card in a zone.
    pub fn entry(&self, zone: Zone, oracle_id: &str) -> Option<&Entry> {
        self.entries
            .iter()
            .find(|e| e.zone == zone && e.oracle_id == oracle_id)
    }

    /// Entries in one zone.
    pub fn zone(&self, zone: Zone) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(move |e| e.zone == zone)
    }

    /// Total copies in one zone.
    pub fn count(&self, zone: Zone) -> u32 {
        self.zone(zone).map(|e| e.quantity).sum()
    }

    /// Every Oracle id the deck refers to, once each.
    pub fn oracle_ids(&self) -> Vec<&str> {
        let mut ids: Vec<&str> = self.entries.iter().map(|e| e.oracle_id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    /// Every tag used in the deck, sorted, once each.
    pub fn tags(&self) -> Vec<&str> {
        let mut tags: Vec<&str> = self
            .entries
            .iter()
            .flat_map(|e| e.tags.iter().map(String::as_str))
            .collect();
        tags.sort_unstable();
        tags.dedup();
        tags
    }
}

/// The card fields deck rules and stats need, resolved from the card DB.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CardFacts {
    pub oracle_id: String,
    pub name: String,
    pub type_line: String,
    /// Oracle text of every face, joined by newlines.
    pub oracle_text: String,
    pub mana_cost: String,
    pub cmc: f64,
    pub identity: ColorSet,
    pub keywords: Vec<String>,
    /// Colors of mana the card can produce; `produces_colorless` for `{C}`.
    pub produces: ColorSet,
    pub produces_colorless: bool,
    /// Only legal, restricted and banned formats; absence means not legal.
    pub legalities: HashMap<Format, Legality>,
}

impl CardFacts {
    /// The card's status in a format.
    pub fn legality(&self, format: Format) -> Legality {
        self.legalities
            .get(&format)
            .copied()
            .unwrap_or(Legality::NotLegal)
    }

    /// Name of the front face ("Fire" for "Fire // Ice").
    pub fn front_name(&self) -> &str {
        self.name.split(" // ").next().unwrap_or(&self.name)
    }

    /// Whether the card produces any mana.
    pub fn is_mana_source(&self) -> bool {
        !self.produces.is_empty() || self.produces_colorless
    }
}

/// Card facts by Oracle id.
pub type CardMap = HashMap<String, CardFacts>;
