//! Deck statistics (DECK-08) and the primary type used for grouping (DECK-09).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::Color;
use crate::types::{TypeKind, front_type_line, parse_type_line};

use super::{CardMap, Deck, Entry, Zone};

/// The one type a card is grouped under.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "lowercase")]
pub enum PrimaryType {
    Creature,
    Planeswalker,
    Battle,
    Instant,
    Sorcery,
    Artifact,
    Enchantment,
    Land,
    Other,
}

/// The primary type of a card from its front face. Creature lands count as
/// creatures; other lands (incl. artifact lands) as lands; MDFC spells by front.
pub fn primary_type(type_line: &str) -> PrimaryType {
    let types: Vec<String> = parse_type_line(front_type_line(type_line))
        .into_iter()
        .filter(|(k, _)| *k == TypeKind::Type)
        .map(|(_, w)| w)
        .collect();
    let has = |t: &str| types.iter().any(|w| w == t);
    if has("Creature") {
        PrimaryType::Creature
    } else if has("Land") {
        PrimaryType::Land
    } else if has("Planeswalker") {
        PrimaryType::Planeswalker
    } else if has("Battle") {
        PrimaryType::Battle
    } else if has("Instant") {
        PrimaryType::Instant
    } else if has("Sorcery") {
        PrimaryType::Sorcery
    } else if has("Artifact") {
        PrimaryType::Artifact
    } else if has("Enchantment") {
        PrimaryType::Enchantment
    } else {
        PrimaryType::Other
    }
}

/// Cards at one mana value (the last bucket is "7 or more").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CurveBucket {
    pub mana_value: u32,
    pub creatures: u32,
    pub others: u32,
}

/// Colored pips the deck asks for vs. cards that make that color.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ColorNeed {
    pub color: Color,
    pub pips: u32,
    /// Lands that produce the color.
    pub land_sources: u32,
    /// Nonland cards that produce the color (rocks, dorks, rituals).
    pub other_sources: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TypeCount {
    pub kind: PrimaryType,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TagCount {
    pub tag: String,
    pub count: u32,
}

/// Numbers for the stats panel. Counts are copies, over the main deck (and
/// the commanders in commander formats).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DeckStats {
    pub cards: u32,
    pub lands: u32,
    /// Average mana value of nonland cards.
    pub average_mana_value: f64,
    pub curve: Vec<CurveBucket>,
    pub colors: Vec<ColorNeed>,
    pub types: Vec<TypeCount>,
    pub tags: Vec<TagCount>,
    /// Sum over every zone except the maybeboard.
    pub price_usd: f64,
    /// Copies with no USD price.
    pub unpriced: u32,
}

/// Colors a mana cost asks for: each symbol counts once for every color in it
/// (`{W/U}` counts W and U, `{2/W}` and `{W/P}` count W).
fn pips(mana_cost: &str) -> [u32; 5] {
    let mut out = [0; 5];
    for symbol in mana_cost.split('{').skip(1) {
        let inner = symbol.split('}').next().unwrap_or("");
        for (i, c) in Color::ALL.iter().enumerate() {
            if inner
                .split('/')
                .any(|p| p.len() == 1 && p.starts_with(c.letter()))
            {
                out[i] += 1;
            }
        }
    }
    out
}

impl DeckStats {
    /// Computes stats; `price_of` gives one copy's USD price for an entry.
    pub fn compute(deck: &Deck, cards: &CardMap, price_of: impl Fn(&Entry) -> Option<f64>) -> Self {
        let commander_format = deck.format.has_commander();
        let in_deck =
            |e: &&Entry| e.zone == Zone::Main || (commander_format && e.zone == Zone::Commander);

        let mut cards_n = 0;
        let mut lands = 0;
        let mut mv_sum = 0.0;
        let mut nonlands = 0u32;
        let mut curve = [(0u32, 0u32); 8];
        let mut need = [(0u32, 0u32, 0u32); 5];
        let mut types: BTreeMap<PrimaryType, u32> = BTreeMap::new();
        let mut tags: BTreeMap<&str, u32> = BTreeMap::new();

        for e in deck.entries.iter().filter(in_deck) {
            let q = e.quantity;
            cards_n += q;
            for t in &e.tags {
                *tags.entry(t).or_default() += q;
            }
            let Some(card) = cards.get(&e.oracle_id) else {
                continue;
            };
            let kind = primary_type(&card.type_line);
            *types.entry(kind).or_default() += q;
            let is_land = kind == PrimaryType::Land;
            for (i, c) in Color::ALL.iter().enumerate() {
                if card.produces.contains(*c) {
                    if is_land {
                        need[i].1 += q;
                    } else {
                        need[i].2 += q;
                    }
                }
            }
            if is_land {
                lands += q;
                continue;
            }
            nonlands += q;
            mv_sum += card.cmc * f64::from(q);
            // Mana values are whole numbers except for a few Un-cards.
            let bucket = if card.cmc >= 7.0 {
                7
            } else {
                card.cmc.max(0.0).floor() as usize
            };
            if let Some(slot) = curve.get_mut(bucket) {
                if kind == PrimaryType::Creature {
                    slot.0 += q;
                } else {
                    slot.1 += q;
                }
            }
            for (i, p) in pips(&card.mana_cost).iter().enumerate() {
                need[i].0 += p * q;
            }
        }

        let mut price = 0.0;
        let mut unpriced = 0;
        for e in deck.entries.iter().filter(|e| e.zone != Zone::Maybeboard) {
            match price_of(e) {
                Some(p) => price += p * f64::from(e.quantity),
                None => unpriced += e.quantity,
            }
        }

        DeckStats {
            cards: cards_n,
            lands,
            average_mana_value: if nonlands == 0 {
                0.0
            } else {
                mv_sum / f64::from(nonlands)
            },
            curve: curve
                .iter()
                .zip(0u32..)
                .map(|(&(creatures, others), mana_value)| CurveBucket {
                    mana_value,
                    creatures,
                    others,
                })
                .collect(),
            colors: Color::ALL
                .iter()
                .zip(need)
                .map(|(&color, (pips, land_sources, other_sources))| ColorNeed {
                    color,
                    pips,
                    land_sources,
                    other_sources,
                })
                .collect(),
            types: types
                .into_iter()
                .map(|(kind, count)| TypeCount { kind, count })
                .collect(),
            tags: tags
                .into_iter()
                .map(|(tag, count)| TagCount {
                    tag: tag.to_owned(),
                    count,
                })
                .collect(),
            price_usd: (price * 100.0).round() / 100.0,
            unpriced,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ColorSet;
    use crate::deck::{CardFacts, DeckFormat};

    #[test]
    fn primary_types() {
        assert_eq!(
            primary_type("Artifact Creature — Golem"),
            PrimaryType::Creature
        );
        assert_eq!(
            primary_type("Land Creature — Forest Dryad"),
            PrimaryType::Creature
        );
        assert_eq!(primary_type("Artifact Land"), PrimaryType::Land);
        assert_eq!(
            primary_type("Legendary Planeswalker — Jace"),
            PrimaryType::Planeswalker
        );
        assert_eq!(
            primary_type("Sorcery // Land"),
            PrimaryType::Sorcery,
            "MDFCs group by their front face"
        );
        assert_eq!(primary_type("Kindred Instant — Elf"), PrimaryType::Instant);
        assert_eq!(
            primary_type("Legendary Enchantment — Background"),
            PrimaryType::Enchantment
        );
    }

    #[test]
    fn pip_counting() {
        assert_eq!(pips("{2}{W}{W}"), [2, 0, 0, 0, 0]);
        assert_eq!(pips("{W/U}{G/P}{2/B}"), [1, 1, 1, 0, 1]);
        assert_eq!(pips("{R} // {U}"), [0, 1, 0, 1, 0]);
        assert_eq!(pips("{C}{X}"), [0; 5]);
    }

    fn facts(id: &str, type_line: &str, cost: &str, cmc: f64, produces: &str) -> CardFacts {
        CardFacts {
            oracle_id: id.into(),
            name: id.into(),
            type_line: type_line.into(),
            mana_cost: cost.into(),
            cmc,
            produces: produces.parse().unwrap_or(ColorSet::COLORLESS),
            ..CardFacts::default()
        }
    }

    #[test]
    fn computes_curve_colors_types_tags_and_price() {
        let mut cards = CardMap::new();
        for f in [
            facts("elf", "Creature — Elf Druid", "{G}", 1.0, "G"),
            facts("bolt", "Instant", "{R}", 1.0, ""),
            facts("giant", "Creature — Giant", "{6}{R}{R}", 8.0, ""),
            facts("mountain", "Basic Land — Mountain", "", 0.0, "R"),
            facts("cmdr", "Legendary Creature — Elf", "{1}{R}{G}", 3.0, ""),
        ] {
            cards.insert(f.oracle_id.clone(), f);
        }
        let mut deck = Deck::new("t", DeckFormat::Commander);
        let mut elf = Entry::new(Zone::Main, "elf", "elf", 1);
        elf.tags = vec!["Ramp".into()];
        deck.entries = vec![
            Entry::new(Zone::Commander, "cmdr", "cmdr", 1),
            elf,
            Entry::new(Zone::Main, "bolt", "bolt", 1),
            Entry::new(Zone::Main, "giant", "giant", 1),
            Entry::new(Zone::Main, "mountain", "mountain", 10),
            Entry::new(Zone::Maybeboard, "bolt", "bolt", 3),
        ];
        let s = DeckStats::compute(&deck, &cards, |e| (e.oracle_id == "bolt").then_some(0.5));
        assert_eq!(s.cards, 14);
        assert_eq!(s.lands, 10);
        assert!((s.average_mana_value - 13.0 / 4.0).abs() < 1e-9);
        assert_eq!(s.curve[1].creatures, 1);
        assert_eq!(s.curve[1].others, 1);
        assert_eq!(s.curve[3].creatures, 1);
        assert_eq!(s.curve[7].creatures, 1);
        let red = &s.colors[3];
        assert_eq!((red.pips, red.land_sources, red.other_sources), (4, 10, 0));
        let green = &s.colors[4];
        assert_eq!(
            (green.pips, green.land_sources, green.other_sources),
            (2, 0, 1)
        );
        assert_eq!(
            s.tags,
            vec![TagCount {
                tag: "Ramp".into(),
                count: 1
            }]
        );
        assert!(s.types.contains(&TypeCount {
            kind: PrimaryType::Creature,
            count: 3
        }));
        assert_eq!(s.price_usd, 0.5, "maybeboard is not priced");
        assert_eq!(s.unpriced, 13);
    }
}
