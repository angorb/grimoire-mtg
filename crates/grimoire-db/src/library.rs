//! The library of owned cards in the user database (LIB-01, LIB-02).
//!
//! Every change returns a [`LibraryChange`]: the affected lines before and
//! after, so the caller can undo and redo it with [`UserDb::apply_library`].

use std::collections::HashMap;

use grimoire_core::library::{
    Condition, CopyKind, Finish, Holdings, ItemIdentity, LibraryItem, Owned,
};
use rusqlite::{OptionalExtension, Row, params};

use crate::{DbError, UserDb};

const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";

const COLUMNS: &str = "id, oracle_id, name, printing_id, kind, finish, language, condition, quantity, note, \
     added_at, updated_at";

const MATCH: &str = "oracle_id = ?1 AND printing_id IS ?2 AND kind = ?3 AND finish = ?4 \
                     AND language = ?5 AND condition IS ?6";

/// A library line as stored.
#[derive(Debug, Clone, PartialEq)]
pub struct LibraryRow {
    pub id: i64,
    pub item: LibraryItem,
    pub added_at: String,
    pub updated_at: String,
}

/// The lines one change touched, before and after. A line missing from a
/// side didn't exist on that side.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LibraryChange {
    pub before: Vec<LibraryItem>,
    pub after: Vec<LibraryItem>,
}

impl LibraryChange {
    /// The change that undoes this one.
    pub fn inverse(&self) -> LibraryChange {
        LibraryChange {
            before: self.after.clone(),
            after: self.before.clone(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.before == self.after
    }
}

fn read_row(r: &Row<'_>) -> rusqlite::Result<LibraryRow> {
    let kind: String = r.get(4)?;
    let finish: String = r.get(5)?;
    let condition: Option<String> = r.get(7)?;
    let quantity: i64 = r.get(8)?;
    Ok(LibraryRow {
        id: r.get(0)?,
        item: LibraryItem {
            oracle_id: r.get(1)?,
            name: r.get(2)?,
            printing_id: r.get(3)?,
            kind: CopyKind::parse(&kind).unwrap_or(CopyKind::Real),
            finish: Finish::parse(&finish).unwrap_or_default(),
            language: r.get(6)?,
            condition: condition.as_deref().and_then(Condition::parse),
            quantity: u32::try_from(quantity).unwrap_or(0),
            note: r.get(9)?,
        },
        added_at: r.get(10)?,
        updated_at: r.get(11)?,
    })
}

fn check(item: &LibraryItem) -> Result<(), DbError> {
    if item.quantity == 0 {
        return Err(DbError::Invalid(
            "A library line needs at least one copy.".to_owned(),
        ));
    }
    if item.oracle_id.trim().is_empty() || item.language.trim().is_empty() {
        return Err(DbError::Invalid(
            "A library line needs a card and a language.".to_owned(),
        ));
    }
    Ok(())
}

impl UserDb {
    /// Every library line, by card name then details.
    pub fn library(&self) -> Result<Vec<LibraryRow>, DbError> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM library_items
             ORDER BY name COLLATE NOCASE, kind, finish, language, printing_id, condition"
        ))?;
        let rows = stmt.query_map([], read_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// One line by id.
    pub fn library_row(&self, id: i64) -> Result<LibraryRow, DbError> {
        self.conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM library_items WHERE id = ?1"),
                [id],
                read_row,
            )
            .optional()?
            .ok_or(DbError::NotFound("library line"))
    }

    fn library_line(&self, id: &ItemIdentity) -> Result<Option<LibraryItem>, DbError> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM library_items WHERE {MATCH}"),
                params![
                    id.oracle_id,
                    id.printing_id,
                    id.kind.as_str(),
                    id.finish.as_str(),
                    id.language,
                    id.condition.map(Condition::as_str)
                ],
                read_row,
            )
            .optional()?
            .map(|r| r.item))
    }

    /// Copies owned per card, real and proxy (LIB-04).
    pub fn library_holdings(&self) -> Result<Holdings, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT oracle_id,
                    SUM(CASE kind WHEN 'real' THEN quantity ELSE 0 END),
                    SUM(CASE kind WHEN 'proxy' THEN quantity ELSE 0 END)
             FROM library_items GROUP BY oracle_id",
        )?;
        let rows = stmt.query_map([], |r| {
            let real: i64 = r.get(1)?;
            let proxy: i64 = r.get(2)?;
            Ok((
                r.get::<_, String>(0)?,
                Owned {
                    real: u32::try_from(real).unwrap_or(u32::MAX),
                    proxy: u32::try_from(proxy).unwrap_or(u32::MAX),
                },
            ))
        })?;
        Ok(Holdings::from_counts(rows.collect::<Result<Vec<_>, _>>()?))
    }

    /// Adds copies. A line that matches an existing one adds to its quantity;
    /// a non-empty note replaces the old one.
    pub fn add_to_library(&mut self, items: &[LibraryItem]) -> Result<LibraryChange, DbError> {
        // Merge the request first, so repeated identities add up.
        let mut merged: Vec<LibraryItem> = Vec::new();
        let mut at: HashMap<ItemIdentity, usize> = HashMap::new();
        for item in items {
            check(item)?;
            match at.get(&item.identity()) {
                Some(&i) => {
                    let m = &mut merged[i];
                    m.quantity = m.quantity.saturating_add(item.quantity);
                    if !item.note.is_empty() {
                        m.note.clone_from(&item.note);
                    }
                }
                None => {
                    at.insert(item.identity(), merged.len());
                    merged.push(item.clone());
                }
            }
        }
        let mut change = LibraryChange::default();
        for item in merged {
            let mut after = item.clone();
            if let Some(old) = self.library_line(&item.identity())? {
                after.quantity = old.quantity.saturating_add(item.quantity);
                if after.note.is_empty() {
                    after.note.clone_from(&old.note);
                }
                after.name.clone_from(&old.name);
                change.before.push(old);
            }
            change.after.push(after);
        }
        self.apply_library(&change)?;
        Ok(change)
    }

    /// Replaces a line with new details. If the new details match another
    /// line, the two merge.
    pub fn update_library_row(
        &mut self,
        id: i64,
        item: &LibraryItem,
    ) -> Result<LibraryChange, DbError> {
        check(item)?;
        let old = self.library_row(id)?.item;
        let mut change = LibraryChange {
            before: vec![old.clone()],
            after: Vec::new(),
        };
        let mut after = item.clone();
        if item.identity() != old.identity()
            && let Some(other) = self.library_line(&item.identity())?
        {
            after.quantity = other.quantity.saturating_add(item.quantity);
            if after.note.is_empty() {
                after.note.clone_from(&other.note);
            }
            change.before.push(other);
        }
        change.after.push(after);
        self.apply_library(&change)?;
        Ok(change)
    }

    /// Removes lines by id.
    pub fn remove_library_rows(&mut self, ids: &[i64]) -> Result<LibraryChange, DbError> {
        let mut change = LibraryChange::default();
        for &id in ids {
            change.before.push(self.library_row(id)?.item);
        }
        self.apply_library(&change)?;
        Ok(change)
    }

    /// Makes the library match `change.after` for every line the change
    /// touches. Used for every edit, and with [`LibraryChange::inverse`] to
    /// undo one. Runs in one transaction.
    pub fn apply_library(&mut self, change: &LibraryChange) -> Result<(), DbError> {
        let tx = self.conn.transaction()?;
        {
            // Keep when each line was first added, if it existed before.
            let mut added: HashMap<ItemIdentity, String> = HashMap::new();
            let mut when =
                tx.prepare(&format!("SELECT added_at FROM library_items WHERE {MATCH}"))?;
            for item in change.before.iter().chain(&change.after) {
                let id = item.identity();
                let at: Option<String> = when
                    .query_row(
                        params![
                            id.oracle_id,
                            id.printing_id,
                            id.kind.as_str(),
                            id.finish.as_str(),
                            id.language,
                            id.condition.map(Condition::as_str)
                        ],
                        |r| r.get(0),
                    )
                    .optional()?;
                if let Some(at) = at {
                    added.insert(id, at);
                }
            }
            let mut del = tx.prepare(&format!("DELETE FROM library_items WHERE {MATCH}"))?;
            for item in change.before.iter().chain(&change.after) {
                let id = item.identity();
                del.execute(params![
                    id.oracle_id,
                    id.printing_id,
                    id.kind.as_str(),
                    id.finish.as_str(),
                    id.language,
                    id.condition.map(Condition::as_str)
                ])?;
            }
            let mut ins = tx.prepare(&format!(
                "INSERT INTO library_items (oracle_id, name, printing_id, kind, finish, language,
                     condition, quantity, note, added_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, IFNULL(?10, {NOW}), {NOW})"
            ))?;
            for item in &change.after {
                check(item)?;
                ins.execute(params![
                    item.oracle_id,
                    item.name,
                    item.printing_id,
                    item.kind.as_str(),
                    item.finish.as_str(),
                    item.language,
                    item.condition.map(Condition::as_str),
                    i64::from(item.quantity),
                    item.note,
                    added.get(&item.identity()),
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Total copies in the library, real and proxy.
    pub fn library_copies(&self) -> Result<Owned, DbError> {
        let (real, proxy): (i64, i64) = self.conn.query_row(
            "SELECT IFNULL(SUM(CASE kind WHEN 'real' THEN quantity END), 0),
                    IFNULL(SUM(CASE kind WHEN 'proxy' THEN quantity END), 0)
             FROM library_items",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(Owned {
            real: u32::try_from(real).unwrap_or(u32::MAX),
            proxy: u32::try_from(proxy).unwrap_or(u32::MAX),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bolt(q: u32) -> LibraryItem {
        LibraryItem::new("bolt-id", "Lightning Bolt", q)
    }

    fn quantities(db: &UserDb) -> Vec<(String, u32)> {
        db.library()
            .unwrap()
            .into_iter()
            .map(|r| {
                (
                    format!(
                        "{} {} {} {}",
                        r.item.name,
                        r.item.kind.as_str(),
                        r.item.finish.as_str(),
                        r.item.printing_id.as_deref().unwrap_or("any")
                    ),
                    r.item.quantity,
                )
            })
            .collect()
    }

    #[test]
    fn adding_the_same_line_adds_up() {
        let mut db = UserDb::open_in_memory().unwrap();
        db.add_to_library(&[bolt(2), bolt(1)]).unwrap();
        let change = db.add_to_library(&[bolt(1)]).unwrap();
        assert_eq!(change.before[0].quantity, 3);
        assert_eq!(change.after[0].quantity, 4);
        assert_eq!(
            quantities(&db),
            vec![("Lightning Bolt real nonfoil any".into(), 4)]
        );
    }

    #[test]
    fn any_printing_lines_are_one_line() {
        // NULL printing must not make two rows look different.
        let mut db = UserDb::open_in_memory().unwrap();
        db.add_to_library(&[bolt(1)]).unwrap();
        db.add_to_library(&[bolt(1)]).unwrap();
        assert_eq!(db.library().unwrap().len(), 1);
    }

    #[test]
    fn different_details_are_different_lines() {
        let mut db = UserDb::open_in_memory().unwrap();
        let mut foil = bolt(1);
        foil.finish = Finish::Foil;
        let mut proxy = bolt(2);
        proxy.kind = CopyKind::Proxy;
        let mut printed = bolt(1);
        printed.printing_id = Some("p1".into());
        let mut graded = bolt(1);
        graded.condition = Some(Condition::LP);
        db.add_to_library(&[bolt(1), foil, proxy, printed, graded])
            .unwrap();
        assert_eq!(db.library().unwrap().len(), 5);
        let h = db.library_holdings().unwrap();
        assert_eq!(h.get("bolt-id"), Owned { real: 4, proxy: 2 });
        assert_eq!(db.library_copies().unwrap(), Owned { real: 4, proxy: 2 });
    }

    #[test]
    fn undo_and_redo_restore_lines() {
        let mut db = UserDb::open_in_memory().unwrap();
        db.add_to_library(&[bolt(2)]).unwrap();
        let change = db.add_to_library(&[bolt(1)]).unwrap();
        db.apply_library(&change.inverse()).unwrap();
        assert_eq!(quantities(&db)[0].1, 2);
        db.apply_library(&change).unwrap();
        assert_eq!(quantities(&db)[0].1, 3);

        let id = db.library().unwrap()[0].id;
        let removed = db.remove_library_rows(&[id]).unwrap();
        assert!(db.library().unwrap().is_empty());
        db.apply_library(&removed.inverse()).unwrap();
        assert_eq!(quantities(&db)[0].1, 3);
    }

    #[test]
    fn editing_into_an_existing_line_merges() {
        let mut db = UserDb::open_in_memory().unwrap();
        let mut foil = bolt(1);
        foil.finish = Finish::Foil;
        db.add_to_library(&[bolt(2), foil.clone()]).unwrap();
        let foil_id = db
            .library()
            .unwrap()
            .into_iter()
            .find(|r| r.item.finish == Finish::Foil)
            .unwrap()
            .id;
        let mut now_nonfoil = foil;
        now_nonfoil.finish = Finish::Nonfoil;
        let change = db.update_library_row(foil_id, &now_nonfoil).unwrap();
        assert_eq!(
            quantities(&db),
            vec![("Lightning Bolt real nonfoil any".into(), 3)]
        );
        db.apply_library(&change.inverse()).unwrap();
        assert_eq!(db.library().unwrap().len(), 2);
    }

    #[test]
    fn notes_and_quantity_edit_in_place() {
        let mut db = UserDb::open_in_memory().unwrap();
        db.add_to_library(&[bolt(1)]).unwrap();
        let row = db.library().unwrap().remove(0);
        let mut item = row.item.clone();
        item.quantity = 5;
        item.note = "red binder".into();
        db.update_library_row(row.id, &item).unwrap();
        let after = db.library().unwrap().remove(0).item;
        assert_eq!((after.quantity, after.note.as_str()), (5, "red binder"));
    }

    #[test]
    fn zero_copies_is_refused() {
        let mut db = UserDb::open_in_memory().unwrap();
        assert!(matches!(
            db.add_to_library(&[bolt(0)]),
            Err(DbError::Invalid(_))
        ));
        assert!(db.library().unwrap().is_empty());
    }

    #[test]
    fn missing_row_is_not_found() {
        let mut db = UserDb::open_in_memory().unwrap();
        assert!(matches!(
            db.remove_library_rows(&[42]),
            Err(DbError::NotFound(_))
        ));
    }
}
