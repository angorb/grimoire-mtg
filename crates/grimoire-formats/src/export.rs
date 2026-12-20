//! One entry point for reading and writing any format.

use grimoire_core::deck::Deck;
use grimoire_db::{CardDb, DbError};

use crate::csvfile::{CsvField, parse_csv, write_csv};
use crate::dek::{parse_dek, write_dek};
use crate::json::{parse_json, write_json};
use crate::model::{ExportDeck, ExportEntry, ListFormat, ParseError, ParsedList};
use crate::text::{parse_text, write_arena, write_mtgo, write_plain};

/// Reads `text` as `format`. `csv_columns` overrides the guessed CSV columns.
pub fn parse_list(
    text: &str,
    format: ListFormat,
    csv_columns: Option<&[CsvField]>,
) -> Result<ParsedList, ParseError> {
    match format {
        ListFormat::PlainText
        | ListFormat::Arena
        | ListFormat::MtgoText
        | ListFormat::Archidekt => Ok(parse_text(text, format)),
        ListFormat::MtgoDek => parse_dek(text),
        ListFormat::Csv => parse_csv(text, csv_columns),
        ListFormat::GrimoireJson => parse_json(text),
    }
}

/// Writes a deck as `format`; `None` for formats Grimoire only reads.
pub fn write_list(deck: &ExportDeck, format: ListFormat) -> Option<String> {
    Some(match format {
        ListFormat::PlainText => write_plain(deck),
        ListFormat::Arena => write_arena(deck),
        ListFormat::MtgoText => write_mtgo(deck),
        ListFormat::MtgoDek => write_dek(deck),
        ListFormat::Csv => write_csv(deck),
        ListFormat::GrimoireJson => write_json(deck),
        ListFormat::Archidekt => return None,
    })
}

/// Gathers what the writers need from the card data: layouts, chosen
/// printings and MTGO IDs. Entries whose card is missing from the card data
/// are written by name.
pub fn prepare_export(
    db: &CardDb,
    deck: &Deck,
    card_data: Option<String>,
    exported_at: String,
) -> Result<ExportDeck, DbError> {
    let mut entries = Vec::with_capacity(deck.entries.len());
    for e in &deck.entries {
        let layout = db
            .card_display(&e.oracle_id)?
            .map(|d| d.layout)
            .unwrap_or_default();
        let printing = match &e.printing_id {
            Some(id) => db
                .entry_printing(&e.oracle_id, Some(id))?
                .filter(|p| &p.printing_id == id),
            None => None,
        };
        let mtgo_id = match printing.as_ref().and_then(|p| p.mtgo_id) {
            Some(id) => Some(id),
            None => db.mtgo_id_of(&e.oracle_id)?,
        };
        entries.push(ExportEntry {
            entry: e.clone(),
            layout,
            printing,
            mtgo_id,
        });
    }
    Ok(ExportDeck {
        name: deck.name.clone(),
        format: deck.format,
        description: deck.description.clone(),
        entries,
        card_data,
        exported_at,
    })
}
