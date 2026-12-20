//! The precision gate (SYN-09, M5 exit criterion): tagging precision on the
//! hand-labeled corpus must stay at 85% or more, overall and for every tag
//! the tagger predicts at least 3 times.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use grimoire_synergy::report::{Corpus, score};
use grimoire_synergy::rules::{RuleSet, TagKind};
use grimoire_synergy::tagger::Tagger;

const GATE: f64 = 0.85;

#[test]
fn precision_on_the_labeled_corpus() {
    let corpus = Corpus::from_toml(include_str!("corpus.toml")).unwrap();
    assert!(
        corpus.cards.len() >= 200,
        "the corpus needs at least 200 cards"
    );
    let types: Vec<String> = include_str!("creature_types.txt")
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(str::to_owned)
        .collect();
    let rules = RuleSet::bundled().unwrap();
    let roles: Vec<&str> = rules
        .tags
        .iter()
        .filter(|t| t.kind == TagKind::Role)
        .map(|t| t.id.as_str())
        .collect();
    let tagger = Tagger::new(&rules, &types).unwrap();
    let report = score(&tagger, &corpus, &roles);
    println!("{}", report.table());
    let overall = report.overall_precision().unwrap();
    assert!(
        overall >= GATE,
        "overall precision {overall:.2}\n{}",
        report.table()
    );
    for (tag, s) in &report.tags {
        if s.predicted() >= 3 {
            let p = s.precision().unwrap();
            assert!(p >= GATE, "{tag}: precision {p:.2}\n{}", report.table());
        }
    }
}
