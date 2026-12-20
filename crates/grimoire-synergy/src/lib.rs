//! Mechanic tags, enabler → payoff relationships and synergy suggestions
//! (SYN-01..04), plus the novice guidance built on them (HELP-02..04).

pub mod glossary;
pub mod hints;
pub mod report;
pub mod rules;
pub mod tagger;
pub mod themes;

pub use rules::{
    BUNDLED_RULES, PairRule, RuleError, RuleSet, TRIBAL_PREFIX, TYPE_PREFIX, TagKind, TagRule,
    fingerprint,
};
pub use tagger::{CardText, Tagger};

pub use tagger::creature_type_list;

/// How a tag is shown: its label and what it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagInfo {
    pub tag: String,
    pub label: String,
    /// `staple`, `mechanic`, `role`, `type` (the card is that creature type)
    /// or `tribal` (it rewards that creature type).
    pub kind: &'static str,
}

/// The label and kind of a tag id, or `None` for an id the rules don't make.
pub fn describe(rules: &RuleSet, tag: &str) -> Option<TagInfo> {
    let info = |label: String, kind| TagInfo {
        tag: tag.to_owned(),
        label,
        kind,
    };
    if let Some(t) = tag.strip_prefix(rules::TRIBAL_PREFIX) {
        return Some(info(format!("{} payoff", title(t)), "tribal"));
    }
    if let Some(t) = tag.strip_prefix(rules::TYPE_PREFIX) {
        return Some(info(title(t), "type"));
    }
    let rule = rules.tag(tag)?;
    let kind = match rule.kind {
        TagKind::Staple => "staple",
        TagKind::Mechanic => "mechanic",
        TagKind::Role => "role",
    };
    Some(info(rule.label.clone(), kind))
}

fn title(word: &str) -> String {
    let mut chars = word.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// Tagging output for a card-data build.
#[derive(Debug)]
pub struct Tagged<I> {
    /// Tags per card.
    pub cards: Vec<(I, Vec<String>)>,
    /// Every tag that occurs, described.
    pub info: Vec<TagInfo>,
    /// Fingerprint of the rules used.
    pub rules: String,
}

/// Tags every card of a card-data build with the bundled rules (SYN-01).
/// `cards` are (id, card); `type_lines` are every card and face type line.
pub fn tag_cards<I>(
    cards: impl IntoIterator<Item = (I, CardText)>,
    type_lines: &[String],
) -> Result<Tagged<I>, RuleError> {
    let rules = RuleSet::bundled()?;
    let types = creature_type_list(type_lines.iter().map(String::as_str));
    let tagger = Tagger::new(&rules, &types)?;
    let cards: Vec<(I, Vec<String>)> = cards
        .into_iter()
        .map(|(id, card)| {
            let tags = tagger.tags(&card);
            (id, tags)
        })
        .collect();
    let seen: std::collections::BTreeSet<&str> = cards
        .iter()
        .flat_map(|(_, tags)| tags.iter().map(String::as_str))
        .collect();
    let info = seen
        .into_iter()
        .filter_map(|t| describe(&rules, t))
        .collect();
    Ok(Tagged {
        cards,
        info,
        rules: fingerprint(BUNDLED_RULES),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_described() {
        let rules = RuleSet::bundled().unwrap();
        let d = |t: &str| describe(&rules, t).map(|i| (i.label, i.kind));
        assert_eq!(d("ramp"), Some(("Ramp".into(), "staple")));
        assert_eq!(d("makes_tokens"), Some(("Makes tokens".into(), "mechanic")));
        assert_eq!(d("tribal:elf"), Some(("Elf payoff".into(), "tribal")));
        assert_eq!(d("type:elf"), Some(("Elf".into(), "type")));
        assert_eq!(d("nonsense"), None);
    }
}
