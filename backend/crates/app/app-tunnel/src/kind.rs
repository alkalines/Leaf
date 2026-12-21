//! Tunnel stream kinds and the actions a stream request carries.
//!
//! These mirror the unified node tunnel protocol. The agent-client adapter maps
//! them onto the wire protocol so the application layer stays free of protocol
//! dependencies.

use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// The scoped stream kinds the unified tunnel carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TunnelKind {
    /// Console input, output, and resize.
    Console,
    /// Opaque RFB bytes for a VNC session.
    Vnc,
    /// File listing, reads, writes, uploads, and downloads.
    File,
    /// Streamed backup archives.
    Backup,
    /// Instance transfer progress and bytes.
    Transfer,
    /// Install-log output.
    InstallLog,
    /// Panel-terminated SFTP gateway relay.
    Sftp,
    /// Activity, callbacks, and node events.
    Events,
}

impl TunnelKind {
    /// Every kind, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 8] {
        [
            Self::Console,
            Self::Vnc,
            Self::File,
            Self::Backup,
            Self::Transfer,
            Self::InstallLog,
            Self::Sftp,
            Self::Events,
        ]
    }

    /// The stable `snake_case` name the wire and error messages use.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Console => "console",
            Self::Vnc => "vnc",
            Self::File => "file",
            Self::Backup => "backup",
            Self::Transfer => "transfer",
            Self::InstallLog => "install_log",
            Self::Sftp => "sftp",
            Self::Events => "events",
        }
    }

    /// The capability action a stream of this kind requires.
    #[must_use]
    pub fn action(self) -> &'static str {
        match self {
            Self::Console => "tunnel.console",
            Self::Vnc => "tunnel.vnc",
            Self::File => "tunnel.file",
            Self::Backup => "tunnel.backup",
            Self::Transfer => "tunnel.transfer",
            Self::InstallLog => "tunnel.install_log",
            Self::Sftp => "tunnel.sftp",
            Self::Events => "tunnel.events",
        }
    }
}

impl fmt::Display for TunnelKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for TunnelKind {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::all()
            .into_iter()
            .find(|kind| kind.as_str() == text)
            .ok_or_else(|| DomainError::validation("kind", format!("unknown tunnel kind `{text}`")))
    }
}

/// The operation a user requests on a tunnel stream.
///
/// The capability action remains `tunnel.<kind>`; the operation selects the
/// concrete server permission checked before the stream opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TunnelAction {
    /// Open a generic stream of the kind.
    Open,
    /// List or read the stream's content.
    Read,
    /// Read one file's content.
    ReadContent,
    /// Create a new file or object.
    Create,
    /// Write or upload content.
    Write,
    /// Delete a file or object.
    Delete,
    /// Archive or extract files.
    Archive,
    /// Download an object or archive.
    Download,
    /// Restore from a backup.
    Restore,
    /// Cancel an in-progress operation.
    Cancel,
}

impl TunnelAction {
    /// The stable `snake_case` name used in errors.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Read => "read",
            Self::ReadContent => "read_content",
            Self::Create => "create",
            Self::Write => "write",
            Self::Delete => "delete",
            Self::Archive => "archive",
            Self::Download => "download",
            Self::Restore => "restore",
            Self::Cancel => "cancel",
        }
    }
}
