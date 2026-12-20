use std::sync::Mutex;

use grimoire_core::AppPaths;
use grimoire_db::UserDb;

/// Shared state managed by Tauri.
pub struct AppState {
    pub paths: AppPaths,
    pub user_db: Mutex<UserDb>,
    /// Set when the app runs as a CI launch smoke test (`GRIMOIRE_SMOKE_TEST=1`).
    pub smoke_test: bool,
}
