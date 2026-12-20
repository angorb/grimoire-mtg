//! The bulk-data index (DATA-01, DATA-02).

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::client::{NetError, ScryfallClient};

/// Bulk file types Grimoire uses.
pub const DEFAULT_CARDS: &str = "default_cards";
pub const RULINGS: &str = "rulings";

/// One entry of `GET /bulk-data`.
///
/// Scryfall has served two shapes: `download_uri` + `size` (a JSON array) and,
/// currently, `jsonl_download_uri` + `compressed_size` (gzipped JSON Lines).
/// Both are accepted; URLs are always read from here, never hard-coded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BulkItem {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub download_uri: Option<String>,
    #[serde(default)]
    pub jsonl_download_uri: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub compressed_size: Option<u64>,
}

impl BulkItem {
    /// The URL to download: the compressed JSON Lines file when offered.
    pub fn file_uri(&self) -> Option<&str> {
        self.jsonl_download_uri
            .as_deref()
            .or(self.download_uri.as_deref())
    }

    /// Size in bytes of the file [`BulkItem::file_uri`] points to, if known.
    pub fn file_size(&self) -> Option<u64> {
        if self.jsonl_download_uri.is_some() {
            self.compressed_size
        } else {
            self.size
        }
    }

    /// A local file name for the download: the last path segment of its URL,
    /// which Scryfall timestamps (e.g. `default-cards-20261219220640.jsonl.gz`).
    pub fn file_name(&self) -> Option<String> {
        let url = reqwest::Url::parse(self.file_uri()?).ok()?;
        let name = url.path_segments()?.next_back()?.to_owned();
        let safe = !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
            && !name.starts_with('.');
        safe.then_some(name)
    }
}

#[derive(Debug, Deserialize)]
struct BulkList {
    data: Vec<BulkItem>,
}

/// The bulk-data index.
#[derive(Debug, Clone)]
pub struct BulkIndex {
    pub items: Vec<BulkItem>,
}

impl BulkIndex {
    /// Fetches `GET /bulk-data`.
    pub async fn fetch(client: &ScryfallClient) -> Result<Self, NetError> {
        let list: BulkList = client.api_json("/bulk-data").await?;
        Ok(BulkIndex { items: list.data })
    }

    /// The entry of a given type.
    pub fn get(&self, kind: &str) -> Option<&BulkItem> {
        self.items.iter().find(|i| i.kind == kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_both_index_shapes() {
        let current = r#"{"object":"bulk_data","id":"e2ef","type":"default_cards",
            "updated_at":"2026-12-19T22:06:40.019+00:00",
            "jsonl_download_uri":"https://data.scryfall.io/default-cards/default-cards-20261219220640.jsonl.gz",
            "compressed_size":56060575,"name":"Default Cards"}"#;
        let item: BulkItem = serde_json::from_str(current).unwrap();
        assert_eq!(item.file_size(), Some(56_060_575));
        assert_eq!(
            item.file_name().as_deref(),
            Some("default-cards-20261219220640.jsonl.gz")
        );

        let legacy = r#"{"id":"x","type":"rulings","updated_at":"2024-01-01T10:00:00.000+00:00",
            "download_uri":"https://data.scryfall.io/rulings/rulings-20240101100000.json",
            "size":23000000}"#;
        let item: BulkItem = serde_json::from_str(legacy).unwrap();
        assert_eq!(item.file_uri(), item.download_uri.as_deref());
        assert_eq!(item.file_size(), Some(23_000_000));
    }

    #[test]
    fn rejects_odd_file_names() {
        let mut item: BulkItem = serde_json::from_str(
            r#"{"id":"x","type":"rulings","updated_at":"2024-01-01T10:00:00Z",
                "download_uri":"https://data.scryfall.io/a/..%2F..%2Fetc"}"#,
        )
        .unwrap();
        assert_eq!(item.file_name(), None);
        item.download_uri = None;
        assert_eq!(item.file_name(), None);
    }
}
