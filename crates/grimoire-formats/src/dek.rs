//! MTGO `.dek` XML (IO-03).
//!
//! ```xml
//! <Deck>
//!   <Cards CatID="12345" Quantity="4" Sideboard="false" Name="Lightning Bolt" Annotation="0" />
//! </Deck>
//! ```

use std::fmt::Write as _;

use grimoire_core::deck::Zone;
use quick_xml::Reader;
use quick_xml::escape::escape;
use quick_xml::events::Event;

use crate::model::{
    ExportDeck, LineIssue, ListFormat, NameStyle, ParseError, ParsedLine, ParsedList, styled_name,
};

/// Reads a `.dek` file. Sideboard cards go to the sideboard; commanders,
/// which MTGO keeps in the sideboard, are found later by the import review.
pub fn parse_dek(text: &str) -> Result<ParsedList, ParseError> {
    let mut list = ParsedList::new(ListFormat::MtgoDek);
    let mut reader = Reader::from_str(text.trim_start_matches('\u{feff}'));
    reader.config_mut().trim_text(true);
    let mut seen_deck = false;
    let mut n = 0;
    loop {
        let event = reader
            .read_event()
            .map_err(|e| ParseError::Xml(e.to_string()))?;
        let element = match event {
            Event::Eof => break,
            Event::Start(e) | Event::Empty(e) => e,
            _ => continue,
        };
        match element.local_name().as_ref() {
            "Deck" => seen_deck = true,
            "Cards" => {
                n += 1;
                let mut line = ParsedLine {
                    line_no: n,
                    count: 1,
                    ..ParsedLine::default()
                };
                let mut count_text = None;
                let mut sideboard = false;
                for attr in element.attributes() {
                    let attr = attr.map_err(|e| ParseError::Xml(e.to_string()))?;
                    let value = attr
                        .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                        .map_err(|e| ParseError::Xml(e.to_string()))?;
                    match attr.key.local_name().as_ref() {
                        "Name" => line.name = value.trim().to_owned(),
                        "Quantity" => count_text = Some(value.trim().to_owned()),
                        "Sideboard" => sideboard = value.trim().eq_ignore_ascii_case("true"),
                        "CatID" => line.mtgo_id = value.trim().parse().ok().filter(|&id| id > 0),
                        _ => {}
                    }
                }
                line.text = format!(
                    "{} {}{}",
                    count_text.as_deref().unwrap_or("1"),
                    line.name,
                    if sideboard { " (sideboard)" } else { "" }
                );
                line.zone = Some(if sideboard {
                    Zone::Sideboard
                } else {
                    Zone::Main
                });
                match count_text.map(|c| c.parse::<u32>()) {
                    Some(Ok(c)) if (1..=crate::line::MAX_COUNT).contains(&c) => line.count = c,
                    None => {}
                    _ => {
                        list.issues.push(LineIssue {
                            line_no: n,
                            text: line.text,
                            message: "The quantity isn't a number between 1 and 999.".to_owned(),
                        });
                        continue;
                    }
                }
                if line.name.is_empty() && line.mtgo_id.is_none() {
                    list.issues.push(LineIssue {
                        line_no: n,
                        text: line.text,
                        message: "This card has no name or ID.".to_owned(),
                    });
                    continue;
                }
                list.lines.push(line);
            }
            _ => {}
        }
    }
    if !seen_deck {
        return Err(ParseError::Xml("there is no <Deck> element".to_owned()));
    }
    // MTGO keeps commanders in the sideboard; treat a sideboard of one or two
    // cards in a 100-card list like a blank-line group so review can spot them.
    let side: u32 = list
        .lines
        .iter()
        .filter(|l| l.zone == Some(Zone::Sideboard))
        .map(|l| l.count)
        .sum();
    let total: u32 = list.lines.iter().map(|l| l.count).sum();
    if total == 100 && (1..=2).contains(&side) {
        for l in &mut list.lines {
            l.block = usize::from(l.zone == Some(Zone::Sideboard));
            l.zone = None;
        }
        list.grouped_by_blank_lines = true;
    }
    Ok(list)
}

/// Writes a `.dek` file. Commanders and the companion go in the sideboard,
/// as MTGO expects; the maybeboard is left out. Cards without an MTGO
/// printing get `CatID="0"`, which MTGO matches by name.
pub fn write_dek(deck: &ExportDeck) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <Deck xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\n  \
         <NetDeckID>0</NetDeckID>\n  <PreconstructedDeckID>0</PreconstructedDeckID>\n",
    );
    let zones = [
        (Zone::Main, false),
        (Zone::Commander, true),
        (Zone::Companion, true),
        (Zone::Sideboard, true),
    ];
    for (zone, sideboard) in zones {
        for e in deck.zone(zone) {
            let name = styled_name(&e.entry.name, &e.layout, NameStyle::Mtgo);
            let _ = writeln!(
                out,
                "  <Cards CatID=\"{}\" Quantity=\"{}\" Sideboard=\"{}\" Name=\"{}\" Annotation=\"0\" />",
                e.mtgo_id.unwrap_or(0),
                e.entry.quantity,
                sideboard,
                escape(name.as_str())
            );
        }
    }
    out.push_str("</Deck>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<Deck xmlns:xsd="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
  <NetDeckID>0</NetDeckID>
  <PreconstructedDeckID>0</PreconstructedDeckID>
  <Cards CatID="67196" Quantity="4" Sideboard="false" Name="Lightning Bolt" Annotation="0" />
  <Cards CatID="0" Quantity="2" Sideboard="true" Name="Fire/Ice" Annotation="0" />
  <Cards CatID="1" Quantity="lots" Sideboard="false" Name="Mountain" Annotation="0" />
  <Cards CatID="2" Quantity="1" Sideboard="false" Name="Lim-D&#251;l&apos;s Vault" />
</Deck>"#;

    #[test]
    fn reads_cards() {
        let list = parse_dek(SAMPLE).unwrap();
        let got: Vec<_> = list
            .lines
            .iter()
            .map(|l| (l.count, l.name.as_str(), l.zone, l.mtgo_id))
            .collect();
        assert_eq!(
            got,
            [
                (4, "Lightning Bolt", Some(Zone::Main), Some(67196)),
                (2, "Fire/Ice", Some(Zone::Sideboard), None),
                (1, "Lim-Dûl's Vault", Some(Zone::Main), Some(2)),
            ]
        );
        assert_eq!(list.issues.len(), 1);
        assert!(!list.grouped_by_blank_lines);
    }

    #[test]
    fn rejects_other_xml() {
        assert!(parse_dek("<Other/>").is_err());
        assert!(parse_dek("<Deck><Cards").is_err());
    }
}
