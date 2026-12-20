use std::sync::Mutex;

use grimoire_core::AppPaths;
use grimoire_db::{CardDb, CardStore, UserDb};
use grimoire_scryfall::ScryfallClient;

/// Shared state managed by Tauri.
pub struct AppState {
    pub paths: AppPaths,
    pub user_db: Mutex<UserDb>,
    /// The installed card database, if any.
    pub card_db: Mutex<Option<CardDb>>,
    pub store: CardStore,
    /// The one HTTP client (NET-01..03).
    pub client: ScryfallClient,
    /// Set when the app runs as a CI launch smoke test (`GRIMOIRE_SMOKE_TEST=1`).
    pub smoke_test: bool,
}
