//! Environment configuration for the game executor binary.
//!
//! The deployment names the Wings binary and config, the game data root and
//! its allowed workload roots, the local shim endpoint, the private game
//! network, the node-local credential file, and the Docker policy broker
//! socket. `DOCKER_HOST` must name the broker's Unix socket; a TCP Docker
//! endpoint is refused because the executor never reaches Docker directly.

use std::path::{Component, Path, PathBuf};

use anyhow::{Result, bail};
use game_executor::GameExecutorSettings;

/// Environment variable naming the Wings binary.
pub const WINGS_BINARY_ENV: &str = "LEAF_WINGS_BINARY";
/// Environment variable naming the Wings configuration file.
pub const WINGS_CONFIG_ENV: &str = "LEAF_WINGS_CONFIG";
/// Environment variable naming the game server data root.
pub const DATA_ROOT_ENV: &str = "LEAF_GAME_DATA_ROOT";
/// Environment variable listing the allowed workload roots, separated by colons.
pub const WORKLOAD_ROOTS_ENV: &str = "LEAF_GAME_WORKLOAD_ROOTS";
/// Environment variable naming the local shim endpoint.
pub const SHIM_ENDPOINT_ENV: &str = "LEAF_SHIM_ENDPOINT";
/// Environment variable carrying the node-local shim credential.
pub const CREDENTIAL_ENV: &str = "LEAF_WINGS_SHIM_CREDENTIAL";
/// Environment variable naming the credential file Wings reads.
pub const CREDENTIAL_FILE_ENV: &str = "LEAF_GAME_CREDENTIAL_FILE";
/// Environment variable naming the private game network.
pub const GAME_NETWORK_ENV: &str = "LEAF_GAME_NETWORK";
/// Environment variable naming the Docker policy broker socket.
pub const DOCKER_HOST_ENV: &str = "DOCKER_HOST";
/// Environment variable naming the reserved game IPC socket.
pub const IPC_ENV: &str = "LEAF_GAME_IPC";
/// Default Wings binary in the node image.
const DEFAULT_WINGS_BINARY: &str = "/usr/local/bin/wings";
/// Default Wings configuration path.
const DEFAULT_WINGS_CONFIG: &str = "/tmp/leaf-wings/config.yml";
/// Default game data root under the Pelican data directory.
const DEFAULT_DATA_ROOT: &str = "/var/lib/pelican/volumes";
/// Default allowed workload root.
const DEFAULT_WORKLOAD_ROOTS: &str = "/var/lib/pelican";
/// Default local shim endpoint.
const DEFAULT_SHIM_ENDPOINT: &str = "127.0.0.1:8081";
/// Default node-local credential file under the game IPC volume.
const DEFAULT_CREDENTIAL_FILE: &str = "/run/leaf/game/wings-credential";
/// Default private game network.
const DEFAULT_GAME_NETWORK: &str = "leaf-wings0";
/// Default Docker policy broker socket.
const DEFAULT_BROKER_SOCKET: &str = "/run/leaf/docker/docker.sock";

/// The validated configuration of the game executor process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceConfig {
    wings_binary: PathBuf,
    wings_config: PathBuf,
    data_root: PathBuf,
    workload_roots: Vec<PathBuf>,
    shim_endpoint: String,
    credential: Option<String>,
    credential_file: PathBuf,
    game_network: String,
    broker_socket: PathBuf,
    ipc_socket: Option<PathBuf>,
}

impl ServiceConfig {
    /// Read the configuration from the process environment.
    ///
    /// # Errors
    ///
    /// Returns an error naming the missing or invalid variable.
    pub fn from_env() -> Result<Self> {
        Self::from_lookup(&|name| std::env::var(name).ok())
    }

    /// Read the configuration through `lookup`, which maps a variable name to
    /// its value.
    ///
    /// # Errors
    ///
    /// Returns an error naming the missing or invalid variable.
    pub fn from_lookup(lookup: &dyn Fn(&str) -> Option<String>) -> Result<Self> {
        let wings_binary = path_or(lookup, WINGS_BINARY_ENV, DEFAULT_WINGS_BINARY)?;
        let wings_config = path_or(lookup, WINGS_CONFIG_ENV, DEFAULT_WINGS_CONFIG)?;
        let data_root = path_or(lookup, DATA_ROOT_ENV, DEFAULT_DATA_ROOT)?;
        let raw_roots = lookup(WORKLOAD_ROOTS_ENV)
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_WORKLOAD_ROOTS.to_owned());
        let mut workload_roots = Vec::new();
        for raw in raw_roots.split(':').filter(|part| !part.trim().is_empty()) {
            workload_roots.push(absolute_path(WORKLOAD_ROOTS_ENV, raw.trim())?);
        }
        if workload_roots.is_empty() {
            bail!("{WORKLOAD_ROOTS_ENV} must name at least one workload root");
        }
        let shim_endpoint = lookup(SHIM_ENDPOINT_ENV)
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_SHIM_ENDPOINT.to_owned());
        let credential = lookup(CREDENTIAL_ENV).filter(|value| !value.trim().is_empty());
        let credential_file = path_or(lookup, CREDENTIAL_FILE_ENV, DEFAULT_CREDENTIAL_FILE)?;
        let game_network = lookup(GAME_NETWORK_ENV)
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_GAME_NETWORK.to_owned());
        let broker_socket = broker_socket(lookup)?;
        let ipc = lookup(IPC_ENV).filter(|value| !value.trim().is_empty());
        let ipc_socket = match ipc {
            Some(raw) => Some(absolute_path(IPC_ENV, &raw)?),
            None => None,
        };
        Ok(Self {
            wings_binary,
            wings_config,
            data_root,
            workload_roots,
            shim_endpoint,
            credential,
            credential_file,
            game_network,
            broker_socket,
            ipc_socket,
        })
    }

    /// Build the validated game executor settings, generating a node-local
    /// credential when none was configured.
    ///
    /// # Errors
    ///
    /// Returns an error when randomness cannot be read.
    pub fn settings(&self) -> Result<GameExecutorSettings> {
        let node_local_credential = match &self.credential {
            Some(credential) => credential.clone(),
            None => generate_credential()?,
        };
        Ok(GameExecutorSettings {
            wings_binary: self.wings_binary.clone(),
            wings_config: self.wings_config.clone(),
            data_root: self.data_root.clone(),
            allowed_workload_roots: self.workload_roots.clone(),
            shim_endpoint: self.shim_endpoint.clone(),
            node_local_credential,
            panel_credentials: Vec::new(),
            panel_data_dir: None,
            game_network: self.game_network.clone(),
            broker_socket: self.broker_socket.clone(),
            credential_file: self.credential_file.clone(),
        })
    }

    /// The Wings binary path.
    #[must_use]
    pub fn wings_binary(&self) -> &Path {
        &self.wings_binary
    }

    /// The Wings configuration file path.
    #[must_use]
    pub fn wings_config(&self) -> &Path {
        &self.wings_config
    }

    /// The Docker policy broker socket.
    #[must_use]
    pub fn broker_socket(&self) -> &Path {
        &self.broker_socket
    }

    /// The reserved game IPC socket, when the deployment names one.
    #[must_use]
    pub fn ipc_socket(&self) -> Option<&Path> {
        self.ipc_socket.as_deref()
    }
}

fn path_or(lookup: &dyn Fn(&str) -> Option<String>, name: &str, default: &str) -> Result<PathBuf> {
    let raw = lookup(name)
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| default.to_owned());
    absolute_path(name, &raw)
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

fn broker_socket(lookup: &dyn Fn(&str) -> Option<String>) -> Result<PathBuf> {
    let Some(raw) = lookup(DOCKER_HOST_ENV).filter(|value| !value.trim().is_empty()) else {
        return absolute_path(DOCKER_HOST_ENV, DEFAULT_BROKER_SOCKET);
    };
    let raw = raw.trim();
    let path = raw.strip_prefix("unix://").unwrap_or(raw);
    if !path.starts_with('/') {
        bail!(
            "{DOCKER_HOST_ENV} must name the policy broker's unix socket, got {raw}; TCP Docker endpoints are not allowed"
        );
    }
    absolute_path(DOCKER_HOST_ENV, path)
}

fn generate_credential() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|error| anyhow::anyhow!("cannot read operating system randomness: {error}"))?;
    let mut secret = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(secret, "{byte:02x}");
    }
    Ok(secret)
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
    fn defaults_match_the_compose_game_executor() {
        let config = ServiceConfig::from_lookup(&lookup(&[])).expect("defaults are valid");

        assert_eq!(config.wings_binary(), Path::new("/usr/local/bin/wings"));
        assert_eq!(
            config.wings_config(),
            Path::new("/tmp/leaf-wings/config.yml")
        );
        assert_eq!(
            config.broker_socket(),
            Path::new("/run/leaf/docker/docker.sock")
        );
        assert_eq!(config.ipc_socket(), None);
    }

    #[test]
    fn reads_explicit_paths_and_a_unix_docker_host() {
        let config = ServiceConfig::from_lookup(&lookup(&[
            (WINGS_BINARY_ENV, "/opt/wings"),
            (WINGS_CONFIG_ENV, "/tmp/leaf-wings/config.yml"),
            (DATA_ROOT_ENV, "/srv/leaf/volumes"),
            (WORKLOAD_ROOTS_ENV, "/srv/leaf/volumes:/srv/leaf/backups"),
            (SHIM_ENDPOINT_ENV, "127.0.0.1:9001"),
            (CREDENTIAL_ENV, "node-local-credential-0123456789"),
            (CREDENTIAL_FILE_ENV, "/run/leaf/game/credential"),
            (GAME_NETWORK_ENV, "leaf-game"),
            (DOCKER_HOST_ENV, "unix:///run/leaf/docker/docker.sock"),
            (IPC_ENV, "/run/leaf/game/executor.sock"),
        ]))
        .expect("valid configuration");

        assert_eq!(config.wings_binary(), Path::new("/opt/wings"));
        assert_eq!(
            config.broker_socket(),
            Path::new("/run/leaf/docker/docker.sock")
        );
        assert_eq!(
            config.ipc_socket(),
            Some(Path::new("/run/leaf/game/executor.sock"))
        );
        let settings = config.settings().expect("settings");
        assert_eq!(settings.shim_endpoint, "127.0.0.1:9001");
        assert_eq!(settings.game_network, "leaf-game");
    }

    #[test]
    fn tcp_docker_hosts_and_relative_paths_are_refused() {
        for host in [
            "tcp://127.0.0.1:2375",
            "http://docker.example.com",
            "relative.sock",
        ] {
            let error = ServiceConfig::from_lookup(&lookup(&[(DOCKER_HOST_ENV, host)]))
                .expect_err("non-unix docker host");
            assert!(
                error.to_string().contains(DOCKER_HOST_ENV),
                "{host}: {error}"
            );
        }
        let error = ServiceConfig::from_lookup(&lookup(&[(WINGS_BINARY_ENV, "wings")]))
            .expect_err("relative wings binary");
        assert!(error.to_string().contains(WINGS_BINARY_ENV), "{error}");
    }

    #[test]
    fn generated_credential_is_a_valid_node_local_secret() {
        let config = ServiceConfig::from_lookup(&lookup(&[])).expect("defaults are valid");
        let settings = config.settings().expect("settings");
        let credential = game_executor::NodeLocalCredential::new(settings.node_local_credential)
            .expect("generated credential is valid");
        assert_eq!(credential.expose_secret().len(), 64);
    }
}
