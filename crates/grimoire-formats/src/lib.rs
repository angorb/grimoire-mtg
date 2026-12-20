//! Deck list import/export (IO-01..10). The line parser arrives first, for
//! quick-add (DECK-04); whole-list parsers arrive in M4.

pub mod line;
pub mod resolve;

pub use line::{CardLine, LineError, parse_line};
pub use resolve::{ResolveError, ResolvedLine, resolve_line};

/// A deck list text format Grimoire can read or write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListFormat {
    PlainText,
    Arena,
    MtgoDek,
    GrimoireJson,
}

/// Guesses the format of pasted text (IO-09). Placeholder heuristics until M4.
pub fn detect(text: &str) -> ListFormat {
    let trimmed = text.trim_start();
    if trimmed.starts_with('{') {
        ListFormat::GrimoireJson
    } else if trimmed.starts_with("<?xml") || trimmed.starts_with("<Deck") {
        ListFormat::MtgoDek
    } else if trimmed.lines().any(|l| l.trim() == "Deck") {
        ListFormat::Arena
    } else {
        ListFormat::PlainText
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_obvious_formats() {
        assert_eq!(detect("{\"schema\":1}"), ListFormat::GrimoireJson);
        assert_eq!(
            detect("Deck\n4 Lightning Bolt (2X2) 117"),
            ListFormat::Arena
        );
        assert_eq!(detect("4 Lightning Bolt"), ListFormat::PlainText);
    }
}
