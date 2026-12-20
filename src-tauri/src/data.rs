//! Card data: first-run download, updates and the update check (DATA-01..08).
//! Glue only: the work happens in `grimoire_scryfall::pipeline` on a background
//! task, reporting through `DataJobEvent` (ARCH-04).

use std::sync::Mutex;
use std::time::{Duration, Instant};

use grimoire_core::{CancelFlag, DataProvenance, UpdatePolicy};
use grimoire_db::card::CardCounts;
use grimoire_scryfall::ingest::IngestStage;
use grimoire_scryfall::pipeline::{self, PipelineProgress, Step};
use grimoire_scryfall::update::{self, UpdateStatus};
use grimoire_scryfall::{BulkIndex, bulk};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use tauri_specta::Event;
use time::OffsetDateTime;

use crate::error::{AppError, CmdResult};
use crate::state::AppState;

/// How often progress events may fire (the UI needs no more).
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);
/// User-DB key holding the last update check.
const UPDATE_CHECK_KEY: &str = "update_check";

/// The running job, if any.
#[derive(Default)]
pub struct DataJob {
    cancel: Mutex<Option<CancelFlag>>,
}

/// What the data job is doing, for the progress UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum JobStep {
    FetchingIndex,
    DownloadingCards,
    DownloadingRulings,
    FetchingSets,
    LoadingSets,
    LoadingCards,
    LoadingRulings,
    Indexing,
    Finishing,
}

/// Progress and outcome of the data job.
#[derive(Debug, Clone, Serialize, specta::Type, Event)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DataJobEvent {
    Progress {
        step: JobStep,
        /// Bytes downloaded or read so far, when the step has a byte count.
        done: Option<f64>,
        total: Option<f64>,
        /// Records loaded so far, while loading.
        records: Option<f64>,
    },
    Finished {
        provenance: DataProvenance,
    },
    Failed {
        error: AppError,
    },
    Cancelled,
}

/// The update indicator changed (DATA-06).
#[derive(Debug, Clone, Serialize, specta::Type, Event)]
pub struct UpdateStatusEvent {
    pub check: UpdateCheck,
}

/// The result of the last update check, persisted in the user database.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
pub struct UpdateCheck {
    #[serde(with = "time::serde::rfc3339")]
    #[specta(type = String)]
    pub checked_at: OffsetDateTime,
    pub status: UpdateStatus,
}

/// Installed data, for the home screen and Settings (DATA-08).
#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct InstalledData {
    pub provenance: Option<DataProvenance>,
    pub cards: u32,
    pub printings: u32,
    pub sets: u32,
    pub rulings: u32,
}

/// Everything the UI needs to decide between first run and the main screens.
#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct DataStatus {
    pub installed: Option<InstalledData>,
    /// Card data from an older version of Grimoire is present and must be
    /// rebuilt (from the cached download when possible).
    pub rebuild_needed: bool,
    pub last_check: Option<UpdateCheck>,
    pub job_running: bool,
}

fn step_of(p: &PipelineProgress) -> JobStep {
    match p {
        PipelineProgress::Step(s) | PipelineProgress::Download { step: s, .. } => match s {
            Step::FetchingIndex => JobStep::FetchingIndex,
            Step::DownloadingCards => JobStep::DownloadingCards,
            Step::DownloadingRulings => JobStep::DownloadingRulings,
            Step::FetchingSets => JobStep::FetchingSets,
            Step::Ingesting => JobStep::LoadingCards,
            Step::Finishing => JobStep::Finishing,
        },
        PipelineProgress::Ingest(i) => match i.stage {
            IngestStage::Sets => JobStep::LoadingSets,
            IngestStage::Cards => JobStep::LoadingCards,
            IngestStage::Rulings => JobStep::LoadingRulings,
            IngestStage::Indexing => JobStep::Indexing,
        },
    }
}

fn to_event(p: &PipelineProgress) -> DataJobEvent {
    let step = step_of(p);
    let (done, total, records) = match p {
        PipelineProgress::Step(_) => (None, None, None),
        PipelineProgress::Download { progress, .. } => (
            Some(progress.bytes_done as f64),
            progress.bytes_total.map(|t| t as f64),
            None,
        ),
        PipelineProgress::Ingest(i) => (
            Some(i.bytes_read as f64),
            Some(i.bytes_total as f64),
            Some(i.records as f64),
        ),
    };
    DataJobEvent::Progress {
        step,
        done,
        total,
        records,
    }
}

fn installed(state: &AppState) -> Option<InstalledData> {
    let guard = state.card_db.lock().ok()?;
    let db = guard.as_ref()?;
    let CardCounts {
        cards,
        printings,
        sets,
        rulings,
    } = db.counts().ok()?;
    Some(InstalledData {
        provenance: db.provenance().ok().flatten(),
        cards,
        printings,
        sets,
        rulings,
    })
}

fn installed_updated_at(state: &AppState) -> Option<OffsetDateTime> {
    installed(state)?.provenance.map(|p| p.updated_at)
}

fn last_check(state: &AppState) -> Option<UpdateCheck> {
    let db = state.user_db.lock().ok()?;
    db.get::<UpdateCheck>(UPDATE_CHECK_KEY).ok().flatten()
}

fn save_check(state: &AppState, check: &UpdateCheck) {
    if let Ok(db) = state.user_db.lock()
        && let Err(err) = db.set(UPDATE_CHECK_KEY, check)
    {
        tracing::warn!(%err, "could not save the update check result");
    }
}

/// Opens the current card database (after first run or an update) and removes
/// files from older versions.
pub fn reopen_card_db(state: &AppState) {
    let opened = match state.store.open_current() {
        Ok(db) => db,
        Err(err) => {
            tracing::error!(%err, "could not open the card database");
            None
        }
    };
    // Card data tagged with other rules than this version's is rebuilt too,
    // like a file from an older schema (SYN-01).
    let rules = grimoire_synergy::fingerprint(grimoire_synergy::BUNDLED_RULES);
    let opened = opened.filter(|db| {
        let current = db.meta("tag_rules").ok().flatten();
        if current.as_deref() != Some(rules.as_str()) {
            tracing::info!(?current, %rules, "card data was tagged with other rules; rebuilding");
            return false;
        }
        true
    });
    // A current file that did not open is from an older schema: rebuild.
    let outdated = opened.is_none() && matches!(state.store.current_path(), Ok(Some(_)));
    state
        .card_db_outdated
        .store(outdated, std::sync::atomic::Ordering::Relaxed);
    if let Ok(mut slot) = state.card_db.lock() {
        // Drop the old connection before sweeping its file.
        *slot = None;
        *slot = opened;
        if let Ok(mut searcher) = state.searcher.lock() {
            *searcher = None;
        }
    }
    match state.store.sweep() {
        Ok(0) => {}
        Ok(n) => tracing::info!(removed = n, "removed old card data files"),
        Err(err) => tracing::warn!(%err, "could not clean up old card data files"),
    }
}

/// Installed data, last update check and whether a download is running.
#[tauri::command]
pub fn data_status(state: State<'_, AppState>, job: State<'_, DataJob>) -> DataStatus {
    DataStatus {
        installed: installed(&state),
        rebuild_needed: state
            .card_db_outdated
            .load(std::sync::atomic::Ordering::Relaxed),
        last_check: last_check(&state),
        job_running: job.cancel.lock().map(|c| c.is_some()).unwrap_or(false),
    }
}

/// Starts downloading and installing the latest card data in the background
/// (first run, "Update now", or resume after cancel). Progress arrives as
/// `DataJobEvent`s. Does nothing if a job is already running.
#[tauri::command]
pub fn start_data_job(app: AppHandle, state: State<'_, AppState>, job: State<'_, DataJob>) {
    if state.smoke_test {
        return;
    }
    let cancel = {
        let Ok(mut slot) = job.cancel.lock() else {
            return;
        };
        if slot.is_some() {
            return;
        }
        let cancel = CancelFlag::new();
        *slot = Some(cancel.clone());
        cancel
    };
    tauri::async_runtime::spawn(run_job(app, cancel));
}

/// Cancels the running data job. Downloaded bytes are kept for resuming.
#[tauri::command]
pub fn cancel_data_job(job: State<'_, DataJob>) {
    if let Ok(slot) = job.cancel.lock()
        && let Some(cancel) = slot.as_ref()
    {
        cancel.cancel();
    }
}

async fn run_job(app: AppHandle, cancel: CancelFlag) {
    let state = app.state::<AppState>();
    let throttle = Mutex::new((Instant::now(), None::<JobStep>));
    let emitter = app.clone();
    let progress: pipeline::ProgressFn = std::sync::Arc::new(move |p| {
        let step = step_of(&p);
        if let Ok(mut last) = throttle.lock() {
            let step_changed = last.1 != Some(step);
            if !step_changed && last.0.elapsed() < PROGRESS_INTERVAL {
                return;
            }
            *last = (Instant::now(), Some(step));
        }
        let _ = to_event(&p).emit(&emitter);
    });

    let result = pipeline::install_latest(
        &state.client,
        &state.store,
        &state.paths.bulk_cache_dir(),
        progress,
        &cancel,
    )
    .await;

    let event = match result {
        Ok(provenance) => {
            reopen_card_db(&state);
            crate::search::spawn_preload(app.clone());
            let check = UpdateCheck {
                checked_at: OffsetDateTime::now_utc(),
                status: UpdateStatus::UpToDate,
            };
            save_check(&state, &check);
            let _ = UpdateStatusEvent { check }.emit(&app);
            DataJobEvent::Finished { provenance }
        }
        Err(err) if err.is_cancel() => {
            tracing::info!("card data download cancelled");
            DataJobEvent::Cancelled
        }
        Err(err) => DataJobEvent::Failed {
            error: AppError::new(
                "Card data could not be downloaded. Check your connection and try again; \
                 anything already downloaded is kept.",
                err,
            ),
        },
    };
    if let Ok(mut slot) = app.state::<DataJob>().cancel.lock() {
        *slot = None;
    }
    let _ = event.emit(&app);
}

/// Checks Scryfall for newer card data now ("Check now", DATA-07). One API call.
#[tauri::command]
pub async fn check_for_updates(app: AppHandle) -> CmdResult<UpdateCheck> {
    let state = app.state::<AppState>();
    let index = BulkIndex::fetch(&state.client)
        .await
        .map_err(|e| AppError::new("Could not reach Scryfall to check for updates.", e))?;
    let remote = index.get(bulk::DEFAULT_CARDS).ok_or_else(|| {
        AppError::new(
            "Scryfall's update list looks different than expected.",
            anyhow::anyhow!("no default_cards entry in /bulk-data"),
        )
    })?;
    let check = UpdateCheck {
        checked_at: OffsetDateTime::now_utc(),
        status: update::compare(installed_updated_at(&state), remote),
    };
    save_check(&state, &check);
    let _ = UpdateStatusEvent {
        check: check.clone(),
    }
    .emit(&app);
    Ok(check)
}

/// The launch-time check (DATA-06): runs only when due under the user's policy,
/// and downloads automatically only with the `automatic` policy.
pub fn spawn_launch_check(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        if state.smoke_test || installed_updated_at(&state).is_none() {
            return;
        }
        let settings = match state.user_db.lock() {
            Ok(db) => db.settings(),
            Err(_) => return,
        };
        let last = last_check(&state).map(|c| c.checked_at);
        if !update::launch_check_due(&settings, last, OffsetDateTime::now_utc()) {
            return;
        }
        match check_for_updates(app.clone()).await {
            Ok(check) => {
                tracing::info!(status = ?check.status, "launch update check");
                if matches!(check.status, UpdateStatus::Available { .. })
                    && settings.update_policy == UpdatePolicy::Automatic
                {
                    start_data_job(app.clone(), app.state(), app.state());
                }
            }
            Err(err) => tracing::warn!(error = %err.details, "launch update check failed"),
        }
    });
}

/// Image cache size, for Settings (IMG-02).
#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct ImageCacheUsage {
    pub files: f64,
    pub bytes: f64,
    pub pinned_bytes: f64,
}

/// How much the image cache holds.
#[tauri::command]
pub fn image_cache_usage(state: State<'_, AppState>) -> CmdResult<ImageCacheUsage> {
    let u = state
        .images
        .usage()
        .map_err(|e| AppError::new("The image cache could not be read.", e))?;
    Ok(ImageCacheUsage {
        files: u.files as f64,
        bytes: u.bytes as f64,
        pinned_bytes: u.pinned_bytes as f64,
    })
}

/// Deletes cached images (pinned ones stay).
#[tauri::command]
pub fn clear_image_cache(state: State<'_, AppState>) -> CmdResult<ImageCacheUsage> {
    state
        .images
        .clear()
        .map_err(|e| AppError::new("The image cache could not be cleared.", e))?;
    image_cache_usage(state)
}
