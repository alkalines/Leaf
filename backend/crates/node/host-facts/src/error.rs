//! Structured failures of the host facts service and its IPC transport.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// A structured host facts failure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Error)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum HostFactsError {
    /// The host could not report its facts.
    #[error("host facts unavailable: {reason}")]
    Unavailable {
        /// Why the host facts could not be read.
        reason: String,
    },
    /// A value failed its invariant at construction.
    #[error("invalid {field}: {reason}")]
    Validation {
        /// The invalid field.
        field: String,
        /// Why the field is invalid.
        reason: String,
    },
    /// The caller did not present the node-local host facts token.
    #[error("authentication failed")]
    Unauthorized,
    /// A frame exceeded the service's frame bound.
    #[error("frame of {size} bytes exceeds the {limit}-byte limit")]
    FrameTooLarge {
        /// The frame size in bytes.
        size: usize,
        /// The maximum allowed size in bytes.
        limit: usize,
    },
    /// The IPC stream carried malformed data.
    #[error("protocol error: {message}")]
    Protocol {
        /// What went wrong on the stream.
        message: String,
    },
    /// The IPC transport failed.
    #[error("io error: {message}")]
    Io {
        /// The underlying transport error.
        message: String,
    },
}

pub(crate) fn validation(field: &str, reason: impl Into<String>) -> HostFactsError {
    HostFactsError::Validation {
        field: field.to_owned(),
        reason: reason.into(),
    }
}
