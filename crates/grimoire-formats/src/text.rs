//! Line-based formats: plain text and Moxfield text (IO-01), MTG Arena
//! (IO-02), MTGO `.txt` (IO-03) and Archidekt text (IO-04).

use std::fmt::Write as _;

use grimoire_core::deck::Zone;

use crate::line::parse_line;
use crate::model::{
    ExportDeck, ExportEntry, LineIssue, ListFormat, NameStyle, ParsedLine, ParsedList, styled_name,
    zone_word,
};

/// A line that starts a section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Header {
    Zone(Zone),
    /// Arena's `About` section (`Name …`).
    About,
    /// A card-type group (`Creatures (20)`) inside the current zone.
    Group,
}

const TYPE_GROUPS: [&str; 18] = [
    "creature",
    "creatures",
    "land",
    "lands",
    "instant",
    "instants",
    "sorcery",
    "sorceries",
    "artifact",
    "artifacts",
    "enchantment",
    "enchantments",
    "planeswalker",
    "planeswalkers",
    "battle",
    "battles",
    "spells",
    "other",
];

fn header(line: &str) -> Option<Header> {
    if line.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let mut s = line.trim_start_matches(['/', '#']).trim();
    s = s.trim_end_matches(':').trim();
    // "Sideboard (15)", "Creatures (20)".
    if let Some(open) = s.rfind('(')
        && s.ends_with(')')
        && s[open + 1..s.len() - 1].chars().all(|c| c.is_ascii_digit())
    {
        s = s[..open].trim().trim_end_matches(':').trim();
    }
    if s.eq_ignore_ascii_case("about") {
        return Some(Header::About);
    }
    if let Some(z) = zone_word(s) {
        return Some(Header::Zone(z));
    }
    let lower = s.to_ascii_lowercase();
    TYPE_GROUPS
        .contains(&lower.as_str())
        .then_some(Header::Group)
}

/// Archidekt puts categories after the card (`[Ramp,Commander{top}]`) and
/// labels at the very end (`^Have,#37d67a^`).
fn archidekt_categories(line: &str) -> (&str, Vec<String>) {
    let mut s = line.trim();
    if let Some(body) = s.strip_suffix('^')
        && let Some(open) = body.rfind('^')
    {
        s = body[..open].trim_end();
    }
    let mut categories = Vec::new();
    if let Some(body) = s.strip_suffix(']')
        && let Some(open) = body.rfind('[')
    {
        for c in body[open + 1..].split(',') {
            let name = c.split('{').next().unwrap_or("").trim();
            if !name.is_empty() {
                categories.push(name.to_owned());
            }
        }
        s = body[..open].trim_end();
    }
    (s, categories)
}

/// Reads a line-based list. `format` says which flavor: Archidekt enables
/// categories; the others share one reader.
pub fn parse_text(text: &str, format: ListFormat) -> ParsedList {
    let mut list = ParsedList::new(format);
    let mut zone: Option<Zone> = None;
    let mut in_about = false;
    let mut headers = false;
    let mut block = 0;
    let mut block_has_cards = false;

    for (i, raw) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let line_no = i + 1;
        let line = raw.trim();
        if line.is_empty() {
            if block_has_cards {
                block += 1;
                block_has_cards = false;
            }
            in_about = false;
            continue;
        }
        if let Some(h) = header(line) {
            match h {
                Header::About => in_about = true,
                Header::Zone(z) => {
                    in_about = false;
                    zone = Some(z);
                }
                Header::Group => {}
            }
            headers = true;
            continue;
        }
        if in_about {
            if let Some(name) = line.strip_prefix("Name ") {
                list.name = Some(name.trim().to_owned());
            }
            continue;
        }
        if line.starts_with("//") || line.starts_with('#') {
            // A leading comment names the deck (Grimoire's plain-text export).
            if list.name.is_none() && list.lines.is_empty() && list.issues.is_empty() {
                let name = line.trim_start_matches(['/', '#']).trim();
                if !name.is_empty() {
                    list.name = Some(name.to_owned());
                }
            }
            continue;
        }

        let (body, categories) = if format == ListFormat::Archidekt {
            archidekt_categories(line)
        } else {
            (line, Vec::new())
        };
        match parse_line(body) {
            Ok(card) => {
                let mut parsed = ParsedLine::from_card_line(line_no, line, card);
                parsed.block = block;
                if parsed.zone.is_none() {
                    parsed.zone = zone;
                }
                for c in categories {
                    match zone_word(&c) {
                        Some(z) if parsed.zone.is_none() || parsed.zone == Some(Zone::Main) => {
                            parsed.zone = Some(z);
                        }
                        Some(_) => {}
                        None => parsed.tags.push(c),
                    }
                }
                list.lines.push(parsed);
                block_has_cards = true;
            }
            Err(e) => list.issues.push(LineIssue {
                line_no,
                text: line.to_owned(),
                message: e.to_string(),
            }),
        }
    }
    list.grouped_by_blank_lines = !headers && list.lines.iter().all(|l| l.zone.is_none());
    list
}

/// Section order in every writer.
const ORDER: [(Zone, &str); 5] = [
    (Zone::Commander, "Commander"),
    (Zone::Companion, "Companion"),
    (Zone::Main, "Deck"),
    (Zone::Sideboard, "Sideboard"),
    (Zone::Maybeboard, "Maybeboard"),
];

fn card_line(out: &mut String, e: &ExportEntry, style: NameStyle, printing: bool) {
    let name = styled_name(&e.entry.name, &e.layout, style);
    let _ = write!(out, "{} {}", e.entry.quantity, name);
    if printing && let Some(p) = &e.printing {
        let _ = write!(
            out,
            " ({}) {}",
            p.set_code.to_ascii_uppercase(),
            p.collector_number
        );
    }
    out.push('\n');
}

fn sections(deck: &ExportDeck, zones: &[(Zone, &str)], style: NameStyle) -> String {
    let mut out = String::new();
    for (zone, title) in zones {
        let mut entries = deck.zone(*zone).peekable();
        if entries.peek().is_none() {
            continue;
        }
        if !out.is_empty() && !out.ends_with("\n\n") {
            out.push('\n');
        }
        out.push_str(title);
        out.push('\n');
        for e in entries {
            card_line(&mut out, e, style, true);
        }
    }
    out
}

/// Plain text with section headers and chosen printings (IO-01). The first
/// line is a `//` comment with the deck name.
pub fn write_plain(deck: &ExportDeck) -> String {
    let mut out = format!("// {}\n\n", deck.name.trim());
    let mut order = ORDER;
    order[2].1 = "Main";
    out.push_str(&sections(deck, &order, NameStyle::Full));
    out
}

/// MTG Arena (IO-02). Arena has no maybeboard, so it is left out.
pub fn write_arena(deck: &ExportDeck) -> String {
    let mut out = format!("About\nName {}\n\n", deck.name.trim());
    out.push_str(&sections(deck, &ORDER[..4], NameStyle::Arena));
    out
}

/// MTGO `.txt` (IO-03): the main deck, a blank line, then the sideboard with
/// commanders and the companion first, as MTGO expects. No maybeboard.
pub fn write_mtgo(deck: &ExportDeck) -> String {
    let mut out = String::new();
    for e in deck.zone(Zone::Main) {
        card_line(&mut out, e, NameStyle::Mtgo, false);
    }
    let side: Vec<&ExportEntry> = [Zone::Commander, Zone::Companion, Zone::Sideboard]
        .into_iter()
        .flat_map(|z| deck.zone(z))
        .collect();
    if !side.is_empty() {
        out.push('\n');
        for e in side {
            card_line(&mut out, e, NameStyle::Mtgo, false);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(list: &ParsedList) -> Vec<(u32, &str, Option<Zone>, usize)> {
        list.lines
            .iter()
            .map(|l| (l.count, l.name.as_str(), l.zone, l.block))
            .collect()
    }

    #[test]
    fn plain_text_with_headers() {
        let text = "\u{feff}// My Deck\r\n\
                    Commander\r\n\
                    1 Thrasios, Triton Hero\r\n\
                    \r\n\
                    Deck\r\n\
                    4x Lightning Bolt (2XM) 117\r\n\
                    Creatures (2)\r\n\
                    2 Llanowar Elves *F*\r\n\
                    \r\n\
                    SIDEBOARD:\r\n\
                    2 Duress\r\n\
                    // a comment\r\n\
                    # another\r\n\
                    Maybeboard\r\n\
                    1 Sol Ring\r\n";
        let list = parse_text(text, ListFormat::PlainText);
        assert_eq!(list.name.as_deref(), Some("My Deck"));
        assert!(!list.grouped_by_blank_lines);
        let got: Vec<_> = summary(&list).iter().map(|l| (l.0, l.1, l.2)).collect();
        assert_eq!(
            got,
            [
                (1, "Thrasios, Triton Hero", Some(Zone::Commander)),
                (4, "Lightning Bolt", Some(Zone::Main)),
                (2, "Llanowar Elves", Some(Zone::Main)),
                (2, "Duress", Some(Zone::Sideboard)),
                (1, "Sol Ring", Some(Zone::Maybeboard)),
            ]
        );
        assert!(list.lines[2].foil);
        assert_eq!(list.lines[1].set_code.as_deref(), Some("2xm"));
        assert_eq!(list.lines[1].line_no, 6);
    }

    #[test]
    fn blank_line_groups() {
        let text = "4 Lightning Bolt\n20 Mountain\n\n\n3 Pyroblast\n";
        let list = parse_text(text, ListFormat::PlainText);
        assert!(list.grouped_by_blank_lines);
        assert_eq!(
            summary(&list),
            [
                (4, "Lightning Bolt", None, 0),
                (20, "Mountain", None, 0),
                (3, "Pyroblast", None, 1)
            ]
        );
    }

    #[test]
    fn bad_lines_are_kept_as_issues() {
        let list = parse_text("4 Lightning Bolt\n0 Forest\n", ListFormat::PlainText);
        assert_eq!(list.lines.len(), 1);
        assert_eq!(list.issues.len(), 1);
        assert_eq!(list.issues[0].line_no, 2);
        assert_eq!(list.issues[0].text, "0 Forest");
    }

    #[test]
    fn arena() {
        let text = "About\nName Gruul Aggro\n\nCompanion\n1 Jegantha, the Wellspring (IKO) 222\n\n\
                    Deck\n4 Llanowar Elves (DAR) 168\n\nSideboard\n2 Duress (M20) 96\n";
        let list = parse_text(text, ListFormat::Arena);
        assert_eq!(list.name.as_deref(), Some("Gruul Aggro"));
        let zones: Vec<_> = list.lines.iter().map(|l| l.zone).collect();
        assert_eq!(
            zones,
            [
                Some(Zone::Companion),
                Some(Zone::Main),
                Some(Zone::Sideboard)
            ]
        );
    }

    #[test]
    fn archidekt_categories_and_labels() {
        let text = "1x Thrasios, Triton Hero (c16) 46 [Commander{top}]\n\
                    1x Sol Ring (cmm) 400 [Ramp,Artifact] ^Have,#37d67a^\n\
                    1x Rhystic Study (pcy) 45 *F* [Maybeboard{noDeck}{noPrice},Draw]\n\
                    1x Forest (unf) 240a\n";
        let list = parse_text(text, ListFormat::Archidekt);
        let got: Vec<_> = list
            .lines
            .iter()
            .map(|l| (l.name.as_str(), l.zone, l.tags.clone(), l.foil))
            .collect();
        assert_eq!(
            got,
            [
                (
                    "Thrasios, Triton Hero",
                    Some(Zone::Commander),
                    vec![],
                    false
                ),
                (
                    "Sol Ring",
                    None,
                    vec!["Ramp".to_owned(), "Artifact".to_owned()],
                    false
                ),
                (
                    "Rhystic Study",
                    Some(Zone::Maybeboard),
                    vec!["Draw".to_owned()],
                    true
                ),
                ("Forest", None, vec![], false),
            ]
        );
        assert_eq!(list.lines[1].collector_number.as_deref(), Some("400"));
        assert!(!list.grouped_by_blank_lines);
    }

    #[test]
    fn card_names_are_not_headers() {
        // "Island" and "Plains" are cards, not type groups.
        for name in ["Island", "Plains", "1 Deck of Many Things"] {
            let list = parse_text(name, ListFormat::PlainText);
            assert_eq!(list.lines.len(), 1, "{name}");
        }
    }
}
