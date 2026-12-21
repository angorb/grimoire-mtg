//! SQLite storage for Grimoire.
//!
//! Two separate files (ARCH-02):
//! - the **user database** ([`UserDb`]): decks, notes, settings; migrated in place
//!   with a backup first (ARCH-03);
//! - the **card database**: rebuilt from Scryfall bulk data and swapped atomically
//!   ([`card`]).

pub mod card;
pub mod decks;
pub mod error;
pub mod library;
pub mod migrate;
pub mod user;

pub use card::{CardDb, CardStore};
pub use decks::{CardUse, DeckSummary, FolderRow, StoredDeck};
pub use error::DbError;
pub use library::{LibraryChange, LibraryRow};
pub use user::UserDb;
