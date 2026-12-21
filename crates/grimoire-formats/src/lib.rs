//! Deck list import and export (IO-01..10).
//!
//! Reading goes text → [`ParsedList`] (per format) → [`ResolvedList`]
//! (matched to cards, for review) → deck entries. Writing goes from an
//! [`ExportDeck`] to text. Nothing here touches the network or the UI.

pub mod collection;
pub mod csvfile;
pub mod dek;
pub mod detect;
pub mod export;
pub mod json;
pub mod line;
pub mod model;
pub mod names;
pub mod resolve;
pub mod text;

pub use csvfile::{CsvField, csv_headers, guess_columns};
pub use detect::{detect, looks_like_list};
pub use export::{parse_list, prepare_export, write_list};
pub use line::{CardLine, LineError, parse_line};
pub use model::{
    ExportDeck, ExportEntry, LineIssue, ListFormat, ParseError, ParsedLine, ParsedList,
};
pub use names::{Candidate, NameIndex};
pub use resolve::{
    FUZZY_ACCEPT, ImportLine, LineChoice, Match, MatchKind, QuickAddError, ResolveError,
    ResolvedLine, ResolvedList, Resolver, add_to_deck, build_deck, build_entries, quick_line,
    resolve_line, resolve_list, resolve_list_with,
};
