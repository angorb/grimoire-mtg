//! Two-commander pairings: Partner, Partner with, Partner—X (incl. Friends
//! forever), Choose a Background, Doctor's companion (DECK-07).

use crate::types::{TypeKind, front_type_line, parse_type_line};

use super::CardFacts;

/// A rule from a card's text that lets it share the commander zone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PairingAbility {
    /// Plain "Partner".
    Partner,
    /// "Partner with <name>".
    PartnerWith(String),
    /// "Partner—<group>", e.g. "Friends forever", "Survivors".
    PartnerGroup(String),
    ChooseBackground,
    DoctorsCompanion,
}

/// The pairing abilities in a card's Oracle text, one per line it starts.
pub fn pairing_abilities(oracle_text: &str) -> Vec<PairingAbility> {
    let mut out = Vec::new();
    for line in oracle_text.lines() {
        // Drop reminder text.
        let line = line.split(" (").next().unwrap_or(line).trim();
        let ability = if line == "Partner" {
            Some(PairingAbility::Partner)
        } else if let Some(name) = line.strip_prefix("Partner with ") {
            Some(PairingAbility::PartnerWith(name.trim().to_owned()))
        } else if let Some(group) = line.strip_prefix("Partner\u{2014}") {
            Some(PairingAbility::PartnerGroup(group.trim().to_lowercase()))
        } else if line.eq_ignore_ascii_case("Friends forever") {
            Some(PairingAbility::PartnerGroup("friends forever".to_owned()))
        } else if line.eq_ignore_ascii_case("Choose a Background") {
            Some(PairingAbility::ChooseBackground)
        } else if line.eq_ignore_ascii_case("Doctor's companion") {
            Some(PairingAbility::DoctorsCompanion)
        } else {
            None
        };
        out.extend(ability);
    }
    out
}

fn front_subtypes(card: &CardFacts) -> Vec<String> {
    parse_type_line(front_type_line(&card.type_line))
        .into_iter()
        .filter(|(k, _)| *k == TypeKind::Subtype)
        .map(|(_, w)| w)
        .collect()
}

/// A legendary Background enchantment.
pub(crate) fn is_background(card: &CardFacts) -> bool {
    front_subtypes(card).iter().any(|s| s == "Background")
}

/// A legendary Time Lord Doctor creature with no other creature types.
fn is_time_lord_doctor(card: &CardFacts) -> bool {
    let front = front_type_line(&card.type_line);
    if !front.contains("Creature") {
        return false;
    }
    let mut subs = front_subtypes(card);
    subs.sort();
    subs == ["Doctor", "Time Lord"]
}

fn one_way(a: &CardFacts, b: &CardFacts) -> bool {
    let a_abilities = pairing_abilities(&a.oracle_text);
    let b_abilities = pairing_abilities(&b.oracle_text);
    a_abilities.iter().any(|ability| match ability {
        PairingAbility::Partner => b_abilities.contains(&PairingAbility::Partner),
        PairingAbility::PartnerWith(name) => name == b.front_name(),
        PairingAbility::PartnerGroup(group) => b_abilities
            .iter()
            .any(|x| matches!(x, PairingAbility::PartnerGroup(g) if g == group)),
        PairingAbility::ChooseBackground => is_background(b),
        PairingAbility::DoctorsCompanion => is_time_lord_doctor(b),
    })
}

/// Whether two cards may be commanders together.
pub fn valid_pair(a: &CardFacts, b: &CardFacts) -> bool {
    a.oracle_id != b.oracle_id && (one_way(a, b) || one_way(b, a))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(name: &str, type_line: &str, text: &str) -> CardFacts {
        CardFacts {
            oracle_id: name.to_owned(),
            name: name.to_owned(),
            type_line: type_line.to_owned(),
            oracle_text: text.to_owned(),
            ..CardFacts::default()
        }
    }

    const LEGEND: &str = "Legendary Creature — Human Wizard";

    #[test]
    fn parses_abilities() {
        assert_eq!(
            pairing_abilities(
                "Flying\nPartner (You can have two commanders if both have partner.)"
            ),
            vec![PairingAbility::Partner]
        );
        assert_eq!(
            pairing_abilities("Partner with Okaun, Eye of Chaos (When this creature enters…)"),
            vec![PairingAbility::PartnerWith("Okaun, Eye of Chaos".into())]
        );
        assert_eq!(
            pairing_abilities("Partner\u{2014}Friends forever (You can have two…)"),
            vec![PairingAbility::PartnerGroup("friends forever".into())]
        );
        assert_eq!(
            pairing_abilities(
                "Choose a Background (You can have a Background as a second commander.)"
            ),
            vec![PairingAbility::ChooseBackground]
        );
        assert!(pairing_abilities("Partners in crime get +1/+1.").is_empty());
    }

    #[test]
    fn plain_partners_pair() {
        let a = card("Thrasios", LEGEND, "Partner");
        let b = card("Tymna", LEGEND, "Partner");
        assert!(valid_pair(&a, &b));
        assert!(!valid_pair(&a, &a));
    }

    #[test]
    fn partner_with_needs_the_named_card() {
        let zndrsplt = card(
            "Zndrsplt, Eye of Wisdom",
            LEGEND,
            "Partner with Okaun, Eye of Chaos",
        );
        let okaun = card(
            "Okaun, Eye of Chaos",
            LEGEND,
            "Partner with Zndrsplt, Eye of Wisdom",
        );
        let tymna = card("Tymna", LEGEND, "Partner");
        assert!(valid_pair(&zndrsplt, &okaun));
        assert!(!valid_pair(&zndrsplt, &tymna));
    }

    #[test]
    fn partner_groups_match_only_their_group() {
        let a = card("A", LEGEND, "Partner\u{2014}Survivors");
        let b = card("B", LEGEND, "Partner\u{2014}Survivors");
        let c = card("C", LEGEND, "Partner\u{2014}Friends forever");
        let d = card("D", LEGEND, "Partner");
        assert!(valid_pair(&a, &b));
        assert!(!valid_pair(&a, &c));
        assert!(!valid_pair(&a, &d));
    }

    #[test]
    fn backgrounds_need_choose_a_background() {
        let wilson = card("Wilson", LEGEND, "Choose a Background");
        let bg = card("Raised by Giants", "Legendary Enchantment — Background", "");
        let tymna = card("Tymna", LEGEND, "Partner");
        assert!(valid_pair(&wilson, &bg));
        assert!(valid_pair(&bg, &wilson));
        assert!(!valid_pair(&tymna, &bg));
    }

    #[test]
    fn doctors_companion_needs_a_plain_doctor() {
        let clara = card("Clara", LEGEND, "Doctor's companion");
        let doctor = card(
            "The Tenth Doctor",
            "Legendary Creature — Time Lord Doctor",
            "",
        );
        let odd = card(
            "Odd Doctor",
            "Legendary Creature — Time Lord Doctor Wizard",
            "",
        );
        assert!(valid_pair(&clara, &doctor));
        assert!(!valid_pair(&clara, &odd));
    }
}
