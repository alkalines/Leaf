//! Structured configuration failures of the `UPnP` service.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// A structured `UPnP` service configuration failure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Error)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum UpnpServiceError {
    /// A configuration value failed validation.
    #[error("invalid {field}: {reason}")]
    Validation {
        /// The invalid field.
        field: String,
        /// Why the field is invalid.
        reason: String,
    },
}

pub(crate) fn validation(field: &str, reason: impl Into<String>) -> UpnpServiceError {
    UpnpServiceError::Validation {
        field: field.to_owned(),
        reason: reason.into(),
    }
}
