//! Environment configuration for the host facts binary.
//!
//! The deployment names the private IPC socket and the node-local token. The
//! token comes from `LEAF_HOST_FACTS_TOKEN` when set, otherwise from the
//! `token` file beside the socket that the node entrypoint creates. A missing
//! or malformed value is a startup error; the service never opens a TCP
//! listener.

use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use host_facts::TOKEN_ENV;

/// Environment variable naming the service's private Unix socket.
pub const SOCKET_ENV: &str = "LEAF_HOST_FACTS_IPC";
/// File name of the shared node-local token beside an IPC socket.
const TOKEN_FILE_NAME: &str = "token";

/// The validated configuration of the host facts process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceConfig {
    socket_path: PathBuf,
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
        let raw = lookup(SOCKET_ENV)
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| anyhow::anyhow!("{SOCKET_ENV} is not set"))?;
        let socket_path = absolute_path(SOCKET_ENV, &raw)?;
        let token = resolve_token(lookup, TOKEN_ENV, &socket_path)?;
        Ok(Self { socket_path, token })
    }

    /// The private Unix socket the service serves.
    #[must_use]
    pub fn socket_path(&self) -> &Path {
        &self.socket_path
    }

    /// The node-local secret that authenticates IPC callers.
    #[must_use]
    pub fn token(&self) -> &str {
        &self.token
    }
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
    fn reads_the_socket_and_token_from_the_environment() {
        let config = ServiceConfig::from_lookup(&lookup(&[
            (SOCKET_ENV, "/run/leaf/host-facts/facts.sock"),
            (TOKEN_ENV, "node-local-secret"),
        ]))
        .expect("valid configuration");

        assert_eq!(
            config.socket_path(),
            Path::new("/run/leaf/host-facts/facts.sock")
        );
        assert_eq!(config.token(), "node-local-secret");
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
        let socket = dir.path().join("facts.sock");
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
        let socket = dir.path().join("facts.sock");
        std::fs::write(dir.path().join(TOKEN_FILE_NAME), "shared-secret\n").expect("token file");
        let config = ServiceConfig::from_lookup(&lookup(&[(
            SOCKET_ENV,
            socket.to_str().expect("utf-8 path"),
        )]))
        .expect("token file configuration");

        assert_eq!(config.token(), "shared-secret");
    }

    #[test]
    fn relative_socket_is_refused() {
        let error = ServiceConfig::from_lookup(&lookup(&[
            (SOCKET_ENV, "facts.sock"),
            (TOKEN_ENV, "secret"),
        ]))
        .expect_err("relative socket");
        assert!(error.to_string().contains(SOCKET_ENV), "{error}");
    }
}
