use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use grimoire_core::AppPaths;
use grimoire_db::{CardDb, CardStore, UserDb};
use grimoire_images::ImageCache;
use grimoire_scryfall::ScryfallClient;
use grimoire_search::Searcher;

/// Shared state managed by Tauri.
///
/// Lock order, where more than one is taken: `searcher_load`, then `card_db`,
/// then `searcher`.
pub struct AppState {
    pub paths: AppPaths,
    pub user_db: Mutex<UserDb>,
    /// The installed card database, if any.
    pub card_db: Mutex<Option<CardDb>>,
    /// Card data exists but in an older format and must be rebuilt.
    pub card_db_outdated: AtomicBool,
    /// Search engine for the open card database; built on first use.
    pub searcher: Mutex<Option<Arc<Searcher>>>,
    /// Held while the search index is being built, so it is built once.
    pub searcher_load: Mutex<()>,
    pub store: CardStore,
    /// The one HTTP client (NET-01..03).
    pub client: ScryfallClient,
    /// Card images and symbols (IMG-01..04).
    pub images: ImageCache,
    /// Set when the app runs as a CI launch smoke test (`GRIMOIRE_SMOKE_TEST=1`).
    pub smoke_test: bool,
    /// When `run` started, for the cold-start measurement (NFR-01).
    pub started: std::time::Instant,
}
