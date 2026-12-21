//! The user database: settings, decks and notes (ARCH-02). Deck queries live
//! in [`crate::decks`].

use std::path::{Path, PathBuf};

use grimoire_core::Settings;
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::{DbError, migrate};

/// Ordered user-database migrations. Append only; never edit a shipped entry.
pub(crate) const MIGRATIONS: &[&str] = &[
    // v1: key/value store for settings and small app state.
    "CREATE TABLE kv (
        key   TEXT PRIMARY KEY NOT NULL,
        value TEXT NOT NULL
    ) STRICT;",
    // v2: decks (M3, DECK-01..06). Cards are referenced by Oracle id so decks
    // survive card-data rebuilds.
    "CREATE TABLE folders (
        id        INTEGER PRIMARY KEY,
        parent_id INTEGER REFERENCES folders (id) ON DELETE CASCADE,
        name      TEXT NOT NULL,
        position  INTEGER NOT NULL DEFAULT 0
    ) STRICT;
    CREATE TABLE decks (
        id          INTEGER PRIMARY KEY,
        uuid        TEXT NOT NULL UNIQUE,
        folder_id   INTEGER REFERENCES folders (id) ON DELETE SET NULL,
        name        TEXT NOT NULL,
        format      TEXT NOT NULL,
        description TEXT NOT NULL DEFAULT '',
        view        TEXT NOT NULL DEFAULT '{}',
        created_at  TEXT NOT NULL,
        updated_at  TEXT NOT NULL,
        deleted_at  TEXT
    ) STRICT;
    CREATE TABLE deck_entries (
        id          INTEGER PRIMARY KEY,
        deck_id     INTEGER NOT NULL REFERENCES decks (id) ON DELETE CASCADE,
        zone        TEXT NOT NULL
                    CHECK (zone IN ('commander', 'companion', 'main', 'side', 'maybe')),
        oracle_id   TEXT NOT NULL,
        name        TEXT NOT NULL,
        printing_id TEXT,
        quantity    INTEGER NOT NULL CHECK (quantity > 0),
        note        TEXT NOT NULL DEFAULT '',
        position    INTEGER NOT NULL DEFAULT 0,
        UNIQUE (deck_id, zone, oracle_id)
    ) STRICT;
    CREATE TABLE entry_tags (
        entry_id INTEGER NOT NULL REFERENCES deck_entries (id) ON DELETE CASCADE,
        tag      TEXT NOT NULL,
        position INTEGER NOT NULL,
        PRIMARY KEY (entry_id, tag)
    ) STRICT, WITHOUT ROWID;
    CREATE INDEX decks_folder ON decks (folder_id);
    CREATE INDEX entries_oracle ON deck_entries (oracle_id);",
    // v3: dismissed guidance per deck (M5, HELP-02, HELP-07). `kind` is
    // `hint` for now; "not interested" suggestions (SYN-07) can reuse it.
    "CREATE TABLE dismissed (
        deck_id INTEGER NOT NULL REFERENCES decks (id) ON DELETE CASCADE,
        kind    TEXT NOT NULL,
        key     TEXT NOT NULL,
        PRIMARY KEY (deck_id, kind, key)
    ) STRICT, WITHOUT ROWID;",
    // v4: the library of owned cards, real and proxy (M7, LIB-01). One row per
    // distinct (card, printing, kind, finish, language, condition); NULL
    // printing means any printing. The unique index treats NULLs as equal,
    // which a UNIQUE constraint would not.
    "CREATE TABLE library_items (
        id          INTEGER PRIMARY KEY,
        oracle_id   TEXT NOT NULL,
        name        TEXT NOT NULL,
        printing_id TEXT,
        kind        TEXT NOT NULL CHECK (kind IN ('real', 'proxy')),
        finish      TEXT NOT NULL DEFAULT 'nonfoil'
                    CHECK (finish IN ('nonfoil', 'foil', 'etched')),
        language    TEXT NOT NULL DEFAULT 'en',
        condition   TEXT CHECK (condition IN ('NM', 'LP', 'MP', 'HP', 'DMG')),
        quantity    INTEGER NOT NULL CHECK (quantity > 0),
        note        TEXT NOT NULL DEFAULT '',
        added_at    TEXT NOT NULL,
        updated_at  TEXT NOT NULL
    ) STRICT;
    CREATE UNIQUE INDEX library_identity ON library_items (
        oracle_id, IFNULL(printing_id, ''), kind, finish, language, IFNULL(condition, '')
    );",
];

const SETTINGS_KEY: &str = "settings";

/// Handle to the user database.
pub struct UserDb {
    pub(crate) conn: Connection,
    path: Option<PathBuf>,
}

impl UserDb {
    /// Opens (creating if needed) and migrates the user database at `path`.
    pub fn open(path: &Path) -> Result<Self, DbError> {
        let mut conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        migrate::run(&mut conn, Some(path), MIGRATIONS)?;
        Ok(UserDb {
            conn,
            path: Some(path.to_path_buf()),
        })
    }

    /// An in-memory database for tests.
    pub fn open_in_memory() -> Result<Self, DbError> {
        let mut conn = Connection::open_in_memory()?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        migrate::run(&mut conn, None, MIGRATIONS)?;
        Ok(UserDb { conn, path: None })
    }

    /// The file this database lives in, if any.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Reads a JSON value by key.
    pub fn get<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>, DbError> {
        let raw: Option<String> = self
            .conn
            .query_row("SELECT value FROM kv WHERE key = ?1", [key], |r| r.get(0))
            .optional()?;
        raw.map(|s| {
            serde_json::from_str(&s).map_err(|source| DbError::BadValue {
                key: key.to_owned(),
                source,
            })
        })
        .transpose()
    }

    /// Writes a JSON value by key.
    pub fn set<T: Serialize>(&self, key: &str, value: &T) -> Result<(), DbError> {
        let json = serde_json::to_string(value).map_err(|source| DbError::BadValue {
            key: key.to_owned(),
            source,
        })?;
        self.conn.execute(
            "INSERT INTO kv (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            (key, json),
        )?;
        Ok(())
    }

    /// Loads settings, falling back to defaults if none are stored or the stored
    /// blob is unreadable (a broken settings blob must never stop the app starting).
    pub fn settings(&self) -> Settings {
        match self.get::<Settings>(SETTINGS_KEY) {
            Ok(Some(s)) => s,
            Ok(None) => Settings::default(),
            Err(err) => {
                tracing::warn!(%err, "stored settings unreadable; using defaults");
                Settings::default()
            }
        }
    }

    /// Saves settings.
    pub fn save_settings(&self, settings: &Settings) -> Result<(), DbError> {
        self.set(SETTINGS_KEY, settings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use grimoire_core::UpdatePolicy;

    #[test]
    fn settings_default_then_persist() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("user.sqlite");
        {
            let db = UserDb::open(&path).unwrap();
            assert_eq!(db.settings(), Settings::default());
            let mut s = db.settings();
            s.update_policy = UpdatePolicy::Automatic;
            db.save_settings(&s).unwrap();
        }
        let db = UserDb::open(&path).unwrap();
        assert_eq!(db.settings().update_policy, UpdatePolicy::Automatic);
    }

    #[test]
    fn corrupt_settings_fall_back_to_defaults() {
        let db = UserDb::open_in_memory().unwrap();
        db.set("settings", &"not an object").unwrap();
        assert_eq!(db.settings(), Settings::default());
    }

    #[test]
    fn kv_round_trip() {
        let db = UserDb::open_in_memory().unwrap();
        assert_eq!(db.get::<u32>("n").unwrap(), None);
        db.set("n", &7u32).unwrap();
        db.set("n", &8u32).unwrap();
        assert_eq!(db.get::<u32>("n").unwrap(), Some(8));
    }
}
