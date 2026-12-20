//! Live deck validation (DECK-07).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::types::{TypeKind, can_be_commander, front_type_line, parse_type_line};
use crate::{ColorSet, Format, Legality};

use super::commander::{is_background, valid_pair};
use super::{CardFacts, CardMap, Deck, DeckSize, Zone};

/// What kind of problem a deck has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ProblemCode {
    UnknownCard,
    TooFewCards,
    TooManyCards,
    SideboardTooLarge,
    TooManyCopies,
    Banned,
    NotLegal,
    NoCommander,
    TooManyCommanders,
    NotACommander,
    InvalidPair,
    OutsideIdentity,
    NoCommanderZone,
    TooManyCompanions,
    NotACompanion,
}

/// One rule the deck breaks, with the cards concerned.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Problem {
    pub code: ProblemCode,
    /// One plain-language line.
    pub message: String,
    /// Oracle ids of the cards concerned (may be empty).
    pub cards: Vec<String>,
}

fn problem(code: ProblemCode, message: String, cards: Vec<String>) -> Problem {
    Problem {
        code,
        message,
        cards,
    }
}

/// "A, B and C", or "A, B, C and 4 more" past three names.
fn name_list(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_owned(),
        _ if names.len() <= 3 => {
            let (last, rest) = names.split_last().map_or((&"", names), |(l, r)| (l, r));
            format!("{} and {last}", rest.join(", "))
        }
        _ => format!("{} and {} more", names[..3].join(", "), names.len() - 3),
    }
}

fn is_basic_land(card: &CardFacts) -> bool {
    let words = parse_type_line(front_type_line(&card.type_line));
    words
        .iter()
        .any(|(k, w)| *k == TypeKind::Supertype && w == "Basic")
        && words
            .iter()
            .any(|(k, w)| *k == TypeKind::Type && w == "Land")
}

fn number_word(word: &str) -> Option<u32> {
    const WORDS: [&str; 20] = [
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
        "twenty",
    ];
    match WORDS.iter().position(|w| *w == word) {
        Some(n) => u32::try_from(n + 1).ok(),
        None => word.parse().ok(),
    }
}

/// How many copies of `card` a deck may hold, given the format's limit
/// (`None` = no limit): basic lands and "any number of cards named" cards are
/// unlimited; "up to seven/nine cards named" and "only one card named" override.
pub fn copy_limit_for(card: &CardFacts, base: Option<u32>) -> Option<u32> {
    let base = base?;
    if is_basic_land(card) {
        return None;
    }
    let text = &card.oracle_text;
    if text.contains("A deck can have any number of cards named") {
        return None;
    }
    if let Some(n) = text
        .split("A deck can have up to ")
        .nth(1)
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(number_word)
    {
        return Some(n);
    }
    if text.contains("A deck can have only one card named") {
        return Some(1);
    }
    Some(base)
}

/// Whether a card may sit in the command zone: a commander, or a Background
/// for a commander that chooses one. Used to spot commanders in imported lists.
pub fn fits_command_zone(card: &CardFacts, planeswalkers: bool) -> bool {
    can_command(card, planeswalkers) || is_background(card)
}

fn can_command(card: &CardFacts, planeswalkers: bool) -> bool {
    if can_be_commander(&card.type_line, &card.oracle_text) {
        return true;
    }
    if !planeswalkers {
        return false;
    }
    let words = parse_type_line(front_type_line(&card.type_line));
    words
        .iter()
        .any(|(k, w)| *k == TypeKind::Supertype && w == "Legendary")
        && words
            .iter()
            .any(|(k, w)| *k == TypeKind::Type && w == "Planeswalker")
}

/// Every rule the deck breaks in its format. Maybeboard entries are ignored;
/// an empty list means the deck is legal.
pub fn validate(deck: &Deck, cards: &CardMap) -> Vec<Problem> {
    let rules = deck.format.rules();
    let legal_in = deck.format.legality_format();
    let mut out = Vec::new();
    let counted = |z: Zone| z != Zone::Maybeboard;

    // Cards missing from the card data.
    let unknown: Vec<&super::Entry> = deck
        .entries
        .iter()
        .filter(|e| counted(e.zone) && !cards.contains_key(&e.oracle_id))
        .collect();
    if !unknown.is_empty() {
        let names: Vec<&str> = unknown.iter().map(|e| e.name.as_str()).collect();
        out.push(problem(
            ProblemCode::UnknownCard,
            format!("Not in the current card data: {}.", name_list(&names)),
            unknown.iter().map(|e| e.oracle_id.clone()).collect(),
        ));
    }

    // Deck size: main deck, plus the commanders in commander formats.
    let size = deck.count(Zone::Main)
        + if rules.commander {
            deck.count(Zone::Commander)
        } else {
            0
        };
    match rules.size {
        DeckSize::Exactly(n) if size < n => out.push(problem(
            ProblemCode::TooFewCards,
            format!(
                "{} decks have exactly {n} cards; this one has {size}.",
                deck.format.label()
            ),
            vec![],
        )),
        DeckSize::Exactly(n) if size > n => out.push(problem(
            ProblemCode::TooManyCards,
            format!(
                "{} decks have exactly {n} cards; this one has {size}.",
                deck.format.label()
            ),
            vec![],
        )),
        DeckSize::AtLeast(n) if size < n => out.push(problem(
            ProblemCode::TooFewCards,
            format!(
                "{} decks need at least {n} cards; this one has {size}.",
                deck.format.label()
            ),
            vec![],
        )),
        _ => {}
    }

    // Sideboard (a companion lives in the sideboard in 60-card formats).
    if let Some(max) = rules.sideboard_max {
        let side = deck.count(Zone::Sideboard) + deck.count(Zone::Companion);
        if side > max {
            out.push(problem(
                ProblemCode::SideboardTooLarge,
                format!("Sideboards hold up to {max} cards; this one has {side}."),
                vec![],
            ));
        }
    }

    // Copy limits across every counted zone.
    let mut copies: BTreeMap<&str, u32> = BTreeMap::new();
    for e in deck.entries.iter().filter(|e| counted(e.zone)) {
        if !rules.commander && e.zone == Zone::Commander {
            continue;
        }
        if rules.commander && e.zone == Zone::Sideboard {
            continue;
        }
        *copies.entry(&e.oracle_id).or_default() += e.quantity;
    }
    let mut too_many: Vec<(&str, &str)> = Vec::new();
    for (&id, &n) in &copies {
        let Some(card) = cards.get(id) else { continue };
        let mut limit = copy_limit_for(card, rules.copy_limit);
        if legal_in.is_some_and(|f| card.legality(f) == Legality::Restricted) {
            limit = Some(1);
        }
        if limit.is_some_and(|l| n > l) {
            too_many.push((id, &card.name));
        }
    }
    if !too_many.is_empty() {
        let names: Vec<&str> = too_many.iter().map(|(_, n)| *n).collect();
        let what = if rules.copy_limit == Some(1) {
            "Singleton deck: only one copy allowed of".to_owned()
        } else {
            "Too many copies of".to_owned()
        };
        out.push(problem(
            ProblemCode::TooManyCopies,
            format!("{what} {}.", name_list(&names)),
            too_many.iter().map(|(id, _)| (*id).to_owned()).collect(),
        ));
    }

    // Banned and not legal.
    if let Some(format) = legal_in {
        legality_problems(deck, cards, format, &copies, &mut out);
    }

    if rules.commander {
        commander_problems(deck, cards, rules.planeswalker_commanders, &mut out);
    } else if deck.count(Zone::Commander) > 0 {
        out.push(problem(
            ProblemCode::NoCommanderZone,
            format!(
                "{} decks have no commander; move these cards to the main deck.",
                deck.format.label()
            ),
            deck.zone(Zone::Commander)
                .map(|e| e.oracle_id.clone())
                .collect(),
        ));
    }

    companion_problems(deck, cards, &mut out);
    out
}

fn legality_problems(
    deck: &Deck,
    cards: &CardMap,
    format: Format,
    copies: &BTreeMap<&str, u32>,
    out: &mut Vec<Problem>,
) {
    let mut banned = Vec::new();
    let mut not_legal = Vec::new();
    for &id in copies.keys() {
        let Some(card) = cards.get(id) else { continue };
        match card.legality(format) {
            Legality::Banned => banned.push(card),
            Legality::NotLegal => not_legal.push(card),
            Legality::Legal | Legality::Restricted => {}
        }
    }
    let label = deck.format.label();
    for (code, list, verb) in [
        (ProblemCode::Banned, banned, "banned"),
        (ProblemCode::NotLegal, not_legal, "not legal"),
    ] {
        if list.is_empty() {
            continue;
        }
        let names: Vec<&str> = list.iter().map(|c| c.name.as_str()).collect();
        let n = u32::try_from(list.len()).unwrap_or(u32::MAX);
        let is = if n == 1 { "is" } else { "are" };
        out.push(problem(
            code,
            format!("{} {is} {verb} in {label}.", name_list(&names)),
            list.iter().map(|c| c.oracle_id.clone()).collect(),
        ));
    }
}

fn commander_problems(deck: &Deck, cards: &CardMap, planeswalkers: bool, out: &mut Vec<Problem>) {
    let commanders: Vec<&CardFacts> = deck
        .zone(Zone::Commander)
        .filter_map(|e| cards.get(&e.oracle_id))
        .collect();
    let entries = deck.zone(Zone::Commander).count();
    if entries == 0 {
        out.push(problem(
            ProblemCode::NoCommander,
            "Choose a commander.".to_owned(),
            vec![],
        ));
        return;
    }
    if entries > 2 {
        out.push(problem(
            ProblemCode::TooManyCommanders,
            format!("A deck has one commander, or two that pair; this one has {entries}."),
            deck.zone(Zone::Commander)
                .map(|e| e.oracle_id.clone())
                .collect(),
        ));
    } else {
        match commanders.as_slice() {
            [one] => {
                if !can_command(one, planeswalkers) {
                    let why = if is_background(one) {
                        "a Background needs a commander with Choose a Background"
                    } else if planeswalkers {
                        "commanders are legendary creatures or planeswalkers"
                    } else {
                        "commanders are legendary creatures"
                    };
                    out.push(problem(
                        ProblemCode::NotACommander,
                        format!("{} can't be your commander: {why}.", one.name),
                        vec![one.oracle_id.clone()],
                    ));
                }
            }
            [a, b] => {
                for c in [a, b] {
                    if !can_command(c, planeswalkers) && !is_background(c) {
                        out.push(problem(
                            ProblemCode::NotACommander,
                            format!("{} can't be your commander.", c.name),
                            vec![c.oracle_id.clone()],
                        ));
                    }
                }
                if !valid_pair(a, b) {
                    out.push(problem(
                        ProblemCode::InvalidPair,
                        format!(
                            "{} and {} can't be commanders together; two commanders need Partner, Friends forever, a Background or Doctor's companion.",
                            a.name, b.name
                        ),
                        vec![a.oracle_id.clone(), b.oracle_id.clone()],
                    ));
                }
            }
            _ => {}
        }
    }

    // Color identity, once the commanders are known.
    if commanders.is_empty() {
        return;
    }
    let identity = commanders.iter().fold(ColorSet::COLORLESS, |acc, c| {
        ColorSet::from_bits(acc.bits() | c.identity.bits())
    });
    let colorless_brawl = planeswalkers && identity.is_empty();
    let mut outside: Vec<&CardFacts> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for e in deck
        .entries
        .iter()
        .filter(|e| matches!(e.zone, Zone::Main | Zone::Companion))
    {
        let Some(card) = cards.get(&e.oracle_id) else {
            continue;
        };
        if colorless_brawl && is_basic_land(card) {
            continue;
        }
        if !card.identity.is_subset_of(identity) && seen.insert(&card.oracle_id) {
            outside.push(card);
        }
    }
    if !outside.is_empty() {
        let names: Vec<&str> = outside.iter().map(|c| c.name.as_str()).collect();
        let n = outside.len();
        let is = if n == 1 { "is" } else { "are" };
        out.push(problem(
            ProblemCode::OutsideIdentity,
            format!(
                "{} {is} outside your commander's color identity ({}).",
                name_list(&names),
                if identity.is_empty() {
                    "colorless".to_owned()
                } else {
                    identity.to_string()
                }
            ),
            outside.iter().map(|c| c.oracle_id.clone()).collect(),
        ));
    }
}

fn companion_problems(deck: &Deck, cards: &CardMap, out: &mut Vec<Problem>) {
    let companions: Vec<&super::Entry> = deck.zone(Zone::Companion).collect();
    let total = deck.count(Zone::Companion);
    if total > 1 {
        out.push(problem(
            ProblemCode::TooManyCompanions,
            format!("A deck can have one companion; this one has {total}."),
            companions.iter().map(|e| e.oracle_id.clone()).collect(),
        ));
    }
    for e in companions {
        let Some(card) = cards.get(&e.oracle_id) else {
            continue;
        };
        if !card.keywords.iter().any(|k| k == "Companion") {
            out.push(problem(
                ProblemCode::NotACompanion,
                format!("{} doesn't have companion.", card.name),
                vec![card.oracle_id.clone()],
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deck::{DeckFormat, Entry};

    fn legal_in(formats: &[Format]) -> std::collections::HashMap<Format, Legality> {
        formats.iter().map(|f| (*f, Legality::Legal)).collect()
    }

    const ALL_LEGAL: [Format; 6] = [
        Format::Commander,
        Format::Brawl,
        Format::Standard,
        Format::Modern,
        Format::Legacy,
        Format::Vintage,
    ];

    fn card(id: &str, type_line: &str, identity: &str, text: &str) -> CardFacts {
        CardFacts {
            oracle_id: id.into(),
            name: id.into(),
            type_line: type_line.into(),
            oracle_text: text.into(),
            identity: identity.parse().unwrap_or(ColorSet::COLORLESS),
            legalities: legal_in(&ALL_LEGAL),
            ..CardFacts::default()
        }
    }

    fn cards() -> CardMap {
        let legend = "Legendary Creature — Elf";
        let mut list = vec![
            card("lathril", legend, "BG", ""),
            card("thrasios", legend, "GU", "Partner"),
            card("tymna", legend, "WB", "Partner"),
            card("wilson", legend, "G", "Choose a Background"),
            card("giants", "Legendary Enchantment — Background", "G", ""),
            card("kozilek", "Legendary Creature — Eldrazi", "", ""),
            card("teferi", "Legendary Planeswalker — Teferi", "WU", ""),
            card("elf", "Creature — Elf", "G", ""),
            card("bolt", "Instant", "R", ""),
            card("forest", "Basic Land — Forest", "G", ""),
            card("wastes", "Basic Land", "", ""),
            card("plains", "Basic Land — Plains", "W", ""),
            card(
                "rats",
                "Creature — Rat",
                "B",
                "A deck can have any number of cards named rats.",
            ),
            card(
                "dwarves",
                "Creature — Dwarf",
                "R",
                "A deck can have up to seven cards named dwarves.",
            ),
            card("lurrus", "Legendary Creature — Cat", "WB", "Companion — …"),
        ];
        list.last_mut().unwrap().keywords = vec!["Companion".into()];
        let mut banned = card("lotus", "Artifact", "", "");
        banned
            .legalities
            .insert(Format::Commander, Legality::Banned);
        banned
            .legalities
            .insert(Format::Vintage, Legality::Restricted);
        list.push(banned);
        let mut not_modern = card("brainstorm", "Instant", "U", "");
        not_modern.legalities.remove(&Format::Modern);
        list.push(not_modern);
        list.into_iter().map(|c| (c.oracle_id.clone(), c)).collect()
    }

    fn deck(format: DeckFormat, entries: &[(Zone, &str, u32)]) -> Deck {
        let mut d = Deck::new("t", format);
        d.entries = entries
            .iter()
            .map(|(z, id, n)| Entry::new(*z, id, id, *n))
            .collect();
        d
    }

    fn codes(d: &Deck) -> Vec<ProblemCode> {
        let mut c: Vec<ProblemCode> = validate(d, &cards()).iter().map(|p| p.code).collect();
        c.sort();
        c
    }

    /// A legal 100-card Commander deck: commander + 99.
    fn commander_deck(commanders: &[&str]) -> Deck {
        let mut e: Vec<(Zone, &str, u32)> = commanders
            .iter()
            .map(|c| (Zone::Commander, *c, 1))
            .collect();
        let n = u32::try_from(commanders.len()).unwrap();
        e.push((Zone::Main, "elf", 1));
        e.push((Zone::Main, "forest", 99 - n));
        deck(DeckFormat::Commander, &e)
    }

    #[test]
    fn a_legal_commander_deck_has_no_problems() {
        assert_eq!(codes(&commander_deck(&["lathril"])), vec![]);
    }

    #[test]
    fn commander_size_and_singleton() {
        let mut d = commander_deck(&["lathril"]);
        d.entries.push(Entry::new(Zone::Main, "rats", "rats", 20));
        assert_eq!(codes(&d), vec![ProblemCode::TooManyCards]);
        d.entries.push(Entry::new(Zone::Main, "elf", "elf", 0));
        d.entries[1].quantity = 2;
        assert!(codes(&d).contains(&ProblemCode::TooManyCopies));
        d.entries
            .retain(|e| e.oracle_id != "rats" && e.quantity > 0);
        d.entries[1].quantity = 1;
        d.entries[2].quantity = 50;
        assert_eq!(codes(&d), vec![ProblemCode::TooFewCards]);
    }

    #[test]
    fn maybeboard_and_sideboard_are_ignored_in_commander() {
        let mut d = commander_deck(&["lathril"]);
        d.entries
            .push(Entry::new(Zone::Maybeboard, "bolt", "bolt", 4));
        d.entries
            .push(Entry::new(Zone::Sideboard, "bolt", "bolt", 3));
        assert_eq!(codes(&d), vec![]);
    }

    #[test]
    fn color_identity() {
        let mut d = commander_deck(&["lathril"]);
        d.entries.push(Entry::new(Zone::Main, "bolt", "bolt", 1));
        d.entries[2].quantity -= 1;
        let problems = validate(&d, &cards());
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].code, ProblemCode::OutsideIdentity);
        assert_eq!(problems[0].cards, vec!["bolt".to_owned()]);
        assert!(
            problems[0].message.contains("(BG)"),
            "{}",
            problems[0].message
        );
    }

    #[test]
    fn colorless_commander_allows_only_colorless_cards() {
        let d = deck(
            DeckFormat::Commander,
            &[
                (Zone::Commander, "kozilek", 1),
                (Zone::Main, "wastes", 98),
                (Zone::Main, "forest", 1),
            ],
        );
        assert_eq!(codes(&d), vec![ProblemCode::OutsideIdentity]);
    }

    #[test]
    fn partners_and_backgrounds() {
        assert_eq!(codes(&commander_deck(&["thrasios", "tymna"])), vec![]);
        assert_eq!(codes(&commander_deck(&["wilson", "giants"])), vec![]);
        assert_eq!(
            codes(&commander_deck(&["lathril", "tymna"])),
            vec![ProblemCode::InvalidPair]
        );
        assert_eq!(
            codes(&commander_deck(&["giants"])),
            vec![ProblemCode::NotACommander]
        );
        assert_eq!(
            codes(&commander_deck(&["thrasios", "tymna", "lathril"])),
            vec![ProblemCode::TooManyCommanders]
        );
    }

    #[test]
    fn partner_identity_is_the_union() {
        let mut d = commander_deck(&["thrasios", "tymna"]);
        d.entries
            .push(Entry::new(Zone::Main, "plains", "plains", 1));
        d.entries[3].quantity -= 1;
        assert_eq!(codes(&d), vec![]);
    }

    #[test]
    fn missing_commander_and_planeswalkers() {
        let d = deck(DeckFormat::Commander, &[(Zone::Main, "forest", 100)]);
        assert_eq!(codes(&d), vec![ProblemCode::NoCommander]);
        assert_eq!(
            codes(&commander_deck(&["teferi"])),
            vec![ProblemCode::NotACommander, ProblemCode::OutsideIdentity]
        );
        let mut brawl = commander_deck(&["teferi"]);
        brawl.format = DeckFormat::Brawl;
        brawl
            .entries
            .retain(|e| e.oracle_id != "elf" && e.oracle_id != "forest");
        brawl
            .entries
            .push(Entry::new(Zone::Main, "plains", "plains", 99));
        assert_eq!(codes(&brawl), vec![]);
    }

    #[test]
    fn colorless_brawl_commander_may_run_basics() {
        let mut d = deck(
            DeckFormat::Brawl,
            &[(Zone::Commander, "kozilek", 1), (Zone::Main, "forest", 99)],
        );
        assert_eq!(codes(&d), vec![]);
        d.format = DeckFormat::Commander;
        assert_eq!(codes(&d), vec![ProblemCode::OutsideIdentity]);
    }

    #[test]
    fn banned_cards() {
        let mut d = commander_deck(&["lathril"]);
        d.entries.push(Entry::new(Zone::Main, "lotus", "lotus", 1));
        d.entries[2].quantity -= 1;
        let p = validate(&d, &cards());
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].code, ProblemCode::Banned);
        assert_eq!(p[0].message, "lotus is banned in Commander.");
    }

    #[test]
    fn a_60_card_constructed_deck() {
        let ok = deck(
            DeckFormat::Modern,
            &[
                (Zone::Main, "bolt", 4),
                (Zone::Main, "rats", 30),
                (Zone::Main, "forest", 26),
                (Zone::Sideboard, "elf", 4),
                (Zone::Sideboard, "dwarves", 7),
                (Zone::Maybeboard, "brainstorm", 4),
            ],
        );
        assert_eq!(codes(&ok), vec![]);

        let bad = deck(
            DeckFormat::Modern,
            &[
                (Zone::Main, "bolt", 4),
                (Zone::Main, "dwarves", 8),
                (Zone::Main, "brainstorm", 4),
                (Zone::Main, "forest", 44),
                (Zone::Sideboard, "bolt", 1),
                (Zone::Sideboard, "elf", 15),
                (Zone::Commander, "lathril", 1),
            ],
        );
        assert_eq!(
            codes(&bad),
            vec![
                ProblemCode::SideboardTooLarge,
                ProblemCode::TooManyCopies,
                ProblemCode::NotLegal,
                ProblemCode::NoCommanderZone,
            ]
        );
        let p = validate(&bad, &cards());
        let copies = p
            .iter()
            .find(|p| p.code == ProblemCode::TooManyCopies)
            .unwrap();
        assert_eq!(copies.cards, vec!["bolt", "dwarves", "elf"]);
        assert_eq!(
            codes(&deck(DeckFormat::Modern, &[(Zone::Main, "forest", 59)])),
            vec![ProblemCode::TooFewCards]
        );
    }

    #[test]
    fn vintage_restricted_is_one_copy() {
        let d = deck(
            DeckFormat::Vintage,
            &[(Zone::Main, "lotus", 2), (Zone::Main, "forest", 58)],
        );
        assert_eq!(codes(&d), vec![ProblemCode::TooManyCopies]);
    }

    #[test]
    fn limited_and_casual() {
        let limited = deck(
            DeckFormat::Limited,
            &[
                (Zone::Main, "elf", 23),
                (Zone::Main, "forest", 17),
                (Zone::Sideboard, "bolt", 30),
            ],
        );
        assert_eq!(codes(&limited), vec![]);
        let casual = deck(DeckFormat::Casual, &[(Zone::Main, "lotus", 12)]);
        assert_eq!(codes(&casual), vec![]);
    }

    #[test]
    fn companions() {
        let mut d = deck(
            DeckFormat::Modern,
            &[(Zone::Main, "forest", 60), (Zone::Companion, "lurrus", 1)],
        );
        assert_eq!(codes(&d), vec![]);
        d.entries.push(Entry::new(Zone::Companion, "elf", "elf", 1));
        assert_eq!(
            codes(&d),
            vec![ProblemCode::TooManyCompanions, ProblemCode::NotACompanion]
        );
    }

    #[test]
    fn unknown_cards_are_reported_not_dropped() {
        let mut d = commander_deck(&["lathril"]);
        d.entries.push(Entry::new(Zone::Main, "gone", "gone", 1));
        d.entries[0].name = "Lathril".into();
        let p = validate(&d, &cards());
        let unknown = p
            .iter()
            .find(|p| p.code == ProblemCode::UnknownCard)
            .unwrap();
        assert_eq!(unknown.message, "Not in the current card data: gone.");
    }

    #[test]
    fn copy_limits() {
        let c = cards();
        assert_eq!(copy_limit_for(&c["forest"], Some(1)), None);
        assert_eq!(copy_limit_for(&c["rats"], Some(4)), None);
        assert_eq!(copy_limit_for(&c["dwarves"], Some(4)), Some(7));
        assert_eq!(copy_limit_for(&c["bolt"], Some(4)), Some(4));
        assert_eq!(copy_limit_for(&c["bolt"], None), None);
    }

    #[test]
    fn name_lists() {
        assert_eq!(name_list(&["a"]), "a");
        assert_eq!(name_list(&["a", "b"]), "a and b");
        assert_eq!(name_list(&["a", "b", "c"]), "a, b and c");
        assert_eq!(name_list(&["a", "b", "c", "d", "e"]), "a, b, c and 2 more");
    }
}
