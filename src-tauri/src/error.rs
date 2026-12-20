//! Errors returned to the frontend (ARCH-05): a plain-language message plus
//! technical details for the "copy details" button.

use serde::Serialize;

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct AppError {
    /// One sentence a user can act on.
    pub message: String,
    /// Full error chain, for bug reports.
    pub details: String,
}

impl AppError {
    pub fn new(message: impl Into<String>, err: impl Into<anyhow::Error>) -> Self {
        let err = err.into();
        tracing::error!(error = %format!("{err:#}"), "command failed");
        AppError {
            message: message.into(),
            details: format!("{err:#}"),
        }
    }

    /// An error with no underlying cause beyond the message.
    pub fn message(message: &str) -> Self {
        AppError::new(message, anyhow::anyhow!("{message}"))
    }
}

pub type CmdResult<T> = Result<T, AppError>;
