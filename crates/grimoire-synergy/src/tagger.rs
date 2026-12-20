//! Derives mechanic tags for a card from its Oracle text, type line and
//! keywords (SYN-01).

use std::collections::{BTreeSet, HashMap};

use regex::Regex;

use crate::rules::{RuleError, RuleSet, TRIBAL_PREFIX, TYPE_PREFIX, TagRule};

/// The parts of a card the tagger reads. `oracle_text` holds every face's
/// text; `name` is the full card name ("Fire // Ice").
#[derive(Debug, Clone, Default)]
pub struct CardText {
    pub name: String,
    pub layout: String,
    pub type_line: String,
    pub oracle_text: String,
    pub keywords: Vec<String>,
}

struct CompiledRule {
    id: String,
    text: Vec<Regex>,
    keywords: Vec<String>,
    types: Vec<String>,
    not_types: Vec<String>,
    unless: Vec<Regex>,
}

/// Applies a rule set to cards. Build once; tagging is read-only.
pub struct Tagger {
    rules: Vec<CompiledRule>,
    reminder: Regex,
    this_object: Regex,
    tribal: Vec<Regex>,
    /// Singular and plural forms of each creature type → the type, lowercase.
    forms: HashMap<String, String>,
}

/// Patterns that make a card a payoff for a creature type. `TYPE` stands for
/// any form of any creature type; types are matched case-sensitively, as card
/// text capitalizes them.
const TRIBAL_PATTERNS: &[&str] = &[
    r"(?:^|[\s,(])(?:[Oo]ther |[Aa]nother |[Ee]ach |untapped |nontoken |attacking )?(TYPE)(?: creatures?| permanents?)?(?: or [A-Z][a-z]+)? you control",
    r"\bor (TYPE)(?: creatures?)? you control",
    r"(?:^|[\s,(])[Oo]ther (TYPE)(?: creatures?)? (?:get|have|gain)",
    r"(?:^|[\s,(])(TYPE) (?:spells?|cards?)\b",
    r"\bfor each (?:other )?(TYPE)\b",
    r"(?:[Ss]acrifice|[Rr]egenerate|[Tt]ap) (?:a|an|another|target|another target|(?:two|three|four|five) untapped) (TYPE)\b",
    r"\bcontrol (?:a|an|another) (TYPE)\b",
    r"(?:^|[\s,(])[Aa]ll (TYPE)(?: creatures)? (?:get|gain|have)",
];

/// Plurals that don't just add "s" or "es".
const IRREGULAR_PLURALS: &[(&str, &str)] = &[
    ("Elf", "Elves"),
    ("Dwarf", "Dwarves"),
    ("Wolf", "Wolves"),
    ("Werewolf", "Werewolves"),
    ("Mouse", "Mice"),
    ("Ox", "Oxen"),
    ("Fungus", "Fungi"),
    ("Cyclops", "Cyclopes"),
    ("Octopus", "Octopuses"),
    ("Sphinx", "Sphinxes"),
];

/// Types whose plural is the same word.
const SAME_PLURAL: &[&str] = &[
    "Merfolk",
    "Kor",
    "Fish",
    "Sheep",
    "Moonfolk",
    "Kithkin",
    "Surrakar",
    "Aetherborn",
    "Kraken",
    "Elk",
    "Bison",
    "Spawn",
    "Squid",
    "Nephilim",
    "Leviathan",
];

pub(crate) fn plural(t: &str) -> String {
    if let Some((_, p)) = IRREGULAR_PLURALS.iter().find(|(s, _)| *s == t) {
        return (*p).to_owned();
    }
    if SAME_PLURAL.contains(&t) {
        return t.to_owned();
    }
    if t.ends_with('s') || t.ends_with('x') || t.ends_with("ch") || t.ends_with("sh") {
        format!("{t}es")
    } else if let Some(stem) = t.strip_suffix('y').filter(|s| {
        s.chars()
            .last()
            .is_some_and(|c| !"aeiou".contains(c.to_ascii_lowercase()))
    }) {
        format!("{stem}ies")
    } else {
        format!("{t}s")
    }
}

fn compile(rule: &TagRule) -> Result<CompiledRule, RuleError> {
    let re = |p: &String| {
        Regex::new(p).map_err(|e| RuleError::Regex {
            tag: rule.id.clone(),
            pattern: p.clone(),
            message: e.to_string(),
        })
    };
    let lower = |v: &[String]| v.iter().map(|s| s.to_lowercase()).collect();
    Ok(CompiledRule {
        id: rule.id.clone(),
        text: rule.text.iter().map(re).collect::<Result<_, _>>()?,
        keywords: lower(&rule.keywords),
        types: lower(&rule.types),
        not_types: lower(&rule.not_types),
        unless: rule.unless.iter().map(re).collect::<Result<_, _>>()?,
    })
}

/// The words of a type line, lowercase, across all faces.
fn type_words(type_line: &str) -> BTreeSet<String> {
    type_line
        .split(|c: char| c.is_whitespace() || c == '—' || c == '/')
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Creature types on a type line: subtypes of faces that are creatures or
/// kindred.
fn creature_types(type_line: &str) -> Vec<String> {
    let mut out = Vec::new();
    for face in type_line.split("//") {
        let Some((types, subtypes)) = face.split_once('—') else {
            continue;
        };
        let creature = types
            .split_whitespace()
            .any(|w| matches!(w, "Creature" | "Kindred" | "Tribal"));
        if creature {
            out.extend(subtypes.split_whitespace().map(str::to_lowercase));
        }
    }
    out
}

/// Every creature type used in the card data: subtypes on creature and
/// kindred faces, minus words that are also subtypes of other card types
/// (Forest on Dryad Arbor, Treasure on artifact creatures…). Sorted.
pub fn creature_type_list<'a>(type_lines: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut creature: BTreeSet<String> = BTreeSet::new();
    let mut other: BTreeSet<String> = BTreeSet::new();
    for line in type_lines {
        for face in line.split("//") {
            let Some((types, subtypes)) = face.split_once('—') else {
                continue;
            };
            let is_creature = types
                .split_whitespace()
                .any(|w| matches!(w, "Creature" | "Kindred" | "Tribal"));
            let target = if is_creature {
                &mut creature
            } else {
                &mut other
            };
            target.extend(subtypes.split_whitespace().map(str::to_owned));
        }
    }
    creature.difference(&other).cloned().collect()
}

impl Tagger {
    /// Compiles a rule set. `creature_types` lists every creature type in the
    /// card data ("Elf", "Goblin"…), for tribal payoffs.
    pub fn new(rules: &RuleSet, creature_types: &[String]) -> Result<Tagger, RuleError> {
        let compiled = rules
            .tags
            .iter()
            .map(compile)
            .collect::<Result<Vec<_>, _>>()?;
        let mut forms = HashMap::new();
        // A type that is another type's plural ("Elves" next to "Elf") is
        // left out, so the plural maps to the singular type.
        let plurals: std::collections::HashSet<String> = creature_types
            .iter()
            .map(|t| t.trim())
            .filter_map(|t| {
                let p = plural(t);
                (p != t).then_some(p)
            })
            .collect();
        for t in creature_types {
            let t = t.trim();
            // Real type words only; joke cards have types like "Human?".
            let word = t.chars().next().is_some_and(char::is_uppercase)
                && t.chars()
                    .all(|c| c.is_alphabetic() || c == '\'' || c == '-');
            if !word || plurals.contains(t) {
                continue;
            }
            forms.insert(t.to_owned(), t.to_lowercase());
            forms.insert(plural(t), t.to_lowercase());
        }
        // Longest first, so "Elves" wins over "Elf".
        let mut words: Vec<&String> = forms.keys().collect();
        words.sort_by(|a, b| b.len().cmp(&a.len()).then(a.cmp(b)));
        let alternation = words
            .iter()
            .map(|w| regex::escape(w))
            .collect::<Vec<_>>()
            .join("|");
        let tribal = if forms.is_empty() {
            Vec::new()
        } else {
            TRIBAL_PATTERNS
                .iter()
                .map(|p| {
                    let p = p.replace("TYPE", &alternation);
                    Regex::new(&p).map_err(|e| RuleError::Regex {
                        tag: "tribal".into(),
                        pattern: p,
                        message: e.to_string(),
                    })
                })
                .collect::<Result<_, _>>()?
        };
        let fixed = |p: &str| {
            Regex::new(p).map_err(|e| RuleError::Regex {
                tag: "internal".into(),
                pattern: p.into(),
                message: e.to_string(),
            })
        };
        Ok(Tagger {
            rules: compiled,
            reminder: fixed(r"\([^()]*\)")?,
            this_object: fixed(
                r"(?i)\bthis (?:creature|artifact|enchantment|land|permanent|spell|card|token|aura|equipment|vehicle|planeswalker|battle|saga|class|case|siege)\b",
            )?,
            tribal,
            forms,
        })
    }

    /// The card's text as rules see it: reminder text removed, and the card
    /// referring to itself written as `~` ("When ~ enters").
    pub fn prepare(&self, card: &CardText) -> String {
        let text = self.reminder.replace_all(&card.oracle_text, "");
        let mut names: Vec<String> = vec![card.name.clone()];
        for face in card.name.split(" // ") {
            names.push(face.to_owned());
            if let Some((short, _)) = face.split_once(", ") {
                names.push(short.to_owned());
            }
        }
        names.sort_by_key(|n| std::cmp::Reverse(n.len()));
        names.dedup();
        let mut text = text.into_owned();
        for n in names.iter().filter(|n| n.len() > 2) {
            text = text.replace(n.as_str(), "~");
        }
        self.this_object.replace_all(&text, "~").into_owned()
    }

    /// The card's tags, sorted, including role tags (`type:elf`) and tribal
    /// payoffs (`tribal:elf`).
    pub fn tags(&self, card: &CardText) -> Vec<String> {
        let text = self.prepare(card);
        let words = type_words(&card.type_line);
        let keywords: Vec<String> = card.keywords.iter().map(|k| k.to_lowercase()).collect();
        let mut out: BTreeSet<String> = BTreeSet::new();
        for r in &self.rules {
            let positive = !r.text.is_empty() || !r.keywords.is_empty();
            let hit = if positive {
                r.text.iter().any(|re| re.is_match(&text))
                    || r.keywords.iter().any(|k| keywords.contains(k))
            } else {
                true
            };
            if !hit {
                continue;
            }
            if !r.types.is_empty() && !r.types.iter().any(|t| words.contains(t)) {
                continue;
            }
            if r.not_types.iter().any(|t| words.contains(t)) {
                continue;
            }
            if r.unless.iter().any(|re| re.is_match(&text)) {
                continue;
            }
            out.insert(r.id.clone());
        }
        for t in creature_types(&card.type_line) {
            out.insert(format!("{TYPE_PREFIX}{t}"));
        }
        for re in &self.tribal {
            for caps in re.captures_iter(&text) {
                if let Some(t) = caps.get(1).and_then(|m| self.forms.get(m.as_str())) {
                    out.insert(format!("{TRIBAL_PREFIX}{t}"));
                }
            }
        }
        out.into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creature_type_list_leaves_out_other_subtypes() {
        let list = creature_type_list([
            "Land Creature — Forest Dryad",
            "Land — Forest",
            "Artifact Creature — Treasure",
            "Artifact — Treasure",
            "Creature — Elf Druid",
        ]);
        assert_eq!(list, ["Druid", "Dryad", "Elf"]);
    }

    #[test]
    fn plurals() {
        assert_eq!(plural("Goblin"), "Goblins");
        assert_eq!(plural("Elf"), "Elves");
        assert_eq!(plural("Merfolk"), "Merfolk");
        assert_eq!(plural("Fox"), "Foxes");
        assert_eq!(plural("Faerie"), "Faeries");
        assert_eq!(plural("Harpy"), "Harpies");
        assert_eq!(plural("Monkey"), "Monkeys");
    }

    #[test]
    fn creature_types_from_type_lines() {
        assert_eq!(creature_types("Creature — Elf Druid"), ["elf", "druid"]);
        assert_eq!(creature_types("Kindred Enchantment — Faerie"), ["faerie"]);
        assert!(creature_types("Enchantment — Aura").is_empty());
        assert_eq!(
            creature_types("Land // Legendary Creature — Demon"),
            ["demon"]
        );
    }

    fn tagger() -> Tagger {
        let rules = RuleSet::bundled().unwrap_or_else(|e| panic!("{e}"));
        let types: Vec<String> = [
            "Elf", "Goblin", "Zombie", "Angel", "Cleric", "Serf", "Spirit",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
        Tagger::new(&rules, &types).unwrap_or_else(|e| panic!("{e}"))
    }

    fn card(name: &str, type_line: &str, text: &str) -> CardText {
        CardText {
            name: name.into(),
            layout: "normal".into(),
            type_line: type_line.into(),
            oracle_text: text.into(),
            keywords: Vec::new(),
        }
    }

    #[test]
    fn self_references_become_a_tilde() {
        let t = tagger();
        let c = card(
            "Krenko, Mob Boss",
            "Legendary Creature — Goblin Warrior",
            "Whenever Krenko attacks, this creature gets +1/+0. (Reminder text.)",
        );
        assert_eq!(t.prepare(&c), "Whenever ~ attacks, ~ gets +1/+0. ");
    }

    #[test]
    fn tribal_payoffs_and_near_misses() {
        let t = tagger();
        let tags = |name: &str, tl: &str, text: &str| t.tags(&card(name, tl, text));
        let lord = tags(
            "Elvish Archdruid",
            "Creature — Elf Druid",
            "Other Elf creatures you control get +1/+1.\n{T}: Add {G} for each Elf you control.",
        );
        assert!(lord.contains(&"tribal:elf".to_owned()), "{lord:?}");
        assert!(lord.contains(&"type:elf".to_owned()));
        let tokens = tags(
            "Hordeling Outburst",
            "Sorcery",
            "Create three 1/1 red Goblin creature tokens.",
        );
        assert!(
            !tokens.iter().any(|t| t.starts_with("tribal:")),
            "{tokens:?}"
        );
        let serfs = tags(
            "Sengir Autocrat",
            "Creature — Human",
            "When this creature leaves the battlefield, exile all Serf tokens.",
        );
        assert!(!serfs.iter().any(|t| t.starts_with("tribal:")), "{serfs:?}");
        let resto = tags(
            "Restoration Angel",
            "Creature — Angel",
            "you may exile target non-Angel creature you control",
        );
        assert!(!resto.contains(&"tribal:angel".to_owned()), "{resto:?}");
        let both = tags(
            "Righteous Valkyrie",
            "Creature — Angel Cleric",
            "Whenever another Angel or Cleric you control enters, you gain life.",
        );
        assert!(both.contains(&"tribal:angel".to_owned()), "{both:?}");
        assert!(both.contains(&"tribal:cleric".to_owned()), "{both:?}");
    }
}
