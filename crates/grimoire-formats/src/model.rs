//! What every reader produces and every writer consumes (IO-01..07).

use grimoire_core::deck::{DeckFormat, Entry, Zone};
use grimoire_core::library::{Condition, Finish};
use grimoire_db::card::PrintingInfo;

use crate::line::CardLine;

/// A deck list format Grimoire can read, and for most, write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ListFormat {
    /// `4 Lightning Bolt`, with optional section headers (IO-01). Also reads
    /// Moxfield's text export.
    PlainText,
    /// MTG Arena (IO-02).
    Arena,
    /// MTGO `.txt`: main deck, a blank line, then the sideboard (IO-03).
    MtgoText,
    /// MTGO `.dek` XML (IO-03).
    MtgoDek,
    /// Archidekt's text export, with `[Categories]` (IO-04). Read only.
    Archidekt,
    /// CSV with a header row: generic, Moxfield and Archidekt (IO-04, IO-06).
    Csv,
    /// Grimoire's own lossless JSON (IO-07).
    GrimoireJson,
}

impl ListFormat {
    pub const ALL: [ListFormat; 7] = [
        ListFormat::PlainText,
        ListFormat::Arena,
        ListFormat::MtgoText,
        ListFormat::MtgoDek,
        ListFormat::Archidekt,
        ListFormat::Csv,
        ListFormat::GrimoireJson,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ListFormat::PlainText => "text",
            ListFormat::Arena => "arena",
            ListFormat::MtgoText => "mtgo",
            ListFormat::MtgoDek => "dek",
            ListFormat::Archidekt => "archidekt",
            ListFormat::Csv => "csv",
            ListFormat::GrimoireJson => "json",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.as_str() == s)
    }

    pub fn label(self) -> &'static str {
        match self {
            ListFormat::PlainText => "Plain text",
            ListFormat::Arena => "MTG Arena",
            ListFormat::MtgoText => "MTGO (.txt)",
            ListFormat::MtgoDek => "MTGO (.dek)",
            ListFormat::Archidekt => "Archidekt (text)",
            ListFormat::Csv => "CSV",
            ListFormat::GrimoireJson => "Grimoire (.json)",
        }
    }

    /// Whether Grimoire can write this format (Archidekt export is P1).
    pub fn can_write(self) -> bool {
        self != ListFormat::Archidekt
    }

    /// The file extension for an exported file.
    pub fn extension(self) -> &'static str {
        match self {
            ListFormat::MtgoDek => "dek",
            ListFormat::Csv => "csv",
            ListFormat::GrimoireJson => "json",
            _ => "txt",
        }
    }
}

/// One card line as a file states it, before it is matched to a card.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ParsedLine {
    /// 1-based line (or row, or entry) number in the source.
    pub line_no: usize,
    /// The line as written, for the review screen.
    pub text: String,
    pub count: u32,
    pub name: String,
    pub set_code: Option<String>,
    pub collector_number: Option<String>,
    pub foil: bool,
    /// The zone the file gives the line, by a header, marker or column.
    pub zone: Option<Zone>,
    /// The blank-line group the line is in, for lists without section
    /// headers (the last group is usually the sideboard).
    pub block: usize,
    pub tags: Vec<String>,
    pub note: String,
    pub oracle_id: Option<String>,
    pub scryfall_id: Option<String>,
    pub mtgo_id: Option<i64>,
    /// Library details (LIB-07); decks ignore them. `finish` is set only
    /// when a file says it; `foil` covers both foil and etched.
    pub finish: Option<Finish>,
    pub condition: Option<Condition>,
    /// Scryfall language code (`en`, `ja`, `zhs`…).
    pub language: Option<String>,
    pub proxy: bool,
}

impl ParsedLine {
    pub fn from_card_line(line_no: usize, text: &str, line: CardLine) -> Self {
        ParsedLine {
            line_no,
            text: text.to_owned(),
            count: line.count,
            name: line.name,
            set_code: line.set_code,
            collector_number: line.collector_number,
            foil: line.foil,
            zone: line.zone,
            ..ParsedLine::default()
        }
    }
}

/// A line that couldn't be read. Kept so nothing disappears silently (IO-08).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineIssue {
    pub line_no: usize,
    pub text: String,
    pub message: String,
}

/// A whole list as read from a file or the clipboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedList {
    pub format: ListFormat,
    pub name: Option<String>,
    pub deck_format: Option<DeckFormat>,
    pub description: Option<String>,
    pub lines: Vec<ParsedLine>,
    pub issues: Vec<LineIssue>,
    /// True when the list has no section headers, so blank-line groups decide
    /// the sideboard and commanders.
    pub grouped_by_blank_lines: bool,
}

impl ParsedList {
    pub fn new(format: ListFormat) -> Self {
        ParsedList {
            format,
            name: None,
            deck_format: None,
            description: None,
            lines: Vec::new(),
            issues: Vec::new(),
            grouped_by_blank_lines: false,
        }
    }
}

/// Why a whole file can't be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ParseError {
    #[error("This isn't valid JSON: {0}")]
    Json(String),
    #[error("This JSON isn't a Grimoire deck file.")]
    NotGrimoire,
    #[error(
        "This deck file was made by a newer Grimoire (schema {found}); this version reads up to schema {known}. Update Grimoire to import it."
    )]
    NewerSchema { found: u64, known: u64 },
    #[error("This isn't a valid MTGO .dek file: {0}")]
    Xml(String),
    #[error("This CSV file can't be read: {0}")]
    Csv(String),
    #[error("Pick which CSV column holds the card names.")]
    NoNameColumn,
}

/// A deck entry with what the writers need to know about its card.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportEntry {
    pub entry: Entry,
    /// The card's layout, which decides how split and two-faced names are
    /// written for Arena and MTGO.
    pub layout: String,
    /// The chosen printing, when the entry has one.
    pub printing: Option<PrintingInfo>,
    /// An MTGO ID for `.dek`: the chosen printing's, else any printing's.
    pub mtgo_id: Option<i64>,
}

/// A deck ready to write.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportDeck {
    pub name: String,
    pub format: DeckFormat,
    pub description: String,
    pub entries: Vec<ExportEntry>,
    /// When the card data was published (YYYY-MM-DD), for Grimoire JSON.
    pub card_data: Option<String>,
    /// When the export was made (RFC 3339), for Grimoire JSON.
    pub exported_at: String,
}

impl ExportDeck {
    /// Entries of one zone, in deck order.
    pub fn zone(&self, zone: Zone) -> impl Iterator<Item = &ExportEntry> {
        self.entries.iter().filter(move |e| e.entry.zone == zone)
    }
}

/// How the name of a split or two-faced card is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NameStyle {
    /// `Fire // Ice`, `Delver of Secrets // Insectile Aberration`.
    Full,
    /// Arena: `Fire // Ice`, but only the front of two-faced cards.
    Arena,
    /// MTGO: `Fire/Ice`, and only the front of two-faced cards.
    Mtgo,
}

/// The card's name as a given tool writes it.
pub(crate) fn styled_name(name: &str, layout: &str, style: NameStyle) -> String {
    let Some((front, _)) = name.split_once(" // ") else {
        return name.to_owned();
    };
    let split = matches!(layout, "split" | "aftermath" | "fuse");
    match (style, split) {
        (NameStyle::Full, _) => name.to_owned(),
        (NameStyle::Arena, true) => name.to_owned(),
        (NameStyle::Mtgo, true) => name.replace(" // ", "/"),
        (_, false) => front.to_owned(),
    }
}

/// The zone a section header, board name or category names.
pub(crate) fn zone_word(word: &str) -> Option<Zone> {
    let w: String = word
        .trim()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    Some(match w.as_str() {
        "commander" | "commanders" | "cmdr" => Zone::Commander,
        "companion" | "companions" => Zone::Companion,
        "deck" | "main" | "maindeck" | "mainboard" => Zone::Main,
        "sideboard" | "side" | "sb" | "sideboards" => Zone::Sideboard,
        "maybeboard" | "maybe" | "considering" => Zone::Maybeboard,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_per_tool() {
        let fire = "Fire // Ice";
        assert_eq!(styled_name(fire, "split", NameStyle::Arena), "Fire // Ice");
        assert_eq!(styled_name(fire, "split", NameStyle::Mtgo), "Fire/Ice");
        let delver = "Delver of Secrets // Insectile Aberration";
        assert_eq!(
            styled_name(delver, "transform", NameStyle::Arena),
            "Delver of Secrets"
        );
        assert_eq!(styled_name(delver, "transform", NameStyle::Full), delver);
        assert_eq!(
            styled_name("Sol Ring", "normal", NameStyle::Mtgo),
            "Sol Ring"
        );
    }

    #[test]
    fn zone_words() {
        assert_eq!(zone_word("SIDEBOARD:"), Some(Zone::Sideboard));
        assert_eq!(zone_word("Commanders"), Some(Zone::Commander));
        assert_eq!(zone_word("Main Deck"), Some(Zone::Main));
        assert_eq!(zone_word("maybe"), Some(Zone::Maybeboard));
        assert_eq!(zone_word("Ramp"), None);
    }

    #[test]
    fn formats_round_trip_their_ids() {
        for f in ListFormat::ALL {
            assert_eq!(ListFormat::parse(f.as_str()), Some(f));
        }
    }
}
