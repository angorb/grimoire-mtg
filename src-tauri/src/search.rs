//! Search commands (SRCH-01..09): thin glue over `grimoire-search`.

use std::sync::Arc;

use grimoire_search::{SearchRequest, SearchResponse, Searcher};
use tauri::{AppHandle, Manager};

use crate::error::{AppError, CmdResult};
use crate::state::AppState;

fn not_installed() -> AppError {
    AppError::new(
        "Card data is not installed yet.",
        anyhow::anyhow!("no card database"),
    )
}

/// Returns the searcher for the open card database, building its in-memory
/// index on first use (about half a second on the full data).
pub fn ensure_searcher(state: &AppState) -> CmdResult<Arc<Searcher>> {
    let _loading = state
        .searcher_load
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(s) = state.searcher.lock().ok().and_then(|g| g.clone()) {
        return Ok(s);
    }
    let db = state
        .card_db
        .lock()
        .map_err(|_| AppError::new("Search is unavailable.", anyhow::anyhow!("lock poisoned")))?;
    let db = db.as_ref().ok_or_else(not_installed)?;
    let started = std::time::Instant::now();
    let searcher = Arc::new(
        Searcher::load(db).map_err(|e| AppError::new("The search index could not be built.", e))?,
    );
    tracing::info!(
        elapsed_ms = started.elapsed().as_millis(),
        "search index ready"
    );
    crate::collection::load_into_searcher(state, &searcher);
    // Stored while the card database lock is held, so a concurrent swap of the
    // database cannot leave a searcher for the old one behind.
    if let Ok(mut slot) = state.searcher.lock() {
        *slot = Some(searcher.clone());
    }
    Ok(searcher)
}

/// Builds the search index in the background so the first search is instant.
pub fn spawn_preload(app: AppHandle) {
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        if state.card_db.lock().map(|g| g.is_some()).unwrap_or(false)
            && let Err(err) = ensure_searcher(&state)
        {
            tracing::warn!(error = %err.details, "search index preload failed");
        }
    });
}

/// Runs a search, or returns another page of the last one (SRCH-01..09). Query
/// mistakes come back as `problems`, not as an error.
#[tauri::command]
pub async fn search(app: AppHandle, request: SearchRequest) -> CmdResult<SearchResponse> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let searcher = ensure_searcher(&state)?;
        crate::collection::prepare_missing(
            &app,
            &searcher,
            request.deck_id.map(i64::from),
            &request.query,
        );
        let db = state.card_db.lock().map_err(|_| {
            AppError::new("Search is unavailable.", anyhow::anyhow!("lock poisoned"))
        })?;
        let db = db.as_ref().ok_or_else(not_installed)?;
        searcher
            .search(db, &request)
            .map_err(|e| AppError::new("The search failed.", e))
    })
    .await
    .map_err(|e| AppError::new("The search failed.", anyhow::anyhow!(e.to_string())))?
}

/// Adds a facet's term to the query, or removes it if already there (SRCH-05).
#[tauri::command]
pub fn toggle_facet(query: String, term: String) -> String {
    grimoire_search::toggle(&query, &term)
}
