//! Prints the tagger's precision and recall on the labeled corpus (SYN-09):
//! `cargo run -p grimoire-synergy --example tag_report`.

use grimoire_synergy::report::{Corpus, score};
use grimoire_synergy::rules::{RuleSet, TagKind};
use grimoire_synergy::tagger::Tagger;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let types: Vec<String> = include_str!("../tests/creature_types.txt")
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(str::to_owned)
        .collect();
    let rules = RuleSet::bundled()?;
    let roles: Vec<&str> = rules
        .tags
        .iter()
        .filter(|t| t.kind == TagKind::Role)
        .map(|t| t.id.as_str())
        .collect();
    let tagger = Tagger::new(&rules, &types)?;
    for (title, text) in [
        (
            "corpus (rules were tuned on these)",
            include_str!("../tests/corpus.toml"),
        ),
        (
            "holdout (never tuned on)",
            include_str!("../tests/holdout.toml"),
        ),
    ] {
        let corpus = Corpus::from_toml(text)?;
        let report = score(&tagger, &corpus, &roles);
        println!("== {title}, {} cards", corpus.cards.len());
        print!("{}", report.table());
    }
    Ok(())
}
