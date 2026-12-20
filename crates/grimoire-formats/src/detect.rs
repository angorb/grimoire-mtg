//! Guessing the format of pasted text or an opened file (IO-09).

use crate::model::ListFormat;

/// The likely format of `text`. Plain text when nothing more specific fits.
pub fn detect(text: &str) -> ListFormat {
    let trimmed = text.trim_start_matches('\u{feff}').trim_start();
    if trimmed.starts_with('{') {
        return ListFormat::GrimoireJson;
    }
    if trimmed.starts_with("<?xml") || trimmed.starts_with("<Deck") {
        return ListFormat::MtgoDek;
    }
    let lines: Vec<&str> = trimmed
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if lines.first().is_some_and(|l| is_csv_header(l)) {
        return ListFormat::Csv;
    }
    if lines.iter().any(|l| is_archidekt_line(l)) {
        return ListFormat::Archidekt;
    }
    if lines.iter().any(|l| matches!(*l, "Deck" | "About")) {
        return ListFormat::Arena;
    }
    ListFormat::PlainText
}

/// Whether pasted text looks like a deck list worth offering to import: a
/// structured format, or at least two `N Name` lines.
pub fn looks_like_list(text: &str) -> bool {
    match detect(text) {
        ListFormat::GrimoireJson => text.contains("\"grimoire\""),
        ListFormat::MtgoDek => text.contains("<Cards"),
        ListFormat::Csv | ListFormat::Archidekt | ListFormat::Arena => true,
        ListFormat::PlainText | ListFormat::MtgoText => {
            text.lines()
                .filter(|l| counted_line(l.trim()))
                .take(2)
                .count()
                == 2
        }
    }
}

/// `4 Name` or `4x Name`.
fn counted_line(line: &str) -> bool {
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 {
        return false;
    }
    let rest = &line[digits..];
    let rest = rest.strip_prefix(['x', 'X']).unwrap_or(rest);
    rest.starts_with(char::is_whitespace)
        && rest.trim().chars().next().is_some_and(char::is_alphabetic)
}

fn is_csv_header(line: &str) -> bool {
    if line.starts_with(|c: char| c.is_ascii_digit()) {
        return false;
    }
    let separated = line.contains(',') || line.contains(';') || line.contains('\t');
    let lower = line.to_ascii_lowercase();
    separated && (lower.contains("name") || lower.contains("card"))
}

/// A card line ending in Archidekt categories or labels, not a `[SET]` code.
fn is_archidekt_line(line: &str) -> bool {
    if !line.starts_with(|c: char| c.is_ascii_digit()) {
        return false;
    }
    if line.ends_with('^') && line[..line.len() - 1].contains('^') {
        return true;
    }
    let Some(body) = line.strip_suffix(']') else {
        return false;
    };
    let Some(open) = body.rfind('[') else {
        return false;
    };
    let inside = &body[open + 1..];
    let set_code = !inside.is_empty()
        && inside.len() <= 6
        && inside.chars().all(|c| c.is_ascii_alphanumeric());
    // A line with a "(SET) 123" printing can't also have a "[SET]" code, so
    // brackets after one are categories.
    let after_printing =
        body[..open].trim_end().contains(") ") || body[..open].trim_end().ends_with(')');
    !set_code || after_printing
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_each_format() {
        let cases = [
            (
                "{\"grimoire\":\"deck\",\"schema\":1}",
                ListFormat::GrimoireJson,
            ),
            ("<?xml version=\"1.0\"?>\n<Deck>", ListFormat::MtgoDek),
            ("\u{feff}Quantity,Name,Set\n1,Sol Ring,cmm", ListFormat::Csv),
            ("\"Count\",\"Tradelist Count\",\"Name\"\n", ListFormat::Csv),
            ("Count\tName\n4\tLightning Bolt", ListFormat::Csv),
            ("1x Sol Ring (cmm) 400 [Ramp]", ListFormat::Archidekt),
            (
                "1x Sol Ring (cmm) 400 ^Have,#37d67a^",
                ListFormat::Archidekt,
            ),
            ("Deck\n4 Lightning Bolt (2X2) 117", ListFormat::Arena),
            ("About\nName X\n\nDeck\n1 Forest", ListFormat::Arena),
            ("4 Lightning Bolt\n1 Sol Ring [C21]", ListFormat::PlainText),
            ("Commander\n1 Thrasios, Triton Hero", ListFormat::PlainText),
        ];
        for (text, want) in cases {
            assert_eq!(detect(text), want, "{text}");
        }
    }

    #[test]
    fn offers_to_import_only_lists() {
        assert!(looks_like_list("4 Lightning Bolt\n20 Mountain"));
        assert!(looks_like_list("Deck\n4 Lightning Bolt"));
        assert!(!looks_like_list("4 Lightning Bolt"));
        assert!(!looks_like_list("Meet at 7 tonight\n3 people coming"));
        assert!(!looks_like_list("{\"some\": \"json\"}"));
        assert!(!looks_like_list("just some words"));
    }
}
