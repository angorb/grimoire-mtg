//! Where the local card data came from (DATA-08).

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

/// Provenance of the installed card database.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DataProvenance {
    /// Scryfall bulk file type, e.g. `default_cards`.
    pub bulk_type: String,
    /// `updated_at` of the bulk file, RFC 3339.
    #[serde(with = "time::serde::rfc3339")]
    #[cfg_attr(feature = "specta", specta(type = String))]
    pub updated_at: OffsetDateTime,
    /// When Grimoire downloaded and ingested it, RFC 3339.
    #[serde(with = "time::serde::rfc3339")]
    #[cfg_attr(feature = "specta", specta(type = String))]
    pub downloaded_at: OffsetDateTime,
    /// `updated_at` of the rulings file, if ingested.
    #[serde(with = "time::serde::rfc3339::option")]
    #[cfg_attr(feature = "specta", specta(type = Option<String>))]
    pub rulings_updated_at: Option<OffsetDateTime>,
    pub card_count: u32,
    pub printing_count: u32,
    pub set_count: u32,
    pub ruling_count: u32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    #[test]
    fn serializes_dates_as_rfc3339() {
        let p = DataProvenance {
            bulk_type: "default_cards".into(),
            updated_at: datetime!(2026-12-19 22:06:40 UTC),
            downloaded_at: datetime!(2026-12-20 09:00:00 UTC),
            rulings_updated_at: None,
            card_count: 1,
            printing_count: 2,
            set_count: 1,
            ruling_count: 0,
        };
        let json = serde_json::to_value(&p).unwrap();
        assert_eq!(json["updated_at"], "2026-12-19T22:06:40Z");
        let back: DataProvenance = serde_json::from_value(json).unwrap();
        assert_eq!(back, p);
    }
}
