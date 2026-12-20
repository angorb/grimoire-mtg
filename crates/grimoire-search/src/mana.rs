//! Mana costs as multisets of symbols, for `m:` (SRCH-02).

use std::collections::BTreeMap;

use crate::filter::Cmp;

/// A mana cost: generic amount plus counts of every other symbol. Hybrid and
/// Phyrexian symbols are keyed with their parts sorted, so `{U/W}` and `{W/U}`
/// are the same symbol.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ManaCost {
    pub generic: u32,
    pub symbols: BTreeMap<String, u32>,
}

fn symbol_key(raw: &str) -> String {
    let upper = raw.trim().to_ascii_uppercase();
    if upper.contains('/') {
        let mut parts: Vec<&str> = upper.split('/').collect();
        parts.sort_unstable();
        parts.join("/")
    } else {
        upper
    }
}

const BARE_SYMBOLS: &str = "WUBRGCXYZS";

impl ManaCost {
    fn add(&mut self, symbol: &str) {
        if let Ok(n) = symbol.trim().parse::<u32>() {
            self.generic = self.generic.saturating_add(n);
        } else if !symbol.trim().is_empty() {
            *self.symbols.entry(symbol_key(symbol)).or_insert(0) += 1;
        }
    }

    /// Parses what a user types: `{2}{W}{W}`, `2WW`, `{W/U}{W/U}`, `XRR`.
    /// Returns a message for anything else.
    pub fn parse_query(text: &str) -> Result<ManaCost, String> {
        let mut cost = ManaCost::default();
        let mut chars = text.chars().peekable();
        let mut any = false;
        while let Some(c) = chars.next() {
            match c {
                '{' => {
                    let mut inner = String::new();
                    loop {
                        match chars.next() {
                            Some('}') => break,
                            Some(ch) => inner.push(ch),
                            None => return Err("A { in the mana cost is never closed.".into()),
                        }
                    }
                    if inner.trim().is_empty() {
                        return Err("Empty {} in the mana cost.".into());
                    }
                    cost.add(&inner);
                    any = true;
                }
                d if d.is_ascii_digit() => {
                    let mut number = String::from(d);
                    while let Some(&next) = chars.peek() {
                        if next.is_ascii_digit() {
                            number.push(next);
                            chars.next();
                        } else {
                            break;
                        }
                    }
                    cost.add(&number);
                    any = true;
                }
                l if BARE_SYMBOLS.contains(l.to_ascii_uppercase()) => {
                    cost.add(&l.to_string());
                    any = true;
                }
                other => {
                    return Err(format!(
                        "“{other}” is not a mana symbol. Use letters like 2WU or symbols like {{W/U}}."
                    ));
                }
            }
        }
        if any {
            Ok(cost)
        } else {
            Err("Expected a mana cost like 2WW or {G}{G}.".into())
        }
    }

    /// Parses a card's mana cost as Scryfall stores it (`{1}{G} // {3}{U}`): every
    /// braced symbol counts; anything outside braces is ignored.
    pub fn parse_card(text: &str) -> ManaCost {
        let mut cost = ManaCost::default();
        let mut rest = text;
        while let Some(open) = rest.find('{') {
            let after = &rest[open + 1..];
            let Some(close) = after.find('}') else { break };
            cost.add(&after[..close]);
            rest = &after[close + 1..];
        }
        cost
    }

    /// `self` has at least everything in `other`.
    pub fn contains(&self, other: &ManaCost) -> bool {
        self.generic >= other.generic
            && other
                .symbols
                .iter()
                .all(|(s, n)| self.symbols.get(s).copied().unwrap_or(0) >= *n)
    }

    pub fn compare(&self, cmp: Cmp, query: &ManaCost) -> bool {
        match cmp {
            Cmp::Eq => self == query,
            Cmp::Ne => self != query,
            Cmp::Ge => self.contains(query),
            Cmp::Gt => self.contains(query) && self != query,
            Cmp::Le => query.contains(self),
            Cmp::Lt => query.contains(self) && self != query,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(s: &str) -> ManaCost {
        ManaCost::parse_query(s).unwrap_or_else(|e| panic!("{s}: {e}"))
    }

    #[test]
    fn shorthand_and_braced_agree() {
        assert_eq!(q("2WW"), q("{2}{W}{W}"));
        assert_eq!(q("{2}ww"), q("{2}{W}{W}"));
        assert_eq!(q("xrr"), q("{X}{R}{R}"));
        assert_eq!(q("10"), q("{10}"));
        assert_eq!(q("{1}{1}").generic, 2);
    }

    #[test]
    fn hybrid_is_order_insensitive() {
        assert_eq!(q("{U/W}"), q("{W/U}"));
        assert_eq!(q("{G/U/P}"), q("{G/P/U}"));
        assert_ne!(q("{W/U}"), q("{W}{U}"));
    }

    #[test]
    fn rejects_garbage() {
        assert!(ManaCost::parse_query("").is_err());
        assert!(ManaCost::parse_query("2Q").is_err());
        assert!(ManaCost::parse_query("{W").is_err());
        assert!(ManaCost::parse_query("{}").is_err());
    }

    #[test]
    fn card_costs_include_every_face() {
        let c = ManaCost::parse_card("{1}{G} // {3}{U}");
        assert_eq!(c.generic, 4);
        assert_eq!(c.symbols.get("G"), Some(&1));
        assert_eq!(c.symbols.get("U"), Some(&1));
        assert_eq!(ManaCost::parse_card(""), ManaCost::default());
    }

    #[test]
    fn comparisons() {
        let card = ManaCost::parse_card("{2}{W}{W}");
        assert!(card.compare(Cmp::Ge, &q("WW")));
        assert!(card.compare(Cmp::Ge, &q("1W")));
        assert!(!card.compare(Cmp::Ge, &q("WWW")));
        assert!(!card.compare(Cmp::Ge, &q("3")));
        assert!(card.compare(Cmp::Eq, &q("2WW")));
        assert!(!card.compare(Cmp::Eq, &q("WW")));
        assert!(card.compare(Cmp::Gt, &q("WW")));
        assert!(!card.compare(Cmp::Gt, &q("2WW")));
        assert!(card.compare(Cmp::Le, &q("3WWU")));
        assert!(card.compare(Cmp::Lt, &q("3WWU")));
        assert!(!card.compare(Cmp::Lt, &q("2WW")));
        assert!(card.compare(Cmp::Ne, &q("W")));
    }
}
