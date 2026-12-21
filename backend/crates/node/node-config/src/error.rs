//! Typed errors for node configuration validation and persistence.

use thiserror::Error;

/// The category of a field validation error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldErrorKind {
    /// The value is invalid and cannot be applied.
    Invalid,
    /// The value is valid but requires a node restart to take effect.
    RestartRequired,
}

/// One structured validation failure tied to a document field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldError {
    /// Dotted path of the offending field, such as `pools[0].driver`.
    pub field: String,
    /// Human-readable reason the field was rejected.
    pub reason: String,
    /// Whether the field needs a restart rather than a corrected value.
    pub kind: FieldErrorKind,
}

impl FieldError {
    /// Builds an invalid-value error for `field`.
    #[must_use]
    pub(crate) fn invalid(field: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            field: field.into(),
            reason: reason.into(),
            kind: FieldErrorKind::Invalid,
        }
    }

    /// Builds a restart-required error for `field`.
    #[must_use]
    pub(crate) fn restart_required(field: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            field: field.into(),
            reason: reason.into(),
            kind: FieldErrorKind::RestartRequired,
        }
    }

    /// Returns this error with `prefix` prepended to its field path.
    #[must_use]
    pub(crate) fn with_prefix(self, prefix: &str) -> Self {
        Self {
            field: format!("{prefix}.{}", self.field),
            ..self
        }
    }
}

/// Errors returned by the node configuration store.
#[derive(Debug, Error)]
pub enum ConfigError {
    /// The configuration file could not be read or written.
    #[error("configuration I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// The configuration file or document is not valid YAML for its schema.
    #[error("configuration YAML error: {0}")]
    Yaml(#[from] serde_yaml::Error),
    /// The configuration carries a schema version this crate does not support.
    #[error("unsupported schema version {found}; supported version is {supported}")]
    UnsupportedSchemaVersion {
        /// The version found in the configuration.
        found: u32,
        /// The version this crate reads and writes.
        supported: u32,
    },
    /// The desired document failed local validation.
    #[error("invalid desired configuration: {errors:?}")]
    InvalidDesired {
        /// Structured field errors describing every rejected field.
        errors: Vec<FieldError>,
    },
    /// The desired document changes a setting that only a restart can apply.
    #[error("desired configuration requires a restart: {errors:?}")]
    RestartRequired {
        /// Structured field errors flagged as restart-required.
        errors: Vec<FieldError>,
    },
    /// The bootstrap section failed validation.
    #[error("invalid bootstrap configuration: {errors:?}")]
    InvalidBootstrap {
        /// Structured field errors describing every rejected field.
        errors: Vec<FieldError>,
    },
    /// The applied-revision bookkeeping failed validation.
    #[error("invalid applied configuration state: {errors:?}")]
    InvalidApplied {
        /// Structured field errors describing every rejected field.
        errors: Vec<FieldError>,
    },
    /// The pushed revision is older than, or conflicts with, the applied revision.
    #[error("revision {pushed} rejected: current revision is {current}")]
    RevisionConflict {
        /// The revision carried by the rejected document.
        pushed: u64,
        /// The revision currently applied by the node.
        current: u64,
    },
    /// Another thread panicked while holding the store lock.
    #[error("configuration store lock is poisoned")]
    LockPoisoned,
}

/// Maps desired-document validation errors to the store error variant.
///
/// A document whose only failures are restart-required is reported as
/// [`ConfigError::RestartRequired`]; any other failure is
/// [`ConfigError::InvalidDesired`].
pub(crate) fn desired_validation_error(errors: Vec<FieldError>) -> ConfigError {
    let all_restart_required = errors
        .iter()
        .all(|error| error.kind == FieldErrorKind::RestartRequired);
    if all_restart_required {
        ConfigError::RestartRequired { errors }
    } else {
        ConfigError::InvalidDesired { errors }
    }
}
