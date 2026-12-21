//! Library commands (LIB-01..03, LIB-06, LIB-08): the cards the user owns.
//!
//! Called "collection" in code because `list_library` already names the list
//! of decks; the UI calls it the Library. Every change is undoable for the
//! session, like deck edits, and refreshes the search engine's copy of the
//! library so `is:owned` and friends see it at once.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use grimoire_core::library::{
    Condition, CopyKind, Finish, Holdings, LibraryItem, deck_coverage, missing_cards,
};
use grimoire_db::{CardDb, LibraryChange, LibraryRow, UserDb};
use grimoire_formats::collection::{
    CollectionFormat, CollectionRow as FileRow, FileStamp, write_collection,
};
use grimoire_search::{QueryProblem, Searcher};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

use crate::decks::{OpenDecks, db_error, deck_snapshot, id_out, lock_err};
use crate::error::{AppError, CmdResult};
use crate::search::ensure_searcher;
use crate::state::AppState;

/// Undo and redo stacks for library changes, for this session.
#[derive(Default)]
pub struct CollectionHistory(Mutex<Stacks>);

#[derive(Default)]
struct Stacks {
    undo: Vec<LibraryChange>,
    redo: Vec<LibraryChange>,
}

const HISTORY_LIMIT: usize = 200;

/// One library line as the Library screen shows it.
#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct CollectionRow {
    pub id: u32,
    pub item: LibraryItem,
    /// False when the card is missing from the current card data.
    pub known: bool,
    pub mana_cost: Option<String>,
    pub type_line: String,
    /// The printing to show: the line's own, else the card's default one.
    pub shown_printing: Option<String>,
    pub set_code: Option<String>,
    pub collector_number: Option<String>,
    pub image_faces: u8,
    /// Price of one copy in this finish (USD).
    pub price_usd: Option<f64>,
    pub added_at: String,
}

/// The Library screen.
#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct CollectionView {
    /// Lines matching the filter, by name.
    pub rows: Vec<CollectionRow>,
    /// Problems with the filter query; rows are then unfiltered.
    pub problems: Vec<QueryProblem>,
    /// Totals over the whole library, not just the shown rows.
    pub real: u32,
    pub proxy: u32,
    pub cards: u32,
    pub lines: u32,
    /// Value of the real copies (USD); proxies have no value.
    pub real_usd: f64,
    /// Lines without a price, left out of the value.
    pub unpriced: u32,
    /// Date of the card data the prices come from.
    pub prices_as_of: Option<String>,
    pub can_undo: bool,
    pub can_redo: bool,
}

fn user_err(e: grimoire_db::DbError) -> AppError {
    db_error("The library could not be saved.", e)
}

/// Sends the library to the search engine, if it is loaded (LIB-06).
pub fn sync_search(state: &AppState, holdings: &Holdings) {
    let searcher = state.searcher.lock().ok().and_then(|g| g.clone());
    if let Some(s) = searcher {
        s.set_library(owned_map(holdings));
    }
}

fn owned_map(holdings: &Holdings) -> HashMap<String, (u32, u32)> {
    holdings
        .iter()
        .map(|(id, o)| (id.to_owned(), (o.real, o.proxy)))
        .collect()
}

/// Loads the library into a freshly built searcher.
pub fn load_into_searcher(state: &AppState, searcher: &Searcher) {
    let holdings = match state.user_db.lock() {
        Ok(db) => db.library_holdings(),
        Err(_) => return,
    };
    match holdings {
        Ok(h) => searcher.set_library(owned_map(&h)),
        Err(err) => tracing::warn!(%err, "could not load the library for search"),
    }
}

/// Before a search: the open deck's missing cards for `is:missing` (LIB-06).
/// Only worked out when the query could use them.
pub fn prepare_missing(app: &AppHandle, searcher: &Searcher, deck_id: Option<i64>, query: &str) {
    let Some(id) = deck_id else {
        searcher.set_missing(None);
        return;
    };
    if !query.to_ascii_lowercase().contains("missing") {
        return;
    }
    let state = app.state::<AppState>();
    let open = app.state::<OpenDecks>();
    let missing = (|| -> CmdResult<HashSet<String>> {
        let deck = deck_snapshot(&state, &open, id)?;
        let holdings = state
            .user_db
            .lock()
            .map_err(|_| lock_err())?
            .library_holdings()
            .map_err(user_err)?;
        let card_db = state.card_db.lock().map_err(|_| lock_err())?;
        let facts = match card_db.as_ref() {
            Some(db) => db
                .card_facts(deck.oracle_ids())
                .map_err(|e| AppError::new("The deck could not be read.", e))?,
            None => HashMap::new(),
        };
        let coverage = deck_coverage(&deck, &holdings, &facts);
        Ok(missing_cards(&coverage)
            .into_iter()
            .map(|c| c.oracle_id.clone())
            .collect())
    })();
    match missing {
        Ok(set) => searcher.set_missing(Some(set)),
        Err(err) => {
            tracing::warn!(error = %err.details, "could not work out missing cards");
            searcher.set_missing(Some(HashSet::new()));
        }
    }
}

fn row_view(row: LibraryRow, card_db: Option<&CardDb>) -> CmdResult<CollectionRow> {
    let err = |e| AppError::new("The library could not be shown.", e);
    let item = &row.item;
    let display = match card_db {
        Some(db) => db.card_display(&item.oracle_id).map_err(err)?,
        None => None,
    };
    let printing = match card_db {
        Some(db) => db
            .entry_printing(&item.oracle_id, item.printing_id.as_deref())
            .map_err(err)?,
        None => None,
    };
    let price_usd = match card_db {
        Some(db) => db
            .finish_price(&item.oracle_id, item.printing_id.as_deref(), item.finish)
            .map_err(err)?,
        None => None,
    };
    // Only the line's own printing names a set; "any printing" lines show
    // the default printing's image without claiming its set.
    let own = item.printing_id.is_some();
    Ok(CollectionRow {
        id: id_out(row.id),
        known: display.is_some(),
        mana_cost: display.as_ref().and_then(|d| d.mana_cost.clone()),
        type_line: display.map(|d| d.type_line).unwrap_or_default(),
        shown_printing: printing.as_ref().map(|p| p.printing_id.clone()),
        set_code: printing
            .as_ref()
            .filter(|_| own)
            .map(|p| p.set_code.clone()),
        collector_number: printing
            .as_ref()
            .filter(|_| own)
            .map(|p| p.collector_number.clone()),
        image_faces: printing.as_ref().map_or(0, |p| p.image_faces),
        price_usd,
        added_at: row.added_at,
        item: row.item,
    })
}

fn build_view(
    state: &AppState,
    history: &CollectionHistory,
    query: &str,
) -> CmdResult<CollectionView> {
    let rows = state
        .user_db
        .lock()
        .map_err(|_| lock_err())?
        .library()
        .map_err(user_err)?;
    let (can_undo, can_redo) = {
        let h = history.0.lock().map_err(|_| lock_err())?;
        (!h.undo.is_empty(), !h.redo.is_empty())
    };

    // Filter with the search syntax (LIB-02).
    let mut problems = Vec::new();
    let mut keep: Option<HashSet<String>> = None;
    if !query.trim().is_empty() {
        let searcher = ensure_searcher(state)?;
        let card_db = state.card_db.lock().map_err(|_| lock_err())?;
        if let Some(db) = card_db.as_ref() {
            match searcher
                .matching_cards(db, query)
                .map_err(|e| AppError::new("The filter failed.", e))?
            {
                Ok(found) => keep = found,
                Err(p) => problems = p,
            }
        }
    }

    let card_db = state.card_db.lock().map_err(|_| lock_err())?;
    let mut real = 0u32;
    let mut proxy = 0u32;
    let mut cards: HashSet<&str> = HashSet::new();
    let mut real_usd = 0.0;
    let mut unpriced = 0u32;
    let mut out = Vec::new();
    for row in &rows {
        cards.insert(&row.item.oracle_id);
    }
    let lines = u32::try_from(rows.len()).unwrap_or(u32::MAX);
    let card_count = u32::try_from(cards.len()).unwrap_or(u32::MAX);
    for row in rows {
        let shown = keep
            .as_ref()
            .is_none_or(|k| k.contains(&row.item.oracle_id));
        let view = row_view(row, card_db.as_ref())?;
        match view.item.kind {
            CopyKind::Real => {
                real = real.saturating_add(view.item.quantity);
                match view.price_usd {
                    Some(p) => real_usd += p * f64::from(view.item.quantity),
                    None => unpriced += 1,
                }
            }
            CopyKind::Proxy => proxy = proxy.saturating_add(view.item.quantity),
        }
        if shown {
            out.push(view);
        }
    }
    let prices_as_of = card_db
        .as_ref()
        .and_then(|db| db.provenance().ok().flatten())
        .map(|p| p.updated_at.date().to_string());
    Ok(CollectionView {
        rows: out,
        problems,
        real,
        proxy,
        cards: card_count,
        lines,
        real_usd,
        unpriced,
        prices_as_of,
        can_undo,
        can_redo,
    })
}

/// Runs a change, records it for undo and refreshes search. Lock order: the
/// user database, then the history.
pub(crate) fn change(
    state: &AppState,
    history: &CollectionHistory,
    f: impl FnOnce(&mut UserDb) -> Result<LibraryChange, grimoire_db::DbError>,
) -> CmdResult<()> {
    let holdings = {
        let mut db = state.user_db.lock().map_err(|_| lock_err())?;
        let c = f(&mut db).map_err(user_err)?;
        if !c.is_empty() {
            let mut h = history.0.lock().map_err(|_| lock_err())?;
            h.undo.push(c);
            if h.undo.len() > HISTORY_LIMIT {
                h.undo.remove(0);
            }
            h.redo.clear();
        }
        db.library_holdings().map_err(user_err)?
    };
    sync_search(state, &holdings);
    Ok(())
}

/// Lock order: the user database, then the history (as in [`change`]).
fn step(state: &AppState, history: &CollectionHistory, undo: bool) -> CmdResult<()> {
    let holdings = {
        let mut db = state.user_db.lock().map_err(|_| lock_err())?;
        let mut h = history.0.lock().map_err(|_| lock_err())?;
        let Some(c) = (if undo { h.undo.pop() } else { h.redo.pop() }) else {
            return Ok(());
        };
        let applied = if undo { c.inverse() } else { c.clone() };
        if let Err(err) = db.apply_library(&applied) {
            // Put it back so the stacks still match the library.
            if undo {
                h.undo.push(c);
            } else {
                h.redo.push(c);
            }
            return Err(user_err(err));
        }
        if undo {
            h.redo.push(c);
        } else {
            h.undo.push(c);
        }
        db.library_holdings().map_err(user_err)?
    };
    sync_search(state, &holdings);
    Ok(())
}

// ---------- commands ----------

/// The library, filtered with the search syntax (LIB-02).
#[tauri::command]
pub async fn collection_list(app: AppHandle, query: String) -> CmdResult<CollectionView> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let history = app.state::<CollectionHistory>();
        build_view(&state, &history, &query)
    })
    .await
    .map_err(|e| {
        AppError::new(
            "The library could not be shown.",
            anyhow::anyhow!(e.to_string()),
        )
    })?
}

/// Adds copies (LIB-03). Matching lines add up.
#[tauri::command]
pub fn collection_add(
    state: State<'_, AppState>,
    history: State<'_, CollectionHistory>,
    items: Vec<LibraryItem>,
    query: String,
) -> CmdResult<CollectionView> {
    change(&state, &history, |db| db.add_to_library(&items))?;
    build_view(&state, &history, &query)
}

/// Changes a line's details or count; matching another line merges them.
#[tauri::command]
pub fn collection_update(
    state: State<'_, AppState>,
    history: State<'_, CollectionHistory>,
    id: u32,
    item: LibraryItem,
    query: String,
) -> CmdResult<CollectionView> {
    change(&state, &history, |db| {
        db.update_library_row(i64::from(id), &item)
    })?;
    build_view(&state, &history, &query)
}

/// Removes lines.
#[tauri::command]
pub fn collection_remove(
    state: State<'_, AppState>,
    history: State<'_, CollectionHistory>,
    ids: Vec<u32>,
    query: String,
) -> CmdResult<CollectionView> {
    let ids: Vec<i64> = ids.into_iter().map(i64::from).collect();
    change(&state, &history, |db| db.remove_library_rows(&ids))?;
    build_view(&state, &history, &query)
}

#[tauri::command]
pub fn collection_undo(
    state: State<'_, AppState>,
    history: State<'_, CollectionHistory>,
    query: String,
) -> CmdResult<CollectionView> {
    step(&state, &history, true)?;
    build_view(&state, &history, &query)
}

#[tauri::command]
pub fn collection_redo(
    state: State<'_, AppState>,
    history: State<'_, CollectionHistory>,
    query: String,
) -> CmdResult<CollectionView> {
    step(&state, &history, false)?;
    build_view(&state, &history, &query)
}

/// One card's place in the library and in decks (LIB-02, LIB-03).
#[derive(Debug, Clone, Default, Serialize, specta::Type)]
pub struct CardInLibrary {
    pub real: u32,
    pub proxy: u32,
    /// Decks that play the card, by name; not maybeboards or trashed decks.
    pub decks: Vec<DeckUseView>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct DeckUseView {
    pub deck_id: u32,
    pub deck_name: String,
    pub quantity: u32,
}

/// How many copies of a card are owned, and which decks play it.
#[tauri::command]
pub fn card_in_library(state: State<'_, AppState>, oracle_id: String) -> CmdResult<CardInLibrary> {
    let db = state.user_db.lock().map_err(|_| lock_err())?;
    let err = |e| db_error("The library could not be read.", e);
    let owned = db.library_holdings().map_err(err)?.get(&oracle_id);
    let decks = db
        .card_uses(&[&oracle_id])
        .map_err(err)?
        .into_iter()
        .map(|u| DeckUseView {
            deck_id: id_out(u.deck_id),
            deck_name: u.deck_name,
            quantity: u.quantity,
        })
        .collect();
    Ok(CardInLibrary {
        real: owned.real,
        proxy: owned.proxy,
        decks,
    })
}

/// The choices the editor offers.
#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct CollectionChoices {
    pub conditions: Vec<Condition>,
    pub finishes: Vec<Finish>,
    /// Language codes as Scryfall writes them, with names.
    pub languages: Vec<(String, String)>,
}

#[tauri::command]
pub fn collection_choices() -> CollectionChoices {
    let languages = [
        ("en", "English"),
        ("es", "Spanish"),
        ("fr", "French"),
        ("de", "German"),
        ("it", "Italian"),
        ("pt", "Portuguese"),
        ("ja", "Japanese"),
        ("ko", "Korean"),
        ("ru", "Russian"),
        ("zhs", "Simplified Chinese"),
        ("zht", "Traditional Chinese"),
        ("he", "Hebrew"),
        ("la", "Latin"),
        ("grc", "Ancient Greek"),
        ("ar", "Arabic"),
        ("sa", "Sanskrit"),
        ("ph", "Phyrexian"),
    ];
    CollectionChoices {
        conditions: Condition::ALL.to_vec(),
        finishes: vec![Finish::Nonfoil, Finish::Foil, Finish::Etched],
        languages: languages
            .iter()
            .map(|(c, n)| ((*c).to_owned(), (*n).to_owned()))
            .collect(),
    }
}

// ---------- files (LIB-07) ----------

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct CollectionFormatInfo {
    pub id: String,
    pub label: String,
    /// False when the tool has no place for proxies, which are then left out.
    pub has_proxies: bool,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct CollectionExportView {
    pub text: String,
    pub proxies_left_out: u32,
}

#[tauri::command]
pub fn collection_formats() -> Vec<CollectionFormatInfo> {
    CollectionFormat::ALL
        .into_iter()
        .map(|f| CollectionFormatInfo {
            id: f.as_str().to_owned(),
            label: f.label().to_owned(),
            has_proxies: f.has_proxies(),
        })
        .collect()
}

fn collection_format(id: &str) -> CmdResult<CollectionFormat> {
    CollectionFormat::parse(id).ok_or_else(|| {
        AppError::new(
            "That file format isn't available.",
            anyhow::anyhow!("unknown collection format {id}"),
        )
    })
}

fn export_text(state: &AppState, format: CollectionFormat) -> CmdResult<CollectionExportView> {
    let rows = state
        .user_db
        .lock()
        .map_err(|_| lock_err())?
        .library()
        .map_err(user_err)?;
    let card_db = state.card_db.lock().map_err(|_| lock_err())?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let printing = match (card_db.as_ref(), row.item.printing_id.as_deref()) {
            (Some(db), Some(id)) => db
                .printing_by_id(id)
                .map_err(|e| AppError::new("The library could not be written.", e))?,
            _ => None,
        };
        out.push(FileRow {
            set_code: printing.as_ref().map(|p| p.set_code.clone()),
            set_name: printing.as_ref().map(|p| p.set_name.clone()),
            collector_number: printing.as_ref().map(|p| p.collector_number.clone()),
            item: row.item,
        });
    }
    let stamp = FileStamp {
        exported_at: time::OffsetDateTime::now_utc()
            .replace_nanosecond(0)
            .ok()
            .and_then(|t| {
                t.format(&time::format_description::well_known::Rfc3339)
                    .ok()
            })
            .unwrap_or_default(),
        card_data: card_db
            .as_ref()
            .and_then(|db| db.provenance().ok().flatten())
            .map(|p| p.updated_at.date().to_string()),
    };
    let file = write_collection(&out, format, &stamp);
    Ok(CollectionExportView {
        text: file.text,
        proxies_left_out: file.proxies_left_out,
    })
}

/// The library as a file's text, for the preview and the clipboard.
#[tauri::command]
pub fn collection_export(
    state: State<'_, AppState>,
    format: String,
) -> CmdResult<CollectionExportView> {
    export_text(&state, collection_format(&format)?)
}

/// Saves the library to a file the user picks. Returns the path, or nothing
/// when canceled.
#[tauri::command]
pub async fn save_collection_export(app: AppHandle, format: String) -> CmdResult<Option<String>> {
    let format = collection_format(&format)?;
    let text = export_text(&app.state::<AppState>(), format)?.text;
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_title("Export library")
        .set_file_name(format.file_name())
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
    tracing::info!(format = format.as_str(), "library exported to a file");
    Ok(Some(path.display().to_string()))
}
