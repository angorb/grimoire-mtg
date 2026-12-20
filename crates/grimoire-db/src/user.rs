//! The user database: settings now, decks and notes from M3 (ARCH-02).

use std::path::{Path, PathBuf};

use grimoire_core::Settings;
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::{DbError, migrate};

/// Ordered user-database migrations. Append only; never edit a shipped entry.
const MIGRATIONS: &[&str] = &[
    // v1: key/value store for settings and small app state.
    "CREATE TABLE kv (
        key   TEXT PRIMARY KEY NOT NULL,
        value TEXT NOT NULL
    ) STRICT;",
];

const SETTINGS_KEY: &str = "settings";

/// Handle to the user database.
pub struct UserDb {
    conn: Connection,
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
