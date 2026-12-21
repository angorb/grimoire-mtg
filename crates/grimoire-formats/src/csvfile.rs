//! CSV with a header row: Grimoire's own, Moxfield's and Archidekt's exports,
//! and any spreadsheet with mapped columns (IO-04, IO-06).

use grimoire_core::deck::Zone;
use grimoire_core::library::{Condition, Finish};

use crate::model::{
    ExportDeck, LineIssue, ListFormat, ParseError, ParsedLine, ParsedList, zone_word,
};

/// What a CSV column holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CsvField {
    Quantity,
    Name,
    SetCode,
    CollectorNumber,
    /// Board or section: main, sideboard, commander…
    Zone,
    /// Tags or categories, separated by commas or semicolons. Zone names
    /// among them (Archidekt's "Commander", "Sideboard") set the zone.
    Tags,
    Note,
    ScryfallId,
    MtgoId,
    /// "foil", "etched", "true", "yes", "1".
    Foil,
    /// Library only (LIB-07): "NM", "Near Mint", "lightly_played"…
    Condition,
    /// Library only: a language code or name ("en", "English", "JA").
    Language,
    /// Library only: "true", "yes", "1" or "proxy" for a proxy.
    Proxy,
    Ignore,
}

impl CsvField {
    pub const ALL: [CsvField; 14] = [
        CsvField::Quantity,
        CsvField::Name,
        CsvField::SetCode,
        CsvField::CollectorNumber,
        CsvField::Zone,
        CsvField::Tags,
        CsvField::Note,
        CsvField::ScryfallId,
        CsvField::MtgoId,
        CsvField::Foil,
        CsvField::Condition,
        CsvField::Language,
        CsvField::Proxy,
        CsvField::Ignore,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            CsvField::Quantity => "quantity",
            CsvField::Name => "name",
            CsvField::SetCode => "set",
            CsvField::CollectorNumber => "collector_number",
            CsvField::Zone => "zone",
            CsvField::Tags => "tags",
            CsvField::Note => "note",
            CsvField::ScryfallId => "scryfall_id",
            CsvField::MtgoId => "mtgo_id",
            CsvField::Foil => "foil",
            CsvField::Condition => "condition",
            CsvField::Language => "language",
            CsvField::Proxy => "proxy",
            CsvField::Ignore => "ignore",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.as_str() == s)
    }

    pub fn label(self) -> &'static str {
        match self {
            CsvField::Quantity => "Quantity",
            CsvField::Name => "Card name",
            CsvField::SetCode => "Set code",
            CsvField::CollectorNumber => "Collector number",
            CsvField::Zone => "Zone / board",
            CsvField::Tags => "Tags / categories",
            CsvField::Note => "Note",
            CsvField::ScryfallId => "Scryfall ID",
            CsvField::MtgoId => "MTGO ID",
            CsvField::Foil => "Foil / finish",
            CsvField::Condition => "Condition",
            CsvField::Language => "Language",
            CsvField::Proxy => "Proxy",
            CsvField::Ignore => "(ignore)",
        }
    }
}

/// A finish as other tools write it: "foil", "etched", "true", "Normal"…
fn finish_word(value: &str) -> Finish {
    match value.trim().to_ascii_lowercase().as_str() {
        "etched" | "foil etched" | "etched foil" => Finish::Etched,
        "foil" | "true" | "yes" | "1" | "y" => Finish::Foil,
        _ => Finish::Nonfoil,
    }
}

fn simplify(header: &str) -> String {
    header
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// A field for each header, by name. Each field is used once at most; later
/// duplicates are ignored. "Edition" is a set code unless an "Edition Code"
/// column exists (Archidekt has both "Edition Name" and "Edition Code").
pub fn guess_columns(headers: &[String]) -> Vec<CsvField> {
    let simple: Vec<String> = headers.iter().map(|h| simplify(h)).collect();
    let has_code_column = simple
        .iter()
        .any(|h| matches!(h.as_str(), "editioncode" | "setcode"));
    let mut used = Vec::new();
    simple
        .iter()
        .map(|h| {
            let field = match h.as_str() {
                "quantity" | "qty" | "count" | "amount" | "copies" => CsvField::Quantity,
                "name" | "card" | "cardname" => CsvField::Name,
                "setcode" | "editioncode" | "set" => CsvField::SetCode,
                "edition" if !has_code_column => CsvField::SetCode,
                "collectornumber" | "collectorsnumber" | "cardnumber" | "cn" | "number" => {
                    CsvField::CollectorNumber
                }
                "zone" | "board" | "section" | "deck" => CsvField::Zone,
                "tags" | "tag" | "category" | "categories" => CsvField::Tags,
                "notes" | "note" | "comment" | "comments" => CsvField::Note,
                "scryfallid" => CsvField::ScryfallId,
                "mtgoid" => CsvField::MtgoId,
                "foil" | "finish" => CsvField::Foil,
                "condition" | "cond" => CsvField::Condition,
                "language" | "lang" => CsvField::Language,
                "proxy" | "kind" => CsvField::Proxy,
                _ => CsvField::Ignore,
            };
            if field != CsvField::Ignore && used.contains(&field) {
                return CsvField::Ignore;
            }
            used.push(field);
            field
        })
        .collect()
}

fn delimiter(text: &str) -> u8 {
    let first = text.lines().next().unwrap_or("");
    let count = |c: char| first.matches(c).count();
    b"\t;,"
        .iter()
        .copied()
        .max_by_key(|&d| (count(d as char), d == b','))
        .unwrap_or(b',')
}

fn reader(text: &str) -> csv::Reader<&[u8]> {
    csv::ReaderBuilder::new()
        .delimiter(delimiter(text))
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(text.trim_start_matches('\u{feff}').as_bytes())
}

/// The header row.
pub fn csv_headers(text: &str) -> Result<Vec<String>, ParseError> {
    let mut r = reader(text);
    let headers = r.headers().map_err(|e| ParseError::Csv(e.to_string()))?;
    Ok(headers.iter().map(str::to_owned).collect())
}

/// Reads a CSV list with the given columns, or guessed ones.
pub fn parse_csv(text: &str, columns: Option<&[CsvField]>) -> Result<ParsedList, ParseError> {
    let headers = csv_headers(text)?;
    let columns = match columns {
        Some(c) => c.to_vec(),
        None => guess_columns(&headers),
    };
    if !columns.contains(&CsvField::Name) {
        return Err(ParseError::NoNameColumn);
    }
    let mut list = ParsedList::new(ListFormat::Csv);
    let mut r = reader(text);
    for (i, row) in r.records().enumerate() {
        // Row 1 is the header.
        let line_no = i + 2;
        let row = match row {
            Ok(r) => r,
            Err(e) => {
                list.issues.push(LineIssue {
                    line_no,
                    text: String::new(),
                    message: e.to_string(),
                });
                continue;
            }
        };
        if row.iter().all(str::is_empty) {
            continue;
        }
        let text_of_row = row.iter().collect::<Vec<_>>().join(", ");
        let mut line = ParsedLine {
            line_no,
            text: text_of_row.clone(),
            count: 1,
            ..ParsedLine::default()
        };
        let mut bad_count = None;
        for (field, value) in columns.iter().zip(row.iter()) {
            if value.is_empty() {
                continue;
            }
            match field {
                CsvField::Quantity => match value.trim_end_matches(['x', 'X']).parse::<u32>() {
                    Ok(n) if (1..=crate::line::MAX_COUNT).contains(&n) => line.count = n,
                    _ => bad_count = Some(value.to_owned()),
                },
                CsvField::Name => line.name = value.to_owned(),
                CsvField::SetCode => line.set_code = Some(value.to_ascii_lowercase()),
                CsvField::CollectorNumber => line.collector_number = Some(value.to_owned()),
                CsvField::Zone => line.zone = Some(zone_word(value).unwrap_or(Zone::Main)),
                CsvField::Tags => {
                    for t in value.split([',', ';']) {
                        let t = t.split('{').next().unwrap_or("").trim();
                        if t.is_empty() {
                            continue;
                        }
                        match zone_word(t) {
                            Some(z) => line.zone = Some(z),
                            None => line.tags.push(t.to_owned()),
                        }
                    }
                }
                CsvField::Note => line.note = value.to_owned(),
                CsvField::ScryfallId => line.scryfall_id = Some(value.to_ascii_lowercase()),
                CsvField::MtgoId => line.mtgo_id = value.parse().ok(),
                CsvField::Foil => {
                    let finish = finish_word(value);
                    line.foil = finish != Finish::Nonfoil;
                    line.finish = Some(finish);
                }
                CsvField::Condition => line.condition = Condition::parse(value),
                CsvField::Language => line.language = crate::collection::language_code(value),
                CsvField::Proxy => {
                    line.proxy = matches!(
                        value.to_ascii_lowercase().as_str(),
                        "true" | "yes" | "1" | "proxy" | "y"
                    );
                }
                CsvField::Ignore => {}
            }
        }
        if let Some(v) = bad_count {
            list.issues.push(LineIssue {
                line_no,
                text: text_of_row,
                message: format!(
                    "\"{v}\" isn't a count between 1 and {}.",
                    crate::line::MAX_COUNT
                ),
            });
        } else if line.name.trim().is_empty() {
            list.issues.push(LineIssue {
                line_no,
                text: text_of_row,
                message: "This row has no card name.".to_owned(),
            });
        } else {
            list.lines.push(line);
        }
    }
    Ok(list)
}

/// Grimoire's CSV: one row per entry, with every field it can hold.
pub fn write_csv(deck: &ExportDeck) -> String {
    let mut w = csv::WriterBuilder::new().from_writer(Vec::new());
    let _ = w.write_record([
        "Quantity",
        "Name",
        "Set",
        "Collector Number",
        "Zone",
        "Tags",
        "Notes",
        "Scryfall ID",
    ]);
    for e in &deck.entries {
        let p = e.printing.as_ref();
        let _ = w.write_record([
            e.entry.quantity.to_string().as_str(),
            e.entry.name.as_str(),
            p.map_or("", |p| p.set_code.as_str()),
            p.map_or("", |p| p.collector_number.as_str()),
            e.entry.zone.as_str(),
            e.entry.tags.join("; ").as_str(),
            e.entry.note.as_str(),
            p.map_or("", |p| p.printing_id.as_str()),
        ]);
    }
    let bytes = w.into_inner().unwrap_or_default();
    String::from_utf8(bytes).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(s: &str) -> Vec<String> {
        s.split(',').map(str::to_owned).collect()
    }

    #[test]
    fn guesses_known_exports() {
        use CsvField::*;
        // Moxfield.
        let got = guess_columns(&headers(
            "Count,Tradelist Count,Name,Edition,Condition,Language,Foil,Tags,Last Modified,Collector Number,Alter,Proxy,Purchase Price",
        ));
        assert_eq!(
            got,
            [
                Quantity,
                Ignore,
                Name,
                SetCode,
                Condition,
                Language,
                Foil,
                Tags,
                Ignore,
                CollectorNumber,
                Ignore,
                Proxy,
                Ignore
            ]
        );
        // ManaBox.
        let got = guess_columns(&headers(
            "Name,Set code,Set name,Collector number,Foil,Rarity,Quantity,ManaBox ID,Scryfall ID,Purchase price,Misprint,Altered,Condition,Language,Purchase price currency",
        ));
        assert_eq!(
            got,
            [
                Name,
                SetCode,
                Ignore,
                CollectorNumber,
                Foil,
                Ignore,
                Quantity,
                Ignore,
                ScryfallId,
                Ignore,
                Ignore,
                Ignore,
                Condition,
                Language,
                Ignore
            ]
        );
        // Archidekt.
        let got = guess_columns(&headers(
            "Quantity,Name,Finish,Edition Name,Edition Code,Category,Scryfall ID,MTGO ID,Collector Number",
        ));
        assert_eq!(
            got,
            [
                Quantity,
                Name,
                Foil,
                Ignore,
                SetCode,
                Tags,
                ScryfallId,
                MtgoId,
                CollectorNumber
            ]
        );
    }

    #[test]
    fn reads_rows_with_quotes_and_categories() {
        let text = "\u{feff}Quantity,Name,Edition Code,Collector Number,Category,Notes\n\
                    1,\"Thrasios, Triton Hero\",c16,46,Commander,\n\
                    1,Sol Ring,cmm,400,\"Ramp,Artifact\",\"Turn 1, ideally\"\n\
                    1,Rhystic Study,,,Maybeboard{noDeck},\n\
                    ,,,,,\n\
                    two,Island,,,,\n\
                    1,,,,,\n";
        let list = parse_csv(text, None).unwrap();
        let got: Vec<_> = list
            .lines
            .iter()
            .map(|l| (l.count, l.name.as_str(), l.zone, l.tags.clone()))
            .collect();
        assert_eq!(
            got,
            [
                (1, "Thrasios, Triton Hero", Some(Zone::Commander), vec![]),
                (
                    1,
                    "Sol Ring",
                    None,
                    vec!["Ramp".to_owned(), "Artifact".to_owned()]
                ),
                (1, "Rhystic Study", Some(Zone::Maybeboard), vec![]),
            ]
        );
        assert_eq!(list.lines[1].note, "Turn 1, ideally");
        assert_eq!(list.lines[1].set_code.as_deref(), Some("cmm"));
        assert_eq!(list.issues.len(), 2, "{:?}", list.issues);
        assert_eq!(list.issues[0].line_no, 6);
    }

    #[test]
    fn semicolons_tabs_and_manual_columns() {
        let list = parse_csv("Anzahl;Karte\n4;Lightning Bolt\n", None);
        assert_eq!(list, Err(ParseError::NoNameColumn));
        let list = parse_csv(
            "Anzahl;Karte\n4;Lightning Bolt\n",
            Some(&[CsvField::Quantity, CsvField::Name]),
        )
        .unwrap();
        assert_eq!(
            (list.lines[0].count, list.lines[0].name.as_str()),
            (4, "Lightning Bolt")
        );

        let list = parse_csv("Count\tName\tBoard\n2\tDuress\tsideboard\n", None).unwrap();
        assert_eq!(list.lines[0].zone, Some(Zone::Sideboard));
    }
}
