//! Structured errors for the Docker policy broker.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// A structured Docker policy broker failure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Error)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum BrokerError {
    /// The request violates the broker policy and was not forwarded.
    #[error("refused {field}: {reason}")]
    Refused {
        /// The refused field or request part.
        field: String,
        /// Why it was refused.
        reason: String,
    },
    /// The request is malformed and was not forwarded.
    #[error("malformed {field}: {reason}")]
    Malformed {
        /// The malformed field or request part.
        field: String,
        /// What is malformed.
        reason: String,
    },
    /// The Docker daemon could not be reached or failed the request.
    #[error("docker unavailable: {reason}")]
    Unavailable {
        /// Why Docker is unavailable.
        reason: String,
    },
    /// The caller did not present the node-local broker token.
    #[error("authentication failed")]
    Unauthorized,
    /// A frame exceeded the broker's frame bound.
    #[error("frame of {size} bytes exceeds the {limit}-byte limit")]
    FrameTooLarge {
        /// The frame size in bytes.
        size: usize,
        /// The maximum allowed size in bytes.
        limit: usize,
    },
    /// The IPC or HTTP stream carried malformed data.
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
