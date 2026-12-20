//! Read access to an installed card database.

use std::path::Path;

use grimoire_core::DataProvenance;
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::Serialize;

use super::raw;
use super::schema::CARD_SCHEMA_VERSION;
use crate::DbError;

/// Row counts, for the placeholder home screen and provenance (DATA-08).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct CardCounts {
    pub cards: u32,
    pub printings: u32,
    pub sets: u32,
    pub rulings: u32,
}

/// A read-only connection to a card database.
pub struct CardDb {
    conn: Connection,
}

impl CardDb {
    /// Opens a card database read-only. Fails with [`DbError::SchemaMismatch`]
    /// if it was built by a different schema version.
    pub fn open(path: &Path) -> Result<Self, DbError> {
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version != CARD_SCHEMA_VERSION {
            return Err(DbError::SchemaMismatch {
                path: path.to_path_buf(),
                found: version,
                expected: CARD_SCHEMA_VERSION,
            });
        }
        Ok(CardDb { conn })
    }

    /// The underlying connection, for query crates (search, synergy).
    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    /// Provenance recorded at build time.
    pub fn provenance(&self) -> Result<Option<DataProvenance>, DbError> {
        let raw: Option<String> = self
            .conn
            .query_row("SELECT value FROM meta WHERE key = 'provenance'", [], |r| {
                r.get(0)
            })
            .optional()?;
        raw.map(|s| {
            serde_json::from_str(&s).map_err(|source| DbError::BadValue {
                key: "provenance".into(),
                source,
            })
        })
        .transpose()
    }

    /// Live row counts.
    pub fn counts(&self) -> Result<CardCounts, DbError> {
        let count = |table: &str| -> Result<u32, DbError> {
            let n: i64 =
                self.conn
                    .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))?;
            Ok(u32::try_from(n).unwrap_or(u32::MAX))
        };
        Ok(CardCounts {
            cards: count("cards")?,
            printings: count("printings")?,
            sets: count("sets")?,
            rulings: count("rulings")?,
        })
    }

    /// The full Scryfall JSON of a printing, by Scryfall ID.
    pub fn raw_json(&self, scryfall_id: &str) -> Result<Option<String>, DbError> {
        let encoding = self
            .meta("raw_encoding")?
            .unwrap_or_else(|| "json".to_owned());
        let data: Option<Vec<u8>> = self
            .conn
            .query_row(
                "SELECT r.data FROM printings_raw r JOIN printings p ON p.id = r.printing_id
                 WHERE p.scryfall_id = ?1",
                [scryfall_id],
                |r| r.get(0),
            )
            .optional()?;
        data.map(|d| raw::decode(&encoding, &d)).transpose()
    }

    /// Reads a metadata value.
    pub fn meta(&self, key: &str) -> Result<Option<String>, DbError> {
        Ok(self
            .conn
            .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
            .optional()?)
    }
}
