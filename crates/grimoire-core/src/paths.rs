//! OS-standard locations for app data, cache and logs (TECH-08).

use std::path::{Path, PathBuf};

use serde::Serialize;

/// Reverse-DNS qualifier/organization used to derive the OS directories.
/// Must match the Tauri bundle identifier's prefix.
const QUALIFIER: &str = "io.github";
const ORGANIZATION: &str = "angorb";

/// Errors resolving or creating app directories.
#[derive(Debug, thiserror::Error)]
pub enum PathsError {
    #[error("could not determine the home directory for this user")]
    NoHomeDir,
    #[error("could not create directory {path}: {source}")]
    Create {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

/// Where Grimoire keeps its files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AppPaths {
    /// Durable data: card database, user database.
    pub data_dir: PathBuf,
    /// Re-creatable data: images, downloaded bulk files.
    pub cache_dir: PathBuf,
    /// Rotating log files (ARCH-06).
    pub log_dir: PathBuf,
}

impl AppPaths {
    /// Resolves the OS-standard directories (e.g. `~/Library/Application Support/…`
    /// on macOS, `%APPDATA%\…` on Windows, `$XDG_DATA_HOME/…` on Linux).
    pub fn from_os() -> Result<Self, PathsError> {
        let dirs = directories::ProjectDirs::from(QUALIFIER, ORGANIZATION, crate::APP_NAME)
            .ok_or(PathsError::NoHomeDir)?;
        let data_dir = dirs.data_dir().to_path_buf();
        Ok(AppPaths {
            log_dir: dirs.data_local_dir().join("logs"),
            cache_dir: dirs.cache_dir().to_path_buf(),
            data_dir,
        })
    }

    /// Puts everything under one root. Used by tests and portable setups.
    pub fn under(root: &Path) -> Self {
        AppPaths {
            data_dir: root.join("data"),
            cache_dir: root.join("cache"),
            log_dir: root.join("logs"),
        }
    }

    /// Creates the directories if they do not exist.
    pub fn ensure(&self) -> Result<(), PathsError> {
        for dir in [&self.data_dir, &self.cache_dir, &self.log_dir] {
            std::fs::create_dir_all(dir).map_err(|source| PathsError::Create {
                path: dir.clone(),
                source,
            })?;
        }
        Ok(())
    }

    /// The user database (decks, notes, settings), separate from card data (ARCH-02).
    pub fn user_db(&self) -> PathBuf {
        self.data_dir.join("user.sqlite")
    }

    /// Directory holding card database files and the pointer to the current one.
    pub fn card_db_dir(&self) -> PathBuf {
        self.data_dir.join("carddata")
    }

    /// Directory for downloaded bulk files.
    pub fn bulk_cache_dir(&self) -> PathBuf {
        self.cache_dir.join("bulk")
    }

    /// Directory for cached card images and symbols (IMG-01).
    pub fn image_cache_dir(&self) -> PathBuf {
        self.cache_dir.join("images")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn under_root_creates_all_dirs() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = AppPaths::under(tmp.path());
        paths.ensure().unwrap();
        assert!(paths.data_dir.is_dir());
        assert!(paths.cache_dir.is_dir());
        assert!(paths.log_dir.is_dir());
        assert!(paths.user_db().starts_with(&paths.data_dir));
    }

    #[test]
    fn os_dirs_resolve() {
        // Every CI runner has a home directory.
        let paths = AppPaths::from_os().unwrap();
        assert!(paths.data_dir.to_string_lossy().contains("rimoire"));
    }
}
