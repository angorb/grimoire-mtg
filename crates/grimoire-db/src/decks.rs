//! Decks and folders in the user database (DECK-01, DECK-03, DECK-05, DECK-06).
//!
//! A deck is saved whole after every edit (autosave, DECK-10): its row is
//! updated and its entries rewritten in one transaction. A Commander deck is a
//! hundred rows, so this takes well under a millisecond.

use grimoire_core::deck::{Deck, DeckFormat, Entry, Zone};
use rusqlite::{OptionalExtension, params};

use crate::{DbError, UserDb};

const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";

/// A folder of decks.
#[derive(Debug, Clone, PartialEq)]
pub struct FolderRow {
    pub id: i64,
    pub parent_id: Option<i64>,
    pub name: String,
    pub position: i64,
}

/// What the deck library shows for a deck.
#[derive(Debug, Clone, PartialEq)]
pub struct DeckSummary {
    pub id: i64,
    pub uuid: String,
    pub folder_id: Option<i64>,
    pub name: String,
    pub format: DeckFormat,
    /// Main deck plus commanders.
    pub cards: u32,
    /// Names of the cards in the commander zone.
    pub commanders: Vec<String>,
    pub updated_at: String,
    /// Set when the deck is in the trash.
    pub deleted_at: Option<String>,
}

/// A deck as stored.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredDeck {
    pub id: i64,
    pub uuid: String,
    pub folder_id: Option<i64>,
    pub deck: Deck,
    /// Grouping, sorting and layout preferences (JSON owned by the UI).
    pub view: String,
    pub created_at: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

fn format_from(s: &str) -> DeckFormat {
    DeckFormat::parse(s).unwrap_or(DeckFormat::Casual)
}

impl UserDb {
    // ---- folders ----

    /// Every folder, ordered by position then name.
    pub fn folders(&self) -> Result<Vec<FolderRow>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, parent_id, name, position FROM folders ORDER BY position, name COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(FolderRow {
                id: r.get(0)?,
                parent_id: r.get(1)?,
                name: r.get(2)?,
                position: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Creates a folder and returns its id.
    pub fn create_folder(&self, name: &str, parent: Option<i64>) -> Result<i64, DbError> {
        let name = clean_name(name)?;
        self.conn.execute(
            "INSERT INTO folders (parent_id, name, position)
             VALUES (?1, ?2, (SELECT IFNULL(MAX(position), -1) + 1 FROM folders))",
            params![parent, name],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn rename_folder(&self, id: i64, name: &str) -> Result<(), DbError> {
        let name = clean_name(name)?;
        let n = self.conn.execute(
            "UPDATE folders SET name = ?2 WHERE id = ?1",
            params![id, name],
        )?;
        found(n, "folder")
    }

    /// Moves a folder under another (or to the top level); refuses cycles.
    pub fn move_folder(&self, id: i64, parent: Option<i64>) -> Result<(), DbError> {
        if let Some(p) = parent {
            let cycle: bool = self.conn.query_row(
                "WITH RECURSIVE up(id) AS (
                     SELECT ?1 UNION SELECT f.parent_id FROM folders f JOIN up ON f.id = up.id
                     WHERE f.parent_id IS NOT NULL)
                 SELECT EXISTS (SELECT 1 FROM up WHERE id = ?2)",
                params![p, id],
                |r| r.get(0),
            )?;
            if cycle {
                return Err(DbError::Invalid(
                    "A folder can't go inside itself.".to_owned(),
                ));
            }
        }
        let n = self.conn.execute(
            "UPDATE folders SET parent_id = ?2 WHERE id = ?1",
            params![id, parent],
        )?;
        found(n, "folder")
    }

    /// Deletes a folder; its decks and subfolders move up to its parent.
    pub fn delete_folder(&self, id: i64) -> Result<(), DbError> {
        let tx = self.conn.unchecked_transaction()?;
        let parent: Option<Option<i64>> = tx
            .query_row("SELECT parent_id FROM folders WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?;
        let parent = parent.ok_or(DbError::NotFound("folder"))?;
        tx.execute(
            "UPDATE decks SET folder_id = ?2 WHERE folder_id = ?1",
            params![id, parent],
        )?;
        tx.execute(
            "UPDATE folders SET parent_id = ?2 WHERE parent_id = ?1",
            params![id, parent],
        )?;
        tx.execute("DELETE FROM folders WHERE id = ?1", [id])?;
        tx.commit()?;
        Ok(())
    }

    // ---- decks ----

    /// Every deck, trashed ones included, most recently changed first.
    pub fn deck_summaries(&self) -> Result<Vec<DeckSummary>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT d.id, d.uuid, d.folder_id, d.name, d.format, d.updated_at, d.deleted_at,
                    (SELECT IFNULL(SUM(quantity), 0) FROM deck_entries e
                      WHERE e.deck_id = d.id
                        AND (e.zone = 'main'
                             OR (e.zone = 'commander'
                                 AND d.format IN ('commander', 'brawl', 'standardbrawl')))),
                    (SELECT group_concat(name, char(31)) FROM
                        (SELECT name FROM deck_entries e
                          WHERE e.deck_id = d.id AND e.zone = 'commander' ORDER BY position))
             FROM decks d
             ORDER BY d.updated_at DESC, d.id DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            let format: String = r.get(4)?;
            let commanders: Option<String> = r.get(8)?;
            Ok(DeckSummary {
                id: r.get(0)?,
                uuid: r.get(1)?,
                folder_id: r.get(2)?,
                name: r.get(3)?,
                format: format_from(&format),
                updated_at: r.get(5)?,
                deleted_at: r.get(6)?,
                cards: r.get(7)?,
                commanders: commanders
                    .map(|s| s.split('\u{1f}').map(str::to_owned).collect())
                    .unwrap_or_default(),
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Creates an empty deck and returns its id.
    pub fn create_deck(
        &self,
        name: &str,
        format: DeckFormat,
        folder: Option<i64>,
    ) -> Result<i64, DbError> {
        let name = clean_name(name)?;
        self.conn.execute(
            &format!(
                "INSERT INTO decks (uuid, folder_id, name, format, created_at, updated_at)
                 VALUES (lower(hex(randomblob(16))), ?1, ?2, ?3, {NOW}, {NOW})"
            ),
            params![folder, name, format.as_str()],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Loads a deck with its entries and tags.
    pub fn load_deck(&self, id: i64) -> Result<StoredDeck, DbError> {
        let mut stored = self
            .conn
            .query_row(
                "SELECT id, uuid, folder_id, name, format, description, view,
                        created_at, updated_at, deleted_at
                 FROM decks WHERE id = ?1",
                [id],
                |r| {
                    let format: String = r.get(4)?;
                    Ok(StoredDeck {
                        id: r.get(0)?,
                        uuid: r.get(1)?,
                        folder_id: r.get(2)?,
                        deck: Deck {
                            name: r.get(3)?,
                            format: format_from(&format),
                            description: r.get(5)?,
                            entries: Vec::new(),
                        },
                        view: r.get(6)?,
                        created_at: r.get(7)?,
                        updated_at: r.get(8)?,
                        deleted_at: r.get(9)?,
                    })
                },
            )
            .optional()?
            .ok_or(DbError::NotFound("deck"))?;

        let mut stmt = self.conn.prepare(
            "SELECT e.zone, e.oracle_id, e.name, e.printing_id, e.quantity, e.note,
                    (SELECT group_concat(tag, char(31)) FROM
                        (SELECT tag FROM entry_tags t WHERE t.entry_id = e.id ORDER BY position))
             FROM deck_entries e WHERE e.deck_id = ?1 ORDER BY e.position, e.id",
        )?;
        let rows = stmt.query_map([id], |r| {
            let zone: String = r.get(0)?;
            let tags: Option<String> = r.get(6)?;
            Ok(Entry {
                zone: Zone::parse(&zone).unwrap_or(Zone::Maybeboard),
                oracle_id: r.get(1)?,
                name: r.get(2)?,
                printing_id: r.get(3)?,
                quantity: r.get(4)?,
                note: r.get(5)?,
                tags: tags
                    .map(|s| s.split('\u{1f}').map(str::to_owned).collect())
                    .unwrap_or_default(),
            })
        })?;
        stored.deck.entries = rows.collect::<Result<_, _>>()?;
        Ok(stored)
    }

    /// Saves a deck's name, format, description and entries (autosave).
    pub fn save_deck(&self, id: i64, deck: &Deck) -> Result<(), DbError> {
        let tx = self.conn.unchecked_transaction()?;
        let n = tx.execute(
            &format!(
                "UPDATE decks SET name = ?2, format = ?3, description = ?4, updated_at = {NOW}
                 WHERE id = ?1"
            ),
            params![id, deck.name, deck.format.as_str(), deck.description],
        )?;
        found(n, "deck")?;
        tx.execute("DELETE FROM deck_entries WHERE deck_id = ?1", [id])?;
        {
            let mut entry = tx.prepare(
                "INSERT INTO deck_entries
                     (deck_id, zone, oracle_id, name, printing_id, quantity, note, position)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )?;
            let mut tag = tx.prepare(
                "INSERT OR IGNORE INTO entry_tags (entry_id, tag, position) VALUES (?1, ?2, ?3)",
            )?;
            for (position, e) in deck.entries.iter().enumerate() {
                if e.quantity == 0 {
                    continue;
                }
                entry.execute(params![
                    id,
                    e.zone.as_str(),
                    e.oracle_id,
                    e.name,
                    e.printing_id,
                    e.quantity,
                    e.note,
                    i64::try_from(position).unwrap_or(i64::MAX),
                ])?;
                let entry_id = tx.last_insert_rowid();
                for (i, t) in e.tags.iter().enumerate() {
                    tag.execute(params![entry_id, t, i64::try_from(i).unwrap_or(i64::MAX)])?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Saves the deck view preferences (JSON).
    pub fn set_deck_view(&self, id: i64, view: &str) -> Result<(), DbError> {
        let n = self.conn.execute(
            "UPDATE decks SET view = ?2 WHERE id = ?1",
            params![id, view],
        )?;
        found(n, "deck")
    }

    /// Copies a deck (entries, notes, tags, view) as "<name> (copy)".
    pub fn duplicate_deck(&self, id: i64) -> Result<i64, DbError> {
        let source = self.load_deck(id)?;
        let mut deck = source.deck;
        deck.name = format!("{} (copy)", deck.name);
        let new_id = self.create_deck(&deck.name, deck.format, source.folder_id)?;
        let filled = self
            .save_deck(new_id, &deck)
            .and_then(|()| self.set_deck_view(new_id, &source.view));
        if let Err(err) = filled {
            // Don't leave a half-made copy behind.
            let _ = self
                .conn
                .execute("DELETE FROM decks WHERE id = ?1", [new_id]);
            return Err(err);
        }
        Ok(new_id)
    }

    /// Moves a deck into a folder (or to the top level).
    pub fn move_deck(&self, id: i64, folder: Option<i64>) -> Result<(), DbError> {
        let n = self.conn.execute(
            "UPDATE decks SET folder_id = ?2 WHERE id = ?1",
            params![id, folder],
        )?;
        found(n, "deck")
    }

    /// Puts a deck in the trash (restorable).
    pub fn trash_deck(&self, id: i64) -> Result<(), DbError> {
        let n = self.conn.execute(
            &format!("UPDATE decks SET deleted_at = {NOW} WHERE id = ?1 AND deleted_at IS NULL"),
            [id],
        )?;
        found(n, "deck")
    }

    /// Takes a deck out of the trash.
    pub fn restore_deck(&self, id: i64) -> Result<(), DbError> {
        let n = self
            .conn
            .execute("UPDATE decks SET deleted_at = NULL WHERE id = ?1", [id])?;
        found(n, "deck")
    }

    /// Deletes a trashed deck for good.
    pub fn purge_deck(&self, id: i64) -> Result<(), DbError> {
        let n = self.conn.execute(
            "DELETE FROM decks WHERE id = ?1 AND deleted_at IS NOT NULL",
            [id],
        )?;
        found(n, "deck in the trash")
    }

    /// Deletes every trashed deck for good; returns how many.
    pub fn empty_trash(&self) -> Result<usize, DbError> {
        Ok(self
            .conn
            .execute("DELETE FROM decks WHERE deleted_at IS NOT NULL", [])?)
    }

    /// Hides a hint for a deck for good (HELP-02, HELP-07).
    pub fn dismiss(&self, deck_id: i64, kind: &str, key: &str) -> Result<(), DbError> {
        self.conn.execute(
            "INSERT OR IGNORE INTO dismissed (deck_id, kind, key) VALUES (?1, ?2, ?3)",
            params![deck_id, kind, key],
        )?;
        Ok(())
    }

    /// Keys dismissed for a deck, of one kind.
    pub fn dismissed(&self, deck_id: i64, kind: &str) -> Result<Vec<String>, DbError> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT key FROM dismissed WHERE deck_id = ?1 AND kind = ?2 ORDER BY key",
        )?;
        let rows = stmt.query_map(params![deck_id, kind], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Brings back everything dismissed of one kind, in every deck ("Reset
    /// hints"). Returns how many were cleared.
    pub fn reset_dismissed(&self, kind: &str) -> Result<usize, DbError> {
        Ok(self
            .conn
            .execute("DELETE FROM dismissed WHERE kind = ?1", [kind])?)
    }

    /// Tags used in decks outside the trash, most used first (DECK-05).
    pub fn used_tags(&self) -> Result<Vec<String>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT t.tag FROM entry_tags t
             JOIN deck_entries e ON e.id = t.entry_id
             JOIN decks d ON d.id = e.deck_id AND d.deleted_at IS NULL
             GROUP BY t.tag ORDER BY COUNT(*) DESC, t.tag COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// (Oracle id, chosen printing) of every entry in decks outside the trash,
    /// for keeping their images in the cache (IMG-04).
    pub fn deck_cards(&self) -> Result<Vec<(String, Option<String>)>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT e.oracle_id, e.printing_id FROM deck_entries e
             JOIN decks d ON d.id = e.deck_id AND d.deleted_at IS NULL",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

/// One deck's use of a card, for "also in" and total-need notes (LIB-04, LIB-05).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardUse {
    pub oracle_id: String,
    pub deck_id: i64,
    pub deck_name: String,
    /// Copies over every zone but the maybeboard.
    pub quantity: u32,
}

impl UserDb {
    /// Which decks outside the trash use each of these cards, and how many
    /// copies (maybeboards don't count).
    pub fn card_uses(&self, oracle_ids: &[&str]) -> Result<Vec<CardUse>, DbError> {
        let mut out = Vec::new();
        let mut stmt = self.conn.prepare_cached(
            "SELECT e.oracle_id, d.id, d.name, SUM(e.quantity) FROM deck_entries e
             JOIN decks d ON d.id = e.deck_id AND d.deleted_at IS NULL
             WHERE e.oracle_id = ?1 AND e.zone <> 'maybe'
             GROUP BY d.id ORDER BY d.name COLLATE NOCASE",
        )?;
        for id in oracle_ids {
            let rows = stmt.query_map([id], |r| {
                let q: i64 = r.get(3)?;
                Ok(CardUse {
                    oracle_id: r.get(0)?,
                    deck_id: r.get(1)?,
                    deck_name: r.get(2)?,
                    quantity: u32::try_from(q).unwrap_or(u32::MAX),
                })
            })?;
            for row in rows {
                out.push(row?);
            }
        }
        Ok(out)
    }
}

fn clean_name(name: &str) -> Result<&str, DbError> {
    let name = name.trim();
    if name.is_empty() {
        Err(DbError::Invalid("A name can't be empty.".to_owned()))
    } else {
        Ok(name)
    }
}

fn found(rows: usize, what: &'static str) -> Result<(), DbError> {
    if rows == 0 {
        Err(DbError::NotFound(what))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Deck {
        let mut deck = Deck::new("Elves", DeckFormat::Commander);
        let mut elf = Entry::new(Zone::Main, "o-elf", "Llanowar Elves", 1);
        elf.note = "**best** elf".into();
        elf.tags = vec!["Ramp".into(), "Creature".into()];
        elf.printing_id = Some("p-1".into());
        deck.entries = vec![
            Entry::new(Zone::Commander, "o-lathril", "Lathril", 1),
            elf,
            Entry::new(Zone::Main, "o-forest", "Forest", 30),
            Entry::new(Zone::Maybeboard, "o-bolt", "Lightning Bolt", 1),
        ];
        deck.description = "# Elves\nGo wide.".into();
        deck
    }

    #[test]
    fn save_and_load_round_trip() {
        let db = UserDb::open_in_memory().unwrap();
        let id = db
            .create_deck("Elves", DeckFormat::Commander, None)
            .unwrap();
        let deck = sample();
        db.save_deck(id, &deck).unwrap();
        let stored = db.load_deck(id).unwrap();
        assert_eq!(stored.deck, deck);
        assert_eq!(stored.uuid.len(), 32);

        // Reordering and removing entries persists.
        let mut deck2 = deck.clone();
        deck2.entries.swap(1, 2);
        deck2.entries.pop();
        db.save_deck(id, &deck2).unwrap();
        assert_eq!(db.load_deck(id).unwrap().deck, deck2);
    }

    #[test]
    fn card_uses_skip_maybeboards_and_trash() {
        let db = UserDb::open_in_memory().unwrap();
        let a = db
            .create_deck("Elves", DeckFormat::Commander, None)
            .unwrap();
        db.save_deck(a, &sample()).unwrap();
        let mut other = Deck::new("Burn", DeckFormat::Modern);
        other.entries = vec![
            Entry::new(Zone::Main, "o-bolt", "Lightning Bolt", 4),
            Entry::new(Zone::Sideboard, "o-bolt", "Lightning Bolt", 1),
        ];
        let b = db.create_deck("Burn", DeckFormat::Modern, None).unwrap();
        db.save_deck(b, &other).unwrap();

        let uses = db.card_uses(&["o-bolt", "o-elf"]).unwrap();
        let summary: Vec<(&str, &str, u32)> = uses
            .iter()
            .map(|u| (u.oracle_id.as_str(), u.deck_name.as_str(), u.quantity))
            .collect();
        assert_eq!(summary, [("o-bolt", "Burn", 5), ("o-elf", "Elves", 1)]);

        db.trash_deck(b).unwrap();
        assert!(db.card_uses(&["o-bolt"]).unwrap().is_empty());
    }

    #[test]
    fn summaries_count_cards_and_list_commanders() {
        let db = UserDb::open_in_memory().unwrap();
        let id = db
            .create_deck("Elves", DeckFormat::Commander, None)
            .unwrap();
        db.save_deck(id, &sample()).unwrap();
        let s = &db.deck_summaries().unwrap()[0];
        assert_eq!(s.cards, 32);
        assert_eq!(s.commanders, vec!["Lathril".to_owned()]);
        assert_eq!(s.format, DeckFormat::Commander);
    }

    #[test]
    fn duplicate_trash_restore_purge() {
        let db = UserDb::open_in_memory().unwrap();
        let id = db
            .create_deck("Elves", DeckFormat::Commander, None)
            .unwrap();
        db.save_deck(id, &sample()).unwrap();
        db.set_deck_view(id, r#"{"group":"type"}"#).unwrap();
        let copy = db.duplicate_deck(id).unwrap();
        let c = db.load_deck(copy).unwrap();
        assert_eq!(c.deck.name, "Elves (copy)");
        assert_eq!(c.deck.entries, sample().entries);
        assert_eq!(c.view, r#"{"group":"type"}"#);

        assert!(
            matches!(db.purge_deck(id), Err(DbError::NotFound(_))),
            "only trashed decks purge"
        );
        db.trash_deck(id).unwrap();
        assert!(db.load_deck(id).unwrap().deleted_at.is_some());
        assert_eq!(db.used_tags().unwrap().len(), 2, "copy still uses the tags");
        db.restore_deck(id).unwrap();
        assert!(db.load_deck(id).unwrap().deleted_at.is_none());
        db.trash_deck(id).unwrap();
        db.trash_deck(copy).unwrap();
        assert!(db.used_tags().unwrap().is_empty());
        assert_eq!(db.empty_trash().unwrap(), 2);
        assert!(db.deck_summaries().unwrap().is_empty());
        let rows: i64 = db
            .conn
            .query_row("SELECT COUNT(*) FROM deck_entries", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 0, "entries go with their deck");
    }

    #[test]
    fn folders_nest_and_refuse_cycles() {
        let db = UserDb::open_in_memory().unwrap();
        let a = db.create_folder("Commander", None).unwrap();
        let b = db.create_folder("Elves", Some(a)).unwrap();
        let c = db.create_folder("Budget", Some(b)).unwrap();
        assert!(matches!(
            db.move_folder(a, Some(c)),
            Err(DbError::Invalid(_))
        ));
        assert!(matches!(
            db.move_folder(a, Some(a)),
            Err(DbError::Invalid(_))
        ));
        db.rename_folder(b, "Elf tribal").unwrap();

        let deck = db
            .create_deck("Lathril", DeckFormat::Commander, Some(b))
            .unwrap();
        db.delete_folder(b).unwrap();
        let folders = db.folders().unwrap();
        assert_eq!(folders.len(), 2);
        let budget = folders.iter().find(|f| f.id == c).unwrap();
        assert_eq!(budget.parent_id, Some(a), "subfolders move up");
        let summary = &db.deck_summaries().unwrap()[0];
        assert_eq!(summary.id, deck);
        assert_eq!(summary.folder_id, Some(a), "decks move up");
    }

    #[test]
    fn empty_names_are_refused() {
        let db = UserDb::open_in_memory().unwrap();
        assert!(matches!(
            db.create_deck("  ", DeckFormat::Casual, None),
            Err(DbError::Invalid(_))
        ));
        assert!(matches!(
            db.create_folder("", None),
            Err(DbError::Invalid(_))
        ));
    }

    #[test]
    fn migrating_from_v1_keeps_settings_and_backs_up() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("user.sqlite");
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE kv (key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL) STRICT;
                 INSERT INTO kv VALUES ('n', '7');
                 PRAGMA user_version = 1;",
            )
            .unwrap();
        }
        let db = UserDb::open(&path).unwrap();
        assert_eq!(db.get::<u32>("n").unwrap(), Some(7));
        assert!(tmp.path().join("user.sqlite.v1.bak").exists());
        db.create_deck("New", DeckFormat::Commander, None).unwrap();
    }

    #[test]
    fn dismissals_are_per_deck_and_reset() {
        let db = UserDb::open_in_memory().unwrap();
        let a = db.create_deck("A", DeckFormat::Commander, None).unwrap();
        let b = db.create_deck("B", DeckFormat::Commander, None).unwrap();
        db.dismiss(a, "hint", "ramp").unwrap();
        db.dismiss(a, "hint", "ramp").unwrap();
        db.dismiss(a, "hint", "lands").unwrap();
        db.dismiss(a, "suggestion", "x").unwrap();
        assert_eq!(db.dismissed(a, "hint").unwrap(), ["lands", "ramp"]);
        assert!(db.dismissed(b, "hint").unwrap().is_empty());
        assert_eq!(db.reset_dismissed("hint").unwrap(), 2);
        assert!(db.dismissed(a, "hint").unwrap().is_empty());
        assert_eq!(db.dismissed(a, "suggestion").unwrap(), ["x"]);
        // Purging a deck drops its dismissals.
        db.trash_deck(a).unwrap();
        db.purge_deck(a).unwrap();
        let n: i64 = db
            .conn
            .query_row("SELECT COUNT(*) FROM dismissed", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn migrating_from_v2_keeps_decks_and_backs_up() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("user.sqlite");
        {
            let mut conn = rusqlite::Connection::open(&path).unwrap();
            crate::migrate::run(&mut conn, None, &crate::user::MIGRATIONS[..2]).unwrap();
            conn.execute_batch(
                "INSERT INTO decks (uuid, name, format, created_at, updated_at)
                 VALUES ('u1', 'Old deck', 'commander', '2026-01-01', '2026-01-01');",
            )
            .unwrap();
        }
        let db = UserDb::open(&path).unwrap();
        assert!(tmp.path().join("user.sqlite.v2.bak").exists());
        let decks = db.deck_summaries().unwrap();
        assert_eq!(decks.len(), 1);
        assert_eq!(decks[0].name, "Old deck");
        db.dismiss(decks[0].id, "hint", "ramp").unwrap();
    }
}
