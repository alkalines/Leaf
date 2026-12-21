//! The unique node-local credential Wings uses to reach the shim.
//!
//! The credential is generated from operating system randomness, kept out of
//! logs, and stored in a `0600` file with an atomic rename. It is deliberately
//! distinct from panel-issued node credentials, which the shim never accepts.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use thiserror::Error;

/// Prefixes reserved for panel-issued node credentials.
pub const PANEL_CREDENTIAL_PREFIXES: &[&str] = &["leafnode_read_", "leafenroll_"];

/// The shortest accepted node-local credential.
const MIN_LENGTH: usize = 16;
/// The longest accepted node-local credential.
const MAX_LENGTH: usize = 256;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Why a node-local credential or its file was refused.
#[derive(Debug, Error)]
pub enum CredentialError {
    /// The value is outside the accepted length range.
    #[error("the node-local credential must be 16 to 256 characters")]
    Length,
    /// The value contains whitespace or control characters.
    #[error("the node-local credential must not contain whitespace or control characters")]
    Characters,
    /// The token id is not a valid node identifier.
    #[error(
        "the token id must be non-empty and must not contain whitespace, control characters, or a dot"
    )]
    InvalidTokenId,
    /// The value reuses a panel credential prefix.
    #[error("the node-local credential must not reuse a panel credential prefix")]
    PanelPrefix,
    /// The value matches a panel node credential.
    #[error("the node-local credential must differ from the panel node credential")]
    PanelValue,
    /// The credential file is readable or writable by other users.
    #[error("the credential file {0} is accessible by other users; expected mode 0600")]
    InsecurePermissions(PathBuf),
    /// Operating system randomness was unavailable.
    #[error("cannot read operating system randomness: {0}")]
    Randomness(String),
    /// The credential file could not be read or written.
    #[error("the credential file {path}: {source}")]
    Io {
        /// The credential file path.
        path: PathBuf,
        /// The operating system error.
        source: std::io::Error,
    },
}

/// A validated node-local credential, distinct from panel credentials.
#[derive(Clone, PartialEq, Eq)]
pub struct NodeLocalCredential(String);

impl NodeLocalCredential {
    /// Validate a node-local credential.
    ///
    /// # Errors
    ///
    /// Returns [`CredentialError::Length`] or [`CredentialError::Characters`]
    /// for a malformed value and [`CredentialError::PanelPrefix`] when it
    /// reuses a panel credential prefix.
    pub fn new(secret: impl Into<String>) -> Result<Self, CredentialError> {
        let secret = secret.into();
        if secret.len() < MIN_LENGTH || secret.len() > MAX_LENGTH {
            return Err(CredentialError::Length);
        }
        if secret
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
        {
            return Err(CredentialError::Characters);
        }
        let lower = secret.to_ascii_lowercase();
        if PANEL_CREDENTIAL_PREFIXES
            .iter()
            .any(|prefix| lower.contains(prefix))
        {
            return Err(CredentialError::PanelPrefix);
        }
        Ok(Self(secret))
    }

    /// Generate a credential from operating system randomness.
    ///
    /// # Errors
    ///
    /// Returns [`CredentialError::Randomness`] when the operating system
    /// random source cannot be read.
    pub fn generate() -> Result<Self, CredentialError> {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes)
            .map_err(|error| CredentialError::Randomness(error.to_string()))?;
        Self::new(hex_encode(&bytes))
    }

    /// Load the credential at `path`, or generate and store a new one.
    ///
    /// The file is written atomically with mode `0600`; an existing file with
    /// group or world permissions is refused instead of being trusted.
    ///
    /// # Errors
    ///
    /// Returns [`CredentialError`] when the existing file is unreadable,
    /// insecure, or invalid, or when a new file cannot be written.
    pub fn load_or_generate(path: impl AsRef<Path>) -> Result<Self, CredentialError> {
        let path = path.as_ref();
        match std::fs::read_to_string(path) {
            Ok(contents) => {
                ensure_private(path)?;
                let secret = contents.trim_end_matches(['\r', '\n']);
                Self::new(secret)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let credential = Self::generate()?;
                write_credential(path, &credential)?;
                Ok(credential)
            }
            Err(error) => Err(CredentialError::Io {
                path: path.to_path_buf(),
                source: error,
            }),
        }
    }

    /// Replace the credential file at `path` with a fresh credential.
    ///
    /// The caller must also rotate the shim and reload Wings so the old
    /// credential stops being accepted everywhere.
    ///
    /// # Errors
    ///
    /// Returns [`CredentialError`] when randomness or the atomic write fails.
    pub fn rotate(path: impl AsRef<Path>) -> Result<Self, CredentialError> {
        let credential = Self::generate()?;
        write_credential(path.as_ref(), &credential)?;
        Ok(credential)
    }

    /// Expose the secret for delivery to Wings.
    ///
    /// Callers must keep the value out of logs and diagnostics.
    #[must_use]
    pub fn expose_secret(&self) -> &str {
        &self.0
    }

    /// Refuse a value that equals any panel-issued node credential.
    ///
    /// # Errors
    ///
    /// Returns [`CredentialError::PanelValue`] when the value matches one of
    /// `panel_credentials`.
    pub fn reject_panel_values(&self, panel_credentials: &[&str]) -> Result<(), CredentialError> {
        if panel_credentials
            .iter()
            .any(|panel| !panel.is_empty() && *panel == self.0)
        {
            return Err(CredentialError::PanelValue);
        }
        Ok(())
    }
}

impl std::fmt::Debug for NodeLocalCredential {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("NodeLocalCredential([redacted])")
    }
}

fn ensure_private(path: &Path) -> Result<(), CredentialError> {
    use std::os::unix::fs::PermissionsExt;

    let metadata = std::fs::metadata(path).map_err(|error| CredentialError::Io {
        path: path.to_path_buf(),
        source: error,
    })?;
    if metadata.permissions().mode() & 0o077 != 0 {
        return Err(CredentialError::InsecurePermissions(path.to_path_buf()));
    }
    Ok(())
}

fn write_credential(path: &Path, credential: &NodeLocalCredential) -> Result<(), CredentialError> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent).map_err(|error| CredentialError::Io {
        path: path.to_path_buf(),
        source: error,
    })?;
    let name = path
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .ok_or_else(|| CredentialError::Io {
            path: path.to_path_buf(),
            source: std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "the credential file name is not valid UTF-8",
            ),
        })?;
    let sequence = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temporary = parent.join(format!(".{name}.tmp-{}-{sequence}", std::process::id()));

    let result = write_and_rename(&temporary, path, parent, credential.expose_secret());
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

fn write_and_rename(
    temporary: &Path,
    destination: &Path,
    parent: &Path,
    secret: &str,
) -> Result<(), CredentialError> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true).mode(0o600);
    let mut file = options
        .open(temporary)
        .map_err(|error| CredentialError::Io {
            path: temporary.to_path_buf(),
            source: error,
        })?;
    file.write_all(secret.as_bytes())
        .map_err(|error| CredentialError::Io {
            path: temporary.to_path_buf(),
            source: error,
        })?;
    file.write_all(b"\n").map_err(|error| CredentialError::Io {
        path: temporary.to_path_buf(),
        source: error,
    })?;
    file.sync_all().map_err(|error| CredentialError::Io {
        path: temporary.to_path_buf(),
        source: error,
    })?;
    drop(file);
    std::fs::set_permissions(temporary, std::fs::Permissions::from_mode(0o600)).map_err(
        |error| CredentialError::Io {
            path: temporary.to_path_buf(),
            source: error,
        },
    )?;
    std::fs::rename(temporary, destination).map_err(|error| CredentialError::Io {
        path: destination.to_path_buf(),
        source: error,
    })?;
    if let Ok(directory) = std::fs::File::open(parent) {
        let _ = directory.sync_all();
    }
    Ok(())
}

fn hex_encode(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        encoded.push(char::from(DIGITS[usize::from(byte >> 4)]));
        encoded.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    encoded
}
