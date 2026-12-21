//! Grimoire's own files (IO-07, LIB-08): a deck, or the library. Lossless:
//! notes, tags, chosen printings, description and format all survive, and
//! for the library kind, finish, condition and language. Documented in
//! `docs/formats/grimoire-json.md`.

use grimoire_core::deck::{DeckFormat, Zone};
use grimoire_core::library::{Condition, Finish};
use serde::{Deserialize, Serialize};

use crate::model::{ExportDeck, LineIssue, ListFormat, ParseError, ParsedLine, ParsedList};

/// The newest schema this version reads and the one it writes.
pub const SCHEMA: u64 = 1;

#[derive(Debug, Serialize, Deserialize)]
struct File {
    grimoire: String,
    schema: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    exported_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    card_data: Option<String>,
    deck: FileDeck,
}

#[derive(Debug, Serialize, Deserialize)]
struct FileDeck {
    name: String,
    format: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    entries: Vec<FileEntry>,
}

#[derive(Debug, Serialize, Deserialize)]
struct FileEntry {
    zone: String,
    quantity: u32,
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    oracle_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    printing: Option<FilePrinting>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tags: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    note: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct FilePrinting {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scryfall_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    set: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    collector_number: Option<String>,
}

/// A library file (LIB-08).
#[derive(Debug, Serialize, Deserialize)]
struct LibraryFile {
    grimoire: String,
    schema: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    exported_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    card_data: Option<String>,
    #[serde(default)]
    library: Vec<FileItem>,
}

#[derive(Debug, Serialize, Deserialize)]
struct FileItem {
    quantity: u32,
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    oracle_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    printing: Option<FilePrinting>,
    /// `real` or `proxy`.
    #[serde(default = "real")]
    kind: String,
    /// `nonfoil`, `foil` or `etched`.
    #[serde(default = "nonfoil")]
    finish: String,
    #[serde(default = "english")]
    language: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    condition: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    note: String,
}

fn real() -> String {
    "real".to_owned()
}
fn nonfoil() -> String {
    "nonfoil".to_owned()
}
fn english() -> String {
    "en".to_owned()
}

/// One library line with its printing, for [`write_library_json`].
#[derive(Debug, Clone, PartialEq)]
pub struct JsonLibraryLine<'a> {
    pub item: &'a grimoire_core::library::LibraryItem,
    pub set_code: Option<&'a str>,
    pub collector_number: Option<&'a str>,
}

/// Reads a Grimoire deck or library file. Unknown fields are ignored; a newer
/// schema is refused with a message saying so.
pub fn parse_json(text: &str) -> Result<ParsedList, ParseError> {
    let value: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|e| ParseError::Json(e.to_string()))?;
    let kind = value.get("grimoire").and_then(|v| v.as_str());
    if kind != Some("deck") && kind != Some("library") {
        return Err(ParseError::NotGrimoire);
    }
    let schema = value
        .get("schema")
        .and_then(serde_json::Value::as_u64)
        .ok_or(ParseError::NotGrimoire)?;
    if schema > SCHEMA {
        return Err(ParseError::NewerSchema {
            found: schema,
            known: SCHEMA,
        });
    }
    if kind == Some("library") {
        let file: LibraryFile =
            serde_json::from_value(value).map_err(|e| ParseError::Json(e.to_string()))?;
        return Ok(library_list(file));
    }
    let file: File = serde_json::from_value(value).map_err(|e| ParseError::Json(e.to_string()))?;

    let mut list = ParsedList::new(ListFormat::GrimoireJson);
    list.name = Some(file.deck.name);
    list.deck_format = DeckFormat::parse(&file.deck.format);
    list.description = Some(file.deck.description);
    for (i, e) in file.deck.entries.into_iter().enumerate() {
        let line_no = i + 1;
        let text = format!("{} {}", e.quantity, e.name);
        if e.quantity == 0 || e.quantity > crate::line::MAX_COUNT {
            list.issues.push(LineIssue {
                line_no,
                text,
                message: "The quantity must be between 1 and 999.".to_owned(),
            });
            continue;
        }
        let printing = e.printing.unwrap_or(FilePrinting {
            scryfall_id: None,
            set: None,
            collector_number: None,
        });
        list.lines.push(ParsedLine {
            line_no,
            text,
            count: e.quantity,
            name: e.name,
            set_code: printing.set.map(|s| s.to_ascii_lowercase()),
            collector_number: printing.collector_number,
            zone: Some(Zone::parse(&e.zone).unwrap_or(Zone::Main)),
            tags: e.tags,
            note: e.note,
            oracle_id: e.oracle_id,
            scryfall_id: printing.scryfall_id,
            ..ParsedLine::default()
        });
    }
    Ok(list)
}

fn library_list(file: LibraryFile) -> ParsedList {
    let mut list = ParsedList::new(ListFormat::GrimoireJson);
    list.name = Some("Library".to_owned());
    for (i, e) in file.library.into_iter().enumerate() {
        let line_no = i + 1;
        let text = format!("{} {}", e.quantity, e.name);
        if e.quantity == 0 {
            list.issues.push(LineIssue {
                line_no,
                text,
                message: "The quantity must be at least 1.".to_owned(),
            });
            continue;
        }
        let printing = e.printing.unwrap_or(FilePrinting {
            scryfall_id: None,
            set: None,
            collector_number: None,
        });
        let finish = Finish::parse(&e.finish).unwrap_or_default();
        list.lines.push(ParsedLine {
            line_no,
            text,
            count: e.quantity,
            name: e.name,
            set_code: printing.set.map(|s| s.to_ascii_lowercase()),
            collector_number: printing.collector_number,
            note: e.note,
            oracle_id: e.oracle_id,
            scryfall_id: printing.scryfall_id,
            foil: finish != Finish::Nonfoil,
            finish: Some(finish),
            condition: e.condition.as_deref().and_then(Condition::parse),
            language: crate::collection::language_code(&e.language),
            proxy: e.kind == "proxy",
            ..ParsedLine::default()
        });
    }
    list
}

/// Writes the library as a Grimoire file (pretty-printed, schema 1) (LIB-08).
pub fn write_library_json(
    lines: &[JsonLibraryLine<'_>],
    exported_at: &str,
    card_data: Option<&str>,
) -> String {
    let file = LibraryFile {
        grimoire: "library".to_owned(),
        schema: SCHEMA,
        exported_at: Some(exported_at.to_owned()),
        card_data: card_data.map(str::to_owned),
        library: lines
            .iter()
            .map(|l| FileItem {
                quantity: l.item.quantity,
                name: l.item.name.clone(),
                oracle_id: Some(l.item.oracle_id.clone()),
                printing: l.item.printing_id.as_ref().map(|id| FilePrinting {
                    scryfall_id: Some(id.clone()),
                    set: l.set_code.map(str::to_owned),
                    collector_number: l.collector_number.map(str::to_owned),
                }),
                kind: l.item.kind.as_str().to_owned(),
                finish: l.item.finish.as_str().to_owned(),
                language: l.item.language.clone(),
                condition: l.item.condition.map(|c| c.as_str().to_owned()),
                note: l.item.note.clone(),
            })
            .collect(),
    };
    let mut out = serde_json::to_string_pretty(&file).unwrap_or_default();
    out.push('\n');
    out
}

/// Writes a Grimoire deck file (pretty-printed, schema 1).
pub fn write_json(deck: &ExportDeck) -> String {
    let file = File {
        grimoire: "deck".to_owned(),
        schema: SCHEMA,
        exported_at: Some(deck.exported_at.clone()),
        card_data: deck.card_data.clone(),
        deck: FileDeck {
            name: deck.name.clone(),
            format: deck.format.as_str().to_owned(),
            description: deck.description.clone(),
            entries: deck
                .entries
                .iter()
                .map(|e| FileEntry {
                    zone: e.entry.zone.as_str().to_owned(),
                    quantity: e.entry.quantity,
                    name: e.entry.name.clone(),
                    oracle_id: Some(e.entry.oracle_id.clone()),
                    printing: e.printing.as_ref().map(|p| FilePrinting {
                        scryfall_id: Some(p.printing_id.clone()),
                        set: Some(p.set_code.clone()),
                        collector_number: Some(p.collector_number.clone()),
                    }),
                    tags: e.entry.tags.clone(),
                    note: e.entry.note.clone(),
                })
                .collect(),
        },
    };
    let mut out = serde_json::to_string_pretty(&file).unwrap_or_default();
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_file() {
        let text = r#"{
          "grimoire": "deck", "schema": 1, "future_field": true,
          "deck": {
            "name": "Bant Partners", "format": "commander", "description": "Hi",
            "entries": [
              {"zone": "commander", "quantity": 1, "name": "Thrasios, Triton Hero",
               "oracle_id": "abc", "printing": {"scryfall_id": "def", "set": "C16", "collector_number": "46"},
               "tags": ["Ramp"], "note": "Go"},
              {"zone": "main", "quantity": 0, "name": "Nothing"},
              {"zone": "mystery", "quantity": 2, "name": "Island"}
            ]
          }
        }"#;
        let list = parse_json(text).unwrap();
        assert_eq!(list.name.as_deref(), Some("Bant Partners"));
        assert_eq!(list.deck_format, Some(DeckFormat::Commander));
        assert_eq!(list.description.as_deref(), Some("Hi"));
        assert_eq!(list.lines.len(), 2);
        let t = &list.lines[0];
        assert_eq!(t.zone, Some(Zone::Commander));
        assert_eq!(t.oracle_id.as_deref(), Some("abc"));
        assert_eq!(t.scryfall_id.as_deref(), Some("def"));
        assert_eq!(t.set_code.as_deref(), Some("c16"));
        assert_eq!(t.tags, ["Ramp"]);
        assert_eq!(t.note, "Go");
        assert_eq!(list.lines[1].zone, Some(Zone::Main));
        assert_eq!(list.issues.len(), 1);
    }

    #[test]
    fn refuses_other_json_and_newer_schemas() {
        assert_eq!(parse_json("{\"a\":1}"), Err(ParseError::NotGrimoire));
        assert_eq!(
            parse_json("{\"grimoire\":\"deck\",\"schema\":2,\"deck\":{}}"),
            Err(ParseError::NewerSchema { found: 2, known: 1 })
        );
        assert!(matches!(parse_json("{oops"), Err(ParseError::Json(_))));
    }
}
