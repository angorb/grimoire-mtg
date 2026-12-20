//! Facet counts and the facet ⇄ query mapping (SRCH-04, SRCH-05).
//!
//! Every facet value carries the exact query text it stands for. Clicking it
//! appends that text to the query (or removes it if present), and a value is
//! "selected" when all of its terms are top-level conjuncts of the parsed query.
//! So the facet panel and the query box can never disagree.

use grimoire_core::{Color, ColorSet, Format};
use serde::Serialize;

use crate::filter::canonical_key;
use crate::index::{CardIndex, RARITY_NAMES};
use crate::syntax::{Node, Span, parse, quote_value};

/// The facet groups, in panel order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum FacetKind {
    Color,
    Identity,
    Type,
    Subtype,
    ManaValue,
    Rarity,
    Set,
    Format,
    Keyword,
    Tag,
    Price,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct FacetValue {
    /// Short machine value (`W`, `creature`, `mh3`…), e.g. for icons.
    pub value: String,
    pub label: String,
    /// The query text this value adds.
    pub term: String,
    /// Distinct cards among the current results.
    pub count: u32,
    pub selected: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct FacetGroup {
    pub kind: FacetKind,
    pub values: Vec<FacetValue>,
}

/// Price buckets: label, lower bound (inclusive), upper bound (exclusive).
pub const PRICE_BUCKETS: [(&str, Option<f32>, Option<f32>); 5] = [
    ("Under $1", None, Some(1.0)),
    ("$1–5", Some(1.0), Some(5.0)),
    ("$5–20", Some(5.0), Some(20.0)),
    ("$20–50", Some(20.0), Some(50.0)),
    ("$50+", Some(50.0), None),
];

fn price_term(lo: Option<f32>, hi: Option<f32>) -> String {
    match (lo, hi) {
        (None, Some(h)) => format!("usd<{h}"),
        (Some(l), Some(h)) => format!("usd>={l} usd<{h}"),
        (Some(l), None) => format!("usd>={l}"),
        (None, None) => String::new(),
    }
}

fn price_bucket(price: f32) -> usize {
    PRICE_BUCKETS
        .iter()
        .position(|(_, lo, hi)| lo.is_none_or(|l| price >= l) && hi.is_none_or(|h| price < h))
        .unwrap_or(0)
}

const MV_BUCKETS: usize = 8; // 0..=6 and 7+

fn mv_bucket(cmc: f32) -> usize {
    (cmc.floor().max(0.0) as usize).min(MV_BUCKETS - 1)
}

/// Canonical form of a term for matching facet selections: canonical key,
/// operator and lowercased value. Plain words have no canonical form.
fn canonical(node: &Node) -> Option<String> {
    let Node::Term(t) = node else { return None };
    let key = canonical_key(t.key.as_deref()?)?;
    Some(format!("{key}{}{}", t.op, t.value.trim().to_lowercase()))
}

/// Canonical terms of a facet value's query text.
fn term_canonicals(term: &str) -> Vec<String> {
    match parse(term) {
        Ok(Some(node)) => node.conjuncts().iter().filter_map(canonical).collect(),
        _ => Vec::new(),
    }
}

/// Top-level conjuncts of a parsed query, canonicalized, with their spans.
pub fn query_conjuncts(node: Option<&Node>) -> Vec<(String, Span)> {
    node.map(|n| {
        n.conjuncts()
            .iter()
            .filter_map(|c| canonical(c).map(|k| (k, c.span())))
            .collect()
    })
    .unwrap_or_default()
}

fn is_selected(term: &str, conjuncts: &[(String, Span)]) -> bool {
    let wanted = term_canonicals(term);
    !wanted.is_empty() && wanted.iter().all(|w| conjuncts.iter().any(|(c, _)| c == w))
}

/// Adds a facet's term to the query, or removes it if every part of it is
/// already a top-level term (SRCH-05). Returns the new query text.
pub fn toggle(query: &str, term: &str) -> String {
    let parsed = parse(query).ok().flatten();
    let conjuncts = query_conjuncts(parsed.as_ref());
    let wanted = term_canonicals(term);
    let selected =
        !wanted.is_empty() && wanted.iter().all(|w| conjuncts.iter().any(|(c, _)| c == w));

    if selected {
        let mut spans: Vec<Span> = conjuncts
            .iter()
            .filter(|(c, _)| wanted.contains(c))
            .map(|(_, s)| *s)
            .collect();
        spans.sort_by_key(|s| std::cmp::Reverse(s.start));
        let mut text = query.to_owned();
        for span in spans {
            text.replace_range(span.start..span.end, "");
        }
        return text.split_whitespace().collect::<Vec<_>>().join(" ");
    }

    let trimmed = query.trim();
    if trimmed.is_empty() {
        return term.to_owned();
    }
    // A top-level OR must be grouped first, or the new term would only bind
    // to its last branch.
    match parsed {
        Some(Node::Or(..)) if !wrapped_in_parens(trimmed) => format!("({trimmed}) {term}"),
        _ => format!("{trimmed} {term}"),
    }
}

/// Whether the first `(` of `s` closes at its last character (quotes respected).
fn wrapped_in_parens(s: &str) -> bool {
    if !s.starts_with('(') {
        return false;
    }
    let mut depth = 0usize;
    let mut in_quotes = false;
    let mut escaped = false;
    for (i, c) in s.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' if in_quotes => escaped = true,
            '"' => in_quotes = !in_quotes,
            '(' if !in_quotes => depth += 1,
            ')' if !in_quotes => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return i + 1 == s.len();
                }
            }
            _ => {}
        }
    }
    false
}

/// Matched results: positions into `CardIndex::prints`, grouped by card.
pub struct Matches<'a> {
    pub index: &'a CardIndex,
    /// Distinct card positions.
    pub cards: &'a [u32],
    /// Matching printing positions, sorted by card.
    pub prints: &'a [u32],
}

fn value(
    value: impl Into<String>,
    label: impl Into<String>,
    term: String,
    count: u32,
) -> FacetValue {
    FacetValue {
        value: value.into(),
        label: label.into(),
        term,
        count,
        selected: false,
    }
}

/// Keeps every value with a count, plus selected ones; sorted by count.
fn top(mut values: Vec<FacetValue>) -> Vec<FacetValue> {
    values.retain(|v| v.count > 0 || v.selected);
    values.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.label.cmp(&b.label)));
    values
}

fn type_term(name: &str) -> String {
    format!("t:{}", quote_value(&name.to_lowercase()))
}

/// Computes every facet group for the matches.
pub fn compute(m: &Matches<'_>, query: Option<&Node>) -> Vec<FacetGroup> {
    let index = m.index;
    let colors_order = Color::ALL;

    let mut color = [0u32; 7]; // W U B R G colorless multicolor
    let mut identity = [0u32; 7];
    let mut types = vec![0u32; index.types.names.len()];
    let mut subtypes = vec![0u32; index.subtypes.names.len()];
    let mut keywords = vec![0u32; index.keywords.names.len()];
    let mut tags = vec![0u32; index.tags.names.len()];
    let mut mv = [0u32; MV_BUCKETS];
    let mut formats = [0u32; Format::ALL.len()];

    let count_colors = |bits: u8, into: &mut [u32; 7]| {
        let set = ColorSet::from_bits(bits);
        for (i, c) in colors_order.iter().enumerate() {
            if set.contains(*c) {
                into[i] += 1;
            }
        }
        match bits.count_ones() {
            0 => into[5] += 1,
            1 => {}
            _ => into[6] += 1,
        }
    };

    for &pos in m.cards {
        let card = index.card(pos);
        count_colors(card.colors, &mut color);
        count_colors(card.identity, &mut identity);
        for &t in &card.types {
            types[usize::from(t)] += 1;
        }
        for &t in &card.subtypes {
            subtypes[usize::from(t)] += 1;
        }
        for &k in &card.keywords {
            keywords[usize::from(k)] += 1;
        }
        for &t in &card.tags {
            tags[usize::from(t)] += 1;
        }
        mv[mv_bucket(card.cmc)] += 1;
        for (i, slot) in formats.iter_mut().enumerate() {
            if card.legal & (1 << i) != 0 {
                *slot += 1;
            }
        }
    }

    // Printing-level facets count distinct cards that have a matching printing
    // with the value. Printings arrive grouped by card, so one small "seen"
    // list per card is enough.
    let mut rarity = [0u32; RARITY_NAMES.len()];
    let mut sets = vec![0u32; index.sets.len()];
    let mut prices = [0u32; PRICE_BUCKETS.len()];
    let mut i = 0;
    let mut seen_sets: Vec<u16> = Vec::new();
    while i < m.prints.len() {
        let card = index.print(m.prints[i]).card;
        let mut seen_rarity = [false; RARITY_NAMES.len()];
        let mut seen_price = [false; PRICE_BUCKETS.len()];
        seen_sets.clear();
        while i < m.prints.len() && index.print(m.prints[i]).card == card {
            let p = index.print(m.prints[i]);
            if let Some(slot) = seen_rarity.get_mut(usize::from(p.rarity)) {
                *slot = true;
            }
            if let Some(price) = p.price {
                seen_price[price_bucket(price)] = true;
            }
            if !seen_sets.contains(&p.set) {
                seen_sets.push(p.set);
            }
            i += 1;
        }
        for (slot, seen) in rarity.iter_mut().zip(seen_rarity) {
            *slot += u32::from(seen);
        }
        for (slot, seen) in prices.iter_mut().zip(seen_price) {
            *slot += u32::from(seen);
        }
        for &s in &seen_sets {
            sets[usize::from(s)] += 1;
        }
    }

    let color_values = |counts: &[u32; 7], key: &str, ge: &str| -> Vec<FacetValue> {
        let names = ["White", "Blue", "Black", "Red", "Green"];
        let mut out: Vec<FacetValue> = colors_order
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let letter = c.letter().to_ascii_lowercase();
                value(
                    c.letter().to_string(),
                    names[i],
                    format!("{key}{ge}{letter}"),
                    counts[i],
                )
            })
            .collect();
        out.push(value("C", "Colorless", format!("{key}:c"), counts[5]));
        out.push(value("M", "Multicolor", format!("{key}:m"), counts[6]));
        out
    };

    let mut groups = vec![
        FacetGroup {
            kind: FacetKind::Color,
            values: color_values(&color, "c", ":"),
        },
        FacetGroup {
            kind: FacetKind::Identity,
            values: color_values(&identity, "id", ">="),
        },
        FacetGroup {
            kind: FacetKind::Type,
            values: top(index
                .types
                .names
                .iter()
                .zip(&types)
                .map(|(name, &n)| value(name.to_lowercase(), name, type_term(name), n))
                .collect()),
        },
        FacetGroup {
            kind: FacetKind::Subtype,
            values: top(index
                .subtypes
                .names
                .iter()
                .zip(&subtypes)
                .map(|(name, &n)| value(name.to_lowercase(), name, type_term(name), n))
                .collect()),
        },
        FacetGroup {
            kind: FacetKind::ManaValue,
            values: mv
                .iter()
                .enumerate()
                .map(|(i, &n)| {
                    if i == MV_BUCKETS - 1 {
                        value(format!("{i}+"), format!("{i}+"), format!("mv>={i}"), n)
                    } else {
                        value(i.to_string(), i.to_string(), format!("mv={i}"), n)
                    }
                })
                .collect(),
        },
        FacetGroup {
            kind: FacetKind::Rarity,
            values: RARITY_NAMES
                .iter()
                .zip(rarity)
                .filter(|(name, n)| {
                    *n > 0 || matches!(**name, "common" | "uncommon" | "rare" | "mythic")
                })
                .map(|(name, n)| {
                    let mut label = name.to_string();
                    if let Some(first) = label.get_mut(0..1) {
                        first.make_ascii_uppercase();
                    }
                    value(*name, label, format!("r:{name}"), n)
                })
                .collect(),
        },
        FacetGroup {
            kind: FacetKind::Set,
            values: top(index
                .sets
                .iter()
                .zip(&sets)
                .map(|(s, &n)| value(&s.code, &s.name, format!("s:{}", s.code), n))
                .collect()),
        },
        FacetGroup {
            kind: FacetKind::Format,
            values: Format::ALL
                .iter()
                .zip(formats)
                .map(|(f, n)| {
                    value(
                        f.scryfall_key(),
                        format_label(*f),
                        format!("f:{}", f.scryfall_key()),
                        n,
                    )
                })
                .collect(),
        },
        FacetGroup {
            kind: FacetKind::Keyword,
            values: top(index
                .keywords
                .names
                .iter()
                .zip(&keywords)
                .map(|(name, &n)| {
                    value(
                        name.to_lowercase(),
                        name,
                        format!("kw:{}", quote_value(&name.to_lowercase())),
                        n,
                    )
                })
                .collect()),
        },
        FacetGroup {
            kind: FacetKind::Tag,
            values: top(index
                .tags
                .names
                .iter()
                .zip(&index.tag_labels)
                .zip(&tags)
                .map(|((tag, label), &n)| {
                    value(tag.clone(), label, format!("tag:{}", quote_value(tag)), n)
                })
                .collect()),
        },
        FacetGroup {
            kind: FacetKind::Price,
            values: PRICE_BUCKETS
                .iter()
                .zip(prices)
                .enumerate()
                .map(|(i, ((label, lo, hi), n))| {
                    value(i.to_string(), *label, price_term(*lo, *hi), n)
                })
                .collect(),
        },
    ];

    let conjuncts = query_conjuncts(query);
    for group in &mut groups {
        for v in &mut group.values {
            v.selected = is_selected(&v.term, &conjuncts);
        }
    }
    // Selected values with no count were dropped by `top` before selection was
    // known; that is fine: a selected value always has its own results.
    groups
}

/// Display name of a format.
pub fn format_label(f: Format) -> &'static str {
    match f {
        Format::Commander => "Commander",
        Format::Brawl => "Brawl",
        Format::StandardBrawl => "Standard Brawl",
        Format::Standard => "Standard",
        Format::Pioneer => "Pioneer",
        Format::Modern => "Modern",
        Format::Legacy => "Legacy",
        Format::Vintage => "Vintage",
        Format::Pauper => "Pauper",
        Format::PauperCommander => "Pauper Commander",
        Format::Oathbreaker => "Oathbreaker",
        Format::Historic => "Historic",
        Format::Timeless => "Timeless",
        Format::Alchemy => "Alchemy",
        Format::Explorer => "Explorer",
        Format::Gladiator => "Gladiator",
        Format::Penny => "Penny Dreadful",
        Format::Duel => "Duel Commander",
        Format::OldSchool => "Old School",
        Format::Premodern => "Premodern",
        Format::Predh => "PreDH",
        Format::Future => "Future",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_appends_and_removes() {
        assert_eq!(toggle("", "c:g"), "c:g");
        assert_eq!(toggle("t:elf", "c:g"), "t:elf c:g");
        assert_eq!(toggle("t:elf c:g", "c:g"), "t:elf");
        assert_eq!(toggle("c:g t:elf", "c:g"), "t:elf");
        assert_eq!(toggle("t:elf  C:G  mv=2", "c:g"), "t:elf mv=2");
        // Aliases and case count as the same term.
        assert_eq!(toggle("type:Creature", "t:creature"), "");
        assert_eq!(toggle("set:MH3", "s:mh3"), "");
    }

    #[test]
    fn toggle_multi_term_values() {
        let term = price_term(Some(1.0), Some(5.0));
        assert_eq!(term, "usd>=1 usd<5");
        let added = toggle("t:elf", &term);
        assert_eq!(added, "t:elf usd>=1 usd<5");
        assert_eq!(toggle(&added, &term), "t:elf");
        // Only half present: not selected, so the click adds the whole range.
        assert_eq!(toggle("usd>=1", &term), "usd>=1 usd>=1 usd<5");
    }

    #[test]
    fn toggle_groups_a_top_level_or() {
        assert_eq!(
            toggle("t:elf or t:goblin", "c:g"),
            "(t:elf or t:goblin) c:g"
        );
        // Nested terms are not top-level selections.
        assert_eq!(toggle("(c:g or c:u)", "c:g"), "(c:g or c:u) c:g");
        assert_eq!(toggle("(a) or (b)", "c:g"), "((a) or (b)) c:g");
        // Negated terms are not selections either.
        assert_eq!(toggle("-c:g", "c:g"), "-c:g c:g");
    }

    #[test]
    fn toggle_with_broken_query_appends() {
        assert_eq!(toggle("t:elf (", "c:g"), "t:elf ( c:g");
    }

    #[test]
    fn selection_matches_terms() {
        let node = parse("t:elf usd>=1 usd<5 c:g").unwrap();
        let c = query_conjuncts(node.as_ref());
        assert!(is_selected("c:g", &c));
        assert!(is_selected("t:elf", &c));
        assert!(is_selected("usd>=1 usd<5", &c));
        assert!(!is_selected("usd<1", &c));
        assert!(!is_selected("c:u", &c));
    }

    #[test]
    fn buckets() {
        assert_eq!(price_bucket(0.1), 0);
        assert_eq!(price_bucket(1.0), 1);
        assert_eq!(price_bucket(4.99), 1);
        assert_eq!(price_bucket(50.0), 4);
        assert_eq!(price_bucket(5000.0), 4);
        assert_eq!(mv_bucket(0.0), 0);
        assert_eq!(mv_bucket(2.5), 2);
        assert_eq!(mv_bucket(16.0), 7);
        assert_eq!(price_term(None, Some(1.0)), "usd<1");
        assert_eq!(price_term(Some(50.0), None), "usd>=50");
    }

    #[test]
    fn type_terms_quote_multi_word_names() {
        assert_eq!(type_term("Creature"), "t:creature");
        assert_eq!(type_term("Time Lord"), "t:\"time lord\"");
    }
}
