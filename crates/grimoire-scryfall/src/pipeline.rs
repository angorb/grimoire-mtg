//! First-run setup and updates end to end: index → download → ingest → swap
//! (DATA-01..05, DATA-08). Long-running; report progress and honor cancel
//! (ARCH-04). The caller runs it on a background task.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use grimoire_core::{CancelFlag, DataProvenance};
use grimoire_db::{CardStore, DbError};

use crate::bulk::{BulkIndex, BulkItem, DEFAULT_CARDS, RULINGS};
use crate::client::{DownloadProgress, NetError, ScryfallClient};
use crate::ingest::{IngestError, IngestFiles, IngestMeta, IngestProgress, ingest_files};

/// What the pipeline is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    FetchingIndex,
    DownloadingCards,
    DownloadingRulings,
    FetchingSets,
    Ingesting,
    Finishing,
}

/// One progress report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PipelineProgress {
    Step(Step),
    Download {
        step: Step,
        progress: DownloadProgress,
    },
    Ingest(IngestProgress),
}

/// Errors that stop the pipeline. The live database is never affected.
#[derive(Debug, thiserror::Error)]
pub enum PipelineError {
    #[error(transparent)]
    Net(#[from] NetError),
    #[error(transparent)]
    Ingest(#[from] IngestError),
    #[error(transparent)]
    Db(#[from] DbError),
    #[error("Scryfall's bulk-data list has no '{0}' file")]
    MissingBulk(&'static str),
    #[error("the card data update was cancelled")]
    Cancelled,
    #[error("the ingest task stopped unexpectedly: {0}")]
    Join(String),
}

impl PipelineError {
    /// Whether this was a user cancel rather than a failure.
    pub fn is_cancel(&self) -> bool {
        matches!(
            self,
            PipelineError::Cancelled
                | PipelineError::Net(NetError::Cancelled)
                | PipelineError::Ingest(IngestError::Cancelled)
        )
    }
}

pub type ProgressFn = Arc<dyn Fn(PipelineProgress) + Send + Sync>;

/// Downloads the current Default Cards and Rulings files (resuming partial
/// downloads) into `bulk_dir`, ingests them into a new database and swaps it in.
pub async fn install_latest(
    client: &ScryfallClient,
    store: &CardStore,
    bulk_dir: &Path,
    progress: ProgressFn,
    cancel: &CancelFlag,
) -> Result<DataProvenance, PipelineError> {
    tokio::fs::create_dir_all(bulk_dir)
        .await
        .map_err(|source| NetError::Io {
            path: bulk_dir.to_path_buf(),
            source,
        })?;

    progress(PipelineProgress::Step(Step::FetchingIndex));
    let index = BulkIndex::fetch(client).await?;
    let cards = index
        .get(DEFAULT_CARDS)
        .ok_or(PipelineError::MissingBulk(DEFAULT_CARDS))?
        .clone();
    let rulings = index.get(RULINGS).cloned();

    let cards_path = download(
        client,
        &cards,
        bulk_dir,
        Step::DownloadingCards,
        &progress,
        cancel,
    )
    .await?;
    let rulings_path = match &rulings {
        Some(item) => Some(
            download(
                client,
                item,
                bulk_dir,
                Step::DownloadingRulings,
                &progress,
                cancel,
            )
            .await?,
        ),
        None => {
            tracing::warn!("bulk-data index has no rulings file; continuing without rulings");
            None
        }
    };
    check_cancel(cancel)?;

    // Set names, dates and symbol URLs (IMG-07): one extra API call, optional.
    progress(PipelineProgress::Step(Step::FetchingSets));
    let sets_path = bulk_dir.join("sets.json");
    let sets_path = match client.api_get("/sets").await {
        Ok(resp) => match resp.bytes().await {
            Ok(bytes) => tokio::fs::write(&sets_path, &bytes)
                .await
                .ok()
                .map(|()| sets_path),
            Err(err) => {
                tracing::warn!(%err, "could not read the sets list; set details will be limited");
                None
            }
        },
        Err(err) => {
            tracing::warn!(%err, "could not fetch the sets list; set details will be limited");
            None
        }
    };
    check_cancel(cancel)?;

    progress(PipelineProgress::Step(Step::Ingesting));
    let meta = IngestMeta {
        bulk_type: cards.kind.clone(),
        updated_at: cards.updated_at,
        rulings_updated_at: rulings.as_ref().map(|r| r.updated_at),
    };
    let store_for_task = store.clone();
    let cancel_for_task = cancel.clone();
    let progress_for_task = progress.clone();
    let provenance = tokio::task::spawn_blocking(move || {
        ingest_files(
            &store_for_task,
            IngestFiles {
                cards: &cards_path,
                rulings: rulings_path.as_deref(),
                sets: sets_path.as_deref(),
            },
            &meta,
            &mut |p| progress_for_task(PipelineProgress::Ingest(p)),
            &cancel_for_task,
        )
    })
    .await
    .map_err(|e| PipelineError::Join(e.to_string()))??;

    progress(PipelineProgress::Step(Step::Finishing));
    prune_bulk_dir(bulk_dir, &[&cards, rulings.as_ref().unwrap_or(&cards)]).await;
    Ok(provenance)
}

fn check_cancel(cancel: &CancelFlag) -> Result<(), PipelineError> {
    if cancel.is_cancelled() {
        Err(PipelineError::Cancelled)
    } else {
        Ok(())
    }
}

async fn download(
    client: &ScryfallClient,
    item: &BulkItem,
    dir: &Path,
    step: Step,
    progress: &ProgressFn,
    cancel: &CancelFlag,
) -> Result<PathBuf, PipelineError> {
    let (Some(url), Some(name)) = (item.file_uri(), item.file_name()) else {
        return Err(PipelineError::MissingBulk(if item.kind == RULINGS {
            RULINGS
        } else {
            DEFAULT_CARDS
        }));
    };
    progress(PipelineProgress::Step(step));
    let dest = dir.join(name);
    let expected = item.file_size();
    let report = progress.clone();
    client
        .download(
            url,
            &dest,
            &mut move |mut p| {
                p.bytes_total = p.bytes_total.or(expected);
                report(PipelineProgress::Download { step, progress: p })
            },
            cancel,
        )
        .await?;
    Ok(dest)
}

/// Deletes bulk files from older versions, keeping the ones just used (they
/// allow a rebuild without re-downloading) and any partial downloads.
async fn prune_bulk_dir(dir: &Path, keep: &[&BulkItem]) {
    let keep: Vec<String> = keep.iter().filter_map(|i| i.file_name()).collect();
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else {
        return;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_bulk = name.ends_with(".json.gz") || name.ends_with(".jsonl.gz");
        let is_old_bulk = is_bulk || (name.ends_with(".json") && name != "sets.json");
        if is_old_bulk && !keep.contains(&name) {
            let _ = tokio::fs::remove_file(entry.path()).await;
        }
    }
}
