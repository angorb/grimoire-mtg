//! The Grimoire desktop app: Tauri glue over the grimoire-* crates (ARCH-01).

mod collection;
mod commands;
mod data;
mod decks;
mod error;
mod images;
mod io;
mod logging;
mod search;
mod state;
mod synergy;

use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use anyhow::Context;
use grimoire_core::AppPaths;
use grimoire_db::{CardStore, UserDb};
use grimoire_images::ImageCache;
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
            data::image_cache_usage,
            data::clear_image_cache,
            search::search,
            search::toggle_facet,
            decks::deck_formats,
            decks::list_library,
            decks::create_deck,
            decks::duplicate_deck,
            decks::move_deck,
            decks::trash_deck,
            decks::restore_deck,
            decks::purge_deck,
            decks::empty_trash,
            decks::create_folder,
            decks::rename_folder,
            decks::move_folder,
            decks::delete_folder,
            decks::open_deck,
            decks::edit_deck,
            decks::undo_deck,
            decks::redo_deck,
            decks::quick_add,
            decks::set_deck_view,
            decks::card_printings,
            decks::render_markdown,
            synergy::card_synergy,
            synergy::deck_synergy,
            synergy::card_tags,
            synergy::glossary,
            synergy::dismiss_hint,
            synergy::reset_hints,
            io::list_formats,
            io::csv_fields,
            io::looks_like_list,
            io::preview_import,
            io::card_candidates,
            io::finish_import,
            io::export_deck,
            io::save_export,
            io::open_import_file,
            collection::collection_list,
            collection::collection_add,
            collection::collection_update,
            collection::collection_remove,
            collection::collection_undo,
            collection::collection_redo,
            collection::collection_choices,
            collection::card_in_library,
            collection::collection_formats,
            collection::collection_export,
            collection::save_collection_export,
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
    let started = std::time::Instant::now();
    // `GRIMOIRE_DATA_DIR` keeps everything (data, cache, logs) under one folder,
    // for measurements and trying a clean first run without touching your data.
    let paths = match std::env::var_os("GRIMOIRE_DATA_DIR") {
        Some(root) if !root.is_empty() => AppPaths::under(std::path::Path::new(&root)),
        _ => AppPaths::from_os()?,
    };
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
    let cap_mb = user_db.settings().image_cache_cap_mb;
    let images = ImageCache::open(&paths.image_cache_dir(), u64::from(cap_mb) << 20)
        .context("opening the image cache")?;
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
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState {
            paths,
            user_db: Mutex::new(user_db),
            card_db: Mutex::new(None),
            card_db_outdated: AtomicBool::new(false),
            searcher: Mutex::new(None),
            searcher_load: Mutex::new(()),
            store,
            client,
            images,
            smoke_test,
            started,
        })
        .manage(data::DataJob::default())
        .manage(decks::OpenDecks::default())
        .manage(collection::CollectionHistory::default())
        .manage(io::Imports::default())
        .invoke_handler(builder.invoke_handler())
        .register_asynchronous_uri_scheme_protocol(images::SCHEME, |ctx, request, responder| {
            images::handle(
                ctx.app_handle().clone(),
                std::borrow::Cow::Owned(request.uri().path().to_owned()),
                responder,
            );
        })
        .setup(move |app| {
            builder.mount_events(app)?;
            data::reopen_card_db(&app.state::<AppState>());
            search::spawn_preload(app.handle().clone());
            decks::refresh_pins(app.handle());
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
