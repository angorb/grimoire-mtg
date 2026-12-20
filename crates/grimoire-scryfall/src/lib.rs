//! Scryfall access for Grimoire: the single shared HTTP client (NET-01..03), bulk
//! data download (DATA-01, DATA-02) and streaming ingest (DATA-03).
//!
//! Only this crate talks to the network.

pub mod bulk;
pub mod client;
pub mod images;
pub mod ingest;
pub mod model;
pub mod pipeline;
pub mod records;
pub mod update;

pub use bulk::{BulkIndex, BulkItem};
pub use client::{ClientConfig, DownloadProgress, HostPolicy, NetError, ScryfallClient};
pub use update::UpdateStatus;

/// The `User-Agent` sent on every request (NET-01).
pub fn user_agent() -> String {
    format!(
        "{}/{} (+{})",
        grimoire_core::APP_NAME,
        grimoire_core::VERSION,
        grimoire_core::PROJECT_URL
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_agent_names_app_version_and_url() {
        let ua = user_agent();
        assert!(ua.starts_with("Grimoire/"));
        assert!(ua.contains("(+https://"));
    }
}
