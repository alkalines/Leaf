//! Environment configuration for the Incus executor binary.
//!
//! The deployment names the private IPC socket, the Incus daemon socket, the
//! executor's own state directory, the data roots it may touch, and the
//! node-local token. The token comes from `LEAF_INCUS_EXECUTOR_TOKEN` when set,
//! otherwise from the `token` file beside the socket that the node entrypoint
//! creates. A missing or malformed value is a startup error; the executor
//! never falls back to TCP or the Incus state directory.

use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use incus_executor::TOKEN_ENV;

/// Environment variable naming the executor's private Unix socket.
pub const IPC_ENV: &str = "LEAF_INCUS_IPC";
/// Environment variable naming the Incus daemon unix socket.
pub const INCUS_SOCKET_ENV: &str = "INCUS_SOCKET";
/// Environment variable naming the executor's own state directory.
pub const STATE_DIR_ENV: &str = "LEAF_INCUS_STATE_DIR";
/// Environment variable listing the data roots the executor may touch,
/// separated by colons.
pub const DATA_ROOTS_ENV: &str = "LEAF_INCUS_DATA_ROOTS";
/// Default Incus daemon socket.
const DEFAULT_INCUS_SOCKET: &str = "/var/lib/incus/unix.socket";
/// Default data roots under the node state directory.
const DEFAULT_DATA_ROOTS: &str = "/var/lib/leaf/volumes:/var/lib/leaf/backups";
/// Directory under the IPC volume that holds the executor's own state.
const STATE_DIR_NAME: &str = "state";
/// File name of the shared node-local token beside an IPC socket.
const TOKEN_FILE_NAME: &str = "token";

/// The validated configuration of the Incus executor process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceConfig {
    ipc_socket: PathBuf,
    incus_socket: PathBuf,
    state_dir: PathBuf,
    data_roots: Vec<PathBuf>,
    token: String,
}

impl ServiceConfig {
    /// Read the configuration from the process environment.
    ///
    /// # Errors
    ///
    /// Returns an error naming the missing or invalid variable, or the token
    /// file when no token environment variable is set.
    pub fn from_env() -> Result<Self> {
        Self::from_lookup(&|name| std::env::var(name).ok())
    }

    /// Read the configuration through `lookup`, which maps a variable name to
    /// its value.
    ///
    /// # Errors
    ///
    /// Returns an error naming the missing or invalid variable, or the token
    /// file when no token environment variable is set.
    pub fn from_lookup(lookup: &dyn Fn(&str) -> Option<String>) -> Result<Self> {
        let ipc_socket = absolute_path(IPC_ENV, &required(lookup, IPC_ENV)?)?;
        let incus = lookup(INCUS_SOCKET_ENV)
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_INCUS_SOCKET.to_owned());
        let incus_socket = absolute_path(INCUS_SOCKET_ENV, &incus)?;
        let state_dir = match lookup(STATE_DIR_ENV).filter(|value| !value.trim().is_empty()) {
            Some(value) => absolute_path(STATE_DIR_ENV, &value)?,
            None => ipc_socket
                .parent()
                .unwrap_or_else(|| Path::new("/"))
                .join(STATE_DIR_NAME),
        };
        let raw_roots = lookup(DATA_ROOTS_ENV)
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_DATA_ROOTS.to_owned());
        let mut data_roots = Vec::new();
        for raw in raw_roots.split(':').filter(|part| !part.trim().is_empty()) {
            data_roots.push(absolute_path(DATA_ROOTS_ENV, raw.trim())?);
        }
        if data_roots.is_empty() {
            bail!("{DATA_ROOTS_ENV} must name at least one data root");
        }
        let token = resolve_token(lookup, TOKEN_ENV, &ipc_socket)?;
        Ok(Self {
            ipc_socket,
            incus_socket,
            state_dir,
            data_roots,
            token,
        })
    }

    /// The private Unix socket the executor serves.
    #[must_use]
    pub fn ipc_socket(&self) -> &Path {
        &self.ipc_socket
    }

    /// The Incus daemon unix socket.
    #[must_use]
    pub fn incus_socket(&self) -> &Path {
        &self.incus_socket
    }

    /// The executor's own state directory.
    #[must_use]
    pub fn state_dir(&self) -> &Path {
        &self.state_dir
    }

    /// The data roots the executor may touch.
    #[must_use]
    pub fn data_roots(&self) -> &[PathBuf] {
        &self.data_roots
    }

    /// The node-local secret that authenticates IPC callers.
    #[must_use]
    pub fn token(&self) -> &str {
        &self.token
    }
}

fn required(lookup: &dyn Fn(&str) -> Option<String>, name: &str) -> Result<String> {
    lookup(name)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| anyhow::anyhow!("{name} is not set"))
}

fn absolute_path(name: &str, value: &str) -> Result<PathBuf> {
    let path = PathBuf::from(value);
    if !path.is_absolute() {
        bail!("{name} must be an absolute path, got {value}");
    }
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        bail!("{name} must not contain `..`");
    }
    Ok(path)
}

fn resolve_token(
    lookup: &dyn Fn(&str) -> Option<String>,
    env: &str,
    socket: &Path,
) -> Result<String> {
    if let Some(value) = lookup(env)
        && !value.trim().is_empty()
    {
        return Ok(value);
    }
    let path = socket
        .parent()
        .unwrap_or_else(|| Path::new("/"))
        .join(TOKEN_FILE_NAME);
    let contents = std::fs::read_to_string(&path).with_context(|| {
        format!(
            "{env} is not set and token file {} cannot be read",
            path.display()
        )
    })?;
    let token = contents.trim();
    if token.is_empty() {
        bail!("token file {} is empty", path.display());
    }
    Ok(token.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let pairs: Vec<(String, String)> = pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.clone())
        }
    }

    #[test]
    fn reads_the_ipc_socket_incus_socket_roots_and_token() {
        let config = ServiceConfig::from_lookup(&lookup(&[
            (IPC_ENV, "/run/leaf/incus/executor.sock"),
            (INCUS_SOCKET_ENV, "/var/lib/incus/unix.socket"),
            (STATE_DIR_ENV, "/run/leaf/incus/state"),
            (DATA_ROOTS_ENV, "/var/lib/leaf/volumes:/srv/leaf/backups"),
            (TOKEN_ENV, "node-local-secret"),
        ]))
        .expect("valid configuration");

        assert_eq!(
            config.ipc_socket(),
            Path::new("/run/leaf/incus/executor.sock")
        );
        assert_eq!(
            config.incus_socket(),
            Path::new("/var/lib/incus/unix.socket")
        );
        assert_eq!(config.state_dir(), Path::new("/run/leaf/incus/state"));
        assert_eq!(
            config.data_roots(),
            [
                PathBuf::from("/var/lib/leaf/volumes"),
                PathBuf::from("/srv/leaf/backups")
            ]
        );
        assert_eq!(config.token(), "node-local-secret");
    }

    #[test]
    fn defaults_the_daemon_socket_state_dir_and_data_roots() {
        let config = ServiceConfig::from_lookup(&lookup(&[
            (IPC_ENV, "/run/leaf/incus/executor.sock"),
            (TOKEN_ENV, "node-local-secret"),
        ]))
        .expect("valid configuration");

        assert_eq!(
            config.incus_socket(),
            Path::new("/var/lib/incus/unix.socket")
        );
        assert_eq!(config.state_dir(), Path::new("/run/leaf/incus/state"));
        assert_eq!(
            config.data_roots(),
            [
                PathBuf::from("/var/lib/leaf/volumes"),
                PathBuf::from("/var/lib/leaf/backups")
            ]
        );
    }

    #[test]
    fn missing_ipc_socket_is_refused() {
        let error = ServiceConfig::from_lookup(&lookup(&[(TOKEN_ENV, "secret")]))
            .expect_err("ipc socket is required");
        assert!(error.to_string().contains(IPC_ENV), "{error}");
    }

    #[test]
    fn missing_token_names_the_environment_and_token_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let socket = dir.path().join("executor.sock");
        let error =
            ServiceConfig::from_lookup(&lookup(&[(IPC_ENV, socket.to_str().expect("utf-8 path"))]))
                .expect_err("token is required");
        let message = error.to_string();
        assert!(message.contains(TOKEN_ENV), "{message}");
        assert!(message.contains("token"), "{message}");
    }

    #[test]
    fn token_file_beside_the_socket_is_used_when_no_token_variable_is_set() {
        let dir = tempfile::tempdir().expect("tempdir");
        let socket = dir.path().join("executor.sock");
        std::fs::write(dir.path().join(TOKEN_FILE_NAME), "shared-secret\n").expect("token file");
        let config =
            ServiceConfig::from_lookup(&lookup(&[(IPC_ENV, socket.to_str().expect("utf-8 path"))]))
                .expect("token file configuration");

        assert_eq!(config.token(), "shared-secret");
    }

    #[test]
    fn relative_paths_and_empty_root_lists_are_refused() {
        let error = ServiceConfig::from_lookup(&lookup(&[
            (IPC_ENV, "executor.sock"),
            (TOKEN_ENV, "secret"),
        ]))
        .expect_err("relative socket");
        assert!(error.to_string().contains(IPC_ENV), "{error}");

        let error = ServiceConfig::from_lookup(&lookup(&[
            (IPC_ENV, "/run/leaf/incus/executor.sock"),
            (DATA_ROOTS_ENV, " : "),
            (TOKEN_ENV, "secret"),
        ]))
        .expect_err("empty roots");
        assert!(error.to_string().contains(DATA_ROOTS_ENV), "{error}");
    }
}
