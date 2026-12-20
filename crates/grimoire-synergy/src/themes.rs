//! Card and deck synergy (SYN-02, SYN-03, SYN-04): which cards pair with a
//! card, a deck's themes, and suggestions that strengthen them.
//!
//! Everything here works on plain data. The caller supplies the deck's cards
//! with their tags and a way to look up candidate cards by tag, so the logic
//! needs no database.

use std::collections::{BTreeMap, BTreeSet};

use crate::describe;
use crate::rules::{RuleSet, TRIBAL_PREFIX, TYPE_PREFIX};

/// Cards per group in the synergy lists.
pub const GROUP_SIZE: usize = 6;
/// Themes shown for a deck, and how many of them get suggestions.
pub const TOP_THEMES: usize = 5;
pub const SUGGESTED_THEMES: usize = 3;

/// A card in the deck and its tags.
#[derive(Debug, Clone)]
pub struct DeckCard {
    pub oracle_id: String,
    pub tags: Vec<String>,
}

/// A card that could be suggested, from the caller's lookup.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub oracle_id: String,
    pub name: String,
    pub tags: Vec<String>,
    /// Scryfall's EDHREC rank; lower is more played.
    pub edhrec_rank: Option<u32>,
}

/// One enabler → payoff relationship with concrete tags.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pair {
    pub theme: String,
    pub enablers: Vec<String>,
    pub payoffs: Vec<String>,
}

/// Which side of a pair a group of cards is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Enablers,
    Payoffs,
}

/// A suggested card and why.
#[derive(Debug, Clone, PartialEq)]
pub struct Suggestion {
    pub oracle_id: String,
    pub name: String,
    pub reason: String,
}

/// Cards on one side of a pair.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub theme: String,
    pub side: Side,
    /// The side's tags, as labels: "Sacrifice outlet".
    pub labels: Vec<String>,
    /// The side's tag ids, for a `tag:` search.
    pub tags: Vec<String>,
    /// The best [`GROUP_SIZE`] cards.
    pub cards: Vec<Suggestion>,
    /// Every matching card.
    pub total: usize,
}

/// A theme the deck has.
#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    pub pair: Pair,
    /// Distinct cards on either side.
    pub cards: usize,
    pub enablers: usize,
    pub payoffs: usize,
}

/// The pairs from the rules, with `type:*` → `tribal:*` made concrete for the
/// creature types in `tags`.
pub fn pairs_for(rules: &RuleSet, tags: &BTreeSet<&str>) -> Vec<Pair> {
    let mut out = Vec::new();
    for p in &rules.pairs {
        let generic = p.enablers.iter().any(|t| t.ends_with('*'));
        if !generic {
            out.push(Pair {
                theme: p.theme.clone(),
                enablers: p.enablers.clone(),
                payoffs: p.payoffs.clone(),
            });
            continue;
        }
        // One pair per creature type seen on either side.
        let types: BTreeSet<&str> = tags
            .iter()
            .filter_map(|t| {
                t.strip_prefix(TYPE_PREFIX)
                    .or_else(|| t.strip_prefix(TRIBAL_PREFIX))
            })
            .collect();
        for t in types {
            let label = describe(rules, &format!("{TYPE_PREFIX}{t}"))
                .map(|i| i.label)
                .unwrap_or_else(|| t.to_owned());
            out.push(Pair {
                theme: format!("{label} {}", p.theme.to_lowercase()),
                enablers: vec![format!("{TYPE_PREFIX}{t}")],
                payoffs: vec![format!("{TRIBAL_PREFIX}{t}")],
            });
        }
    }
    out
}

fn has_any(card_tags: &[String], side: &[String]) -> bool {
    card_tags.iter().any(|t| side.contains(t))
}

/// Themes with at least one enabler and one payoff in the deck, strongest
/// first (SYN-04).
pub fn deck_themes(rules: &RuleSet, deck: &[DeckCard]) -> Vec<Theme> {
    let all: BTreeSet<&str> = deck
        .iter()
        .flat_map(|c| c.tags.iter().map(String::as_str))
        .collect();
    let mut themes: Vec<Theme> = pairs_for(rules, &all)
        .into_iter()
        .filter_map(|pair| {
            let mut cards = 0;
            let mut enablers = 0;
            let mut payoffs = 0;
            for c in deck {
                let e = has_any(&c.tags, &pair.enablers);
                let p = has_any(&c.tags, &pair.payoffs);
                enablers += usize::from(e);
                payoffs += usize::from(p);
                cards += usize::from(e || p);
            }
            (enablers > 0 && payoffs > 0).then_some(Theme {
                pair,
                cards,
                enablers,
                payoffs,
            })
        })
        .collect();
    themes.sort_by(|a, b| {
        b.cards
            .cmp(&a.cards)
            .then(b.payoffs.min(b.enablers).cmp(&a.payoffs.min(a.enablers)))
            .then(a.pair.theme.cmp(&b.pair.theme))
    });
    themes
}

/// Ranks and explains candidates for one side of a pair.
struct Ranker<'a> {
    rules: &'a RuleSet,
    /// Every tag in the deck.
    deck_tags: BTreeSet<&'a str>,
    deck: &'a [DeckCard],
    /// Pairs over the deck's tags and the candidates'.
    pairs: Vec<Pair>,
}

impl<'a> Ranker<'a> {
    fn new(rules: &'a RuleSet, deck: &'a [DeckCard]) -> Self {
        let deck_tags = deck
            .iter()
            .flat_map(|c| c.tags.iter().map(String::as_str))
            .collect();
        Ranker {
            rules,
            deck_tags,
            deck,
            pairs: Vec::new(),
        }
    }

    /// How many of the candidate's tags pair with something in the deck.
    fn fit(&self, c: &Candidate) -> usize {
        c.tags
            .iter()
            .filter(|t| {
                self.pairs.iter().any(|p| {
                    let other = if p.enablers.contains(t) {
                        &p.payoffs
                    } else if p.payoffs.contains(t) {
                        &p.enablers
                    } else {
                        return false;
                    };
                    other.iter().any(|o| self.deck_tags.contains(o.as_str()))
                })
            })
            .count()
    }

    /// "Makes creature tokens. Your deck has 4 cards tagged Sacrifice outlet."
    fn reason(&self, c: &Candidate, side: &[String], other: &[String]) -> String {
        let why = c
            .tags
            .iter()
            .find(|t| side.contains(t))
            .map(|t| tag_reason(self.rules, t))
            .unwrap_or_default();
        let mut text = capitalize(&why);
        text.push('.');
        if !self.deck.is_empty() {
            let n = self.deck.iter().filter(|d| has_any(&d.tags, other)).count();
            if n > 0 {
                let labels = labels(self.rules, other).join(" or ");
                let cards = if n == 1 { "card" } else { "cards" };
                text.push_str(&format!(" Your deck has {n} {cards} tagged {labels}."));
            }
        }
        text
    }

    /// The best cards from `candidates` for one side of `pair`.
    fn group(&mut self, pair: &Pair, side: Side, candidates: Vec<Candidate>) -> Group {
        let (tags, other) = match side {
            Side::Enablers => (&pair.enablers, &pair.payoffs),
            Side::Payoffs => (&pair.payoffs, &pair.enablers),
        };
        let mut all: BTreeSet<&str> = self.deck_tags.clone();
        all.extend(
            candidates
                .iter()
                .flat_map(|c| c.tags.iter().map(String::as_str)),
        );
        self.pairs = pairs_for(self.rules, &all);
        let mut scored: Vec<(usize, Candidate)> = candidates
            .into_iter()
            .filter(|c| has_any(&c.tags, tags))
            .map(|c| (self.fit(&c), c))
            .collect();
        scored.sort_by(|(fa, a), (fb, b)| {
            fb.cmp(fa)
                .then(
                    a.edhrec_rank
                        .unwrap_or(u32::MAX)
                        .cmp(&b.edhrec_rank.unwrap_or(u32::MAX)),
                )
                .then(a.name.cmp(&b.name))
        });
        let total = scored.len();
        let cards = scored
            .into_iter()
            .take(GROUP_SIZE)
            .map(|(_, c)| Suggestion {
                reason: self.reason(&c, tags, other),
                oracle_id: c.oracle_id,
                name: c.name,
            })
            .collect();
        Group {
            theme: pair.theme.clone(),
            side,
            labels: labels(self.rules, tags),
            tags: tags.clone(),
            cards,
            total,
        }
    }
}

/// The reason text of a tag: "makes creature tokens", "rewards Elves".
pub fn tag_reason(rules: &RuleSet, tag: &str) -> String {
    if let Some(t) = tag.strip_prefix(TRIBAL_PREFIX) {
        return format!("rewards {}", crate::tagger::plural(&title(t)));
    }
    if let Some(t) = tag.strip_prefix(TYPE_PREFIX) {
        let t = title(t);
        let article = if t.starts_with(['A', 'E', 'I', 'O', 'U']) {
            "an"
        } else {
            "a"
        };
        return format!("is {article} {t}");
    }
    rules
        .tag(tag)
        .map(|r| r.reason.clone())
        .unwrap_or_else(|| tag.replace('_', " "))
}

fn labels(rules: &RuleSet, tags: &[String]) -> Vec<String> {
    tags.iter()
        .map(|t| {
            describe(rules, t)
                .map(|i| i.label)
                .unwrap_or_else(|| t.clone())
        })
        .collect()
}

fn title(word: &str) -> String {
    capitalize(word)
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// Looks up candidate cards with any of the given tags. The caller filters by
/// format and color identity and leaves out cards already in the deck.
pub trait CandidateSource {
    type Error;
    fn candidates(&self, tags: &[String]) -> Result<Vec<Candidate>, Self::Error>;
}

impl<E, F: Fn(&[String]) -> Result<Vec<Candidate>, E>> CandidateSource for F {
    type Error = E;
    fn candidates(&self, tags: &[String]) -> Result<Vec<Candidate>, E> {
        self(tags)
    }
}

/// Cards that pair with a card, grouped by relationship (SYN-03). `deck` is
/// the open deck's cards (empty with no deck open), used for ranking and
/// reasons.
pub fn card_synergy<S: CandidateSource>(
    rules: &RuleSet,
    oracle_id: &str,
    card_tags: &[String],
    deck: &[DeckCard],
    source: &S,
) -> Result<Vec<Group>, S::Error> {
    let own: BTreeSet<&str> = card_tags.iter().map(String::as_str).collect();
    let mut ranker = Ranker::new(rules, deck);
    let mut groups = Vec::new();
    for pair in pairs_for(rules, &own) {
        for (mine, side) in [
            (&pair.enablers, Side::Payoffs),
            (&pair.payoffs, Side::Enablers),
        ] {
            if !has_any(card_tags, mine) {
                continue;
            }
            let wanted = match side {
                Side::Enablers => &pair.enablers,
                Side::Payoffs => &pair.payoffs,
            };
            let candidates = source
                .candidates(wanted)?
                .into_iter()
                .filter(|c| c.oracle_id != oracle_id)
                .collect();
            let group = ranker.group(&pair, side, candidates);
            if group.total > 0 {
                groups.push(group);
            }
        }
    }
    Ok(groups)
}

/// The deck's themes and suggestions for the strongest (SYN-04).
#[derive(Debug, Clone, PartialEq)]
pub struct DeckSynergy {
    pub themes: Vec<Theme>,
    /// Suggestions for the first [`SUGGESTED_THEMES`] themes, in the same
    /// order.
    pub suggestions: Vec<Group>,
}

/// Themes, and suggestions that fill each top theme's thinner side first.
pub fn deck_synergy<S: CandidateSource>(
    rules: &RuleSet,
    deck: &[DeckCard],
    source: &S,
) -> Result<DeckSynergy, S::Error> {
    let mut themes = deck_themes(rules, deck);
    themes.truncate(TOP_THEMES);
    let mut ranker = Ranker::new(rules, deck);
    let in_deck: BTreeSet<&str> = deck.iter().map(|c| c.oracle_id.as_str()).collect();
    let mut suggestions = Vec::new();
    for theme in themes.iter().take(SUGGESTED_THEMES) {
        let side = if theme.enablers < theme.payoffs {
            Side::Enablers
        } else {
            Side::Payoffs
        };
        let tags = match side {
            Side::Enablers => &theme.pair.enablers,
            Side::Payoffs => &theme.pair.payoffs,
        };
        let candidates = source
            .candidates(tags)?
            .into_iter()
            .filter(|c| !in_deck.contains(c.oracle_id.as_str()))
            .collect();
        suggestions.push(ranker.group(&theme.pair, side, candidates));
    }
    Ok(DeckSynergy {
        themes,
        suggestions,
    })
}

/// Counts of each tag over deck entries, as copies (for hints).
pub fn tag_copies<'a>(
    entries: impl IntoIterator<Item = (&'a [String], u32)>,
) -> BTreeMap<String, u32> {
    let mut out = BTreeMap::new();
    for (tags, quantity) in entries {
        for t in tags {
            *out.entry(t.clone()).or_default() += quantity;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;

    use super::*;

    fn card(id: &str, tags: &[&str]) -> DeckCard {
        DeckCard {
            oracle_id: id.into(),
            tags: tags.iter().map(|t| (*t).to_owned()).collect(),
        }
    }

    fn cand(id: &str, rank: u32, tags: &[&str]) -> Candidate {
        Candidate {
            oracle_id: id.into(),
            name: id.into(),
            tags: tags.iter().map(|t| (*t).to_owned()).collect(),
            edhrec_rank: Some(rank),
        }
    }

    /// A pool of cards; the lookup returns those with any wanted tag.
    fn pool(cards: Vec<Candidate>) -> impl Fn(&[String]) -> Result<Vec<Candidate>, Infallible> {
        move |tags: &[String]| {
            Ok(cards
                .iter()
                .filter(|c| c.tags.iter().any(|t| tags.contains(t)))
                .cloned()
                .collect())
        }
    }

    fn rules() -> RuleSet {
        RuleSet::bundled().unwrap()
    }

    #[test]
    fn tokens_and_sacrifice_lead_the_themes() {
        let deck = vec![
            card("krenko", &["makes_tokens", "type:goblin", "tribal:goblin"]),
            card("bitterblossom", &["makes_tokens"]),
            card("young-pyro", &["makes_tokens", "spells_matter"]),
            card("seer", &["sacrifice_outlet"]),
            card("altar", &["sacrifice_outlet", "artifact", "ramp"]),
            card("bolt", &["instant_sorcery", "removal"]),
            card("goblin", &["type:goblin"]),
        ];
        let themes = deck_themes(&rules(), &deck);
        let names: Vec<&str> = themes.iter().map(|t| t.pair.theme.as_str()).collect();
        assert_eq!(names[0], "Tokens + sacrifice");
        assert_eq!(
            (themes[0].cards, themes[0].enablers, themes[0].payoffs),
            (5, 3, 2)
        );
        assert!(names.contains(&"Goblin tribal"));
        assert!(names.contains(&"Spells"));
        // Lifegain has no cards here at all.
        assert!(!names.contains(&"Lifegain"));
    }

    #[test]
    fn a_theme_needs_both_sides() {
        let deck = vec![card("a", &["makes_tokens"]), card("b", &["makes_tokens"])];
        assert!(deck_themes(&rules(), &deck).is_empty());
    }

    #[test]
    fn card_synergy_groups_by_relationship() {
        let source = pool(vec![
            cand("viscera", 50, &["sacrifice_outlet"]),
            cand("ashnod", 20, &["sacrifice_outlet", "artifact", "ramp"]),
            cand("blood-artist", 10, &["death_matters"]),
            cand("tokens", 5, &["makes_tokens"]),
        ]);
        let groups =
            card_synergy(&rules(), "tokens", &["makes_tokens".into()], &[], &source).unwrap();
        let summary: Vec<(&str, Side, usize)> = groups
            .iter()
            .map(|g| (g.theme.as_str(), g.side, g.total))
            .collect();
        assert_eq!(
            summary,
            [
                ("Tokens + sacrifice", Side::Payoffs, 2),
                ("Aristocrats", Side::Payoffs, 1),
            ]
        );
        // With no deck, the more played card comes first, and the card itself
        // is never suggested.
        assert_eq!(groups[0].cards[0].oracle_id, "ashnod");
        assert_eq!(groups[0].cards[0].reason, "Sacrifices at will.");
        assert_eq!(groups[0].labels, ["Sacrifice outlet"]);
    }

    #[test]
    fn deck_fit_ranks_before_popularity_and_reasons_count_the_deck() {
        let deck = vec![
            card("t1", &["makes_tokens"]),
            card("t2", &["makes_tokens"]),
            card("t3", &["makes_tokens"]),
            card("artist", &["death_matters"]),
        ];
        let source = pool(vec![
            cand("popular", 1, &["sacrifice_outlet"]),
            // Also an artifact for nothing in the deck, but pairs twice:
            // sacrifices tokens and feeds the death payoff.
            cand("fits", 900, &["sacrifice_outlet", "makes_tokens"]),
        ]);
        let groups =
            card_synergy(&rules(), "t1", &["makes_tokens".into()], &deck, &source).unwrap();
        let first = &groups[0];
        assert_eq!(first.theme, "Tokens + sacrifice");
        assert_eq!(first.cards[0].oracle_id, "fits");
        assert_eq!(
            first.cards[1].reason,
            "Sacrifices at will. Your deck has 3 cards tagged Makes tokens."
        );
    }

    #[test]
    fn suggestions_fill_the_thinner_side_and_skip_deck_cards() {
        let deck = vec![
            card("t1", &["makes_tokens"]),
            card("t2", &["makes_tokens"]),
            card("t3", &["makes_tokens"]),
            card("seer", &["sacrifice_outlet"]),
        ];
        let source = pool(vec![
            cand("seer", 1, &["sacrifice_outlet"]),
            cand("altar", 2, &["sacrifice_outlet"]),
            cand("more-tokens", 3, &["makes_tokens"]),
        ]);
        let out = deck_synergy(&rules(), &deck, &source).unwrap();
        assert_eq!(out.themes[0].pair.theme, "Tokens + sacrifice");
        let g = &out.suggestions[0];
        assert_eq!(g.side, Side::Payoffs);
        let ids: Vec<&str> = g.cards.iter().map(|c| c.oracle_id.as_str()).collect();
        assert_eq!(ids, ["altar"]);
    }

    #[test]
    fn tribal_pairs_and_reasons() {
        let r = rules();
        assert_eq!(tag_reason(&r, "tribal:elf"), "rewards Elves");
        assert_eq!(tag_reason(&r, "type:elf"), "is an Elf");
        assert_eq!(tag_reason(&r, "type:goblin"), "is a Goblin");
        let source = pool(vec![
            cand("archdruid", 3, &["type:elf", "tribal:elf", "ramp"]),
            cand("llanowar", 1, &["type:elf", "ramp"]),
        ]);
        let groups = card_synergy(
            &r,
            "lord",
            &["tribal:elf".into(), "type:elf".into()],
            &[],
            &source,
        )
        .unwrap();
        let elf: Vec<(&str, Side)> = groups.iter().map(|g| (g.theme.as_str(), g.side)).collect();
        assert_eq!(
            elf,
            [
                ("Elf tribal", Side::Payoffs),
                ("Elf tribal", Side::Enablers)
            ]
        );
        assert_eq!(groups[1].cards[0].reason, "Is an Elf.");
    }

    #[test]
    fn copies_per_tag() {
        let a = vec!["ramp".to_owned()];
        let b = vec!["ramp".to_owned(), "card_draw".to_owned()];
        let counts = tag_copies([(a.as_slice(), 1), (b.as_slice(), 4)]);
        assert_eq!(counts["ramp"], 5);
        assert_eq!(counts["card_draw"], 4);
    }
}
