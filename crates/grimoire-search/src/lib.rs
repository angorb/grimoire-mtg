//! Scryfall-style search (SRCH-01..09): query parsing, SQL generation over the
//! card database, facet counting, sorting and paging.
//!
//! Layers, each testable on its own:
//! - [`syntax`]: text → tree, with spans (no knowledge of keys);
//! - [`filter`]: tree → typed filter, with friendly errors for unknown keys and
//!   bad values;
//! - [`sql`]: typed filter → parameterized SQL over printings ⋈ cards;
//! - [`index`] + [`facets`] + [`engine`]: grouping, sorting, facet counts and
//!   paging in memory.

pub mod engine;
pub mod facets;
pub mod filter;
pub mod index;
pub mod library;
pub mod mana;
pub mod sql;
pub mod syntax;

pub use engine::{
    DeckRestriction, QueryProblem, ResultItem, ResultMode, SearchRequest, SearchResponse, Searcher,
    SortKey,
};
pub use facets::{FacetGroup, FacetKind, FacetValue, toggle};
pub use filter::{Filter, compile};
pub use syntax::{Node, Op, QueryError, Span, Term, parse, quote_value};

/// Database errors while searching. Query mistakes are not errors: they come
/// back as [`QueryProblem`]s in the response.
#[derive(Debug, thiserror::Error)]
pub enum SearchError {
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
}
