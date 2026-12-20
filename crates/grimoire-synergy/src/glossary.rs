//! The keyword glossary (HELP-04): one-sentence definitions shown when
//! hovering a term in Oracle text.

use serde::Deserialize;

/// The bundled glossary.
pub const BUNDLED_GLOSSARY: &str = include_str!("../data/glossary.toml");

/// One glossary term.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GlossaryEntry {
    pub term: String,
    /// Other forms matched in text ("scries", "milled").
    #[serde(default)]
    pub also: Vec<String>,
    pub text: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(rename = "term")]
    terms: Vec<GlossaryEntry>,
}

/// Parses a glossary file.
pub fn from_toml(text: &str) -> Result<Vec<GlossaryEntry>, toml::de::Error> {
    Ok(toml::from_str::<File>(text)?.terms)
}

/// The bundled glossary.
pub fn bundled() -> Result<Vec<GlossaryEntry>, toml::de::Error> {
    from_toml(BUNDLED_GLOSSARY)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn bundled_glossary_is_well_formed() {
        let terms = bundled().unwrap();
        assert!(terms.len() >= 85, "{} terms", terms.len());
        let mut seen = BTreeSet::new();
        for t in &terms {
            for form in std::iter::once(&t.term).chain(&t.also) {
                assert!(seen.insert(form.to_lowercase()), "{form} appears twice");
            }
            assert!(t.text.ends_with('.'), "{}: ends with a period", t.term);
            // One sentence: no full stop before the end.
            let body = &t.text[..t.text.len() - 1];
            assert!(!body.contains(". "), "{}: one sentence", t.term);
        }
        for needed in [
            "Flying",
            "Scry",
            "Commander tax",
            "Color identity",
            "Partner",
        ] {
            assert!(terms.iter().any(|t| t.term == needed), "{needed}");
        }
    }
}
