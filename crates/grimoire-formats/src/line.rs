//! One deck-list line: `3 Lightning Bolt`, `3x Lightning Bolt (2XM) 117`,
//! `SB: 2 Duress`, `1 Atraxa, Praetors' Voice *CMDR*` (DECK-04, and the base of
//! the M4 text parsers).

use grimoire_core::deck::Zone;

/// A parsed line: how many of which card, and optionally which printing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardLine {
    pub count: u32,
    pub name: String,
    /// Lowercase set code, from `(SET)` or `[SET]`.
    pub set_code: Option<String>,
    pub collector_number: Option<String>,
    /// A zone the line names itself (`SB:` prefix, `*CMDR*` marker).
    pub zone: Option<Zone>,
    pub foil: bool,
}

/// Why a line can't be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LineError {
    #[error("Type a card name, like \"3 Lightning Bolt\".")]
    Empty,
    #[error("The count must be between 1 and {max}.")]
    BadCount { max: u32 },
}

/// The largest count one line may ask for.
pub const MAX_COUNT: u32 = 999;

/// Parses one line.
pub fn parse_line(line: &str) -> Result<CardLine, LineError> {
    let mut rest = line.trim();
    let mut zone = None;

    // "SB: 2 Duress" (MTGO / plain text sideboard prefix).
    if let Some(after) = strip_prefix_ci(rest, "SB:") {
        zone = Some(Zone::Sideboard);
        rest = after.trim_start();
    }

    // Markers at the end: *CMDR*, *F*, *E* (Moxfield).
    let mut foil = false;
    loop {
        let trimmed = rest.trim_end();
        let Some(body) = trimmed.strip_suffix('*') else {
            break;
        };
        let Some(star) = body.rfind('*') else { break };
        let marker = &body[star + 1..];
        match marker.to_ascii_uppercase().as_str() {
            "CMDR" => zone = Some(Zone::Commander),
            "F" | "E" | "FOIL" | "ETCHED" => foil = true,
            _ => break,
        }
        rest = &body[..star];
    }
    rest = rest.trim();

    // Count: "3 ", "3x ", "3X ".
    let mut count = 1;
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 {
        let after = &rest[digits..];
        let after = after
            .strip_prefix(['x', 'X'])
            .filter(|a| a.starts_with(char::is_whitespace))
            .unwrap_or(after);
        if after.starts_with(char::is_whitespace) {
            count = rest[..digits]
                .parse::<u32>()
                .ok()
                .filter(|n| (1..=MAX_COUNT).contains(n))
                .ok_or(LineError::BadCount { max: MAX_COUNT })?;
            rest = after.trim_start();
        }
    }

    // Printing: "(SET) 123" or "[SET] 123" at the end.
    let (name, set_code, collector_number) = split_printing(rest);
    let name = name.trim();
    if name.is_empty() {
        return Err(LineError::Empty);
    }
    Ok(CardLine {
        count,
        name: name.to_owned(),
        set_code,
        collector_number,
        zone,
        foil,
    })
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &s[prefix.len()..])
}

fn split_printing(s: &str) -> (&str, Option<String>, Option<String>) {
    let s = s.trim_end();
    // Optional collector number after the set: "123", "123a", "★12", "2022-1".
    let (head, number) = match s.rsplit_once(char::is_whitespace) {
        Some((head, last))
            if last.chars().any(|c| c.is_ascii_digit())
                && !last.ends_with([')', ']'])
                && head.trim_end().ends_with([')', ']']) =>
        {
            (head.trim_end(), Some(last.to_owned()))
        }
        _ => (s, None),
    };
    let close = match head.chars().last() {
        Some(')') => '(',
        Some(']') => '[',
        _ => return (s, None, None),
    };
    let Some(open) = head.rfind(close) else {
        return (s, None, None);
    };
    let code = &head[open + 1..head.len() - 1];
    let valid =
        !code.is_empty() && code.len() <= 6 && code.chars().all(|c| c.is_ascii_alphanumeric());
    if !valid {
        return (s, None, None);
    }
    (&head[..open], Some(code.to_ascii_lowercase()), number)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(count: u32, name: &str) -> CardLine {
        CardLine {
            count,
            name: name.to_owned(),
            set_code: None,
            collector_number: None,
            zone: None,
            foil: false,
        }
    }

    #[test]
    fn counts_and_names() {
        let cases = [
            ("Lightning Bolt", line(1, "Lightning Bolt")),
            ("3 Lightning Bolt", line(3, "Lightning Bolt")),
            ("3x Lightning Bolt", line(3, "Lightning Bolt")),
            ("  12X   Forest  ", line(12, "Forest")),
            ("1 Fire // Ice", line(1, "Fire // Ice")),
            (
                "Atraxa, Praetors' Voice",
                line(1, "Atraxa, Praetors' Voice"),
            ),
            // A name that starts with a number stays whole.
            ("1 1996 World Champion", line(1, "1996 World Champion")),
            ("Xenagos, God of Revels", line(1, "Xenagos, God of Revels")),
        ];
        for (text, want) in cases {
            assert_eq!(parse_line(text), Ok(want), "{text}");
        }
    }

    #[test]
    fn printings() {
        let got = parse_line("4 Lightning Bolt (2XM) 117").unwrap();
        assert_eq!(got.set_code.as_deref(), Some("2xm"));
        assert_eq!(got.collector_number.as_deref(), Some("117"));
        assert_eq!(got.name, "Lightning Bolt");

        let got = parse_line("1 Sol Ring [C21]").unwrap();
        assert_eq!(got.set_code.as_deref(), Some("c21"));
        assert_eq!(got.collector_number, None);

        let got = parse_line("1 Forest (UNF) 240a").unwrap();
        assert_eq!(got.collector_number.as_deref(), Some("240a"));

        // Parentheses that aren't a set code stay in the name.
        let got = parse_line("1 Who/What/When/Where/Why (Not a set)").unwrap();
        assert_eq!(got.set_code, None);
        assert_eq!(got.name, "Who/What/When/Where/Why (Not a set)");
    }

    #[test]
    fn zones_and_markers() {
        let got = parse_line("SB: 2 Duress").unwrap();
        assert_eq!((got.count, got.zone), (2, Some(Zone::Sideboard)));

        let got = parse_line("1 Atraxa, Praetors' Voice (2X2) 190 *CMDR*").unwrap();
        assert_eq!(got.zone, Some(Zone::Commander));
        assert_eq!(got.name, "Atraxa, Praetors' Voice");
        assert_eq!(got.set_code.as_deref(), Some("2x2"));

        let got = parse_line("1 Sol Ring *F*").unwrap();
        assert!(got.foil);
        assert_eq!(got.name, "Sol Ring");
    }

    #[test]
    fn errors() {
        assert_eq!(parse_line("   "), Err(LineError::Empty));
        assert_eq!(
            parse_line("0 Forest"),
            Err(LineError::BadCount { max: MAX_COUNT })
        );
        assert_eq!(
            parse_line("100000 Forest"),
            Err(LineError::BadCount { max: MAX_COUNT })
        );
    }
}
