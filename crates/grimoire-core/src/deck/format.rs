//! Deck formats and their construction rules (DECK-02).

use serde::{Deserialize, Serialize};

use crate::Format;

/// The format a deck is built for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "lowercase")]
pub enum DeckFormat {
    Commander,
    /// Arena's 100-card Brawl (formerly Historic Brawl).
    Brawl,
    #[serde(rename = "standardbrawl")]
    StandardBrawl,
    Standard,
    Pioneer,
    Modern,
    Legacy,
    Vintage,
    Pauper,
    /// 40-card sealed or draft decks.
    Limited,
    /// No rules.
    Casual,
}

/// How many cards a deck must have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeckSize {
    Exactly(u32),
    AtLeast(u32),
    Any,
}

/// Construction rules for a format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormatRules {
    pub size: DeckSize,
    /// Copies of one card across main deck, sideboard and companion;
    /// `None` means no limit.
    pub copy_limit: Option<u32>,
    /// `None` means no sideboard limit (or no sideboard rules).
    pub sideboard_max: Option<u32>,
    /// The deck has a commander zone, and color identity applies.
    pub commander: bool,
    /// Legendary planeswalkers can be commanders (Brawl).
    pub planeswalker_commanders: bool,
}

impl DeckFormat {
    /// Every deck format, in display order (Commander and Brawl first, §13 Q3).
    pub const ALL: [DeckFormat; 11] = [
        DeckFormat::Commander,
        DeckFormat::Brawl,
        DeckFormat::StandardBrawl,
        DeckFormat::Standard,
        DeckFormat::Pioneer,
        DeckFormat::Modern,
        DeckFormat::Legacy,
        DeckFormat::Vintage,
        DeckFormat::Pauper,
        DeckFormat::Limited,
        DeckFormat::Casual,
    ];

    /// The stored name.
    pub fn as_str(self) -> &'static str {
        match self {
            DeckFormat::Commander => "commander",
            DeckFormat::Brawl => "brawl",
            DeckFormat::StandardBrawl => "standardbrawl",
            DeckFormat::Standard => "standard",
            DeckFormat::Pioneer => "pioneer",
            DeckFormat::Modern => "modern",
            DeckFormat::Legacy => "legacy",
            DeckFormat::Vintage => "vintage",
            DeckFormat::Pauper => "pauper",
            DeckFormat::Limited => "limited",
            DeckFormat::Casual => "casual",
        }
    }

    /// Parses the stored name.
    pub fn parse(s: &str) -> Option<Self> {
        DeckFormat::ALL.into_iter().find(|f| f.as_str() == s)
    }

    /// The display name.
    pub fn label(self) -> &'static str {
        match self {
            DeckFormat::Commander => "Commander",
            DeckFormat::Brawl => "Brawl",
            DeckFormat::StandardBrawl => "Standard Brawl",
            DeckFormat::Standard => "Standard",
            DeckFormat::Pioneer => "Pioneer",
            DeckFormat::Modern => "Modern",
            DeckFormat::Legacy => "Legacy",
            DeckFormat::Vintage => "Vintage",
            DeckFormat::Pauper => "Pauper",
            DeckFormat::Limited => "Limited",
            DeckFormat::Casual => "Casual",
        }
    }

    /// The Scryfall legality list the format uses, if any.
    pub fn legality_format(self) -> Option<Format> {
        match self {
            DeckFormat::Commander => Some(Format::Commander),
            DeckFormat::Brawl => Some(Format::Brawl),
            DeckFormat::StandardBrawl => Some(Format::StandardBrawl),
            DeckFormat::Standard => Some(Format::Standard),
            DeckFormat::Pioneer => Some(Format::Pioneer),
            DeckFormat::Modern => Some(Format::Modern),
            DeckFormat::Legacy => Some(Format::Legacy),
            DeckFormat::Vintage => Some(Format::Vintage),
            DeckFormat::Pauper => Some(Format::Pauper),
            DeckFormat::Limited | DeckFormat::Casual => None,
        }
    }

    /// Whether the format has a commander zone.
    pub fn has_commander(self) -> bool {
        self.rules().commander
    }

    /// The format's construction rules.
    pub fn rules(self) -> FormatRules {
        let constructed = FormatRules {
            size: DeckSize::AtLeast(60),
            copy_limit: Some(4),
            sideboard_max: Some(15),
            commander: false,
            planeswalker_commanders: false,
        };
        let singleton = |size, planeswalkers| FormatRules {
            size: DeckSize::Exactly(size),
            copy_limit: Some(1),
            sideboard_max: None,
            commander: true,
            planeswalker_commanders: planeswalkers,
        };
        match self {
            DeckFormat::Commander => singleton(100, false),
            DeckFormat::Brawl => singleton(100, true),
            DeckFormat::StandardBrawl => singleton(60, true),
            DeckFormat::Standard
            | DeckFormat::Pioneer
            | DeckFormat::Modern
            | DeckFormat::Legacy
            | DeckFormat::Vintage
            | DeckFormat::Pauper => constructed,
            DeckFormat::Limited => FormatRules {
                size: DeckSize::AtLeast(40),
                copy_limit: None,
                sideboard_max: None,
                commander: false,
                planeswalker_commanders: false,
            },
            DeckFormat::Casual => FormatRules {
                size: DeckSize::Any,
                copy_limit: None,
                sideboard_max: None,
                commander: false,
                planeswalker_commanders: false,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for f in DeckFormat::ALL {
            assert_eq!(DeckFormat::parse(f.as_str()), Some(f));
            let json = serde_json::to_string(&f).unwrap();
            assert_eq!(json, format!("\"{}\"", f.as_str()));
        }
    }

    #[test]
    fn rules_by_format() {
        assert_eq!(DeckFormat::Commander.rules().size, DeckSize::Exactly(100));
        assert_eq!(
            DeckFormat::StandardBrawl.rules().size,
            DeckSize::Exactly(60)
        );
        assert!(DeckFormat::Brawl.rules().planeswalker_commanders);
        assert!(!DeckFormat::Commander.rules().planeswalker_commanders);
        assert_eq!(DeckFormat::Modern.rules().copy_limit, Some(4));
        assert_eq!(DeckFormat::Limited.rules().size, DeckSize::AtLeast(40));
        assert_eq!(DeckFormat::Casual.legality_format(), None);
    }
}
