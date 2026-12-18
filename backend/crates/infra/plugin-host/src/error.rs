//! Errors returned by the extension host.

use thiserror::Error;

use crate::manifest::ExtensionId;

/// A lifecycle, archive, or sandbox failure raised by the extension host.
#[derive(Debug, Error)]
pub enum ExtensionError {
    /// The manifest, archive, or argument failed validation.
    #[error("invalid extension: {0}")]
    Validation(String),

    /// The requested extension is not installed.
    #[error("extension `{0}` is not installed")]
    NotFound(ExtensionId),

    /// The extension cannot run on this panel or API version.
    #[error("incompatible extension: {0}")]
    Incompatible(String),

    /// The host is in safe mode and refuses to load or enable extensions.
    #[error("extensions are disabled while safe mode is enabled")]
    SafeMode,

    /// The uploaded archive is malformed or exceeds the import limits.
    #[error("invalid archive: {0}")]
    Archive(String),

    /// An archive entry would escape the extraction directory.
    #[error("archive entry escapes the extraction directory: {0}")]
    Traversal(String),

    /// The archive checksum does not match the supplied value.
    #[error("archive checksum mismatch")]
    ChecksumMismatch,

    /// A filesystem operation failed.
    #[error("extension filesystem error: {0}")]
    Io(String),

    /// The extension module failed to compile or execute.
    #[error("extension runtime error: {0}")]
    Runtime(String),

    /// The settings update is not valid for the extension.
    #[error("invalid extension settings: {0}")]
    Settings(String),

    /// A required external service is unavailable.
    #[error("extension service unavailable: {0}")]
    Unavailable(String),
}

impl From<std::io::Error> for ExtensionError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}
