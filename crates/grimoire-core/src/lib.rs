//! Domain types shared by every Grimoire crate.
//!
//! This crate has no I/O beyond resolving directories and must never depend on
//! Tauri (ARCH-01).

pub mod cancel;
pub mod color;
pub mod deck;
pub mod format;
pub mod library;
pub mod markdown;
pub mod paths;
pub mod provenance;
pub mod settings;
pub mod types;

pub use cancel::CancelFlag;
pub use color::{Color, ColorSet};
pub use format::{Format, Layout, Legality, Rarity};
pub use paths::{AppPaths, PathsError};
pub use provenance::DataProvenance;
pub use settings::{GuidanceLevel, Settings, Theme, UpdateFrequency, UpdatePolicy};

/// Application name used for directories, logs and the User-Agent.
pub const APP_NAME: &str = "Grimoire";

/// Crate version, shared by the whole workspace.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Public project URL, used in the User-Agent (NET-01) and the About screen.
pub const PROJECT_URL: &str = env!("CARGO_PKG_REPOSITORY");
