//! Deck list import and export commands (IO-01..09). All parsing, matching
//! and writing is in `grimoire-formats`; this module passes text in and out,
//! keeps an import between preview and save, and runs the system file
//! dialogs from Rust so the webview needs no file or dialog permissions.

use std::collections::HashMap;
use std::sync::Mutex;

use grimoire_core::deck::{Deck, DeckFormat, Zone};
use grimoire_core::library::{CopyKind, LibraryItem};
use grimoire_db::CardDb;
use grimoire_formats::{
    Candidate, CsvField, ListFormat, MatchKind, NameIndex, ResolvedList, Resolver, csv_headers,
    guess_columns,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

use crate::collection::{self, CollectionHistory};
use crate::decks::{
    OpenDecks, edit_error, id_out, lock_err, refresh_pins, with_deck, with_user_db,
};
use crate::error::{AppError, CmdResult};
use crate::state::AppState;

/// The largest list or file accepted for import.
const MAX_IMPORT_BYTES: usize = 5 * 1024 * 1024;

/// Imports waiting for review, and the name index for the current card data.
#[derive(Default)]
pub struct Imports(Mutex<ImportsInner>);

#[derive(Default)]
struct ImportsInner {
    next: u32,
    pending: Vec<(u32, ResolvedList)>,
    /// Keyed by the card data's publication time, so an update reloads it.
    index: Option<(String, NameIndex)>,
}

// ---------- IPC types ----------

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct ListFormatInfo {
    pub id: String,
    pub label: String,
    pub can_write: bool,
    pub extension: String,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct CsvFieldInfo {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, Copy, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum MatchHow {
    Exact,
    Loose,
    ById,
    Fuzzy,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct CandidateView {
    pub oracle_id: String,
    pub name: String,
    pub score: u8,
}

impl From<Candidate> for CandidateView {
    fn from(c: Candidate) -> Self {
        CandidateView {
            oracle_id: c.oracle_id,
            name: c.name,
            score: c.score,
        }
    }
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct ImportLineView {
    /// Position in the preview, used for choices.
    pub index: u32,
    pub line_no: u32,
    pub text: String,
    pub count: u32,
    pub zone: Zone,
    /// The name as the list wrote it.
    pub typed: String,
    pub found: Option<CandidateView>,
    pub how: Option<MatchHow>,
    pub printing_ignored: bool,
    pub needs_review: bool,
    pub candidates: Vec<CandidateView>,
    pub tags: Vec<String>,
    pub has_note: bool,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct IssueView {
    pub line_no: u32,
    pub text: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct CsvColumns {
    pub headers: Vec<String>,
    /// A `CsvFieldInfo` id per header.
    pub columns: Vec<String>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct ImportPreview {
    pub token: u32,
    pub format: String,
    pub format_label: String,
    /// The deck name the list gives, or a suggestion.
    pub name: String,
    pub deck_format: DeckFormat,
    pub deck_format_guessed: bool,
    pub commanders_guessed: bool,
    pub sideboard_guessed: bool,
    pub lines: Vec<ImportLineView>,
    pub issues: Vec<IssueView>,
    pub csv: Option<CsvColumns>,
    /// Cards (copies) that will be imported as things stand.
    pub cards: u32,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct ImportFile {
    pub name: String,
    pub text: String,
}

#[derive(Debug, Clone, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ImportChoice {
    Skip {
        index: u32,
    },
    Card {
        index: u32,
        oracle_id: String,
        name: String,
    },
}

#[derive(Debug, Clone, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ImportTarget {
    /// A new deck.
    New {
        name: String,
        format: DeckFormat,
        folder_id: Option<u32>,
    },
    /// Added to an existing deck as one undo step.
    Into { deck_id: u32 },
    /// Added to the library as one undo step (LIB-03).
    Library { copies: CopyKind },
}

// ---------- helpers ----------

fn no_card_data() -> AppError {
    AppError::new(
        "Card data is not installed yet, so lists can't be matched to cards.",
        anyhow::anyhow!("no card database"),
    )
}

fn data_key(db: &CardDb) -> String {
    db.provenance()
        .ok()
        .flatten()
        .map(|p| p.updated_at.to_string())
        .unwrap_or_default()
}

/// Runs `f` with a resolver that reuses the cached name index.
fn with_resolver<T>(
    state: &AppState,
    imports: &Imports,
    f: impl FnOnce(&mut Resolver<'_>) -> CmdResult<T>,
) -> CmdResult<T> {
    let card_db = state.card_db.lock().map_err(|_| lock_err())?;
    let db = card_db.as_ref().ok_or_else(no_card_data)?;
    let key = data_key(db);
    let cached = {
        let mut inner = imports.0.lock().map_err(|_| lock_err())?;
        inner
            .index
            .take()
            .filter(|(k, _)| *k == key)
            .map(|(_, ix)| ix)
    };
    let mut resolver = Resolver::with_index(db, cached);
    let out = f(&mut resolver);
    if let Some(ix) = resolver.into_index() {
        let mut inner = imports.0.lock().map_err(|_| lock_err())?;
        inner.index = Some((key, ix));
    }
    out
}

fn how(kind: MatchKind) -> MatchHow {
    match kind {
        MatchKind::Exact => MatchHow::Exact,
        MatchKind::Loose => MatchHow::Loose,
        MatchKind::ById => MatchHow::ById,
        MatchKind::Fuzzy => MatchHow::Fuzzy,
    }
}

fn u32_of(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn preview_of(
    token: u32,
    list: &ResolvedList,
    fallback_name: &str,
    csv: Option<CsvColumns>,
) -> ImportPreview {
    let lines: Vec<ImportLineView> = list
        .lines
        .iter()
        .enumerate()
        .map(|(i, l)| ImportLineView {
            index: u32_of(i),
            line_no: u32_of(l.line.line_no),
            text: l.line.text.clone(),
            count: l.line.count,
            zone: l.zone,
            typed: l.line.name.clone(),
            found: l.found.as_ref().map(|m| CandidateView {
                oracle_id: m.oracle_id.clone(),
                name: m.name.clone(),
                score: m.score,
            }),
            how: l.found.as_ref().map(|m| how(m.how)),
            printing_ignored: l.printing_ignored,
            needs_review: l.needs_review(),
            candidates: l.candidates.iter().cloned().map(Into::into).collect(),
            tags: l.line.tags.clone(),
            has_note: !l.line.note.trim().is_empty(),
        })
        .collect();
    let cards = list
        .lines
        .iter()
        .filter(|l| l.found.is_some())
        .map(|l| l.line.count)
        .sum();
    ImportPreview {
        token,
        format: list.format.as_str().to_owned(),
        format_label: list.format.label().to_owned(),
        name: list
            .name
            .clone()
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| fallback_name.to_owned()),
        deck_format: list.deck_format,
        deck_format_guessed: list.deck_format_guessed,
        commanders_guessed: list.commanders_guessed,
        sideboard_guessed: list.sideboard_guessed,
        lines,
        issues: list
            .issues
            .iter()
            .map(|i| IssueView {
                line_no: u32_of(i.line_no),
                text: i.text.clone(),
                message: i.message.clone(),
            })
            .collect(),
        csv,
        cards,
    }
}

/// The deck as it is now: the open copy if there is one, else the saved one.
fn current_deck(state: &AppState, open: &OpenDecks, id: u32) -> CmdResult<Deck> {
    if let Some(d) = open.0.lock().map_err(|_| lock_err())?.get(&i64::from(id)) {
        return Ok(d.deck.clone());
    }
    with_user_db(state, "The deck could not be loaded.", |db| {
        db.load_deck(i64::from(id))
    })
    .map(|s| s.deck)
}

fn list_format(id: &str) -> CmdResult<ListFormat> {
    ListFormat::parse(id).ok_or_else(|| {
        AppError::new(
            "That list format isn't supported.",
            anyhow::anyhow!("unknown list format {id}"),
        )
    })
}

fn export_text(
    state: &AppState,
    open: &OpenDecks,
    id: u32,
    format: ListFormat,
) -> CmdResult<String> {
    let deck = current_deck(state, open, id)?;
    let card_db = state.card_db.lock().map_err(|_| lock_err())?;
    let db = card_db.as_ref().ok_or_else(no_card_data)?;
    let card_data = db
        .provenance()
        .ok()
        .flatten()
        .map(|p| p.updated_at.date().to_string());
    let now = time::OffsetDateTime::now_utc()
        .replace_nanosecond(0)
        .ok()
        .and_then(|t| {
            t.format(&time::format_description::well_known::Rfc3339)
                .ok()
        })
        .unwrap_or_default();
    let export = grimoire_formats::prepare_export(db, &deck, card_data, now)
        .map_err(|e| AppError::new("The deck could not be exported.", e))?;
    grimoire_formats::write_list(&export, format).ok_or_else(|| {
        AppError::new(
            format!("Grimoire can't write {} files yet.", format.label()),
            anyhow::anyhow!("format {format:?} is read-only"),
        )
    })
}

/// A file name without characters that file systems reject.
fn file_name(name: &str, extension: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let clean = clean.trim().trim_matches('.');
    let stem = if clean.is_empty() { "Deck" } else { clean };
    format!("{stem}.{extension}")
}

// ---------- commands ----------

/// Formats Grimoire reads, and which it writes.
#[tauri::command]
pub fn list_formats() -> Vec<ListFormatInfo> {
    ListFormat::ALL
        .into_iter()
        .map(|f| ListFormatInfo {
            id: f.as_str().to_owned(),
            label: f.label().to_owned(),
            can_write: f.can_write(),
            extension: f.extension().to_owned(),
        })
        .collect()
}

/// What a CSV column can hold, for the column mapping on review (IO-06).
#[tauri::command]
pub fn csv_fields() -> Vec<CsvFieldInfo> {
    CsvField::ALL
        .into_iter()
        .map(|f| CsvFieldInfo {
            id: f.as_str().to_owned(),
            label: f.label().to_owned(),
        })
        .collect()
}

/// Whether pasted text looks like a deck list (IO-09).
#[tauri::command]
pub fn looks_like_list(text: String) -> bool {
    text.len() <= MAX_IMPORT_BYTES && grimoire_formats::looks_like_list(&text)
}

/// Reads and matches a list for review; nothing is saved (IO-08). `format`
/// overrides detection; `csv_columns` overrides the guessed CSV columns.
#[tauri::command]
pub fn preview_import(
    state: State<'_, AppState>,
    imports: State<'_, Imports>,
    text: String,
    format: Option<String>,
    csv_columns: Option<Vec<String>>,
    file_name: Option<String>,
) -> CmdResult<ImportPreview> {
    if text.len() > MAX_IMPORT_BYTES {
        return Err(AppError::new(
            "That list is too large to import (over 5 MB).",
            anyhow::anyhow!("import of {} bytes", text.len()),
        ));
    }
    let format = match format {
        Some(f) => list_format(&f)?,
        None => grimoire_formats::detect(&text),
    };
    let columns: Option<Vec<CsvField>> = csv_columns.map(|c| {
        c.iter()
            .map(|id| CsvField::parse(id).unwrap_or(CsvField::Ignore))
            .collect()
    });
    let parsed = grimoire_formats::parse_list(&text, format, columns.as_deref())
        .map_err(|e| AppError::new(e.to_string(), e))?;
    let csv = (format == ListFormat::Csv)
        .then(|| csv_headers(&text).ok())
        .flatten()
        .map(|headers| CsvColumns {
            columns: columns
                .clone()
                .unwrap_or_else(|| guess_columns(&headers))
                .iter()
                .map(|f| f.as_str().to_owned())
                .collect(),
            headers,
        });
    let resolved = with_resolver(&state, &imports, |r| {
        grimoire_formats::resolve_list_with(r, parsed)
            .map_err(|e| AppError::new("The list could not be matched to cards.", e))
    })?;
    tracing::info!(
        format = format.as_str(),
        lines = resolved.lines.len(),
        review = resolved.lines.iter().filter(|l| l.needs_review()).count(),
        issues = resolved.issues.len(),
        "import previewed"
    );
    let fallback = file_name
        .as_deref()
        .and_then(|f| std::path::Path::new(f).file_stem())
        .and_then(|s| s.to_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Imported deck")
        .to_owned();
    let mut inner = imports.0.lock().map_err(|_| lock_err())?;
    inner.next = inner.next.wrapping_add(1);
    let token = inner.next;
    let preview = preview_of(token, &resolved, &fallback, csv);
    inner.pending.push((token, resolved));
    // Keep only the latest few previews.
    let extra = inner.pending.len().saturating_sub(4);
    inner.pending.drain(..extra);
    Ok(preview)
}

/// Cards a typed name might mean (the review screen's card picker).
#[tauri::command]
pub fn card_candidates(
    state: State<'_, AppState>,
    imports: State<'_, Imports>,
    text: String,
) -> CmdResult<Vec<CandidateView>> {
    if text.trim().chars().count() < 2 {
        return Ok(Vec::new());
    }
    with_resolver(&state, &imports, |r| {
        r.candidates(&text, 8)
            .map(|c| c.into_iter().map(Into::into).collect())
            .map_err(|e| AppError::new("Cards could not be looked up.", e))
    })
}

/// Saves a reviewed import as a new deck or into an existing one. Matched
/// lines are kept and unmatched ones skipped unless `choices` say otherwise.
/// Returns the deck's id, or nothing for the library.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn finish_import(
    app: AppHandle,
    state: State<'_, AppState>,
    open: State<'_, OpenDecks>,
    imports: State<'_, Imports>,
    history: State<'_, CollectionHistory>,
    token: u32,
    choices: Vec<ImportChoice>,
    target: ImportTarget,
) -> CmdResult<Option<u32>> {
    let list = {
        let mut inner = imports.0.lock().map_err(|_| lock_err())?;
        let at = inner.pending.iter().position(|(t, _)| *t == token);
        at.map(|i| inner.pending.remove(i).1).ok_or_else(|| {
            AppError::new(
                "This import is no longer available. Paste or open the list again.",
                anyhow::anyhow!("no pending import {token}"),
            )
        })?
    };
    let choices: HashMap<usize, grimoire_formats::LineChoice> = choices
        .into_iter()
        .map(|c| match c {
            ImportChoice::Skip { index } => (index as usize, grimoire_formats::LineChoice::Skip),
            ImportChoice::Card {
                index,
                oracle_id,
                name,
            } => (
                index as usize,
                grimoire_formats::LineChoice::Card { oracle_id, name },
            ),
        })
        .collect();
    let entries = grimoire_formats::build_entries(&list, &choices);
    if entries.is_empty() {
        return Err(AppError::new(
            "There is nothing to import: no line has a card.",
            anyhow::anyhow!("empty import"),
        ));
    }
    let id = match target {
        ImportTarget::New {
            name,
            format,
            folder_id,
        } => with_user_db(&state, "The deck could not be created.", |db| {
            let id = db.create_deck(&name, format, folder_id.map(i64::from))?;
            let deck = grimoire_formats::build_deck(
                &name,
                format,
                list.description.as_deref().unwrap_or(""),
                entries,
            );
            if let Err(err) = db.save_deck(id, &deck) {
                // Don't leave an empty deck behind.
                let _ = db.trash_deck(id).and_then(|()| db.purge_deck(id));
                return Err(err);
            }
            Ok(id_out(id))
        })?,
        ImportTarget::Into { deck_id } => {
            with_deck(&state, &open, deck_id, |d| {
                let edit = grimoire_formats::add_to_deck(&d.deck, &entries);
                d.history.apply(&mut d.deck, &edit).map_err(edit_error)
            })?;
            deck_id
        }
        ImportTarget::Library { copies } => {
            let items: Vec<LibraryItem> = entries
                .iter()
                .map(|e| {
                    let mut item = LibraryItem::new(&e.oracle_id, &e.name, e.quantity);
                    item.kind = copies;
                    item.printing_id.clone_from(&e.printing_id);
                    item
                })
                .collect();
            collection::change(&state, &history, |db| db.add_to_library(&items))?;
            tracing::info!(lines = items.len(), "import added to the library");
            return Ok(None);
        }
    };
    tracing::info!(deck = id, "import saved");
    refresh_pins(&app);
    Ok(Some(id))
}

/// The deck written in a format, for the export preview and the clipboard.
#[tauri::command]
pub fn export_deck(
    state: State<'_, AppState>,
    open: State<'_, OpenDecks>,
    id: u32,
    format: String,
) -> CmdResult<String> {
    export_text(&state, &open, id, list_format(&format)?)
}

/// Asks where to save the deck, then writes it there. `None` when the user
/// cancels; otherwise the file's path.
#[tauri::command]
pub async fn save_export(app: AppHandle, id: u32, format: String) -> CmdResult<Option<String>> {
    let format = list_format(&format)?;
    let (text, name) = {
        let state = app.state::<AppState>();
        let open = app.state::<OpenDecks>();
        let text = export_text(&state, &open, id, format)?;
        let name = current_deck(&state, &open, id)?.name;
        (text, name)
    };
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_title("Export deck")
        .set_file_name(file_name(&name, format.extension()))
        .add_filter(format.label(), &[format.extension()])
        .save_file(move |path| {
            let _ = tx.send(path);
        });
    let Some(path) = rx.await.ok().flatten() else {
        return Ok(None);
    };
    let path = path
        .into_path()
        .map_err(|e| AppError::new("That location can't be saved to.", anyhow::anyhow!("{e}")))?;
    std::fs::write(&path, text).map_err(|e| {
        AppError::new(
            format!("The file could not be saved: {e}."),
            anyhow::Error::new(e),
        )
    })?;
    tracing::info!(
        deck = id,
        format = format.as_str(),
        "deck exported to a file"
    );
    Ok(Some(path.display().to_string()))
}

/// Asks for a deck list file and returns its text (IO-09). `None` when the
/// user cancels.
#[tauri::command]
pub async fn open_import_file(app: AppHandle) -> CmdResult<Option<ImportFile>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_title("Import a deck list")
        .add_filter("Deck lists", &["txt", "dek", "csv", "json", "dck", "cod"])
        .add_filter("All files", &["*"])
        .pick_file(move |path| {
            let _ = tx.send(path);
        });
    let Some(path) = rx.await.ok().flatten() else {
        return Ok(None);
    };
    let path = path
        .into_path()
        .map_err(|e| AppError::new("That file can't be opened.", anyhow::anyhow!("{e}")))?;
    let read_error = |e: std::io::Error| {
        AppError::new(
            format!("The file could not be read: {e}."),
            anyhow::Error::new(e),
        )
    };
    let size = std::fs::metadata(&path).map_err(read_error)?.len();
    if size > MAX_IMPORT_BYTES as u64 {
        return Err(AppError::new(
            "That file is too large to be a deck list (over 5 MB).",
            anyhow::anyhow!("file of {size} bytes"),
        ));
    }
    let bytes = std::fs::read(&path).map_err(read_error)?;
    let text = String::from_utf8(bytes)
        .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(Some(ImportFile { name, text }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_are_safe() {
        assert_eq!(file_name("Bant Partners", "txt"), "Bant Partners.txt");
        assert_eq!(file_name("a/b:c?", "dek"), "a_b_c_.dek");
        assert_eq!(file_name("  ...  ", "json"), "Deck.json");
    }

    #[test]
    fn every_format_is_listed() {
        let formats = list_formats();
        assert_eq!(formats.len(), ListFormat::ALL.len());
        assert!(formats.iter().any(|f| f.id == "archidekt" && !f.can_write));
    }
}
