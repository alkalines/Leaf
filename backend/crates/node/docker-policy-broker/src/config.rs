//! Environment configuration for the Docker policy broker binary.
//!
//! The deployment names the private IPC socket, the host Docker socket, the
//! workload policy allowlists, and the node-local token. The token comes from
//! `LEAF_DOCKER_POLICY_BROKER_TOKEN` when set, otherwise from the `token` file
//! beside the socket that the node entrypoint creates. A missing or malformed
//! value is a startup error; the broker never falls back to TCP or an
//! unvalidated Docker request.

use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use docker_policy_broker::TOKEN_ENV;

/// Environment variable naming the broker's private Unix socket.
pub const SOCKET_ENV: &str = "LEAF_DOCKER_BROKER_SOCKET";
/// Environment variable naming the host Docker unix socket.
pub const DOCKER_SOCKET_ENV: &str = "DOCKER_SOCKET";
/// Environment variable listing the allowed workload roots, separated by colons.
pub const ALLOWED_ROOTS_ENV: &str = "LEAF_DOCKER_ALLOWED_ROOTS";
/// Environment variable listing the allowed image patterns, separated by commas.
pub const ALLOWED_IMAGES_ENV: &str = "LEAF_DOCKER_ALLOWED_IMAGES";
/// Environment variable listing the allowed network patterns, separated by commas.
pub const ALLOWED_NETWORKS_ENV: &str = "LEAF_DOCKER_ALLOWED_NETWORKS";
/// Environment variable listing the allowed device patterns, separated by commas.
pub const ALLOWED_DEVICES_ENV: &str = "LEAF_DOCKER_ALLOWED_DEVICES";
/// Environment variable listing the allowed capabilities, separated by commas.
pub const ALLOWED_CAPABILITIES_ENV: &str = "LEAF_DOCKER_ALLOWED_CAPABILITIES";
/// Default host Docker socket.
const DEFAULT_DOCKER_SOCKET: &str = "/var/run/docker.sock";
/// Default workload roots under the Pelican data directory.
const DEFAULT_ALLOWED_ROOTS: &str = "/var/lib/pelican/volumes:/var/lib/pelican/backups";
/// Default image patterns for Pelican eggs.
const DEFAULT_ALLOWED_IMAGES: &str = "ghcr.io/pelican-eggs/*,ghcr.io/parkervcp/*,pelican/*";
/// Default network patterns for per-server bridges and the install network.
const DEFAULT_ALLOWED_NETWORKS: &str = "ip-*,leaf-*,leaf-install";
/// Default capability allowlist: no workload gets more than binding low ports.
const DEFAULT_ALLOWED_CAPABILITIES: &str = "NET_BIND_SERVICE";
/// File name of the shared node-local token beside an IPC socket.
const TOKEN_FILE_NAME: &str = "token";

/// The validated configuration of the Docker policy broker process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceConfig {
    socket_path: PathBuf,
    docker_socket: PathBuf,
    allowed_roots: Vec<PathBuf>,
    allowed_images: Vec<String>,
    allowed_networks: Vec<String>,
    allowed_devices: Vec<String>,
    allowed_capabilities: Vec<String>,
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
        let docker = lookup(DOCKER_SOCKET_ENV)
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_DOCKER_SOCKET.to_owned());
        let docker_socket = absolute_path(DOCKER_SOCKET_ENV, &docker)?;
        let raw_roots = lookup(ALLOWED_ROOTS_ENV)
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_ALLOWED_ROOTS.to_owned());
        let mut allowed_roots = Vec::new();
        for raw in raw_roots.split(':').filter(|part| !part.trim().is_empty()) {
            allowed_roots.push(absolute_path(ALLOWED_ROOTS_ENV, raw.trim())?);
        }
        if allowed_roots.is_empty() {
            bail!("{ALLOWED_ROOTS_ENV} must name at least one workload root");
        }
        let allowed_images = list(lookup, ALLOWED_IMAGES_ENV, DEFAULT_ALLOWED_IMAGES, ',');
        let allowed_networks = list(lookup, ALLOWED_NETWORKS_ENV, DEFAULT_ALLOWED_NETWORKS, ',');
        let allowed_devices = list(lookup, ALLOWED_DEVICES_ENV, "", ',');
        let allowed_capabilities = list(
            lookup,
            ALLOWED_CAPABILITIES_ENV,
            DEFAULT_ALLOWED_CAPABILITIES,
            ',',
        );
        let token = resolve_token(lookup, TOKEN_ENV, &socket_path)?;
        Ok(Self {
            socket_path,
            docker_socket,
            allowed_roots,
            allowed_images,
            allowed_networks,
            allowed_devices,
            allowed_capabilities,
            token,
        })
    }

    /// The private Unix socket the broker serves.
    #[must_use]
    pub fn socket_path(&self) -> &Path {
        &self.socket_path
    }

    /// The host Docker unix socket.
    #[must_use]
    pub fn docker_socket(&self) -> &Path {
        &self.docker_socket
    }

    /// The workload roots the broker may mount from.
    #[must_use]
    pub fn allowed_roots(&self) -> &[PathBuf] {
        &self.allowed_roots
    }

    /// The allowed image patterns.
    #[must_use]
    pub fn allowed_images(&self) -> &[String] {
        &self.allowed_images
    }

    /// The allowed network patterns.
    #[must_use]
    pub fn allowed_networks(&self) -> &[String] {
        &self.allowed_networks
    }

    /// The allowed device patterns.
    #[must_use]
    pub fn allowed_devices(&self) -> &[String] {
        &self.allowed_devices
    }

    /// The allowed capability names.
    #[must_use]
    pub fn allowed_capabilities(&self) -> &[String] {
        &self.allowed_capabilities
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

fn list(
    lookup: &dyn Fn(&str) -> Option<String>,
    name: &str,
    default: &str,
    separator: char,
) -> Vec<String> {
    lookup(name)
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| default.to_owned())
        .split(separator)
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect()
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
    fn reads_the_sockets_policy_and_token_from_the_environment() {
        let config = ServiceConfig::from_lookup(&lookup(&[
            (SOCKET_ENV, "/run/leaf/docker/docker.sock"),
            (DOCKER_SOCKET_ENV, "/var/run/docker.sock"),
            (
                ALLOWED_ROOTS_ENV,
                "/var/lib/pelican/volumes:/srv/leaf/backups",
            ),
            (ALLOWED_IMAGES_ENV, "ghcr.io/pelican-eggs/*,pelican/*"),
            (ALLOWED_NETWORKS_ENV, "ip-*,leaf-*"),
            (ALLOWED_DEVICES_ENV, "/dev/kvm"),
            (ALLOWED_CAPABILITIES_ENV, "NET_BIND_SERVICE,CHOWN"),
            (TOKEN_ENV, "node-local-secret"),
        ]))
        .expect("valid configuration");

        assert_eq!(
            config.socket_path(),
            Path::new("/run/leaf/docker/docker.sock")
        );
        assert_eq!(config.docker_socket(), Path::new("/var/run/docker.sock"));
        assert_eq!(
            config.allowed_roots(),
            [
                PathBuf::from("/var/lib/pelican/volumes"),
                PathBuf::from("/srv/leaf/backups")
            ]
        );
        assert_eq!(
            config.allowed_images(),
            ["ghcr.io/pelican-eggs/*", "pelican/*"]
        );
        assert_eq!(config.allowed_networks(), ["ip-*", "leaf-*"]);
        assert_eq!(config.allowed_devices(), ["/dev/kvm"]);
        assert_eq!(config.allowed_capabilities(), ["NET_BIND_SERVICE", "CHOWN"]);
        assert_eq!(config.token(), "node-local-secret");
    }

    #[test]
    fn defaults_the_docker_socket_roots_and_allowlists() {
        let config = ServiceConfig::from_lookup(&lookup(&[
            (SOCKET_ENV, "/run/leaf/docker/docker.sock"),
            (TOKEN_ENV, "node-local-secret"),
        ]))
        .expect("valid configuration");

        assert_eq!(config.docker_socket(), Path::new("/var/run/docker.sock"));
        assert_eq!(
            config.allowed_roots(),
            [
                PathBuf::from("/var/lib/pelican/volumes"),
                PathBuf::from("/var/lib/pelican/backups")
            ]
        );
        assert!(
            config
                .allowed_images()
                .contains(&"ghcr.io/pelican-eggs/*".to_owned())
        );
        assert!(config.allowed_networks().contains(&"ip-*".to_owned()));
        let no_devices: &[String] = &[];
        assert_eq!(config.allowed_devices(), no_devices);
        assert_eq!(config.allowed_capabilities(), ["NET_BIND_SERVICE"]);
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
        let socket = dir.path().join("docker.sock");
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
        let socket = dir.path().join("docker.sock");
        std::fs::write(dir.path().join(TOKEN_FILE_NAME), "shared-secret\n").expect("token file");
        let config = ServiceConfig::from_lookup(&lookup(&[(
            SOCKET_ENV,
            socket.to_str().expect("utf-8 path"),
        )]))
        .expect("token file configuration");

        assert_eq!(config.token(), "shared-secret");
    }

    #[test]
    fn relative_sockets_and_empty_root_lists_are_refused() {
        let error = ServiceConfig::from_lookup(&lookup(&[
            (SOCKET_ENV, "docker.sock"),
            (TOKEN_ENV, "secret"),
        ]))
        .expect_err("relative socket");
        assert!(error.to_string().contains(SOCKET_ENV), "{error}");

        let error = ServiceConfig::from_lookup(&lookup(&[
            (SOCKET_ENV, "/run/leaf/docker/docker.sock"),
            (ALLOWED_ROOTS_ENV, " : "),
            (TOKEN_ENV, "secret"),
        ]))
        .expect_err("empty roots");
        assert!(error.to_string().contains(ALLOWED_ROOTS_ENV), "{error}");
    }
}
