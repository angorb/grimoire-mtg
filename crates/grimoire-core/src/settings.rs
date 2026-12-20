//! User settings. Persisted as JSON in the user database (ARCH-02); every field
//! has a default so older or newer settings blobs always load.

use serde::{Deserialize, Serialize};

/// What to do when newer card data is available (DATA-06, DATA-07).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum UpdatePolicy {
    /// Only check when the user presses "Check now".
    Manual,
    /// Check on launch and show an indicator; never download without consent.
    #[default]
    Notify,
    /// Check on launch and download + ingest automatically.
    Automatic,
}

/// How often the launch-time update check may run (DATA-07). The check never
/// runs more than once per 24 hours regardless (DATA-06).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum UpdateFrequency {
    Daily,
    #[default]
    Weekly,
}

impl UpdateFrequency {
    /// Minimum time between automatic checks.
    pub fn interval(self) -> time::Duration {
        match self {
            UpdateFrequency::Daily => time::Duration::days(1),
            UpdateFrequency::Weekly => time::Duration::weeks(1),
        }
    }
}

/// Novice guidance level (HELP-01).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum GuidanceLevel {
    Off,
    #[default]
    Light,
    Detailed,
}

/// Color theme (NFR-05).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

/// All user-adjustable settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default)]
pub struct Settings {
    pub update_policy: UpdatePolicy,
    pub update_frequency: UpdateFrequency,
    pub guidance_level: GuidanceLevel,
    pub theme: Theme,
    /// Image cache size cap in MiB (IMG-04).
    pub image_cache_cap_mb: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            update_policy: UpdatePolicy::Notify,
            update_frequency: UpdateFrequency::Weekly,
            guidance_level: GuidanceLevel::Light,
            theme: Theme::System,
            image_cache_cap_mb: 2048,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_spec() {
        let s = Settings::default();
        assert_eq!(s.update_policy, UpdatePolicy::Notify); // DATA-07
        assert_eq!(s.update_frequency, UpdateFrequency::Weekly); // DATA-07
        assert_eq!(s.guidance_level, GuidanceLevel::Light); // HELP-01
        assert_eq!(s.image_cache_cap_mb, 2048); // IMG-04
    }

    #[test]
    fn missing_and_unknown_fields_are_tolerated() {
        let s: Settings =
            serde_json::from_str(r#"{"update_policy":"manual","from_the_future":1}"#).unwrap();
        assert_eq!(s.update_policy, UpdatePolicy::Manual);
        assert_eq!(s.theme, Theme::System);
    }
}
