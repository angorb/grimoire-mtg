//! Deck hints (HELP-01..03): rules from `data/hints.toml` checked against a
//! deck's stats and synergy tag counts.

use std::collections::BTreeMap;

use grimoire_core::deck::{DeckFormat, DeckSize, DeckStats};
use grimoire_core::{Color, GuidanceLevel};
use serde::Deserialize;

/// The bundled hint rules.
pub const BUNDLED_HINTS: &str = include_str!("../data/hints.toml");

/// A format group's numbers.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    /// The deck size the thresholds are written for.
    pub size: u32,
    /// Cards a deck needs before hints show.
    pub ready: u32,
}

/// A value per format group; a group without one gets no hint.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PerGroup {
    pub commander: Option<f64>,
    pub constructed: Option<f64>,
    pub limited: Option<f64>,
}

impl PerGroup {
    fn get(&self, group: GroupKind) -> Option<f64> {
        match group {
            GroupKind::Commander => self.commander,
            GroupKind::Constructed => self.constructed,
            GroupKind::Limited => self.limited,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HintRule {
    pub id: String,
    pub metric: String,
    #[serde(default)]
    pub below: PerGroup,
    #[serde(default)]
    pub above: PerGroup,
    pub typical: PerGroup,
    /// For `sources`: the share of colored pips that makes a color "main".
    #[serde(default)]
    pub min_share: f64,
    pub text: String,
    pub detail: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Groups {
    pub commander: Group,
    pub constructed: Group,
    pub limited: Group,
}

/// The hints file.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HintRules {
    pub groups: Groups,
    #[serde(rename = "hint")]
    pub hints: Vec<HintRule>,
}

#[derive(Debug, thiserror::Error)]
pub enum HintError {
    #[error("the hints file is not valid: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("hint {id}: unknown metric {metric}")]
    Metric { id: String, metric: String },
    #[error("hint {id}: no threshold")]
    NoThreshold { id: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GroupKind {
    Commander,
    Constructed,
    Limited,
}

/// One hint to show.
#[derive(Debug, Clone, PartialEq)]
pub struct Hint {
    /// Stable id, used to dismiss it: `ramp`, `sources:U`.
    pub id: String,
    pub text: String,
    /// The explanation sentence, at guidance level Detailed only.
    pub detail: Option<String>,
}

/// What hints look at.
pub struct DeckFacts<'a> {
    pub format: DeckFormat,
    pub stats: &'a DeckStats,
    /// Copies per synergy tag over the main deck and commanders.
    pub tag_copies: &'a BTreeMap<String, u32>,
}

enum Metric<'a> {
    Lands,
    Tag(&'a str),
    ManaValue(u32),
    AverageMv,
    Sources,
}

fn metric(m: &str) -> Option<Metric<'_>> {
    Some(match m {
        "lands" => Metric::Lands,
        "average_mv" => Metric::AverageMv,
        "sources" => Metric::Sources,
        _ => {
            if let Some(t) = m.strip_prefix("tag:") {
                Metric::Tag(t)
            } else {
                Metric::ManaValue(m.strip_prefix("mv:")?.parse().ok()?)
            }
        }
    })
}

fn color_name(c: Color) -> &'static str {
    match c {
        Color::White => "white",
        Color::Blue => "blue",
        Color::Black => "black",
        Color::Red => "red",
        Color::Green => "green",
    }
}

/// The format's group, and its size divided by the group's.
fn group_of(format: DeckFormat) -> Option<GroupKind> {
    match format {
        DeckFormat::Commander | DeckFormat::Brawl | DeckFormat::StandardBrawl => {
            Some(GroupKind::Commander)
        }
        DeckFormat::Standard
        | DeckFormat::Pioneer
        | DeckFormat::Modern
        | DeckFormat::Legacy
        | DeckFormat::Vintage
        | DeckFormat::Pauper => Some(GroupKind::Constructed),
        DeckFormat::Limited => Some(GroupKind::Limited),
        DeckFormat::Casual => None,
    }
}

/// "Commander", "60-card", "Limited".
fn format_name(format: DeckFormat, group: GroupKind) -> String {
    match group {
        GroupKind::Constructed => "60-card".to_owned(),
        _ => format.label().to_owned(),
    }
}

fn show(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{v:.0}")
    } else {
        format!("{v:.1}")
    }
}

impl HintRules {
    pub fn bundled() -> Result<Self, HintError> {
        Self::from_toml(BUNDLED_HINTS)
    }

    pub fn from_toml(text: &str) -> Result<Self, HintError> {
        let rules: HintRules = toml::from_str(text)?;
        for h in &rules.hints {
            if metric(&h.metric).is_none() {
                return Err(HintError::Metric {
                    id: h.id.clone(),
                    metric: h.metric.clone(),
                });
            }
            let any = |p: &PerGroup| {
                p.commander.is_some() || p.constructed.is_some() || p.limited.is_some()
            };
            if !any(&h.below) && !any(&h.above) {
                return Err(HintError::NoThreshold { id: h.id.clone() });
            }
        }
        Ok(rules)
    }

    fn group(&self, kind: GroupKind) -> &Group {
        match kind {
            GroupKind::Commander => &self.groups.commander,
            GroupKind::Constructed => &self.groups.constructed,
            GroupKind::Limited => &self.groups.limited,
        }
    }

    /// The hints for a deck at a guidance level, leaving out `dismissed` ids.
    pub fn check(
        &self,
        deck: &DeckFacts<'_>,
        level: GuidanceLevel,
        dismissed: &[String],
    ) -> Vec<Hint> {
        if level == GuidanceLevel::Off {
            return Vec::new();
        }
        let Some(kind) = group_of(deck.format) else {
            return Vec::new();
        };
        let group = self.group(kind);
        let size = match deck.format.rules().size {
            DeckSize::Exactly(n) | DeckSize::AtLeast(n) => n,
            DeckSize::Any => group.size,
        };
        let scale = f64::from(size) / f64::from(group.size);
        if f64::from(deck.stats.cards) < (f64::from(group.ready) * scale).round() {
            return Vec::new();
        }
        let format = format_name(deck.format, kind);
        let mut out = Vec::new();
        for rule in &self.hints {
            let Some(m) = metric(&rule.metric) else {
                continue;
            };
            // Averages don't scale with deck size; counts do.
            let scaled = |v: f64| match m {
                Metric::AverageMv => v,
                _ => (v * scale).round(),
            };
            let below = rule.below.get(kind).map(scaled);
            let above = rule.above.get(kind).map(scaled);
            if below.is_none() && above.is_none() {
                continue;
            }
            let typical = rule.typical.get(kind).map(scaled).unwrap_or_default();
            let fires =
                |count: f64| below.is_some_and(|b| count < b) || above.is_some_and(|a| count > a);
            let average = matches!(m, Metric::AverageMv);
            let fill = |template: &str, count: f64, extra: &[(&str, String)]| {
                let count = if average {
                    format!("{count:.1}")
                } else {
                    show(count)
                };
                let mut s = template
                    .replace("{format}", &format)
                    .replace("{count}", &count)
                    .replace("{typical}", &show(typical));
                for (k, v) in extra {
                    s = s.replace(&format!("{{{k}}}"), v);
                }
                s
            };
            let mut push = |id: String, count: f64, extra: &[(&str, String)]| {
                if dismissed.contains(&id) {
                    return;
                }
                out.push(Hint {
                    id,
                    text: fill(&rule.text, count, extra),
                    detail: (level == GuidanceLevel::Detailed)
                        .then(|| fill(&rule.detail, count, extra)),
                });
            };
            match m {
                Metric::Sources => {
                    let total: u32 = deck.stats.colors.iter().map(|c| c.pips).sum();
                    for need in &deck.stats.colors {
                        if total == 0 || f64::from(need.pips) / f64::from(total) < rule.min_share {
                            continue;
                        }
                        let count = f64::from(need.land_sources + need.other_sources);
                        if fires(count) {
                            let name = color_name(need.color);
                            push(
                                format!("{}:{}", rule.id, need.color.letter()),
                                count,
                                &[("color", name.to_owned()), ("pips", need.pips.to_string())],
                            );
                        }
                    }
                }
                _ => {
                    let count = match m {
                        Metric::Lands => f64::from(deck.stats.lands),
                        Metric::Tag(t) => f64::from(deck.tag_copies.get(t).copied().unwrap_or(0)),
                        Metric::ManaValue(n) => deck
                            .stats
                            .curve
                            .iter()
                            .find(|b| b.mana_value == n)
                            .map_or(0.0, |b| f64::from(b.creatures + b.others)),
                        Metric::AverageMv => (deck.stats.average_mana_value * 10.0).round() / 10.0,
                        Metric::Sources => continue,
                    };
                    if fires(count) {
                        push(rule.id.clone(), count, &[]);
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use grimoire_core::deck::{ColorNeed, CurveBucket};

    use super::*;

    fn stats(cards: u32, lands: u32) -> DeckStats {
        DeckStats {
            cards,
            lands,
            average_mana_value: 3.0,
            curve: (0..8)
                .map(|mana_value| CurveBucket {
                    mana_value,
                    creatures: 5,
                    others: 6,
                })
                .collect(),
            colors: Color::ALL
                .iter()
                .map(|&color| ColorNeed {
                    color,
                    pips: 0,
                    land_sources: 0,
                    other_sources: 0,
                })
                .collect(),
            types: Vec::new(),
            tags: Vec::new(),
            price_usd: 0.0,
            unpriced: 0,
        }
    }

    fn tags(pairs: &[(&str, u32)]) -> BTreeMap<String, u32> {
        pairs.iter().map(|(t, n)| ((*t).to_owned(), *n)).collect()
    }

    fn ids(hints: &[Hint]) -> Vec<&str> {
        hints.iter().map(|h| h.id.as_str()).collect()
    }

    /// A healthy Commander deck: no hints.
    fn good_counts() -> BTreeMap<String, u32> {
        tags(&[
            ("ramp", 10),
            ("card_draw", 10),
            ("removal", 8),
            ("board_wipe", 3),
        ])
    }

    #[test]
    fn bundled_rules_parse() {
        let rules = HintRules::bundled().unwrap();
        assert!(rules.hints.len() >= 8);
        assert!(matches!(
            HintRules::from_toml(
                "[groups.commander]\nsize=100\nready=1\n[groups.constructed]\nsize=60\nready=1\n\
                 [groups.limited]\nsize=40\nready=1\n[[hint]]\nid='x'\nmetric='nope'\n\
                 below={commander=1}\ntypical={commander=1}\ntext=''\ndetail=''"
            ),
            Err(HintError::Metric { .. })
        ));
    }

    #[test]
    fn commander_deck_short_on_draw() {
        let rules = HintRules::bundled().unwrap();
        let s = stats(100, 37);
        let mut counts = good_counts();
        counts.insert("card_draw".into(), 4);
        let deck = DeckFacts {
            format: DeckFormat::Commander,
            stats: &s,
            tag_copies: &counts,
        };
        let hints = rules.check(&deck, GuidanceLevel::Light, &[]);
        assert_eq!(ids(&hints), ["card_draw"]);
        assert_eq!(
            hints[0].text,
            "Commander decks usually run about 10 card draw sources; you have 4."
        );
        assert_eq!(hints[0].detail, None);

        let detailed = rules.check(&deck, GuidanceLevel::Detailed, &[]);
        assert!(
            detailed[0]
                .detail
                .as_deref()
                .is_some_and(|d| d.contains("three opponents"))
        );
        assert!(rules.check(&deck, GuidanceLevel::Off, &[]).is_empty());
        assert!(
            rules
                .check(&deck, GuidanceLevel::Light, &["card_draw".into()])
                .is_empty()
        );
    }

    #[test]
    fn thresholds_come_from_the_format_group() {
        let rules = HintRules::bundled().unwrap();
        let none = BTreeMap::new();
        // 30 lands: low for Commander, high for 60-card decks.
        let s = stats(100, 30);
        let commander = DeckFacts {
            format: DeckFormat::Commander,
            stats: &s,
            tag_copies: &good_counts(),
        };
        assert_eq!(
            ids(&rules.check(&commander, GuidanceLevel::Light, &[])),
            ["lands_low"]
        );
        let s60 = stats(60, 30);
        let modern = DeckFacts {
            format: DeckFormat::Modern,
            stats: &s60,
            tag_copies: &none,
        };
        // No tag hints outside Commander.
        assert_eq!(
            ids(&rules.check(&modern, GuidanceLevel::Light, &[])),
            ["lands_high"]
        );
        // Standard Brawl is 60 cards: Commander numbers × 0.6 (34 → 20 lands).
        let brawl = DeckFacts {
            format: DeckFormat::StandardBrawl,
            stats: &stats(60, 21),
            tag_copies: &tags(&[
                ("ramp", 6),
                ("card_draw", 6),
                ("removal", 5),
                ("board_wipe", 2),
            ]),
        };
        assert!(rules.check(&brawl, GuidanceLevel::Light, &[]).is_empty());
        // Casual decks and unfinished decks get none.
        let casual = DeckFacts {
            format: DeckFormat::Casual,
            ..modern
        };
        assert!(rules.check(&casual, GuidanceLevel::Light, &[]).is_empty());
        let early = DeckFacts {
            format: DeckFormat::Commander,
            stats: &stats(20, 2),
            tag_copies: &none,
        };
        assert!(rules.check(&early, GuidanceLevel::Light, &[]).is_empty());
    }

    #[test]
    fn color_sources_for_main_colors() {
        let rules = HintRules::bundled().unwrap();
        let mut s = stats(100, 37);
        for need in &mut s.colors {
            match need.color {
                Color::Blue => (need.pips, need.land_sources, need.other_sources) = (40, 8, 1),
                Color::Green => (need.pips, need.land_sources, need.other_sources) = (50, 25, 3),
                // A light splash isn't a main color.
                Color::Red => (need.pips, need.land_sources) = (5, 2),
                _ => {}
            }
        }
        let deck = DeckFacts {
            format: DeckFormat::Commander,
            stats: &s,
            tag_copies: &good_counts(),
        };
        let hints = rules.check(&deck, GuidanceLevel::Light, &[]);
        assert_eq!(ids(&hints), ["sources:U"]);
        assert_eq!(
            hints[0].text,
            "Your blue cards ask for 40 blue pips, but only 9 cards make blue mana."
        );
    }

    #[test]
    fn curve_hints() {
        let rules = HintRules::bundled().unwrap();
        let mut s = stats(100, 37);
        s.average_mana_value = 4.04;
        s.curve[2] = CurveBucket {
            mana_value: 2,
            creatures: 1,
            others: 2,
        };
        let deck = DeckFacts {
            format: DeckFormat::Commander,
            stats: &s,
            tag_copies: &good_counts(),
        };
        let hints = rules.check(&deck, GuidanceLevel::Light, &[]);
        assert_eq!(ids(&hints), ["two_drops", "curve_high"]);
        assert_eq!(
            hints[0].text,
            "Only 3 cards at 2 mana; Commander decks usually want 10 or more."
        );
        assert_eq!(
            hints[1].text,
            "Your average mana value is 4.0; Commander decks usually sit near 3.2."
        );
    }
}
