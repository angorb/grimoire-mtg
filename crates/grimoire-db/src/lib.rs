//! SQLite storage for Grimoire.
//!
//! Two separate files (ARCH-02):
//! - the **user database** ([`UserDb`]): decks, notes, settings; migrated in place
//!   with a backup first (ARCH-03);
//! - the **card database**: rebuilt from Scryfall bulk data and swapped atomically
//!   (added in M1).

pub mod error;
pub mod migrate;
pub mod user;

pub use error::DbError;
pub use user::UserDb;
