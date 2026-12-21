//! Validated configuration for the game executor: Wings paths, workload
//! roots, shim endpoint, node-local credential, game network, and broker
//! socket.

use std::fmt;
use std::net::SocketAddr;
use std::path::{Component, Path, PathBuf};

use crate::error::GameExecutorError;

/// Prefixes reserved for panel-issued node credentials.
pub const PANEL_CREDENTIAL_PREFIXES: &[&str] = &["leafnode_read_", "leafenroll_"];

/// The Docker daemon socket paths the game executor must never reference.
pub const DOCKER_SOCKET_PATHS: &[&str] = &["/var/run/docker.sock", "/run/docker.sock"];

/// Host roots the game executor never accepts as workload roots.
const FORBIDDEN_ROOTS: &[&str] = &[
    "/etc",
    "/proc",
    "/sys",
    "/dev",
    "/boot",
    "/root",
    "/run",
    "/var/run",
    "/var/lib/docker",
    "/var/lib/incus",
];

/// Unvalidated game executor settings, validated by [`GameExecutorConfig::new`].
pub struct GameExecutorSettings {
    /// The Wings binary path.
    pub wings_binary: PathBuf,
    /// The Wings configuration file path.
    pub wings_config: PathBuf,
    /// The game server's data root, confined under an allowed workload root.
    pub data_root: PathBuf,
    /// The workload roots the executor may serve.
    pub allowed_workload_roots: Vec<PathBuf>,
    /// The shim endpoint: a Unix socket path or a loopback address.
    pub shim_endpoint: String,
    /// The node-local credential Wings uses to authenticate to the shim.
    pub node_local_credential: String,
    /// Panel-issued credentials the node-local credential must differ from.
    pub panel_credentials: Vec<String>,
    /// The panel data directory the executor must never reference, when known.
    pub panel_data_dir: Option<PathBuf>,
    /// The private game network name.
    pub game_network: String,
    /// The Docker policy broker's Unix socket path.
    pub broker_socket: PathBuf,
    /// The file that holds the node-local credential for Wings.
    pub credential_file: PathBuf,
}

/// A node-local credential distinct from panel credentials.
#[derive(Clone, PartialEq, Eq)]
pub struct NodeLocalCredential(String);

impl NodeLocalCredential {
    /// Validate a node-local credential.
    ///
    /// The value must be 16 to 256 characters without whitespace or control
    /// characters, and must not carry a panel credential prefix.
    ///
    /// # Errors
    ///
    /// Returns [`GameExecutorError::Validation`] for a malformed value and
    /// [`GameExecutorError::Forbidden`] when it reuses a panel credential
    /// prefix.
    pub fn new(secret: impl Into<String>) -> Result<Self, GameExecutorError> {
        let secret = secret.into();
        if secret.len() < 16 || secret.len() > 256 {
            return Err(GameExecutorError::Validation {
                field: "node_local_credential".to_owned(),
                reason: "must be 16 to 256 characters".to_owned(),
            });
        }
        if secret
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
        {
            return Err(GameExecutorError::Validation {
                field: "node_local_credential".to_owned(),
                reason: "must not contain whitespace or control characters".to_owned(),
            });
        }
        let lower = secret.to_ascii_lowercase();
        if PANEL_CREDENTIAL_PREFIXES
            .iter()
            .any(|prefix| lower.contains(prefix))
        {
            return Err(GameExecutorError::Forbidden {
                field: "node_local_credential".to_owned(),
                reason: "must not reuse a panel credential prefix".to_owned(),
            });
        }
        Ok(Self(secret))
    }

    /// Expose the credential for delivery to Wings.
    ///
    /// Callers must keep the value out of logs and diagnostics.
    #[must_use]
    pub fn expose_secret(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for NodeLocalCredential {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("NodeLocalCredential([redacted])")
    }
}

/// A local-only shim endpoint: a Unix socket or a loopback address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShimEndpoint {
    /// A Unix socket path.
    Unix(PathBuf),
    /// A loopback TCP address.
    Loopback(SocketAddr),
}

impl ShimEndpoint {
    /// Parse a shim endpoint, refusing public bind addresses.
    ///
    /// Accepts `unix:///path`, an absolute path, a loopback socket address
    /// (`127.0.0.1:port` or `[::1]:port`), and `localhost:port`.
    ///
    /// # Errors
    ///
    /// Returns [`GameExecutorError::Validation`] when the endpoint is not a
    /// local Unix socket or loopback address.
    pub fn parse(raw: &str) -> Result<Self, GameExecutorError> {
        if raw.is_empty() {
            return Err(invalid_endpoint("must not be empty"));
        }
        if let Some(path) = raw.strip_prefix("unix://") {
            return Ok(Self::Unix(validate_unix_endpoint(path)?));
        }
        if raw.starts_with('/') {
            return Ok(Self::Unix(validate_unix_endpoint(raw)?));
        }
        let address = raw
            .strip_prefix("http://")
            .or_else(|| raw.strip_prefix("tcp://"))
            .unwrap_or(raw);
        if let Ok(socket) = address.parse::<SocketAddr>() {
            if socket.ip().is_loopback() {
                return Ok(Self::Loopback(socket));
            }
            return Err(invalid_endpoint(
                "must bind a loopback address or a Unix socket",
            ));
        }
        if let Some(port) = address.strip_prefix("localhost:") {
            let port = port
                .parse::<u16>()
                .map_err(|_| invalid_endpoint("port is invalid"))?;
            if port == 0 {
                return Err(invalid_endpoint("port must be greater than zero"));
            }
            return Ok(Self::Loopback(SocketAddr::from(([127, 0, 0, 1], port))));
        }
        Err(invalid_endpoint(
            "must bind a loopback address or a Unix socket",
        ))
    }
}

impl fmt::Display for ShimEndpoint {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unix(path) => write!(formatter, "unix://{}", path.display()),
            Self::Loopback(address) => write!(formatter, "{address}"),
        }
    }
}

fn invalid_endpoint(reason: &str) -> GameExecutorError {
    GameExecutorError::Validation {
        field: "shim_endpoint".to_owned(),
        reason: reason.to_owned(),
    }
}

fn validate_unix_endpoint(path: &str) -> Result<PathBuf, GameExecutorError> {
    if path.is_empty() {
        return Err(invalid_endpoint("Unix socket path must not be empty"));
    }
    let path = PathBuf::from(path);
    if !path.is_absolute() {
        return Err(invalid_endpoint("Unix socket path must be absolute"));
    }
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(invalid_endpoint("Unix socket path must not contain `..`"));
    }
    Ok(path)
}

/// A validated game executor configuration.
#[derive(Debug, Clone)]
pub struct GameExecutorConfig {
    wings_binary: PathBuf,
    wings_config: PathBuf,
    data_root: PathBuf,
    allowed_workload_roots: Vec<PathBuf>,
    shim_endpoint: ShimEndpoint,
    node_local_credential: NodeLocalCredential,
    game_network: String,
    broker_socket: PathBuf,
    credential_file: PathBuf,
}

impl GameExecutorConfig {
    /// Validate and canonicalize game executor settings.
    ///
    /// # Errors
    ///
    /// Returns [`GameExecutorError::Validation`] for a malformed value and
    /// [`GameExecutorError::Forbidden`] when a path references the panel data
    /// directory, deployment PKI, the Docker socket, or escapes the allowed
    /// workload roots.
    pub fn new(settings: GameExecutorSettings) -> Result<Self, GameExecutorError> {
        let panel_data = match settings.panel_data_dir {
            Some(directory) => Some(validate_panel_data_dir(directory)?),
            None => None,
        };

        let allowed_workload_roots = validate_roots(settings.allowed_workload_roots)?;
        let data_root = validate_data_root(
            settings.data_root,
            &allowed_workload_roots,
            panel_data.as_deref(),
        )?;
        let wings_binary =
            validate_config_path("wings_binary", settings.wings_binary, panel_data.as_deref())?;
        let wings_config =
            validate_config_path("wings_config", settings.wings_config, panel_data.as_deref())?;
        let shim_endpoint = ShimEndpoint::parse(&settings.shim_endpoint)?;
        let node_local_credential = NodeLocalCredential::new(settings.node_local_credential)?;
        if settings
            .panel_credentials
            .iter()
            .any(|panel| panel == node_local_credential.expose_secret())
        {
            return Err(GameExecutorError::Forbidden {
                field: "node_local_credential".to_owned(),
                reason: "must be distinct from panel credentials".to_owned(),
            });
        }
        let game_network = validate_game_network(&settings.game_network)?;
        let broker_socket = validate_socket_path(
            "broker_socket",
            settings.broker_socket,
            panel_data.as_deref(),
        )?;
        let credential_file =
            validate_credential_file(settings.credential_file, panel_data.as_deref())?;

        Ok(Self {
            wings_binary,
            wings_config,
            data_root,
            allowed_workload_roots,
            shim_endpoint,
            node_local_credential,
            game_network,
            broker_socket,
            credential_file,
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

    /// The canonicalized game server data root.
    #[must_use]
    pub fn data_root(&self) -> &Path {
        &self.data_root
    }

    /// The canonicalized workload roots the executor may serve.
    #[must_use]
    pub fn allowed_workload_roots(&self) -> &[PathBuf] {
        &self.allowed_workload_roots
    }

    /// The local shim endpoint.
    #[must_use]
    pub fn shim_endpoint(&self) -> &ShimEndpoint {
        &self.shim_endpoint
    }

    /// The node-local credential Wings uses for the shim.
    #[must_use]
    pub fn node_local_credential(&self) -> &NodeLocalCredential {
        &self.node_local_credential
    }

    /// The private game network name.
    #[must_use]
    pub fn game_network(&self) -> &str {
        &self.game_network
    }

    /// The Docker policy broker's Unix socket.
    #[must_use]
    pub fn broker_socket(&self) -> &Path {
        &self.broker_socket
    }

    /// The credential file Wings reads.
    #[must_use]
    pub fn credential_file(&self) -> &Path {
        &self.credential_file
    }
}

fn validate_panel_data_dir(directory: PathBuf) -> Result<PathBuf, GameExecutorError> {
    validate_absolute_path("panel_data_dir", &directory)?;
    let resolved = resolve_existing_prefix("panel_data_dir", directory)?;
    if resolved == Path::new("/") {
        return Err(GameExecutorError::Forbidden {
            field: "panel_data_dir".to_owned(),
            reason: "must not be the filesystem root".to_owned(),
        });
    }
    Ok(resolved)
}

fn validate_roots(roots: Vec<PathBuf>) -> Result<Vec<PathBuf>, GameExecutorError> {
    if roots.is_empty() {
        return Err(GameExecutorError::Validation {
            field: "allowed_workload_roots".to_owned(),
            reason: "must name at least one workload root".to_owned(),
        });
    }
    let mut resolved_roots = Vec::with_capacity(roots.len());
    for root in roots {
        validate_absolute_path("allowed_workload_roots", &root)?;
        if is_forbidden_root(&root) {
            return Err(GameExecutorError::Forbidden {
                field: "allowed_workload_roots".to_owned(),
                reason: "must not be a host system path".to_owned(),
            });
        }
        let resolved = resolve_existing_prefix("allowed_workload_roots", root)?;
        if is_forbidden_root(&resolved) {
            return Err(GameExecutorError::Forbidden {
                field: "allowed_workload_roots".to_owned(),
                reason: "must not be a host system path".to_owned(),
            });
        }
        require_directory("allowed_workload_roots", &resolved)?;
        resolved_roots.push(resolved);
    }
    Ok(resolved_roots)
}

fn validate_data_root(
    data_root: PathBuf,
    allowed_roots: &[PathBuf],
    panel_data: Option<&Path>,
) -> Result<PathBuf, GameExecutorError> {
    validate_absolute_path("data_root", &data_root)?;
    if is_forbidden_root(&data_root) {
        return Err(GameExecutorError::Forbidden {
            field: "data_root".to_owned(),
            reason: "must not be a host system path".to_owned(),
        });
    }
    let resolved = resolve_existing_prefix("data_root", data_root)?;
    if is_forbidden_root(&resolved) {
        return Err(GameExecutorError::Forbidden {
            field: "data_root".to_owned(),
            reason: "must not be a host system path".to_owned(),
        });
    }
    if panel_data.is_some_and(|panel| resolved.starts_with(panel)) {
        return Err(GameExecutorError::Forbidden {
            field: "data_root".to_owned(),
            reason: "must not reference the panel data directory".to_owned(),
        });
    }
    require_directory("data_root", &resolved)?;
    if !allowed_roots.iter().any(|root| resolved.starts_with(root)) {
        return Err(GameExecutorError::Forbidden {
            field: "data_root".to_owned(),
            reason: "must sit under an allowed workload root".to_owned(),
        });
    }
    Ok(resolved)
}

fn validate_config_path(
    field: &str,
    path: PathBuf,
    panel_data: Option<&Path>,
) -> Result<PathBuf, GameExecutorError> {
    validate_absolute_path(field, &path)?;
    reject_forbidden_components(field, &path)?;
    if is_forbidden_root(&path) {
        return Err(GameExecutorError::Forbidden {
            field: field.to_owned(),
            reason: "must not be a host system path".to_owned(),
        });
    }
    let resolved = resolve_existing_prefix(field, path)?;
    reject_forbidden_components(field, &resolved)?;
    reject_panel_data(field, &resolved, panel_data)?;
    Ok(resolved)
}

fn validate_socket_path(
    field: &str,
    path: PathBuf,
    panel_data: Option<&Path>,
) -> Result<PathBuf, GameExecutorError> {
    validate_absolute_path(field, &path)?;
    reject_forbidden_components(field, &path)?;
    let resolved = resolve_existing_prefix(field, path)?;
    reject_forbidden_components(field, &resolved)?;
    reject_panel_data(field, &resolved, panel_data)?;
    if DOCKER_SOCKET_PATHS
        .iter()
        .any(|socket| resolved == Path::new(socket))
    {
        return Err(GameExecutorError::Forbidden {
            field: field.to_owned(),
            reason: "must not use the Docker socket directly".to_owned(),
        });
    }
    Ok(resolved)
}

fn validate_credential_file(
    path: PathBuf,
    panel_data: Option<&Path>,
) -> Result<PathBuf, GameExecutorError> {
    validate_absolute_path("credential_file", &path)?;
    reject_forbidden_components("credential_file", &path)?;
    let resolved = resolve_existing_prefix("credential_file", path)?;
    reject_forbidden_components("credential_file", &resolved)?;
    reject_panel_data("credential_file", &resolved, panel_data)?;
    if DOCKER_SOCKET_PATHS
        .iter()
        .any(|socket| resolved == Path::new(socket))
    {
        return Err(GameExecutorError::Forbidden {
            field: "credential_file".to_owned(),
            reason: "must not use the Docker socket directly".to_owned(),
        });
    }
    let Some(parent) = resolved.parent() else {
        return Err(GameExecutorError::Validation {
            field: "credential_file".to_owned(),
            reason: "must have a parent directory".to_owned(),
        });
    };
    require_directory("credential_file", parent)?;
    Ok(resolved)
}

fn validate_game_network(network: &str) -> Result<String, GameExecutorError> {
    let reserved = matches!(network, "host" | "bridge" | "none" | "default");
    let valid = !network.is_empty()
        && network.len() <= 64
        && network
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_alphanumeric())
        && network
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "_.-".contains(character));
    if !valid || reserved {
        return Err(GameExecutorError::Validation {
            field: "game_network".to_owned(),
            reason: "must name a private game network".to_owned(),
        });
    }
    Ok(network.to_owned())
}

fn validate_absolute_path(field: &str, path: &Path) -> Result<(), GameExecutorError> {
    if !path.is_absolute() {
        return Err(GameExecutorError::Validation {
            field: field.to_owned(),
            reason: "must be an absolute path".to_owned(),
        });
    }
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(GameExecutorError::Forbidden {
            field: field.to_owned(),
            reason: "must not contain `..`".to_owned(),
        });
    }
    Ok(())
}

fn reject_forbidden_components(field: &str, path: &Path) -> Result<(), GameExecutorError> {
    for component in path.components() {
        let Component::Normal(name) = component else {
            continue;
        };
        let name = name.to_string_lossy();
        if name == "pki" || name == "ca-key.pem" {
            return Err(GameExecutorError::Forbidden {
                field: field.to_owned(),
                reason: "must not reference the deployment PKI or CA key".to_owned(),
            });
        }
    }
    Ok(())
}

fn reject_panel_data(
    field: &str,
    path: &Path,
    panel_data: Option<&Path>,
) -> Result<(), GameExecutorError> {
    if panel_data.is_some_and(|panel| path.starts_with(panel)) {
        return Err(GameExecutorError::Forbidden {
            field: field.to_owned(),
            reason: "must not reference the panel data directory".to_owned(),
        });
    }
    Ok(())
}

fn require_directory(field: &str, path: &Path) -> Result<(), GameExecutorError> {
    let metadata = std::fs::metadata(path).map_err(|error| GameExecutorError::Validation {
        field: field.to_owned(),
        reason: format!("cannot read path: {error}"),
    })?;
    if !metadata.is_dir() {
        return Err(GameExecutorError::Validation {
            field: field.to_owned(),
            reason: "must be a directory".to_owned(),
        });
    }
    Ok(())
}

fn is_forbidden_root(path: &Path) -> bool {
    path == Path::new("/")
        || FORBIDDEN_ROOTS
            .iter()
            .any(|prefix| path == Path::new(prefix) || path.starts_with(prefix))
}

fn resolve_existing_prefix(field: &str, path: PathBuf) -> Result<PathBuf, GameExecutorError> {
    let mut suffix = Vec::new();
    let mut current = path;
    loop {
        match std::fs::canonicalize(&current) {
            Ok(mut resolved) => {
                for part in suffix.iter().rev() {
                    resolved.push(part);
                }
                return Ok(resolved);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let Some(name) = current.file_name().map(std::ffi::OsStr::to_os_string) else {
                    return Err(GameExecutorError::Forbidden {
                        field: field.to_owned(),
                        reason: "cannot resolve the path".to_owned(),
                    });
                };
                suffix.push(name);
                if !current.pop() {
                    return Err(GameExecutorError::Forbidden {
                        field: field.to_owned(),
                        reason: "cannot resolve the path".to_owned(),
                    });
                }
            }
            Err(error) => {
                return Err(GameExecutorError::Validation {
                    field: field.to_owned(),
                    reason: format!("cannot resolve path: {error}"),
                });
            }
        }
    }
}
