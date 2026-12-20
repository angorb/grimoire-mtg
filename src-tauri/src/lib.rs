//! The Grimoire desktop app: Tauri glue over the grimoire-* crates (ARCH-01).

mod commands;
mod data;
mod error;
mod logging;
mod state;

use std::sync::Mutex;
use std::time::Duration;

use anyhow::Context;
use grimoire_core::AppPaths;
use grimoire_db::{CardStore, UserDb};
use grimoire_scryfall::{ClientConfig, ScryfallClient};
use tauri::Manager;
use tauri_specta::{ErrorHandlingMode, collect_commands, collect_events};

pub use state::AppState;

/// How long the CI smoke test waits for the UI before failing.
const SMOKE_TEST_TIMEOUT: Duration = Duration::from_secs(60);

/// Where the generated TypeScript bindings live.
pub const BINDINGS_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../ui/src/lib/bindings.ts");

/// The typed IPC surface (TECH-06). Shared by the app and the bindings export test.
pub fn specta_builder() -> tauri_specta::Builder<tauri::Wry> {
    tauri_specta::Builder::<tauri::Wry>::new()
        .error_handling(ErrorHandlingMode::Result)
        .commands(collect_commands![
            commands::app_info,
            commands::get_settings,
            commands::save_settings,
            commands::open_folder,
            commands::open_link,
            commands::app_ready,
            data::data_status,
            data::start_data_job,
            data::cancel_data_job,
            data::check_for_updates,
        ])
        .events(collect_events![data::DataJobEvent, data::UpdateStatusEvent])
}

/// Writes `ui/src/lib/bindings.ts`.
pub fn export_bindings() -> anyhow::Result<()> {
    specta_builder()
        .export(
            specta_typescript::Typescript::default().header("// @ts-nocheck\n/* eslint-disable */"),
            BINDINGS_PATH,
        )
        .context("exporting TypeScript bindings")
}

/// Starts the app.
pub fn run() -> anyhow::Result<()> {
    let paths = AppPaths::from_os()?;
    paths.ensure()?;
    let _log_guard = logging::init(&paths.log_dir)?;
    tracing::info!(
        version = grimoire_core::VERSION,
        data = %paths.data_dir.display(),
        cache = %paths.cache_dir.display(),
        "starting Grimoire"
    );

    let user_db = UserDb::open(&paths.user_db()).context("opening the user database")?;
    let store = CardStore::new(&paths.card_db_dir()).context("opening the card data folder")?;
    let client =
        ScryfallClient::new(ClientConfig::default()).context("creating the HTTP client")?;
    let smoke_test = std::env::var_os("GRIMOIRE_SMOKE_TEST").is_some();
    if smoke_test {
        std::thread::spawn(|| {
            std::thread::sleep(SMOKE_TEST_TIMEOUT);
            tracing::error!("smoke test timed out waiting for the UI");
            std::process::exit(1);
        });
    }

    let builder = specta_builder();
    #[cfg(debug_assertions)]
    if let Err(err) = export_bindings() {
        tracing::warn!(error = %format!("{err:#}"), "could not refresh TypeScript bindings");
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(AppState {
            paths,
            user_db: Mutex::new(user_db),
            card_db: Mutex::new(None),
            store,
            client,
            smoke_test,
        })
        .manage(data::DataJob::default())
        .invoke_handler(builder.invoke_handler())
        .setup(move |app| {
            builder.mount_events(app)?;
            data::reopen_card_db(&app.state::<AppState>());
            data::spawn_launch_check(app.handle().clone());
            Ok(())
        })
        .run(tauri::generate_context!())
        .context("running the Tauri application")
}

#[cfg(test)]
mod tests {
    /// Regenerates the TypeScript bindings. CI runs `git diff --exit-code` after
    /// the tests, so a change to a command signature that was not committed with
    /// its bindings fails the build.
    #[test]
    fn export_typescript_bindings() {
        super::export_bindings().unwrap();
    }
}
