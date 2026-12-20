//! Mechanic tags, enabler → payoff relationships and synergy suggestions
//! (SYN-01..04), plus the novice guidance built on them (HELP-02..04).

pub mod report;
pub mod rules;
pub mod tagger;

pub use rules::{BUNDLED_RULES, PairRule, RuleError, RuleSet, TagKind, TagRule, fingerprint};
pub use tagger::{CardText, Tagger};
