//! Deck edits with exact inverses, and per-deck undo/redo (DECK-10).

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use super::{Deck, DeckFormat, Entry, Zone};

/// An entry as it was, at its position in the deck (for undo).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PlacedEntry {
    pub position: u32,
    pub entry: Entry,
}

/// Identifies an entry: one card in one zone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct EntryKey {
    pub zone: Zone,
    pub oracle_id: String,
}

/// One change to a deck.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DeckEdit {
    /// Adds copies, creating the entry at the end of the deck if needed.
    Add {
        zone: Zone,
        oracle_id: String,
        name: String,
        count: u32,
        /// Used only when the entry is created.
        printing_id: Option<String>,
    },
    /// Removes copies; the entry goes when none are left.
    Remove {
        zone: Zone,
        oracle_id: String,
        count: u32,
    },
    /// Sets the count; zero removes the entry.
    SetQuantity {
        zone: Zone,
        oracle_id: String,
        quantity: u32,
    },
    /// Moves copies to another zone, merging with an entry already there.
    Move {
        from: Zone,
        to: Zone,
        oracle_id: String,
        count: u32,
    },
    SetPrinting {
        zone: Zone,
        oracle_id: String,
        printing_id: Option<String>,
    },
    SetNote {
        zone: Zone,
        oracle_id: String,
        note: String,
    },
    SetTags {
        zone: Zone,
        oracle_id: String,
        tags: Vec<String>,
    },
    Rename {
        name: String,
    },
    SetFormat {
        format: DeckFormat,
    },
    SetDescription {
        description: String,
    },
    /// Several edits undone and redone as one.
    Batch {
        edits: Vec<DeckEdit>,
    },
    /// Removes the entries with these keys, then puts these entries back at
    /// their positions. The inverse of every entry edit.
    Restore {
        remove: Vec<EntryKey>,
        insert: Vec<PlacedEntry>,
    },
}

/// Why an edit can't be applied.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EditError {
    #[error("that card isn't in the deck")]
    NoSuchEntry,
    #[error("a deck needs a name")]
    EmptyName,
    #[error("nothing to undo")]
    NothingToUndo,
    #[error("nothing to redo")]
    NothingToRedo,
}

fn key(zone: Zone, oracle_id: &str) -> EntryKey {
    EntryKey {
        zone,
        oracle_id: oracle_id.to_owned(),
    }
}

impl DeckEdit {
    /// The entries this edit may change.
    fn touched(&self) -> Vec<EntryKey> {
        match self {
            DeckEdit::Add {
                zone, oracle_id, ..
            }
            | DeckEdit::Remove {
                zone, oracle_id, ..
            }
            | DeckEdit::SetQuantity {
                zone, oracle_id, ..
            }
            | DeckEdit::SetPrinting {
                zone, oracle_id, ..
            }
            | DeckEdit::SetNote {
                zone, oracle_id, ..
            }
            | DeckEdit::SetTags {
                zone, oracle_id, ..
            } => vec![key(*zone, oracle_id)],
            DeckEdit::Move {
                from,
                to,
                oracle_id,
                ..
            } => vec![key(*from, oracle_id), key(*to, oracle_id)],
            DeckEdit::Restore { remove, insert } => {
                let mut keys = remove.clone();
                for p in insert {
                    let k = key(p.entry.zone, &p.entry.oracle_id);
                    if !keys.contains(&k) {
                        keys.push(k);
                    }
                }
                keys
            }
            DeckEdit::Rename { .. }
            | DeckEdit::SetFormat { .. }
            | DeckEdit::SetDescription { .. }
            | DeckEdit::Batch { .. } => Vec::new(),
        }
    }
}

fn position(deck: &Deck, zone: Zone, oracle_id: &str) -> Option<usize> {
    deck.entries
        .iter()
        .position(|e| e.zone == zone && e.oracle_id == oracle_id)
}

fn entry_mut<'a>(
    deck: &'a mut Deck,
    zone: Zone,
    oracle_id: &str,
) -> Result<&'a mut Entry, EditError> {
    deck.entries
        .iter_mut()
        .find(|e| e.zone == zone && e.oracle_id == oracle_id)
        .ok_or(EditError::NoSuchEntry)
}

fn remove_entry(deck: &mut Deck, zone: Zone, oracle_id: &str) -> Option<Entry> {
    position(deck, zone, oracle_id).map(|i| deck.entries.remove(i))
}

fn clean_tags(tags: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in tags {
        let t = t.trim();
        if !t.is_empty() && !out.iter().any(|x| x.eq_ignore_ascii_case(t)) {
            out.push(t.to_owned());
        }
    }
    out
}

fn set_quantity(
    deck: &mut Deck,
    zone: Zone,
    oracle_id: &str,
    quantity: u32,
) -> Result<(), EditError> {
    if quantity == 0 {
        remove_entry(deck, zone, oracle_id).ok_or(EditError::NoSuchEntry)?;
    } else {
        entry_mut(deck, zone, oracle_id)?.quantity = quantity;
    }
    Ok(())
}

/// Applies an edit to `deck` and returns the edit that undoes it. On error the
/// deck is unchanged.
pub fn apply(deck: &mut Deck, edit: &DeckEdit) -> Result<DeckEdit, EditError> {
    let mut work = deck.clone();
    let inverse = apply_in_place(&mut work, edit)?;
    *deck = work;
    Ok(inverse)
}

fn apply_in_place(deck: &mut Deck, edit: &DeckEdit) -> Result<DeckEdit, EditError> {
    let touched = edit.touched();
    let before: Vec<PlacedEntry> = touched
        .iter()
        .filter_map(|k| {
            let i = position(deck, k.zone, &k.oracle_id)?;
            let entry = deck.entries.get(i)?.clone();
            Some(PlacedEntry {
                position: u32::try_from(i).unwrap_or(u32::MAX),
                entry,
            })
        })
        .collect();
    let entry_inverse = DeckEdit::Restore {
        remove: touched.clone(),
        insert: before,
    };

    match edit {
        DeckEdit::Add {
            zone,
            oracle_id,
            name,
            count,
            printing_id,
        } => {
            if let Ok(e) = entry_mut(deck, *zone, oracle_id) {
                e.quantity = e.quantity.saturating_add(*count);
            } else if *count > 0 {
                let mut e = Entry::new(*zone, oracle_id, name, *count);
                e.printing_id.clone_from(printing_id);
                deck.entries.push(e);
            }
        }
        DeckEdit::Remove {
            zone,
            oracle_id,
            count,
        } => {
            let q = entry_mut(deck, *zone, oracle_id)?.quantity;
            set_quantity(deck, *zone, oracle_id, q.saturating_sub(*count))?;
        }
        DeckEdit::SetQuantity {
            zone,
            oracle_id,
            quantity,
        } => set_quantity(deck, *zone, oracle_id, *quantity)?,
        DeckEdit::Move {
            from,
            to,
            oracle_id,
            count,
        } => {
            if from == to {
                return Ok(entry_inverse);
            }
            let source = entry_mut(deck, *from, oracle_id)?;
            let moved = (*count).min(source.quantity);
            let template = source.clone();
            set_quantity(deck, *from, oracle_id, template.quantity - moved)?;
            if moved > 0 {
                if let Ok(e) = entry_mut(deck, *to, oracle_id) {
                    e.quantity = e.quantity.saturating_add(moved);
                } else {
                    deck.entries.push(Entry {
                        zone: *to,
                        quantity: moved,
                        ..template
                    });
                }
            }
        }
        DeckEdit::SetPrinting {
            zone,
            oracle_id,
            printing_id,
        } => entry_mut(deck, *zone, oracle_id)?
            .printing_id
            .clone_from(printing_id),
        DeckEdit::SetNote {
            zone,
            oracle_id,
            note,
        } => note
            .trim()
            .clone_into(&mut entry_mut(deck, *zone, oracle_id)?.note),
        DeckEdit::SetTags {
            zone,
            oracle_id,
            tags,
        } => entry_mut(deck, *zone, oracle_id)?.tags = clean_tags(tags),
        DeckEdit::Rename { name } => {
            let name = name.trim();
            if name.is_empty() {
                return Err(EditError::EmptyName);
            }
            let old = std::mem::replace(&mut deck.name, name.to_owned());
            return Ok(DeckEdit::Rename { name: old });
        }
        DeckEdit::SetFormat { format } => {
            let old = std::mem::replace(&mut deck.format, *format);
            return Ok(DeckEdit::SetFormat { format: old });
        }
        DeckEdit::SetDescription { description } => {
            let old = std::mem::replace(&mut deck.description, description.clone());
            return Ok(DeckEdit::SetDescription { description: old });
        }
        DeckEdit::Batch { edits } => {
            let mut inverses = Vec::with_capacity(edits.len());
            for e in edits {
                inverses.push(apply_in_place(deck, e)?);
            }
            inverses.reverse();
            return Ok(DeckEdit::Batch { edits: inverses });
        }
        DeckEdit::Restore { remove, insert } => {
            for k in remove {
                remove_entry(deck, k.zone, &k.oracle_id);
            }
            for p in insert {
                remove_entry(deck, p.entry.zone, &p.entry.oracle_id);
            }
            let mut sorted: Vec<&PlacedEntry> = insert.iter().collect();
            sorted.sort_by_key(|p| p.position);
            for p in sorted {
                let at = usize::try_from(p.position)
                    .unwrap_or(usize::MAX)
                    .min(deck.entries.len());
                deck.entries.insert(at, p.entry.clone());
            }
        }
    }
    Ok(entry_inverse)
}

/// Undo/redo stacks for one deck (DECK-10). Held in memory for the session.
#[derive(Debug, Default)]
pub struct History {
    undo: VecDeque<DeckEdit>,
    redo: Vec<DeckEdit>,
}

impl History {
    /// Most undo steps kept per deck.
    pub const CAP: usize = 500;

    /// Applies an edit and records its inverse; clears the redo stack.
    pub fn apply(&mut self, deck: &mut Deck, edit: &DeckEdit) -> Result<(), EditError> {
        let inverse = apply(deck, edit)?;
        if self.undo.len() == Self::CAP {
            self.undo.pop_front();
        }
        self.undo.push_back(inverse);
        self.redo.clear();
        Ok(())
    }

    /// Undoes the last edit.
    pub fn undo(&mut self, deck: &mut Deck) -> Result<(), EditError> {
        let inverse = self.undo.pop_back().ok_or(EditError::NothingToUndo)?;
        match apply(deck, &inverse) {
            Ok(redo) => {
                self.redo.push(redo);
                Ok(())
            }
            Err(err) => {
                self.undo.push_back(inverse);
                Err(err)
            }
        }
    }

    /// Redoes the last undone edit.
    pub fn redo(&mut self, deck: &mut Deck) -> Result<(), EditError> {
        let edit = self.redo.pop().ok_or(EditError::NothingToRedo)?;
        match apply(deck, &edit) {
            Ok(inverse) => {
                self.undo.push_back(inverse);
                Ok(())
            }
            Err(err) => {
                self.redo.push(edit);
                Err(err)
            }
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(zone: Zone, id: &str, count: u32) -> DeckEdit {
        DeckEdit::Add {
            zone,
            oracle_id: id.into(),
            name: id.to_uppercase(),
            count,
            printing_id: None,
        }
    }

    fn sample() -> Deck {
        let mut deck = Deck::new("Elves", DeckFormat::Commander);
        for (z, id, n) in [
            (Zone::Commander, "lathril", 1),
            (Zone::Main, "llanowar", 1),
            (Zone::Main, "forest", 30),
            (Zone::Sideboard, "bolt", 2),
        ] {
            apply(&mut deck, &add(z, id, n)).unwrap();
        }
        deck.entries[1].note = "best elf".into();
        deck.entries[1].tags = vec!["Ramp".into()];
        deck
    }

    #[test]
    fn add_merges_and_remove_drops_empty_entries() {
        let mut deck = sample();
        apply(&mut deck, &add(Zone::Main, "forest", 2)).unwrap();
        assert_eq!(deck.entry(Zone::Main, "forest").unwrap().quantity, 32);
        let remove = DeckEdit::Remove {
            zone: Zone::Main,
            oracle_id: "llanowar".into(),
            count: 5,
        };
        apply(&mut deck, &remove).unwrap();
        assert!(deck.entry(Zone::Main, "llanowar").is_none());
        assert_eq!(apply(&mut deck, &remove), Err(EditError::NoSuchEntry));
    }

    #[test]
    fn move_keeps_note_and_tags_and_merges() {
        let mut deck = sample();
        let mv = DeckEdit::Move {
            from: Zone::Main,
            to: Zone::Maybeboard,
            oracle_id: "llanowar".into(),
            count: 1,
        };
        apply(&mut deck, &mv).unwrap();
        let moved = deck.entry(Zone::Maybeboard, "llanowar").unwrap();
        assert_eq!(moved.note, "best elf");
        assert_eq!(moved.tags, vec!["Ramp".to_owned()]);
        assert!(deck.entry(Zone::Main, "llanowar").is_none());
    }

    #[test]
    fn tags_are_trimmed_and_deduplicated() {
        let mut deck = sample();
        apply(
            &mut deck,
            &DeckEdit::SetTags {
                zone: Zone::Main,
                oracle_id: "forest".into(),
                tags: vec![" Land ".into(), "land".into(), String::new(), "Mana".into()],
            },
        )
        .unwrap();
        assert_eq!(
            deck.entry(Zone::Main, "forest").unwrap().tags,
            vec!["Land", "Mana"]
        );
    }

    #[test]
    fn rename_rejects_empty_names() {
        let mut deck = sample();
        assert_eq!(
            apply(&mut deck, &DeckEdit::Rename { name: "  ".into() }),
            Err(EditError::EmptyName)
        );
        assert_eq!(deck.name, "Elves");
    }

    /// Every edit, then every undo, gives back the original deck exactly;
    /// redoing everything gives back the edited deck.
    #[test]
    fn undo_and_redo_restore_exactly() {
        let original = sample();
        let edits = vec![
            add(Zone::Main, "elvish mystic", 1),
            add(Zone::Main, "forest", 3),
            DeckEdit::Remove {
                zone: Zone::Main,
                oracle_id: "llanowar".into(),
                count: 1,
            },
            DeckEdit::Move {
                from: Zone::Sideboard,
                to: Zone::Main,
                oracle_id: "bolt".into(),
                count: 1,
            },
            DeckEdit::Move {
                from: Zone::Sideboard,
                to: Zone::Main,
                oracle_id: "bolt".into(),
                count: 9,
            },
            DeckEdit::SetQuantity {
                zone: Zone::Main,
                oracle_id: "forest".into(),
                quantity: 0,
            },
            DeckEdit::SetPrinting {
                zone: Zone::Commander,
                oracle_id: "lathril".into(),
                printing_id: Some("abc".into()),
            },
            DeckEdit::SetNote {
                zone: Zone::Commander,
                oracle_id: "lathril".into(),
                note: "the boss".into(),
            },
            DeckEdit::Rename {
                name: "Elf Ball".into(),
            },
            DeckEdit::SetFormat {
                format: DeckFormat::Brawl,
            },
            DeckEdit::SetDescription {
                description: "# Elves".into(),
            },
            DeckEdit::Batch {
                edits: vec![
                    add(Zone::Main, "a", 1),
                    add(Zone::Main, "b", 1),
                    DeckEdit::Remove {
                        zone: Zone::Main,
                        oracle_id: "a".into(),
                        count: 1,
                    },
                ],
            },
        ];
        let mut deck = original.clone();
        let mut history = History::default();
        for e in &edits {
            history.apply(&mut deck, e).unwrap();
        }
        let edited = deck.clone();
        assert_ne!(edited, original);
        while history.can_undo() {
            history.undo(&mut deck).unwrap();
        }
        assert_eq!(deck, original);
        assert_eq!(history.undo(&mut deck), Err(EditError::NothingToUndo));
        while history.can_redo() {
            history.redo(&mut deck).unwrap();
        }
        assert_eq!(deck, edited);
    }

    #[test]
    fn a_failed_batch_changes_nothing() {
        let mut deck = sample();
        let before = deck.clone();
        let bad = DeckEdit::Batch {
            edits: vec![
                add(Zone::Main, "x", 1),
                DeckEdit::SetNote {
                    zone: Zone::Main,
                    oracle_id: "missing".into(),
                    note: String::new(),
                },
            ],
        };
        assert!(apply(&mut deck, &bad).is_err());
        assert_eq!(deck, before);
    }

    #[test]
    fn history_is_capped_and_new_edits_clear_redo() {
        let mut deck = sample();
        let mut h = History::default();
        for i in 0..(History::CAP + 10) {
            h.apply(&mut deck, &add(Zone::Main, &i.to_string(), 1))
                .unwrap();
        }
        assert_eq!(h.undo.len(), History::CAP);
        h.undo(&mut deck).unwrap();
        assert!(h.can_redo());
        h.apply(&mut deck, &add(Zone::Main, "z", 1)).unwrap();
        assert!(!h.can_redo());
    }
}
