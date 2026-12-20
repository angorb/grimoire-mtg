//! When to check for new card data and what the answer means (DATA-06, DATA-07).
//! Pure logic; the app layer stores the last check and acts on the result.

use grimoire_core::{Settings, UpdatePolicy};
use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};

use crate::bulk::BulkItem;

/// The floor on automatic checks, whatever the frequency setting (DATA-06).
pub const MIN_CHECK_INTERVAL: Duration = Duration::DAY;

/// Whether the launch-time check should run now. `Manual` never checks on its
/// own; otherwise at most once per the configured frequency and never more
/// than once per 24 hours. A clock that went backwards counts as "not due".
pub fn launch_check_due(
    settings: &Settings,
    last_checked: Option<OffsetDateTime>,
    now: OffsetDateTime,
) -> bool {
    if settings.update_policy == UpdatePolicy::Manual {
        return false;
    }
    let interval = settings.update_frequency.interval().max(MIN_CHECK_INTERVAL);
    match last_checked {
        None => true,
        Some(t) => now - t >= interval,
    }
}

/// Result of comparing installed data with the bulk-data index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UpdateStatus {
    /// No card data installed.
    NotInstalled,
    UpToDate,
    Available {
        #[serde(with = "time::serde::rfc3339")]
        #[cfg_attr(feature = "specta", specta(type = String))]
        updated_at: OffsetDateTime,
        /// Download size in bytes, if Scryfall reports it.
        #[cfg_attr(feature = "specta", specta(type = Option<f64>))]
        download_size: Option<u64>,
    },
}

/// Compares the installed data's `updated_at` with the remote entry.
pub fn compare(installed: Option<OffsetDateTime>, remote: &BulkItem) -> UpdateStatus {
    match installed {
        None => UpdateStatus::NotInstalled,
        Some(local) if remote.updated_at > local => UpdateStatus::Available {
            updated_at: remote.updated_at,
            download_size: remote.file_size(),
        },
        Some(_) => UpdateStatus::UpToDate,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use grimoire_core::UpdateFrequency;
    use time::macros::datetime;

    fn settings(policy: UpdatePolicy, frequency: UpdateFrequency) -> Settings {
        Settings {
            update_policy: policy,
            update_frequency: frequency,
            ..Settings::default()
        }
    }

    const NOW: OffsetDateTime = datetime!(2026-12-20 12:00 UTC);

    #[test]
    fn manual_never_checks_on_launch() {
        let s = settings(UpdatePolicy::Manual, UpdateFrequency::Daily);
        assert!(!launch_check_due(&s, None, NOW));
    }

    #[test]
    fn first_launch_checks() {
        let s = Settings::default();
        assert!(launch_check_due(&s, None, NOW));
    }

    #[test]
    fn weekly_default_waits_a_week() {
        let s = Settings::default();
        assert!(!launch_check_due(&s, Some(NOW - Duration::days(6)), NOW));
        assert!(launch_check_due(&s, Some(NOW - Duration::days(7)), NOW));
    }

    #[test]
    fn daily_waits_24_hours() {
        for policy in [UpdatePolicy::Notify, UpdatePolicy::Automatic] {
            let s = settings(policy, UpdateFrequency::Daily);
            assert!(!launch_check_due(&s, Some(NOW - Duration::hours(23)), NOW));
            assert!(launch_check_due(&s, Some(NOW - Duration::hours(24)), NOW));
        }
    }

    #[test]
    fn clock_going_backwards_is_not_due() {
        let s = settings(UpdatePolicy::Notify, UpdateFrequency::Daily);
        assert!(!launch_check_due(&s, Some(NOW + Duration::days(3)), NOW));
    }

    fn remote(updated_at: OffsetDateTime) -> BulkItem {
        BulkItem {
            id: "x".into(),
            kind: "default_cards".into(),
            updated_at,
            name: None,
            download_uri: None,
            jsonl_download_uri: Some("https://data.scryfall.io/d/d.jsonl.gz".into()),
            size: None,
            compressed_size: Some(56),
        }
    }

    #[test]
    fn compares_timestamps() {
        let t = datetime!(2026-12-19 22:06:40 UTC);
        assert_eq!(compare(None, &remote(t)), UpdateStatus::NotInstalled);
        assert_eq!(compare(Some(t), &remote(t)), UpdateStatus::UpToDate);
        assert_eq!(
            compare(Some(t), &remote(t - Duration::days(1))),
            UpdateStatus::UpToDate
        );
        assert_eq!(
            compare(Some(t - Duration::days(1)), &remote(t)),
            UpdateStatus::Available {
                updated_at: t,
                download_size: Some(56)
            }
        );
    }
}
