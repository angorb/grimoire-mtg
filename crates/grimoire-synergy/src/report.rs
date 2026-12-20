//! Scores the tagger against a hand-labeled corpus (SYN-09): precision and
//! recall per tag, so rule changes can be measured.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

use crate::rules::TYPE_PREFIX;
use crate::tagger::{CardText, Tagger};

/// One labeled card.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CorpusCard {
    pub name: String,
    pub layout: String,
    pub type_line: String,
    pub oracle_text: String,
    pub keywords: Vec<String>,
    /// The tags a person says the card should have.
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Corpus {
    #[serde(rename = "card")]
    pub cards: Vec<CorpusCard>,
}

impl Corpus {
    pub fn from_toml(text: &str) -> Result<Corpus, String> {
        toml::from_str(text).map_err(|e| e.to_string())
    }
}

impl CorpusCard {
    pub fn text(&self) -> CardText {
        CardText {
            name: self.name.clone(),
            layout: self.layout.clone(),
            type_line: self.type_line.clone(),
            oracle_text: self.oracle_text.clone(),
            keywords: self.keywords.clone(),
        }
    }
}

/// Counts for one tag.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TagScore {
    pub true_positives: u32,
    pub false_positives: u32,
    pub false_negatives: u32,
    /// Card names, for finding what to fix.
    pub wrong: Vec<String>,
    pub missed: Vec<String>,
}

impl TagScore {
    /// Share of the tagger's predictions that were right; `None` when it
    /// predicted nothing.
    pub fn precision(&self) -> Option<f64> {
        let predicted = self.true_positives + self.false_positives;
        (predicted > 0).then(|| f64::from(self.true_positives) / f64::from(predicted))
    }

    /// Share of the labels the tagger found.
    pub fn recall(&self) -> Option<f64> {
        let labeled = self.true_positives + self.false_negatives;
        (labeled > 0).then(|| f64::from(self.true_positives) / f64::from(labeled))
    }

    pub fn predicted(&self) -> u32 {
        self.true_positives + self.false_positives
    }
}

/// Scores for every tag that appears in the labels or the predictions.
#[derive(Debug, Clone, Default)]
pub struct Report {
    pub tags: BTreeMap<String, TagScore>,
}

impl Report {
    /// Precision over all predictions of all tags.
    pub fn overall_precision(&self) -> Option<f64> {
        let mut total = TagScore::default();
        for s in self.tags.values() {
            total.true_positives += s.true_positives;
            total.false_positives += s.false_positives;
        }
        total.precision()
    }

    pub fn overall_recall(&self) -> Option<f64> {
        let mut total = TagScore::default();
        for s in self.tags.values() {
            total.true_positives += s.true_positives;
            total.false_negatives += s.false_negatives;
        }
        total.recall()
    }

    /// A plain-text table, worst precision first.
    pub fn table(&self) -> String {
        let pct = |v: Option<f64>| {
            v.map_or_else(|| "    —".to_owned(), |v| format!("{:4.0}%", v * 100.0))
        };
        let mut rows: Vec<(&String, &TagScore)> = self.tags.iter().collect();
        rows.sort_by(|a, b| {
            let pa = a.1.precision().unwrap_or(1.0);
            let pb = b.1.precision().unwrap_or(1.0);
            pa.total_cmp(&pb).then(a.0.cmp(b.0))
        });
        let mut out = format!(
            "{:<24} {:>5} {:>6} {:>4} {:>4} {:>4}\n",
            "tag", "prec", "recall", "tp", "fp", "fn"
        );
        for (tag, s) in rows {
            out.push_str(&format!(
                "{:<24} {} {}  {:>4} {:>4} {:>4}\n",
                tag,
                pct(s.precision()),
                pct(s.recall()),
                s.true_positives,
                s.false_positives,
                s.false_negatives
            ));
            if !s.wrong.is_empty() {
                out.push_str(&format!("    wrongly tagged: {}\n", s.wrong.join("; ")));
            }
            if !s.missed.is_empty() {
                out.push_str(&format!("    missed: {}\n", s.missed.join("; ")));
            }
        }
        out.push_str(&format!(
            "overall precision {}, recall {}\n",
            pct(self.overall_precision()),
            pct(self.overall_recall())
        ));
        out
    }
}

/// Tags that are labeled in the corpus. Role and creature-type tags come
/// straight from the type line and aren't scored.
fn scored(tag: &str, roles: &BTreeSet<&str>) -> bool {
    !tag.starts_with(TYPE_PREFIX) && !roles.contains(tag)
}

/// Runs the tagger over the corpus. `roles` are rule ids of kind role.
pub fn score(tagger: &Tagger, corpus: &Corpus, roles: &[&str]) -> Report {
    let roles: BTreeSet<&str> = roles.iter().copied().collect();
    let mut report = Report::default();
    for card in &corpus.cards {
        let got: BTreeSet<String> = tagger
            .tags(&card.text())
            .into_iter()
            .filter(|t| scored(t, &roles))
            .collect();
        let want: BTreeSet<String> = card.tags.iter().cloned().collect();
        for t in got.union(&want) {
            let s = report.tags.entry(t.clone()).or_default();
            match (got.contains(t), want.contains(t)) {
                (true, true) => s.true_positives += 1,
                (true, false) => {
                    s.false_positives += 1;
                    s.wrong.push(card.name.clone());
                }
                (false, true) => {
                    s.false_negatives += 1;
                    s.missed.push(card.name.clone());
                }
                (false, false) => {}
            }
        }
    }
    report
}
