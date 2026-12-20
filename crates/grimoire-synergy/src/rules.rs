//! The tag rules and enabler → payoff pairs, read from a data file
//! (SYN-01, SYN-02) so they can be tuned without code changes.

use std::collections::HashSet;

use serde::Deserialize;

/// The rules that ship with Grimoire.
pub const BUNDLED_RULES: &str = include_str!("../data/tags.toml");

/// What a tag is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TagKind {
    /// A mechanic that builds themes (makes tokens, sacrifice outlet…).
    Mechanic,
    /// A deck-building staple counted by hints and suggested as a category
    /// (ramp, card draw, removal…).
    Staple,
    /// A fact from the type line used only to pair cards (is an artifact…);
    /// not shown on its own.
    Role,
}

/// One tag and the conditions that give a card that tag.
///
/// A card gets the tag when any `text` regex or any `keyword` matches; a rule
/// with neither matches on its type conditions alone. `types` (any of) and
/// `not_types` (none of) then restrict by type line, and any `unless` regex
/// that matches takes the tag away again.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TagRule {
    pub id: String,
    pub label: String,
    pub kind: TagKind,
    /// A short phrase for reasons: "makes tokens", "sacrifices creatures".
    pub reason: String,
    #[serde(default)]
    pub text: Vec<String>,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub types: Vec<String>,
    #[serde(default)]
    pub not_types: Vec<String>,
    #[serde(default)]
    pub unless: Vec<String>,
}

/// An enabler → payoff relationship and the theme it forms (SYN-02).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PairRule {
    /// Cards with any of these tags feed the theme. `type:*` means a
    /// creature type, paired with `tribal:*` of the same type.
    pub enablers: Vec<String>,
    /// Cards with any of these tags reward it.
    pub payoffs: Vec<String>,
    /// The theme's name: "Tokens + sacrifice".
    pub theme: String,
}

/// The whole rules file.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleSet {
    #[serde(rename = "tag", default)]
    pub tags: Vec<TagRule>,
    #[serde(rename = "pair", default)]
    pub pairs: Vec<PairRule>,
}

#[derive(Debug, thiserror::Error)]
pub enum RuleError {
    #[error("the rules file can't be read: {0}")]
    Parse(String),
    #[error("tag {tag}: bad regex {pattern:?}: {message}")]
    Regex {
        tag: String,
        pattern: String,
        message: String,
    },
    #[error("tag {0} is defined twice")]
    DuplicateTag(String),
    #[error("pair {theme:?} names unknown tag {tag}")]
    UnknownTag { theme: String, tag: String },
}

/// Tags made in code rather than by rules: a creature type on the type line
/// (`type:elf`) and a payoff for it (`tribal:elf`).
pub const TYPE_PREFIX: &str = "type:";
pub const TRIBAL_PREFIX: &str = "tribal:";

impl RuleSet {
    /// The rules that ship with Grimoire.
    pub fn bundled() -> Result<RuleSet, RuleError> {
        RuleSet::from_toml(BUNDLED_RULES)
    }

    /// Reads and checks a rules file.
    pub fn from_toml(text: &str) -> Result<RuleSet, RuleError> {
        let rules: RuleSet = toml::from_str(text).map_err(|e| RuleError::Parse(e.to_string()))?;
        rules.check()?;
        Ok(rules)
    }

    fn check(&self) -> Result<(), RuleError> {
        let mut ids = HashSet::new();
        for t in &self.tags {
            if !ids.insert(t.id.as_str()) {
                return Err(RuleError::DuplicateTag(t.id.clone()));
            }
            for p in t.text.iter().chain(&t.unless) {
                regex::Regex::new(p).map_err(|e| RuleError::Regex {
                    tag: t.id.clone(),
                    pattern: p.clone(),
                    message: e.to_string(),
                })?;
            }
        }
        for p in &self.pairs {
            for tag in p.enablers.iter().chain(&p.payoffs) {
                let generic = tag == "type:*" || tag == "tribal:*";
                if !generic && !ids.contains(tag.as_str()) {
                    return Err(RuleError::UnknownTag {
                        theme: p.theme.clone(),
                        tag: tag.clone(),
                    });
                }
            }
        }
        Ok(())
    }

    /// The rule for a tag id.
    pub fn tag(&self, id: &str) -> Option<&TagRule> {
        self.tags.iter().find(|t| t.id == id)
    }
}

/// A stable fingerprint of a rules file, stored with the card data so a
/// changed rule set is noticed (FNV-1a, 64 bit).
pub fn fingerprint(text: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_rules_are_valid() {
        let rules = RuleSet::bundled();
        assert!(rules.is_ok(), "{:?}", rules.err());
    }

    #[test]
    fn bad_rules_are_refused() {
        let bad_regex = r#"
            [[tag]]
            id = "x"
            label = "X"
            kind = "mechanic"
            reason = "x"
            text = ["("]
        "#;
        assert!(matches!(
            RuleSet::from_toml(bad_regex),
            Err(RuleError::Regex { .. })
        ));
        let unknown = r#"
            [[pair]]
            enablers = ["nope"]
            payoffs = ["nope"]
            theme = "Nope"
        "#;
        assert!(matches!(
            RuleSet::from_toml(unknown),
            Err(RuleError::UnknownTag { .. })
        ));
    }

    #[test]
    fn fingerprint_is_stable() {
        assert_eq!(fingerprint(""), "cbf29ce484222325");
        assert_ne!(fingerprint("a"), fingerprint("b"));
    }
}
