//! Environment configuration for the firewall executor binary.
//!
//! The deployment names the private IPC socket, the egress uplink, the
//! firewall state file, and the node-local token. The token comes from
//! `LEAF_FIREWALL_EXECUTOR_TOKEN` when set, otherwise from the `token` file
//! beside the socket that the node entrypoint creates. A missing or malformed
//! value is a startup error; there is no plaintext or TCP fallback.

use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use firewall_executor::TOKEN_ENV;

/// Environment variable naming the executor's Unix socket.
pub const SOCKET_ENV: &str = "LEAF_FIREWALL_IPC";
/// Environment variable naming the egress interface the firewall NATs through.
pub const UPLINK_ENV: &str = "LEAF_FIREWALL_UPLINK";
/// Environment variable naming the firewall state file.
pub const STATE_PATH_ENV: &str = "LEAF_FIREWALL_STATE_PATH";
/// Default egress interface when the deployment names none.
const DEFAULT_UPLINK: &str = "eth0";
/// Default firewall state file under the node state directory.
const DEFAULT_STATE_PATH: &str = "/var/lib/leaf/firewall/state.json";
/// File name of the shared node-local token beside an IPC socket.
const TOKEN_FILE_NAME: &str = "token";

/// The validated configuration of the firewall executor process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceConfig {
    socket_path: PathBuf,
    uplink: String,
    state_path: PathBuf,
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
        let socket_path = absolute_path(SOCKET_ENV, &required(lookup, SOCKET_ENV)?)?;
        let uplink = lookup(UPLINK_ENV)
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_UPLINK.to_owned());
        nft_firewall::validate_uplink(&uplink)
            .map_err(|error| anyhow::anyhow!("{UPLINK_ENV} is invalid: {error}"))?;
        let state = lookup(STATE_PATH_ENV)
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_STATE_PATH.to_owned());
        let state_path = absolute_path(STATE_PATH_ENV, &state)?;
        let token = resolve_token(lookup, TOKEN_ENV, &socket_path)?;
        Ok(Self {
            socket_path,
            uplink,
            state_path,
            token,
        })
    }

    /// The Unix socket the executor serves.
    #[must_use]
    pub fn socket_path(&self) -> &Path {
        &self.socket_path
    }

    /// The egress interface the firewall source-NATs through.
    #[must_use]
    pub fn uplink(&self) -> &str {
        &self.uplink
    }

    /// The file the executor persists its firewall state in.
    #[must_use]
    pub fn state_path(&self) -> &Path {
        &self.state_path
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
    fn reads_socket_uplink_state_and_token_from_the_environment() {
        let config = ServiceConfig::from_lookup(&lookup(&[
            (SOCKET_ENV, "/run/leaf/firewall/executor.sock"),
            (UPLINK_ENV, "ens3"),
            (TOKEN_ENV, "node-local-secret"),
        ]))
        .expect("valid configuration");

        assert_eq!(
            config.socket_path(),
            Path::new("/run/leaf/firewall/executor.sock")
        );
        assert_eq!(config.uplink(), "ens3");
        assert_eq!(
            config.state_path(),
            Path::new("/var/lib/leaf/firewall/state.json")
        );
        assert_eq!(config.token(), "node-local-secret");
    }

    #[test]
    fn defaults_the_uplink_and_state_path() {
        let config = ServiceConfig::from_lookup(&lookup(&[
            (SOCKET_ENV, "/run/leaf/firewall/executor.sock"),
            (TOKEN_ENV, "node-local-secret"),
        ]))
        .expect("valid configuration");

        assert_eq!(config.uplink(), "eth0");
        assert_eq!(
            config.state_path(),
            Path::new("/var/lib/leaf/firewall/state.json")
        );
    }

    #[test]
    fn missing_socket_is_refused() {
        let error = ServiceConfig::from_lookup(&lookup(&[(TOKEN_ENV, "secret")]))
            .expect_err("socket is required");
        assert!(error.to_string().contains(SOCKET_ENV), "{error}");
    }

    #[test]
    fn missing_token_names_the_environment_and_token_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let socket = dir.path().join("executor.sock");
        let error = ServiceConfig::from_lookup(&lookup(&[(
            SOCKET_ENV,
            socket.to_str().expect("utf-8 path"),
        )]))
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
        let config = ServiceConfig::from_lookup(&lookup(&[(
            SOCKET_ENV,
            socket.to_str().expect("utf-8 path"),
        )]))
        .expect("token file configuration");

        assert_eq!(config.token(), "shared-secret");
    }

    #[test]
    fn relative_socket_and_invalid_uplink_are_refused() {
        let error = ServiceConfig::from_lookup(&lookup(&[
            (SOCKET_ENV, "executor.sock"),
            (TOKEN_ENV, "secret"),
        ]))
        .expect_err("relative socket");
        assert!(error.to_string().contains(SOCKET_ENV), "{error}");

        let error = ServiceConfig::from_lookup(&lookup(&[
            (SOCKET_ENV, "/run/leaf/firewall/executor.sock"),
            (UPLINK_ENV, "bad interface"),
            (TOKEN_ENV, "secret"),
        ]))
        .expect_err("invalid uplink");
        assert!(error.to_string().contains(UPLINK_ENV), "{error}");
    }
}
