//! The local address the Wings shim listens on.
//!
//! The shim answers only Wings on the same node, so it must never bind a
//! public interface: only a loopback TCP address or a Unix domain socket is
//! accepted.

use std::fmt;
use std::net::SocketAddr;
use std::os::unix::fs::FileTypeExt;
use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::Shim;

/// Why a shim bind address was refused.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ShimBindError {
    /// The address is neither loopback nor a Unix socket.
    #[error("the wings shim must bind loopback or a Unix socket, not `{0}`")]
    NotLocal(String),
}

/// A validated address the Wings shim may listen on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShimBind {
    /// A loopback TCP socket.
    Loopback(SocketAddr),
    /// A Unix domain socket path.
    Unix(PathBuf),
}

impl ShimBind {
    /// Parse and validate a shim bind address.
    ///
    /// Accepts a loopback `host:port` (`127.0.0.0/8`, `::1`, or `localhost`)
    /// or an absolute Unix socket path, optionally prefixed with `unix://`.
    ///
    /// # Errors
    ///
    /// Returns [`ShimBindError::NotLocal`] for any other address.
    pub fn parse(address: &str) -> Result<Self, ShimBindError> {
        let trimmed = address.trim();
        if trimmed.is_empty() {
            return Err(ShimBindError::NotLocal(address.to_owned()));
        }
        if let Some(path) = trimmed
            .strip_prefix("unix://")
            .or_else(|| trimmed.strip_prefix("unix:"))
        {
            return unix_socket(path, address);
        }
        if trimmed.starts_with('/') {
            return unix_socket(trimmed, address);
        }
        if let Ok(socket) = trimmed.parse::<SocketAddr>() {
            if socket.ip().is_loopback() {
                return Ok(Self::Loopback(socket));
            }
            return Err(ShimBindError::NotLocal(address.to_owned()));
        }
        if let Some((host, port)) = trimmed.rsplit_once(':')
            && host == "localhost"
            && let Ok(port) = port.parse::<u16>()
            && let Ok(socket) = format!("127.0.0.1:{port}").parse::<SocketAddr>()
        {
            return Ok(Self::Loopback(socket));
        }
        Err(ShimBindError::NotLocal(address.to_owned()))
    }
}

fn unix_socket(path: &str, original: &str) -> Result<ShimBind, ShimBindError> {
    if path.starts_with('/') && !path.contains('\0') {
        Ok(ShimBind::Unix(PathBuf::from(path)))
    } else {
        Err(ShimBindError::NotLocal(original.to_owned()))
    }
}

impl fmt::Display for ShimBind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Loopback(socket) => write!(formatter, "{socket}"),
            Self::Unix(path) => write!(formatter, "unix://{}", path.display()),
        }
    }
}

/// Why the shim could not serve.
#[derive(Debug, Error)]
pub enum ShimServeError {
    /// The bind address is not local.
    #[error(transparent)]
    Bind(#[from] ShimBindError),
    /// The listener failed to bind or serve.
    #[error("the wings shim listener failed: {0}")]
    Io(#[from] std::io::Error),
}

/// A bound local listener for the Wings shim.
#[derive(Debug)]
pub enum ShimListener {
    /// A loopback TCP listener.
    Tcp(tokio::net::TcpListener),
    /// A Unix domain socket listener.
    Unix(tokio::net::UnixListener),
}

impl ShimListener {
    /// Bind `bind`, refusing non-local addresses.
    ///
    /// A Unix socket is created with mode `0600`; an existing socket at the
    /// path is treated as stale and replaced, while any other file is left
    /// untouched and the bind fails.
    ///
    /// # Errors
    ///
    /// Returns [`ShimServeError::Io`] when the listener cannot bind or the
    /// Unix socket path cannot be prepared.
    pub async fn bind(bind: &ShimBind) -> Result<Self, ShimServeError> {
        match bind {
            ShimBind::Loopback(socket) => {
                Ok(Self::Tcp(tokio::net::TcpListener::bind(socket).await?))
            }
            ShimBind::Unix(path) => {
                prepare_unix_socket(path)?;
                let listener = tokio::net::UnixListener::bind(path)?;
                set_private_socket(path)?;
                Ok(Self::Unix(listener))
            }
        }
    }

    /// Serve the shim router on this listener.
    ///
    /// # Errors
    ///
    /// Returns [`ShimServeError::Io`] when the listener stops with an error.
    pub async fn serve(self, shim: Shim) -> Result<(), ShimServeError> {
        match self {
            Self::Tcp(listener) => axum::serve(listener, shim.router()).await?,
            Self::Unix(listener) => axum::serve(listener, shim.router()).await?,
        }
        Ok(())
    }
}

fn prepare_unix_socket(path: &Path) -> Result<(), ShimServeError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_socket() => {
            std::fs::remove_file(path)?;
            Ok(())
        }
        Ok(_) => Err(ShimServeError::Io(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!(
                "refusing to replace the non-socket file at {}",
                path.display()
            ),
        ))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(ShimServeError::Io(error)),
    }
}

fn set_private_socket(path: &Path) -> Result<(), ShimServeError> {
    use std::os::unix::fs::PermissionsExt;

    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(())
}

/// Validate `address`, bind the shim listener there, and serve the router.
///
/// # Errors
///
/// Returns [`ShimServeError::Bind`] for a non-loopback TCP address and
/// [`ShimServeError::Io`] when the listener cannot bind or stops with an error.
pub async fn serve(shim: Shim, address: &str) -> Result<(), ShimServeError> {
    let bind = ShimBind::parse(address)?;
    let listener = ShimListener::bind(&bind).await?;
    listener.serve(shim).await
}
