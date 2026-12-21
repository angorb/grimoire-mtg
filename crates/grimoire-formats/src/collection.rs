//! Library (collection) files (LIB-07): turning an import into library lines,
//! and writing the library as CSV for Grimoire, Moxfield, Archidekt and
//! ManaBox.
//!
//! Reading goes through the ordinary CSV reader ([`crate::csvfile`]), which
//! knows each tool's headers; this module adds what only the library needs.

use std::collections::HashMap;

use grimoire_core::library::{Condition, CopyKind, Finish, LibraryItem};

use crate::resolve::{LineChoice, ResolvedList};

/// Scryfall language codes, with the names other tools write.
const LANGUAGES: [(&str, &[&str]); 17] = [
    ("en", &["english"]),
    ("es", &["spanish", "espanol", "español", "sp"]),
    ("fr", &["french", "francais", "français"]),
    ("de", &["german", "deutsch"]),
    ("it", &["italian", "italiano"]),
    (
        "pt",
        &[
            "portuguese",
            "portuguesebrazil",
            "portuguese (brazil)",
            "brazilian",
        ],
    ),
    ("ja", &["japanese", "jp"]),
    ("ko", &["korean", "kr"]),
    ("ru", &["russian"]),
    (
        "zhs",
        &[
            "chinesesimplified",
            "simplifiedchinese",
            "chinese simplified",
            "simplified chinese",
            "zh",
            "zhcn",
            "cs",
            "chinese",
        ],
    ),
    (
        "zht",
        &[
            "chinesetraditional",
            "traditionalchinese",
            "chinese traditional",
            "traditional chinese",
            "zhtw",
            "ct",
        ],
    ),
    ("he", &["hebrew"]),
    ("la", &["latin"]),
    ("grc", &["ancientgreek", "ancient greek", "greek"]),
    ("ar", &["arabic"]),
    ("sa", &["sanskrit"]),
    ("ph", &["phyrexian"]),
];

/// The Scryfall language code for a code or name another tool wrote
/// ("EN", "English", "Chinese Simplified", "zh_CN"). `None` when unknown.
pub fn language_code(value: &str) -> Option<String> {
    let lower = value.trim().to_lowercase();
    if lower.is_empty() {
        return None;
    }
    let squashed: String = lower.chars().filter(|c| c.is_alphanumeric()).collect();
    LANGUAGES
        .iter()
        .find(|(code, names)| {
            *code == lower
                || *code == squashed
                || names.iter().any(|n| *n == lower || *n == squashed)
        })
        .map(|(code, _)| (*code).to_owned())
}

/// The English name of a language code, for the files that want names.
fn language_name(code: &str) -> &str {
    match code {
        "en" => "English",
        "es" => "Spanish",
        "fr" => "French",
        "de" => "German",
        "it" => "Italian",
        "pt" => "Portuguese",
        "ja" => "Japanese",
        "ko" => "Korean",
        "ru" => "Russian",
        "zhs" => "Chinese Simplified",
        "zht" => "Chinese Traditional",
        "he" => "Hebrew",
        "la" => "Latin",
        "grc" => "Ancient Greek",
        "ar" => "Arabic",
        "sa" => "Sanskrit",
        "ph" => "Phyrexian",
        other => other,
    }
}

/// The library lines an import makes: matched lines (or the user's picks),
/// with lines that share every detail added together. `default_kind` is for
/// lines the file doesn't mark as proxies.
pub fn build_library_items(
    list: &ResolvedList,
    choices: &HashMap<usize, LineChoice>,
    default_kind: CopyKind,
) -> Vec<LibraryItem> {
    let mut items: Vec<LibraryItem> = Vec::new();
    for (i, l) in list.lines.iter().enumerate() {
        let (oracle_id, name, printing_id) = match (choices.get(&i), &l.found) {
            (Some(LineChoice::Skip), _) | (None | Some(LineChoice::Keep), None) => continue,
            (Some(LineChoice::Card { oracle_id, name }), _) => {
                (oracle_id.clone(), name.clone(), None)
            }
            (None | Some(LineChoice::Keep), Some(m)) => {
                (m.oracle_id.clone(), m.name.clone(), l.printing_id.clone())
            }
        };
        let line = &l.line;
        let mut item = LibraryItem::new(&oracle_id, &name, line.count);
        item.printing_id = printing_id;
        item.kind = if line.proxy {
            CopyKind::Proxy
        } else {
            default_kind
        };
        item.finish = line.finish.unwrap_or(if line.foil {
            Finish::Foil
        } else {
            Finish::Nonfoil
        });
        item.condition = line.condition;
        if let Some(lang) = &line.language {
            item.language.clone_from(lang);
        }
        item.note = line.note.trim().to_owned();
        match items.iter_mut().find(|x| x.identity() == item.identity()) {
            Some(x) => {
                x.quantity = x.quantity.saturating_add(item.quantity);
                if x.note.is_empty() {
                    x.note = item.note;
                }
            }
            None => items.push(item),
        }
    }
    items
}

/// The tools a library can be written for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CollectionFormat {
    /// Grimoire JSON: the lossless backup (LIB-08).
    GrimoireJson,
    Grimoire,
    Moxfield,
    Archidekt,
    ManaBox,
}

impl CollectionFormat {
    pub const ALL: [CollectionFormat; 5] = [
        CollectionFormat::GrimoireJson,
        CollectionFormat::Grimoire,
        CollectionFormat::Moxfield,
        CollectionFormat::Archidekt,
        CollectionFormat::ManaBox,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            CollectionFormat::GrimoireJson => "grimoire_json",
            CollectionFormat::Grimoire => "grimoire",
            CollectionFormat::Moxfield => "moxfield",
            CollectionFormat::Archidekt => "archidekt",
            CollectionFormat::ManaBox => "manabox",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.as_str() == s)
    }

    pub fn label(self) -> &'static str {
        match self {
            CollectionFormat::GrimoireJson => "Grimoire JSON (backup)",
            CollectionFormat::Grimoire => "Grimoire CSV (every detail)",
            CollectionFormat::Moxfield => "Moxfield collection CSV",
            CollectionFormat::Archidekt => "Archidekt collection CSV",
            CollectionFormat::ManaBox => "ManaBox CSV",
        }
    }

    /// Whether the tool records proxies. Proxies are left out for the
    /// others, so they aren't taken for real cards.
    pub fn has_proxies(self) -> bool {
        matches!(
            self,
            CollectionFormat::GrimoireJson
                | CollectionFormat::Grimoire
                | CollectionFormat::Moxfield
        )
    }

    pub fn extension(self) -> &'static str {
        match self {
            CollectionFormat::GrimoireJson => "json",
            _ => "csv",
        }
    }

    pub fn file_name(self) -> &'static str {
        match self {
            CollectionFormat::GrimoireJson => "library.json",
            CollectionFormat::Grimoire => "library.csv",
            CollectionFormat::Moxfield => "library-moxfield.csv",
            CollectionFormat::Archidekt => "library-archidekt.csv",
            CollectionFormat::ManaBox => "library-manabox.csv",
        }
    }
}

/// One library line with the printing details a file needs.
#[derive(Debug, Clone, PartialEq)]
pub struct CollectionRow {
    pub item: LibraryItem,
    pub set_code: Option<String>,
    pub set_name: Option<String>,
    pub collector_number: Option<String>,
}

/// When and from what card data a file is written (Grimoire JSON only).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileStamp {
    /// RFC 3339.
    pub exported_at: String,
    /// `YYYY-MM-DD`.
    pub card_data: Option<String>,
}

/// A written library file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectionExport {
    pub text: String,
    /// Proxy lines left out because the tool has no place for them.
    pub proxies_left_out: u32,
}

fn condition_words(c: Option<Condition>, format: CollectionFormat) -> &'static str {
    let Some(c) = c else {
        // Most tools want a condition; near mint is their default.
        return match format {
            CollectionFormat::GrimoireJson | CollectionFormat::Grimoire => "",
            CollectionFormat::Moxfield => "Near Mint",
            CollectionFormat::Archidekt => "NM",
            CollectionFormat::ManaBox => "near_mint",
        };
    };
    match format {
        CollectionFormat::GrimoireJson
        | CollectionFormat::Grimoire
        | CollectionFormat::Archidekt => c.as_str(),
        CollectionFormat::Moxfield => match c {
            Condition::NM => "Near Mint",
            Condition::LP => "Lightly Played",
            Condition::MP => "Moderately Played",
            Condition::HP => "Heavily Played",
            Condition::DMG => "Damaged",
        },
        CollectionFormat::ManaBox => match c {
            Condition::NM => "near_mint",
            Condition::LP => "light_played",
            Condition::MP => "played",
            Condition::HP => "poor",
            Condition::DMG => "poor",
        },
    }
}

/// Writes the library for a tool. Rows for "any printing" leave the set
/// empty so the tool picks one.
pub fn write_collection(
    rows: &[CollectionRow],
    format: CollectionFormat,
    stamp: &FileStamp,
) -> CollectionExport {
    if format == CollectionFormat::GrimoireJson {
        let lines: Vec<crate::json::JsonLibraryLine<'_>> = rows
            .iter()
            .map(|r| crate::json::JsonLibraryLine {
                item: &r.item,
                set_code: r.set_code.as_deref(),
                collector_number: r.collector_number.as_deref(),
            })
            .collect();
        return CollectionExport {
            text: crate::json::write_library_json(
                &lines,
                &stamp.exported_at,
                stamp.card_data.as_deref(),
            ),
            proxies_left_out: 0,
        };
    }
    let mut w = csv::WriterBuilder::new()
        .quote_style(if format == CollectionFormat::Moxfield {
            csv::QuoteStyle::Always
        } else {
            csv::QuoteStyle::Necessary
        })
        .from_writer(Vec::new());
    let header: &[&str] = match format {
        CollectionFormat::GrimoireJson | CollectionFormat::Grimoire => &[
            "Quantity",
            "Name",
            "Set",
            "Collector Number",
            "Kind",
            "Finish",
            "Condition",
            "Language",
            "Scryfall ID",
            "Notes",
        ],
        CollectionFormat::Moxfield => &[
            "Count",
            "Tradelist Count",
            "Name",
            "Edition",
            "Condition",
            "Language",
            "Foil",
            "Tags",
            "Last Modified",
            "Collector Number",
            "Alter",
            "Proxy",
            "Purchase Price",
        ],
        CollectionFormat::Archidekt => &[
            "Quantity",
            "Name",
            "Finish",
            "Condition",
            "Language",
            "Edition Name",
            "Edition Code",
            "Scryfall ID",
            "Collector Number",
        ],
        CollectionFormat::ManaBox => &[
            "Name",
            "Set code",
            "Set name",
            "Collector number",
            "Foil",
            "Quantity",
            "Scryfall ID",
            "Condition",
            "Language",
        ],
    };
    let _ = w.write_record(header);
    let mut left_out = 0u32;
    for row in rows {
        let item = &row.item;
        if item.kind == CopyKind::Proxy && !format.has_proxies() {
            left_out += 1;
            continue;
        }
        let quantity = item.quantity.to_string();
        let set = row.set_code.as_deref().unwrap_or("");
        let set_name = row.set_name.as_deref().unwrap_or("");
        let number = row.collector_number.as_deref().unwrap_or("");
        let id = item.printing_id.as_deref().unwrap_or("");
        let condition = condition_words(item.condition, format);
        let record: Vec<&str> = match format {
            CollectionFormat::GrimoireJson | CollectionFormat::Grimoire => vec![
                &quantity,
                &item.name,
                set,
                number,
                item.kind.as_str(),
                item.finish.as_str(),
                condition,
                &item.language,
                id,
                &item.note,
            ],
            CollectionFormat::Moxfield => vec![
                &quantity,
                "0",
                &item.name,
                set,
                condition,
                language_name(&item.language),
                match item.finish {
                    Finish::Nonfoil => "",
                    Finish::Foil => "foil",
                    Finish::Etched => "etched",
                },
                "",
                "",
                number,
                "False",
                if item.kind == CopyKind::Proxy {
                    "True"
                } else {
                    "False"
                },
                "",
            ],
            CollectionFormat::Archidekt => vec![
                &quantity,
                &item.name,
                match item.finish {
                    Finish::Nonfoil => "Normal",
                    Finish::Foil => "Foil",
                    Finish::Etched => "Etched",
                },
                condition,
                &item.language,
                set_name,
                set,
                id,
                number,
            ],
            CollectionFormat::ManaBox => vec![
                &item.name,
                set,
                set_name,
                number,
                match item.finish {
                    Finish::Nonfoil => "normal",
                    Finish::Foil => "foil",
                    Finish::Etched => "etched",
                },
                &quantity,
                id,
                condition,
                &item.language,
            ],
        };
        let _ = w.write_record(record);
    }
    let text = w
        .into_inner()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    CollectionExport {
        text,
        proxies_left_out: left_out,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_codes_and_names() {
        for (input, code) in [
            ("en", "en"),
            ("EN", "en"),
            ("English", "en"),
            ("Japanese", "ja"),
            ("JA", "ja"),
            ("Chinese Simplified", "zhs"),
            ("zh_CN", "zhs"),
            ("Traditional Chinese", "zht"),
            ("Portuguese (Brazil)", "pt"),
            ("Phyrexian", "ph"),
        ] {
            assert_eq!(language_code(input).as_deref(), Some(code), "{input}");
        }
        assert_eq!(language_code("Klingon"), None);
        assert_eq!(language_code(""), None);
    }

    fn row(name: &str, kind: CopyKind, finish: Finish) -> CollectionRow {
        let mut item = LibraryItem::new("o", name, 2);
        item.kind = kind;
        item.finish = finish;
        item.condition = Some(Condition::LP);
        item.language = "ja".into();
        item.printing_id = Some("0852f9f3-d7ef-4d31-93e3-93bc7c5a4ec9".into());
        CollectionRow {
            item,
            set_code: Some("fdc".into()),
            set_name: Some("Foundations Jumpstart".into()),
            collector_number: Some("163".into()),
        }
    }

    /// Every writer's file reads back with the same details.
    #[test]
    fn written_files_read_back() {
        let rows = [
            row("Lightning Bolt", CopyKind::Real, Finish::Foil),
            row("Sol Ring", CopyKind::Real, Finish::Etched),
            row("Counterspell", CopyKind::Proxy, Finish::Nonfoil),
        ];
        for format in CollectionFormat::ALL {
            let out = write_collection(&rows, format, &FileStamp::default());
            let list = crate::parse_list(&out.text, crate::detect(&out.text), None).unwrap();
            assert!(list.issues.is_empty(), "{format:?}: {:?}", list.issues);
            let expected = if format.has_proxies() { 3 } else { 2 };
            assert_eq!(list.lines.len(), expected, "{format:?}");
            assert_eq!(out.proxies_left_out, 3 - expected as u32);
            let bolt = &list.lines[0];
            assert_eq!(bolt.name, "Lightning Bolt");
            assert_eq!(bolt.count, 2);
            assert_eq!(bolt.set_code.as_deref(), Some("fdc"), "{format:?}");
            assert_eq!(bolt.collector_number.as_deref(), Some("163"));
            assert_eq!(bolt.finish, Some(Finish::Foil), "{format:?}");
            assert_eq!(list.lines[1].finish, Some(Finish::Etched), "{format:?}");
            assert_eq!(bolt.language.as_deref(), Some("ja"), "{format:?}");
            assert_eq!(bolt.condition, Some(Condition::LP), "{format:?}");
            assert!(!bolt.proxy);
            if format.has_proxies() {
                assert!(list.lines[2].proxy, "{format:?}");
            }
        }
    }

    #[test]
    fn moxfield_quotes_every_field() {
        let out = write_collection(
            &[row("Lightning Bolt", CopyKind::Real, Finish::Nonfoil)],
            CollectionFormat::Moxfield,
            &FileStamp::default(),
        );
        let mut lines = out.text.lines();
        assert_eq!(
            lines.next(),
            Some(
                "\"Count\",\"Tradelist Count\",\"Name\",\"Edition\",\"Condition\",\"Language\",\"Foil\",\"Tags\",\"Last Modified\",\"Collector Number\",\"Alter\",\"Proxy\",\"Purchase Price\""
            )
        );
        assert_eq!(
            lines.next(),
            Some(
                "\"2\",\"0\",\"Lightning Bolt\",\"fdc\",\"Lightly Played\",\"Japanese\",\"\",\"\",\"\",\"163\",\"False\",\"False\",\"\""
            )
        );
    }
}
