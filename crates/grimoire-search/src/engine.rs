//! Running a search: parse → compile → SQL for matching printings → group,
//! sort, facet and page in memory (SRCH-01..09).

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::Instant;

use grimoire_core::{ColorSet, Format};
use grimoire_db::CardDb;
use rusqlite::params_from_iter;
use serde::{Deserialize, Serialize};

use crate::SearchError;
use crate::facets::{self, FacetGroup, Matches};
use crate::filter::{
    Cmp, ColorField, ColorQuery, Filter, IsKind, LegalStatus, compile, missing_terms, set_terms,
};
use crate::index::{CardIndex, RARITY_NAMES};
use crate::library::{self, SharedLibrary};
use crate::sql::{PRICE_SQL, register_functions, where_clause};
use crate::syntax::{Node, QueryError, parse};

/// One result per Oracle card, or every matching printing (SRCH-07).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ResultMode {
    #[default]
    Cards,
    Prints,
}

/// Sort orders (SRCH-06), plus EDHREC popularity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum SortKey {
    #[default]
    Relevance,
    Name,
    ManaValue,
    Color,
    Rarity,
    Released,
    Price,
    Popularity,
}

/// Deck-aware restriction (SRCH-09): format legality and, for Commander-style
/// formats, the commander's color identity.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DeckRestriction {
    pub format: Option<Format>,
    /// Color letters, e.g. `"GU"`; empty for colorless.
    #[cfg_attr(feature = "specta", specta(type = Option<String>))]
    pub identity: Option<ColorSet>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SearchRequest {
    pub query: String,
    #[serde(default)]
    pub mode: ResultMode,
    #[serde(default)]
    pub sort: SortKey,
    #[serde(default)]
    pub descending: bool,
    #[serde(default)]
    pub offset: u32,
    #[serde(default = "default_limit")]
    pub limit: u32,
    #[serde(default)]
    pub restrict: Option<DeckRestriction>,
    /// The open deck, for `is:missing` (LIB-06). The app fills in its
    /// missing cards with [`Searcher::set_missing`] before searching.
    #[serde(default)]
    pub deck_id: Option<u32>,
    /// "Only cards I own" (LIB-06): the same as adding `is:owned`.
    #[serde(default)]
    pub owned_only: bool,
}

fn default_limit() -> u32 {
    60
}

/// A query problem, with the range to underline in UTF-16 code units (what
/// JavaScript string indices count).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct QueryProblem {
    pub message: String,
    pub start: u32,
    pub end: u32,
}

fn utf16_offset(text: &str, byte: usize) -> u32 {
    let byte = byte.min(text.len());
    let prefix = text.get(..byte).unwrap_or(text);
    u32::try_from(prefix.encode_utf16().count()).unwrap_or(u32::MAX)
}

impl QueryProblem {
    fn from_error(query: &str, e: &QueryError) -> Self {
        QueryProblem {
            message: e.message.clone(),
            start: utf16_offset(query, e.span.start),
            end: utf16_offset(query, e.span.end.max(e.span.start)),
        }
    }
}

/// One row of results.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ResultItem {
    /// Scryfall ID of the printing shown.
    pub printing_id: String,
    pub oracle_id: String,
    pub name: String,
    pub mana_cost: Option<String>,
    pub cmc: f64,
    pub type_line: String,
    pub oracle_text: Option<String>,
    pub power: Option<String>,
    pub toughness: Option<String>,
    pub loyalty: Option<String>,
    pub layout: String,
    pub set_code: String,
    pub set_name: String,
    pub collector_number: String,
    pub rarity: String,
    pub price_usd: Option<f64>,
    /// Number of image faces (0 = no image, 2 = double-faced).
    pub image_faces: u8,
    /// Matching printings of this card (1 in prints mode).
    pub matching_printings: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SearchResponse {
    /// Non-empty when the query could not be run; results are then empty.
    pub problems: Vec<QueryProblem>,
    /// Results in the current mode.
    pub total: u32,
    /// Distinct cards matched.
    pub card_total: u32,
    pub offset: u32,
    pub items: Vec<ResultItem>,
    pub facets: Vec<FacetGroup>,
    pub elapsed_ms: f64,
}

/// The ordered results of the last query, so paging does not search again.
struct Cached {
    key: SearchRequest,
    /// Library generation the results were computed with.
    library: u64,
    order: Vec<(u32, u32)>, // (print position, matching printings)
    card_total: u32,
    facets: Vec<FacetGroup>,
}

/// A loaded search engine for one card database.
pub struct Searcher {
    index: CardIndex,
    last: Mutex<Option<Cached>>,
    library: SharedLibrary,
}

impl Searcher {
    /// Loads the in-memory index and registers SQL functions on `db`.
    pub fn load(db: &CardDb) -> Result<Self, SearchError> {
        register_functions(db.conn())?;
        let library = SharedLibrary::default();
        library::register(db.conn(), &library)?;
        Ok(Searcher {
            index: CardIndex::load(db)?,
            last: Mutex::new(None),
            library,
        })
    }

    fn library_generation(&self) -> u64 {
        self.library.read().map(|v| v.generation).unwrap_or(0)
    }

    /// Replaces the library snapshot: (real, proxy) copies per Oracle id.
    pub fn set_library(&self, owned: HashMap<String, (u32, u32)>) {
        if let Ok(mut v) = self.library.write()
            && v.owned != owned
        {
            v.owned = owned;
            v.generation += 1;
        }
    }

    /// Sets the open deck's missing cards, or `None` when no deck is open.
    pub fn set_missing(&self, missing: Option<HashSet<String>>) {
        if let Ok(mut v) = self.library.write()
            && v.missing != missing
        {
            v.missing = missing;
            v.generation += 1;
        }
    }

    pub fn index(&self) -> &CardIndex {
        &self.index
    }

    /// Runs (or pages through) a search. `db` must be the database this
    /// searcher was loaded from.
    pub fn search(&self, db: &CardDb, req: &SearchRequest) -> Result<SearchResponse, SearchError> {
        let started = Instant::now();
        let limit = req.limit.clamp(1, 500);
        let key = SearchRequest {
            offset: 0,
            limit: 0,
            ..req.clone()
        };

        let cached = self.last.lock().ok().and_then(|mut guard| {
            let generation = self.library_generation();
            guard
                .take()
                .filter(|c| c.key == key && c.library == generation)
        });
        let cached = match cached {
            Some(c) => c,
            None => match self.run(db, req)? {
                Ok(c) => c,
                Err(problems) => {
                    return Ok(SearchResponse {
                        problems,
                        total: 0,
                        card_total: 0,
                        offset: 0,
                        items: Vec::new(),
                        facets: Vec::new(),
                        elapsed_ms: elapsed_ms(started),
                    });
                }
            },
        };

        let start = (req.offset as usize).min(cached.order.len());
        let end = (start + limit as usize).min(cached.order.len());
        let items = cached.order[start..end]
            .iter()
            .map(|&(pos, n)| self.item(db, pos, n))
            .collect::<Result<Vec<_>, _>>()?;
        let response = SearchResponse {
            problems: Vec::new(),
            total: u32::try_from(cached.order.len()).unwrap_or(u32::MAX),
            card_total: cached.card_total,
            offset: u32::try_from(start).unwrap_or(u32::MAX),
            items,
            facets: cached.facets.clone(),
            elapsed_ms: elapsed_ms(started),
        };
        if let Ok(mut guard) = self.last.lock() {
            *guard = Some(cached);
        }
        Ok(response)
    }

    /// Oracle ids of every card matching a query, for filtering a list the
    /// caller already has, such as the library (LIB-02). `Ok(None)` for an
    /// empty query (everything matches).
    #[allow(clippy::type_complexity)]
    pub fn matching_cards(
        &self,
        db: &CardDb,
        query: &str,
    ) -> Result<Result<Option<HashSet<String>>, Vec<QueryProblem>>, SearchError> {
        let filter = match self.prepare(query) {
            Ok((_, Some(filter))) => filter,
            Ok((_, None)) => return Ok(Ok(None)),
            Err(problems) => return Ok(Err(problems)),
        };
        let sql = where_clause(Some(&filter));
        let text = format!(
            "SELECT DISTINCT c.oracle_id FROM printings p JOIN cards c ON c.id = p.card_id WHERE {}",
            sql.text
        );
        let mut stmt = db.conn().prepare_cached(&text)?;
        let rows = stmt.query_map(params_from_iter(sql.params.iter()), |r| r.get(0))?;
        Ok(Ok(Some(rows.collect::<Result<HashSet<String>, _>>()?)))
    }

    /// Parses and validates; `Err(problems)` for a query that cannot run.
    fn prepare(&self, query: &str) -> Result<(Option<Node>, Option<Filter>), Vec<QueryProblem>> {
        let problem = |e: &QueryError| QueryProblem::from_error(query, e);
        let node = parse(query).map_err(|e| vec![problem(&e)])?;
        let Some(node) = node else {
            return Ok((None, None));
        };
        let filter = compile(&node).map_err(|errs| errs.iter().map(problem).collect::<Vec<_>>())?;
        let mut problems = Vec::new();
        let no_deck = self
            .library
            .read()
            .map(|v| v.missing.is_none())
            .unwrap_or(true);
        if no_deck && filter.uses_missing() {
            for span in missing_terms(&node) {
                problems.push(problem(&QueryError::new(
                    "is:missing works while a deck is open: it finds cards the deck needs and your library lacks.",
                    span,
                )));
            }
        }
        for code in filter.set_codes() {
            if !self.index.has_set(code) {
                for span in set_terms(&node, code) {
                    problems.push(problem(&QueryError::new(
                        format!("There is no set with the code “{code}”."),
                        span,
                    )));
                }
            }
        }
        if problems.is_empty() {
            Ok((Some(node), Some(filter)))
        } else {
            problems.dedup();
            Err(problems)
        }
    }

    fn run(
        &self,
        db: &CardDb,
        req: &SearchRequest,
    ) -> Result<Result<Cached, Vec<QueryProblem>>, SearchError> {
        // Read before searching: a change during the search makes the
        // result stale, and the next search runs again.
        let generation = self.library_generation();
        let (node, filter) = match self.prepare(&req.query) {
            Ok(v) => v,
            Err(problems) => return Ok(Err(problems)),
        };
        let words = filter
            .as_ref()
            .map(Filter::positive_words)
            .unwrap_or_default();

        let mut parts: Vec<Filter> = filter.into_iter().collect();
        if let Some(r) = &req.restrict {
            if let Some(format) = r.format {
                parts.push(Filter::Legal(format, LegalStatus::Playable));
            }
            if let Some(identity) = r.identity {
                parts.push(Filter::Color(
                    ColorField::Identity,
                    ColorQuery::Set(Cmp::Le, identity),
                ));
            }
        }
        if req.owned_only {
            parts.push(Filter::Is(IsKind::Owned));
        }
        let combined = match parts.len() {
            0 => None,
            1 => parts.pop(),
            _ => Some(Filter::And(parts)),
        };
        let sql = where_clause(combined.as_ref());
        let text = format!(
            "SELECT p.id FROM printings p JOIN cards c ON c.id = p.card_id WHERE {}",
            sql.text
        );
        let mut stmt = db.conn().prepare_cached(&text)?;
        let mut rows = stmt.query(params_from_iter(sql.params.iter()))?;
        let mut prints: Vec<u32> = Vec::new();
        while let Some(r) = rows.next()? {
            if let Some(pos) = self.index.print_pos(r.get(0)?) {
                prints.push(pos);
            }
        }
        drop(rows);

        let index = &self.index;
        prints.sort_unstable_by_key(|&p| (index.print(p).card, index.print(p).pref));
        // First printing of each run is the card's best match (lowest pref).
        let mut cards: Vec<u32> = Vec::new();
        let mut groups: Vec<(u32, u32)> = Vec::new(); // (best print, count)
        for &p in &prints {
            let card = index.print(p).card;
            if cards.last() == Some(&card) {
                if let Some(last) = groups.last_mut() {
                    last.1 += 1;
                }
            } else {
                cards.push(card);
                groups.push((p, 1));
            }
        }

        let facets = facets::compute(
            &Matches {
                index,
                cards: &cards,
                prints: &prints,
            },
            node.as_ref(),
        );

        let mut order: Vec<(u32, u32)> = match req.mode {
            ResultMode::Cards => groups,
            ResultMode::Prints => prints.iter().map(|&p| (p, 1)).collect(),
        };
        let relevance = Relevance::new(&words);
        if req.sort == SortKey::Price && req.mode == ResultMode::Cards {
            // Cards are priced by their cheapest matching printing.
            let mut cheapest: std::collections::HashMap<u32, f32> =
                std::collections::HashMap::new();
            for &p in &prints {
                let e = index.print(p);
                if let Some(price) = e.price {
                    let slot = cheapest.entry(e.card).or_insert(price);
                    *slot = slot.min(price);
                }
            }
            let price_of = |p: u32| cheapest.get(&index.print(p).card).copied();
            order.sort_by(|a, b| {
                cmp_option(price_of(a.0), price_of(b.0), req.descending, |x, y| {
                    x.total_cmp(y)
                })
                .then_with(|| self.tiebreak(a.0, b.0))
            });
        } else {
            order.sort_by(|a, b| self.compare(req, &relevance, a.0, b.0));
        }

        Ok(Ok(Cached {
            library: generation,
            key: SearchRequest {
                offset: 0,
                limit: 0,
                ..req.clone()
            },
            order,
            card_total: u32::try_from(cards.len()).unwrap_or(u32::MAX),
            facets,
        }))
    }

    fn tiebreak(&self, a: u32, b: u32) -> Ordering {
        let (pa, pb) = (self.index.print(a), self.index.print(b));
        let (ca, cb) = (self.index.card(pa.card), self.index.card(pb.card));
        ca.name_rank
            .cmp(&cb.name_rank)
            .then(pb.released.cmp(&pa.released))
            .then(pa.id.cmp(&pb.id))
    }

    fn compare(&self, req: &SearchRequest, rel: &Relevance, a: u32, b: u32) -> Ordering {
        let index = &self.index;
        let (pa, pb) = (index.print(a), index.print(b));
        let (ca, cb) = (index.card(pa.card), index.card(pb.card));
        let flip = |o: Ordering| if req.descending { o.reverse() } else { o };
        let primary = match req.sort {
            SortKey::Name => flip(ca.name_rank.cmp(&cb.name_rank)),
            SortKey::ManaValue => flip(ca.cmc.total_cmp(&cb.cmc)),
            SortKey::Color => flip(color_rank(ca.colors).cmp(&color_rank(cb.colors))),
            SortKey::Rarity => flip(pa.rarity.cmp(&pb.rarity)),
            // Newest first unless reversed: what people expect from "release date".
            SortKey::Released => flip(pb.released.cmp(&pa.released)),
            SortKey::Price => cmp_option(pa.price, pb.price, req.descending, |x, y| x.total_cmp(y)),
            SortKey::Popularity => cmp_option(ca.edhrec, cb.edhrec, req.descending, Ord::cmp),
            SortKey::Relevance => flip(
                rel.class(&ca.name_lower)
                    .cmp(&rel.class(&cb.name_lower))
                    .then_with(|| cmp_option(ca.edhrec, cb.edhrec, false, Ord::cmp)),
            ),
        };
        primary.then_with(|| self.tiebreak(a, b))
    }

    fn item(&self, db: &CardDb, pos: u32, matching: u32) -> Result<ResultItem, SearchError> {
        let entry = self.index.print(pos);
        let set_name = self
            .index
            .sets
            .get(usize::from(entry.set))
            .map(|s| s.name.clone())
            .unwrap_or_default();
        let mut stmt = db.conn().prepare_cached(&format!(
            "SELECT p.scryfall_id, c.oracle_id, c.name, c.mana_cost, c.cmc, c.type_line,
                    c.all_text, c.power, c.toughness, c.loyalty, c.layout, p.set_code,
                    p.collector_number, p.rarity, {PRICE_SQL}, p.image_version, p.image_sides,
                    p.image_uris
             FROM printings p JOIN cards c ON c.id = p.card_id WHERE p.id = ?1"
        ))?;
        let item = stmt.query_row([entry.id], |r| {
            let version: Option<String> = r.get(15)?;
            let sides: Option<String> = r.get(16)?;
            let uris: Option<String> = r.get(17)?;
            let image_faces = match (version, sides, uris) {
                (Some(_), Some(sides), _) => sides.split(',').count(),
                (_, _, Some(json)) => json.matches("\"normal\"").count().max(1),
                _ => 0,
            };
            Ok(ResultItem {
                printing_id: r.get(0)?,
                oracle_id: r.get(1)?,
                name: r.get(2)?,
                mana_cost: r.get(3)?,
                cmc: r.get(4)?,
                type_line: r.get(5)?,
                oracle_text: r.get(6)?,
                power: r.get(7)?,
                toughness: r.get(8)?,
                loyalty: r.get(9)?,
                layout: r.get(10)?,
                set_code: r.get(11)?,
                set_name: set_name.clone(),
                collector_number: r.get(12)?,
                rarity: r.get(13)?,
                price_usd: r.get(14)?,
                image_faces: u8::try_from(image_faces).unwrap_or(u8::MAX),
                matching_printings: matching,
            })
        })?;
        Ok(item)
    }
}

fn elapsed_ms(started: Instant) -> f64 {
    started.elapsed().as_secs_f64() * 1000.0
}

/// Compares optional values with `None` always last.
fn cmp_option<T>(
    a: Option<T>,
    b: Option<T>,
    descending: bool,
    f: impl Fn(&T, &T) -> Ordering,
) -> Ordering {
    match (a, b) {
        (Some(x), Some(y)) => {
            let o = f(&x, &y);
            if descending { o.reverse() } else { o }
        }
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// W, U, B, R, G, then multicolor (by count), then colorless.
fn color_rank(bits: u8) -> u16 {
    match bits.count_ones() {
        0 => 1000,
        1 => u16::from(bits.trailing_zeros() as u8),
        n => 100 * n as u16 + u16::from(bits),
    }
}

/// Name-first relevance for plain words (SRCH-01): exact name, then name
/// starting with the words, then all words in the name, then the rest.
struct Relevance {
    words: Vec<String>,
    joined: String,
}

impl Relevance {
    fn new(words: &[String]) -> Self {
        Relevance {
            joined: words.join(" "),
            words: words.to_vec(),
        }
    }

    fn class(&self, name_lower: &str) -> u8 {
        if self.words.is_empty() {
            return 0;
        }
        if name_lower == self.joined || name_lower.split(" // ").any(|f| f == self.joined) {
            0
        } else if name_lower.starts_with(&self.joined) {
            1
        } else if self.words.iter().all(|w| name_lower.contains(w.as_str())) {
            2
        } else {
            3
        }
    }
}

/// Labels for rarity codes, for callers that show printings.
pub fn rarity_name(rank: u8) -> &'static str {
    RARITY_NAMES.get(usize::from(rank)).copied().unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_offsets() {
        assert_eq!(utf16_offset("abc", 2), 2);
        // "Æ" is 2 bytes in UTF-8, 1 code unit in UTF-16.
        assert_eq!(utf16_offset("Æther t:", 2), 1);
        // An emoji is 4 bytes and 2 UTF-16 units.
        assert_eq!(utf16_offset("😀x", 4), 2);
        assert_eq!(utf16_offset("ab", 99), 2);
    }

    #[test]
    fn relevance_classes() {
        let r = Relevance::new(&["sol".into(), "ring".into()]);
        assert_eq!(r.class("sol ring"), 0);
        assert_eq!(r.class("sol ring of doom"), 1);
        assert_eq!(r.class("ring of sol"), 2);
        assert_eq!(r.class("lightning bolt"), 3);
        let r = Relevance::new(&["fire".into()]);
        assert_eq!(r.class("fire // ice"), 0);
    }

    #[test]
    fn color_ranks() {
        let w = ColorSet::from_letters_lossy(["W"]).bits();
        let g = ColorSet::from_letters_lossy(["G"]).bits();
        let wu = ColorSet::from_letters_lossy(["W", "U"]).bits();
        let wub = ColorSet::from_letters_lossy(["W", "U", "B"]).bits();
        assert!(color_rank(w) < color_rank(g));
        assert!(color_rank(g) < color_rank(wu));
        assert!(color_rank(wu) < color_rank(wub));
        assert!(color_rank(wub) < color_rank(0));
    }

    #[test]
    fn none_sorts_last_both_ways() {
        assert_eq!(cmp_option(Some(1), None, false, Ord::cmp), Ordering::Less);
        assert_eq!(cmp_option(Some(1), None, true, Ord::cmp), Ordering::Less);
        assert_eq!(
            cmp_option(Some(1), Some(2), true, Ord::cmp),
            Ordering::Greater
        );
    }
}
