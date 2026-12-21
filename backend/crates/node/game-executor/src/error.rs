//! Structured errors for the game executor.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// A structured game executor failure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Error)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum GameExecutorError {
    /// A configuration value failed validation.
    #[error("invalid {field}: {reason}")]
    Validation {
        /// The invalid field.
        field: String,
        /// Why the field is invalid.
        reason: String,
    },
    /// A configuration value references a forbidden host path or credential.
    #[error("forbidden {field}: {reason}")]
    Forbidden {
        /// The refused field.
        field: String,
        /// Why it is refused.
        reason: String,
    },
    /// The Wings process could not be spawned.
    #[error("cannot spawn wings: {reason}")]
    SpawnFailed {
        /// Why spawning failed.
        reason: String,
    },
    /// The Wings process could not be stopped.
    #[error("cannot stop wings: {reason}")]
    StopFailed {
        /// Why stopping failed.
        reason: String,
    },
    /// A filesystem operation failed.
    #[error("io error: {message}")]
    Io {
        /// The underlying failure.
        message: String,
    },
}
