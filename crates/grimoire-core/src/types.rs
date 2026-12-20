//! Type lines, stats and Commander eligibility, derived once at ingest and used by
//! search (SRCH-02, SRCH-04) and later by deck validation.

/// What a word of a type line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TypeKind {
    Supertype,
    Type,
    Subtype,
}

impl TypeKind {
    pub fn code(self) -> i64 {
        match self {
            TypeKind::Supertype => 0,
            TypeKind::Type => 1,
            TypeKind::Subtype => 2,
        }
    }

    pub fn from_code(code: i64) -> Option<Self> {
        match code {
            0 => Some(TypeKind::Supertype),
            1 => Some(TypeKind::Type),
            2 => Some(TypeKind::Subtype),
            _ => None,
        }
    }
}

const SUPERTYPES: &[&str] = &[
    "Basic",
    "Legendary",
    "Snow",
    "World",
    "Ongoing",
    "Elite",
    "Host",
    "Token",
];

/// Splits a type line (all faces, separated by ` // `) into unique
/// `(kind, word)` pairs, in order of first appearance. Words left of the dash
/// are supertypes or card types; words right of it are subtypes. Multi-word
/// subtypes are not split specially: Scryfall's own subtype lists have only
/// one ("Time Lord"), and `t:` matches substrings anyway.
pub fn parse_type_line(type_line: &str) -> Vec<(TypeKind, String)> {
    let mut out: Vec<(TypeKind, String)> = Vec::new();
    let mut push = |kind: TypeKind, word: &str| {
        if !word.is_empty() && !out.iter().any(|(k, w)| *k == kind && w == word) {
            out.push((kind, word.to_owned()));
        }
    };
    for face in type_line.split("//") {
        let (left, right) = match face.split_once('—') {
            Some((l, r)) => (l, r),
            None => (face, ""),
        };
        for word in left.split_whitespace() {
            let kind = if SUPERTYPES.contains(&word) {
                TypeKind::Supertype
            } else {
                TypeKind::Type
            };
            push(kind, word);
        }
        let right = right.trim();
        if right == "Time Lord" || right.starts_with("Time Lord ") {
            push(TypeKind::Subtype, "Time Lord");
            for word in right["Time Lord".len()..].split_whitespace() {
                push(TypeKind::Subtype, word);
            }
        } else {
            for word in right.split_whitespace() {
                push(TypeKind::Subtype, word);
            }
        }
    }
    out
}

/// The front face's part of a type line.
pub fn front_type_line(type_line: &str) -> &str {
    type_line.split(" // ").next().unwrap_or(type_line).trim()
}

/// Numeric value of a power, toughness or loyalty string for comparisons:
/// `None` for anything with `*`, `X`, `?` or `∞` in it.
pub fn stat_value(stat: &str) -> Option<f64> {
    let s = stat.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(whole) = s.strip_suffix('½') {
        let base = if whole.is_empty() || whole == "+" {
            0.0
        } else if whole == "-" {
            return Some(-0.5);
        } else {
            whole.parse::<f64>().ok()?
        };
        return Some(if base < 0.0 { base - 0.5 } else { base + 0.5 });
    }
    s.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Whether a card can be your commander on its own: a legendary creature
/// (front face), or a card whose text says it can be your commander.
pub fn can_be_commander(type_line: &str, oracle_text: &str) -> bool {
    let front = front_type_line(type_line);
    let (left, _) = front.split_once('—').unwrap_or((front, ""));
    let words: Vec<&str> = left.split_whitespace().collect();
    (words.contains(&"Legendary") && words.contains(&"Creature"))
        || oracle_text.contains("can be your commander")
}

/// Layouts of objects that are not cards you put in a deck.
pub fn is_extra_layout(layout: &str) -> bool {
    matches!(
        layout,
        "token" | "double_faced_token" | "emblem" | "art_series" | "vanguard" | "planar" | "scheme"
    )
}

/// Objects that are not cards you put in a deck: extra layouts, tokens with a
/// regular layout (Role tokens are `flip`), and helper cards typed just "Card".
pub fn is_extra(layout: &str, type_line: &str) -> bool {
    let front = front_type_line(type_line);
    is_extra_layout(layout) || front == "Card" || front.split_whitespace().next() == Some("Token")
}

/// A card name reduced for loose matching: lowercase, accents, apostrophes and
/// punctuation dropped, "æ" spelled "ae", whitespace collapsed.
/// "Lim-Dûl's Vault" becomes "lim duls vault".
pub fn normalize_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut space = true;
    for ch in name.chars().flat_map(char::to_lowercase) {
        let mapped: &str = match ch {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => "a",
            'è' | 'é' | 'ê' | 'ë' => "e",
            'ì' | 'í' | 'î' | 'ï' => "i",
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' => "o",
            'ù' | 'ú' | 'û' | 'ü' => "u",
            'ñ' => "n",
            'æ' => "ae",
            _ => "",
        };
        if !mapped.is_empty() {
            out.push_str(mapped);
            space = false;
        } else if ch.is_alphanumeric() {
            out.push(ch);
            space = false;
        } else if ch == '\'' || ch == '\u{2019}' {
            // "Urza's" and "Urzas" match.
        } else if !space {
            out.push(' ');
            space = true;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_names() {
        assert_eq!(normalize_name("Lim-Dûl's Vault"), "lim duls vault");
        assert_eq!(normalize_name("  Æther   Vial "), "aether vial");
        assert_eq!(normalize_name("Fire // Ice"), "fire ice");
        assert_eq!(
            normalize_name("Urza\u{2019}s Saga"),
            normalize_name("urzas saga")
        );
        assert_eq!(normalize_name("Nazgûl"), "nazgul");
    }

    fn words(line: &str) -> Vec<(TypeKind, &str)> {
        parse_type_line(line)
            .into_iter()
            .map(|(k, w)| (k, Box::leak(w.into_boxed_str()) as &str))
            .collect()
    }

    #[test]
    fn parses_simple_and_legendary_lines() {
        use TypeKind::*;
        assert_eq!(words("Instant"), vec![(Type, "Instant")]);
        assert_eq!(
            words("Legendary Creature — Elf Druid"),
            vec![
                (Supertype, "Legendary"),
                (Type, "Creature"),
                (Subtype, "Elf"),
                (Subtype, "Druid")
            ]
        );
        assert_eq!(
            words("Basic Snow Land — Forest"),
            vec![
                (Supertype, "Basic"),
                (Supertype, "Snow"),
                (Type, "Land"),
                (Subtype, "Forest")
            ]
        );
    }

    #[test]
    fn parses_multi_face_lines_without_duplicates() {
        use TypeKind::*;
        assert_eq!(
            words("Creature — Human Werewolf // Creature — Werewolf"),
            vec![
                (Type, "Creature"),
                (Subtype, "Human"),
                (Subtype, "Werewolf")
            ]
        );
        assert_eq!(
            words("Instant // Sorcery — Adventure"),
            vec![(Type, "Instant"), (Type, "Sorcery"), (Subtype, "Adventure")]
        );
    }

    #[test]
    fn keeps_time_lord_together() {
        use TypeKind::*;
        assert_eq!(
            words("Legendary Creature — Time Lord Doctor"),
            vec![
                (Supertype, "Legendary"),
                (Type, "Creature"),
                (Subtype, "Time Lord"),
                (Subtype, "Doctor")
            ]
        );
    }

    #[test]
    fn stat_values() {
        assert_eq!(stat_value("3"), Some(3.0));
        assert_eq!(stat_value("-1"), Some(-1.0));
        assert_eq!(stat_value("0"), Some(0.0));
        assert_eq!(stat_value("2.5"), Some(2.5));
        assert_eq!(stat_value("½"), Some(0.5));
        assert_eq!(stat_value("3½"), Some(3.5));
        assert_eq!(stat_value("*"), None);
        assert_eq!(stat_value("1+*"), None);
        assert_eq!(stat_value("X"), None);
        assert_eq!(stat_value("?"), None);
        assert_eq!(stat_value("∞"), None);
        assert_eq!(stat_value(""), None);
    }

    #[test]
    fn commander_eligibility() {
        assert!(can_be_commander("Legendary Creature — Elf Druid", ""));
        assert!(can_be_commander(
            "Legendary Planeswalker — Teferi",
            "Teferi, Temporal Archmage can be your commander."
        ));
        assert!(!can_be_commander("Creature — Elf", ""));
        assert!(!can_be_commander("Legendary Enchantment — Background", ""));
        assert!(!can_be_commander("Legendary Artifact", ""));
        // Only the front face counts.
        assert!(can_be_commander(
            "Legendary Creature — Human Wizard // Legendary Planeswalker — Jace",
            ""
        ));
        assert!(!can_be_commander(
            "Instant // Legendary Creature — Dragon",
            ""
        ));
    }

    #[test]
    fn extra_layouts() {
        assert!(is_extra_layout("token"));
        assert!(is_extra_layout("art_series"));
        assert!(!is_extra_layout("normal"));
        assert!(!is_extra_layout("modal_dfc"));
        assert!(is_extra(
            "flip",
            "Token Enchantment — Aura Role // Token Enchantment — Aura Role"
        ));
        assert!(is_extra("front_card", "Card"));
        assert!(!is_extra("normal", "Legendary Creature — Elf"));
        assert!(!is_extra("normal", "Creature — Cardinal"));
    }
}
