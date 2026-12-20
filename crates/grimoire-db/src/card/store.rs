//! Versioned card database files with an atomically replaced pointer (DATA-05).
//!
//! ```text
//! carddata/
//!   current                        <- file name of the live database
//!   cards-<stamp>.sqlite           <- live (and possibly older, swept later)
//!   cards-<stamp>.sqlite.building  <- in progress; never read
//! ```
//!
//! A build only becomes visible when `current` is replaced, which is a single
//! rename. Anything that fails before that leaves the old data untouched. Readers
//! with the old file open keep working (we never rename over a live file, which
//! Windows would refuse anyway).

use std::io::Write;
use std::path::{Path, PathBuf};

use time::OffsetDateTime;

use super::builder::{BuiltDb, CardDbBuilder};
use super::read::CardDb;
use crate::DbError;

const POINTER: &str = "current";
const PREFIX: &str = "cards-";
const EXT: &str = ".sqlite";
const BUILDING: &str = ".building";

/// Manages the card database files in one directory.
#[derive(Debug, Clone)]
pub struct CardStore {
    dir: PathBuf,
}

impl CardStore {
    /// A store rooted at `dir` (created if missing).
    pub fn new(dir: &Path) -> Result<Self, DbError> {
        std::fs::create_dir_all(dir).map_err(|source| io(dir, source))?;
        Ok(CardStore {
            dir: dir.to_path_buf(),
        })
    }

    /// Path of the live database, if one is installed and its file exists.
    pub fn current_path(&self) -> Result<Option<PathBuf>, DbError> {
        let pointer = self.dir.join(POINTER);
        let name = match std::fs::read_to_string(&pointer) {
            Ok(name) => name,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(source) => return Err(io(&pointer, source)),
        };
        let name = name.trim();
        // The pointer only ever names a file in this directory.
        if name.is_empty() || name.contains(['/', '\\']) || !is_db_name(name) {
            tracing::warn!(pointer = %pointer.display(), "ignoring invalid card data pointer");
            return Ok(None);
        }
        let path = self.dir.join(name);
        Ok(path.is_file().then_some(path))
    }

    /// Opens the live database. `Ok(None)` means none is installed or the
    /// installed one was built by another schema version (rebuild needed).
    pub fn open_current(&self) -> Result<Option<CardDb>, DbError> {
        let Some(path) = self.current_path()? else {
            return Ok(None);
        };
        match CardDb::open(&path) {
            Ok(db) => Ok(Some(db)),
            Err(DbError::SchemaMismatch {
                found, expected, ..
            }) => {
                tracing::info!(
                    found,
                    expected,
                    "card database schema changed; rebuild needed"
                );
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }

    /// Starts building a new database next to the live one.
    pub fn begin_build(&self) -> Result<CardDbBuilder, DbError> {
        let stamp = OffsetDateTime::now_utc().unix_timestamp_nanos();
        let path = self.dir.join(format!("{PREFIX}{stamp}{EXT}{BUILDING}"));
        CardDbBuilder::create(&path)
    }

    /// Makes a finished build the live database. Returns its final path.
    pub fn commit(&self, built: BuiltDb) -> Result<PathBuf, DbError> {
        let building = built.path;
        let name = building
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_suffix(BUILDING))
            .ok_or_else(|| {
                io(
                    &building,
                    std::io::Error::new(std::io::ErrorKind::InvalidInput, "not a build file"),
                )
            })?
            .to_owned();
        let final_path = self.dir.join(&name);
        std::fs::rename(&building, &final_path).map_err(|source| io(&building, source))?;

        // Write the new pointer next to the old one, flush it to disk, then swap.
        let tmp = self.dir.join(format!("{POINTER}.tmp"));
        {
            let mut f = std::fs::File::create(&tmp).map_err(|source| io(&tmp, source))?;
            f.write_all(name.as_bytes())
                .and_then(|()| f.sync_all())
                .map_err(|source| io(&tmp, source))?;
        }
        let pointer = self.dir.join(POINTER);
        std::fs::rename(&tmp, &pointer).map_err(|source| io(&pointer, source))?;
        tracing::info!(db = %final_path.display(), "card database swapped in");
        Ok(final_path)
    }

    /// Deletes partial builds and databases other than the live one. Files still
    /// open elsewhere (Windows) are skipped and retried next time.
    pub fn sweep(&self) -> Result<usize, DbError> {
        let current = self.current_path()?;
        let mut removed = 0;
        let entries = std::fs::read_dir(&self.dir).map_err(|source| io(&self.dir, source))?;
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let stale_build = name.starts_with(PREFIX) && name.ends_with(BUILDING);
            let old_db = is_db_name(name) && current.as_deref() != Some(path.as_path());
            if (stale_build || old_db) && std::fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        }
        Ok(removed)
    }
}

fn is_db_name(name: &str) -> bool {
    name.starts_with(PREFIX) && name.ends_with(EXT)
}

fn io(path: &Path, source: std::io::Error) -> DbError {
    DbError::Io {
        path: path.to_path_buf(),
        source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{NewCard, NewPrinting};
    use grimoire_core::DataProvenance;
    use time::macros::datetime;

    fn provenance() -> DataProvenance {
        DataProvenance {
            bulk_type: "default_cards".into(),
            updated_at: datetime!(2026-12-19 22:06:40 UTC),
            downloaded_at: datetime!(2026-12-20 09:00:00 UTC),
            rulings_updated_at: None,
            card_count: 0,
            printing_count: 0,
            set_count: 0,
            ruling_count: 0,
        }
    }

    fn build_one(store: &CardStore, name: &str) -> PathBuf {
        let b = store.begin_build().unwrap();
        let card_id = b
            .insert_card(
                &NewCard {
                    oracle_id: name,
                    name,
                    layout: "normal",
                    type_line: "Instant",
                    keywords: "[]",
                    ..Default::default()
                },
                &[],
            )
            .unwrap();
        b.insert_printing(
            card_id,
            &NewPrinting {
                scryfall_id: name,
                set_code: "tst",
                collector_number: "1",
                lang: "en",
                rarity: "common",
                released_at: "2026-01-01",
                finishes: "[]",
                games: "[]",
                ..Default::default()
            },
            b"{}",
        )
        .unwrap();
        let built = b.finish(provenance()).unwrap();
        store.commit(built).unwrap()
    }

    fn card_name(store: &CardStore) -> String {
        let db = store.open_current().unwrap().unwrap();
        db.conn()
            .query_row("SELECT name FROM cards", [], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn empty_store_has_no_current() {
        let tmp = tempfile::tempdir().unwrap();
        let store = CardStore::new(tmp.path()).unwrap();
        assert!(store.current_path().unwrap().is_none());
        assert!(store.open_current().unwrap().is_none());
    }

    #[test]
    fn commit_swaps_and_old_readers_keep_working() {
        let tmp = tempfile::tempdir().unwrap();
        let store = CardStore::new(tmp.path()).unwrap();
        build_one(&store, "Old");
        let old_reader = store.open_current().unwrap().unwrap();
        build_one(&store, "New");
        assert_eq!(card_name(&store), "New");
        let still: String = old_reader
            .conn()
            .query_row("SELECT name FROM cards", [], |r| r.get(0))
            .unwrap();
        assert_eq!(still, "Old");
        let prov = store
            .open_current()
            .unwrap()
            .unwrap()
            .provenance()
            .unwrap()
            .unwrap();
        assert_eq!(prov.card_count, 1);
        assert_eq!(prov.printing_count, 1);
    }

    #[test]
    fn abandoned_build_leaves_current_and_no_files() {
        let tmp = tempfile::tempdir().unwrap();
        let store = CardStore::new(tmp.path()).unwrap();
        let live = build_one(&store, "Live");
        {
            let b = store.begin_build().unwrap();
            b.insert_card(
                &NewCard {
                    oracle_id: "x",
                    name: "Half",
                    layout: "normal",
                    type_line: "Instant",
                    keywords: "[]",
                    ..Default::default()
                },
                &[],
            )
            .unwrap();
            // Dropped without finish: simulates an ingest error or cancel.
        }
        assert_eq!(store.current_path().unwrap(), Some(live));
        assert_eq!(card_name(&store), "Live");
        let leftovers: Vec<_> = std::fs::read_dir(tmp.path())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(BUILDING))
            .collect();
        assert!(leftovers.is_empty());
    }

    #[test]
    fn sweep_removes_stale_files_only() {
        let tmp = tempfile::tempdir().unwrap();
        let store = CardStore::new(tmp.path()).unwrap();
        build_one(&store, "A");
        let live = build_one(&store, "B");
        std::fs::write(
            tmp.path().join("cards-1.sqlite.building"),
            b"crash leftover",
        )
        .unwrap();
        std::fs::write(tmp.path().join("notes.txt"), b"unrelated").unwrap();
        assert_eq!(store.sweep().unwrap(), 2);
        assert!(live.exists());
        assert!(tmp.path().join("notes.txt").exists());
        assert_eq!(card_name(&store), "B");
    }

    #[test]
    fn pointer_outside_dir_is_ignored() {
        let tmp = tempfile::tempdir().unwrap();
        let store = CardStore::new(tmp.path()).unwrap();
        std::fs::write(tmp.path().join("current"), "../../etc/passwd").unwrap();
        assert!(store.current_path().unwrap().is_none());
    }

    #[test]
    fn schema_mismatch_reads_as_not_installed() {
        let tmp = tempfile::tempdir().unwrap();
        let store = CardStore::new(tmp.path()).unwrap();
        let live = build_one(&store, "A");
        {
            let conn = rusqlite::Connection::open(&live).unwrap();
            conn.pragma_update(None, "user_version", 999).unwrap();
        }
        assert!(store.open_current().unwrap().is_none());
    }
}
