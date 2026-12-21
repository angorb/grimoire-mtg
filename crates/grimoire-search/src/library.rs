//! Library search keys (LIB-06): `is:owned`, `is:proxy`, `is:missing` and
//! `own>=N`.
//!
//! The library lives in the user database, a different file, so the app hands
//! the searcher a snapshot of it ([`Searcher::set_library`]) and of the open
//! deck's missing cards ([`Searcher::set_missing`]). SQL reads them through
//! two functions registered on the card database connection:
//! `owned_count(oracle_id, kind)` (kind 0 all, 1 real, 2 proxy) and
//! `deck_missing(oracle_id)`.
//!
//! [`Searcher::set_library`]: crate::Searcher::set_library
//! [`Searcher::set_missing`]: crate::Searcher::set_missing

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock};

use rusqlite::Connection;
use rusqlite::functions::FunctionFlags;

/// Which copies `owned_count` adds up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnKind {
    All = 0,
    Real = 1,
    Proxy = 2,
}

/// What the searcher knows about the user's library.
#[derive(Debug, Default)]
pub struct LibraryView {
    /// (real, proxy) copies per Oracle id.
    pub owned: HashMap<String, (u32, u32)>,
    /// Missing cards of the open deck; `None` when no deck is open.
    pub missing: Option<HashSet<String>>,
    /// Bumped on every change, so cached results are not reused.
    pub generation: u64,
}

pub type SharedLibrary = Arc<RwLock<LibraryView>>;

pub(crate) fn register(conn: &Connection, view: &SharedLibrary) -> rusqlite::Result<()> {
    let owned = view.clone();
    conn.create_scalar_function("owned_count", 2, FunctionFlags::SQLITE_UTF8, move |ctx| {
        let id: String = ctx.get(0)?;
        let kind: i64 = ctx.get(1)?;
        let Ok(view) = owned.read() else {
            return Ok(0i64);
        };
        let (real, proxy) = view.owned.get(&id).copied().unwrap_or((0, 0));
        Ok(match kind {
            1 => i64::from(real),
            2 => i64::from(proxy),
            _ => i64::from(real) + i64::from(proxy),
        })
    })?;
    let missing = view.clone();
    conn.create_scalar_function("deck_missing", 1, FunctionFlags::SQLITE_UTF8, move |ctx| {
        let id: String = ctx.get(0)?;
        Ok(missing
            .read()
            .ok()
            .and_then(|v| v.missing.as_ref().map(|m| m.contains(&id)))
            .unwrap_or(false))
    })
}
