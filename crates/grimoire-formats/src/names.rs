//! Loose and fuzzy card-name matching for import (IO-08).

use std::collections::HashMap;

use grimoire_core::types::normalize_name;
use grimoire_db::card::CardName;

/// A card that a name might mean, with how close the name was (0–100).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub oracle_id: String,
    pub name: String,
    pub score: u8,
}

#[derive(Debug, Clone)]
struct Indexed {
    oracle_id: String,
    card_name: String,
    norm: Vec<char>,
    is_extra: bool,
}

/// Every card and face name, normalized once.
#[derive(Debug, Clone, Default)]
pub struct NameIndex {
    entries: Vec<Indexed>,
    by_norm: HashMap<String, usize>,
}

impl NameIndex {
    pub fn new(names: Vec<CardName>) -> Self {
        let mut index = NameIndex::default();
        for n in names {
            let norm = normalize_name(&n.name);
            if norm.is_empty() {
                continue;
            }
            let i = index.entries.len();
            // Prefer game cards over extras, and card names over face names.
            let rank = |e: &Indexed, face: bool| (e.is_extra, face);
            let entry = Indexed {
                oracle_id: n.oracle_id,
                card_name: n.card_name,
                norm: norm.chars().collect(),
                is_extra: n.is_extra,
            };
            match index.by_norm.get(&norm) {
                Some(&j) => {
                    let current = &index.entries[j];
                    let current_face = normalize_name(&current.card_name) != norm;
                    if rank(&entry, n.is_face) < rank(current, current_face) {
                        index.by_norm.insert(norm, i);
                    }
                }
                None => {
                    index.by_norm.insert(norm, i);
                }
            }
            index.entries.push(entry);
        }
        index
    }

    /// The card whose name matches once case, accents and punctuation are
    /// ignored: `fire/ice`, `Lim-Dul's Vault`, a front face. Alchemy names
    /// (`A-Name`) fall back to the paper card when no Alchemy card matches.
    pub fn loose(&self, name: &str) -> Option<(String, String)> {
        let found = self.by_norm.get(&normalize_name(name)).or_else(|| {
            let rest = name.trim();
            let stripped = rest
                .get(..2)
                .filter(|p| p.eq_ignore_ascii_case("a-"))
                .map(|_| &rest[2..])?;
            self.by_norm.get(&normalize_name(stripped))
        })?;
        let e = &self.entries[*found];
        Some((e.oracle_id.clone(), e.card_name.clone()))
    }

    /// The closest names by edit distance, best first, one per card. Extra
    /// cards (tokens, art cards and the like) are never suggested.
    pub fn fuzzy(&self, name: &str, limit: usize) -> Vec<Candidate> {
        let wanted: Vec<char> = normalize_name(name).chars().collect();
        if wanted.is_empty() {
            return Vec::new();
        }
        let mut scored: Vec<(u8, bool, usize)> = Vec::new();
        for (i, e) in self.entries.iter().enumerate() {
            if e.is_extra {
                continue;
            }
            let longest = wanted.len().max(e.norm.len());
            // Too different in length to score 50 or more.
            if wanted.len().abs_diff(e.norm.len()) * 2 > longest {
                continue;
            }
            let d = levenshtein(&wanted, &e.norm, longest / 2);
            let Some(d) = d else { continue };
            let score = 100 - (d * 100 / longest).min(100);
            let score = u8::try_from(score).unwrap_or(0);
            if score >= 50 {
                scored.push((score, e.is_extra, i));
            }
        }
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        let mut out: Vec<Candidate> = Vec::new();
        for (score, _, i) in scored {
            let e = &self.entries[i];
            if out.iter().any(|c| c.oracle_id == e.oracle_id) {
                continue;
            }
            out.push(Candidate {
                oracle_id: e.oracle_id.clone(),
                name: e.card_name.clone(),
                score,
            });
            if out.len() == limit {
                break;
            }
        }
        out
    }

    /// Cards whose name contains every word typed (for the review screen's
    /// card picker), shortest names first. Extra cards are left out.
    pub fn containing(&self, text: &str, limit: usize) -> Vec<Candidate> {
        let norm = normalize_name(text);
        let words: Vec<&str> = norm.split(' ').filter(|w| !w.is_empty()).collect();
        if words.is_empty() {
            return Vec::new();
        }
        let mut hits: Vec<(bool, usize, usize)> = Vec::new();
        for (i, e) in self.entries.iter().enumerate() {
            if e.is_extra {
                continue;
            }
            let s: String = e.norm.iter().collect();
            if words.iter().all(|w| s.contains(w)) {
                hits.push((e.is_extra, e.norm.len(), i));
            }
        }
        hits.sort();
        let mut out: Vec<Candidate> = Vec::new();
        for (_, _, i) in hits {
            let e = &self.entries[i];
            if out.iter().any(|c| c.oracle_id == e.oracle_id) {
                continue;
            }
            out.push(Candidate {
                oracle_id: e.oracle_id.clone(),
                name: e.card_name.clone(),
                score: 100,
            });
            if out.len() == limit {
                break;
            }
        }
        out
    }
}

/// Edit distance counting a swap of two neighboring letters as one edit
/// (optimal string alignment), or `None` once it must exceed `max`.
fn levenshtein(a: &[char], b: &[char], max: usize) -> Option<usize> {
    let mut before: Vec<usize> = vec![0; b.len() + 1];
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0; b.len() + 1];
    for (i, ca) in a.iter().enumerate() {
        cur[0] = i + 1;
        let mut row_min = cur[0];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            let mut d = (prev[j] + cost).min(prev[j + 1] + 1).min(cur[j] + 1);
            if i > 0 && j > 0 && a[i - 1] == *cb && *ca == b[j - 1] {
                d = d.min(before[j - 1] + 1);
            }
            cur[j + 1] = d;
            row_min = row_min.min(d);
        }
        if row_min > max {
            return None;
        }
        std::mem::swap(&mut before, &mut prev);
        std::mem::swap(&mut prev, &mut cur);
    }
    let d = prev[b.len()];
    (d <= max).then_some(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(id: &str, card: &str, name: &str, face: bool, extra: bool) -> CardName {
        CardName {
            oracle_id: id.into(),
            card_name: card.into(),
            name: name.into(),
            is_face: face,
            is_extra: extra,
        }
    }

    fn index() -> NameIndex {
        NameIndex::new(vec![
            name("bolt", "Lightning Bolt", "Lightning Bolt", false, false),
            name("fire", "Fire // Ice", "Fire // Ice", false, false),
            name("fire", "Fire // Ice", "Fire", true, false),
            name("fire", "Fire // Ice", "Ice", true, false),
            name(
                "delver",
                "Delver of Secrets // Insectile Aberration",
                "Delver of Secrets",
                true,
                false,
            ),
            name("vault", "Lim-Dûl's Vault", "Lim-Dûl's Vault", false, false),
            name("goblin-token", "Goblin", "Goblin", false, true),
            name("helix", "Lightning Helix", "Lightning Helix", false, false),
            name(
                "bolt-art",
                "Lightning Bolt // Lightning Bolt",
                "Lightning Bolt // Lightning Bolt",
                false,
                true,
            ),
        ])
    }

    fn levenshtein_of(a: &str, b: &str) -> Option<usize> {
        let a: Vec<char> = a.chars().collect();
        let b: Vec<char> = b.chars().collect();
        levenshtein(&a, &b, 99)
    }

    #[test]
    fn edit_distance() {
        assert_eq!(levenshtein_of("kitten", "sitting"), Some(3));
        assert_eq!(levenshtein_of("", "abc"), Some(3));
        assert_eq!(levenshtein_of("same", "same"), Some(0));
        // A swapped pair of letters is one edit.
        assert_eq!(levenshtein_of("blot", "bolt"), Some(1));
        let a: Vec<char> = "abcdef".chars().collect();
        let b: Vec<char> = "uvwxyz".chars().collect();
        assert_eq!(levenshtein(&a, &b, 2), None);
    }

    #[test]
    fn loose_names() {
        let ix = index();
        let id = |n: &str| ix.loose(n).map(|(id, _)| id);
        assert_eq!(id("fire/ice").as_deref(), Some("fire"));
        assert_eq!(id("Fire /// Ice").as_deref(), Some("fire"));
        assert_eq!(id("ice").as_deref(), Some("fire"));
        assert_eq!(id("delver of secrets").as_deref(), Some("delver"));
        assert_eq!(id("Lim-Dul's Vault").as_deref(), Some("vault"));
        assert_eq!(id("A-Lightning Bolt").as_deref(), Some("bolt"));
        assert_eq!(id("Lightnig Bolt"), None);
        // The full card name comes back, not the face that matched.
        assert_eq!(
            ix.loose("ICE").map(|(_, n)| n).as_deref(),
            Some("Fire // Ice")
        );
    }

    #[test]
    fn extras_are_never_suggested() {
        let ix = index();
        let ids = |c: Vec<Candidate>| c.into_iter().map(|c| c.oracle_id).collect::<Vec<_>>();
        assert!(!ids(ix.fuzzy("Lightnig Blot", 10)).contains(&"bolt-art".to_owned()));
        assert!(!ids(ix.containing("bolt", 10)).contains(&"bolt-art".to_owned()));
        assert!(ix.fuzzy("Goblim", 10).is_empty());
        // An exact name still finds an extra card.
        assert_eq!(
            ix.loose("goblin").map(|(id, _)| id).as_deref(),
            Some("goblin-token")
        );
    }

    #[test]
    fn fuzzy_names() {
        let ix = index();
        let got = ix.fuzzy("Lightnig Blot", 3);
        assert_eq!(got.first().map(|c| c.oracle_id.as_str()), Some("bolt"));
        assert!(got[0].score >= 80, "{got:?}");
        // One candidate per card, best first.
        let got = ix.fuzzy("Lightning Helx", 5);
        assert_eq!(got[0].oracle_id, "helix");
        assert_eq!(
            got.iter().filter(|c| c.oracle_id == "helix").count(),
            1,
            "{got:?}"
        );
        assert!(ix.fuzzy("Completely Different Thing", 3).is_empty());
    }

    #[test]
    fn containing_words() {
        let ix = index();
        let got = ix.containing("light", 5);
        let ids: Vec<_> = got.iter().map(|c| c.oracle_id.as_str()).collect();
        assert_eq!(ids, ["bolt", "helix"]);
    }
}
