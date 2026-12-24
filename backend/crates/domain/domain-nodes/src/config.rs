//! Node configuration, credentials, and enrollment.
//!
//! The panel pushes a node's connection settings to its agent as a
//! [`NodeConfig`]. Daemon overrides stay in the agent's own configuration and
//! are never copied into the node record or the pushed document.

use std::collections::BTreeMap;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use serde::{Deserialize, Serialize};

use crate::node::Node;
use crate::scheme::NodeScheme;
use crate::snapshot::{StorageLocationKind, StorageLocationPurpose};

/// The scope a node token carries.
pub const NODE_SCOPE: &str = "node";

/// The prefix that marks a node token secret.
pub const NODE_TOKEN_PREFIX: &str = "leafnode_";

/// What a configuration document shows where a caller may not read a secret.
pub const REDACTED_VALUE: &str = "[redacted]";

/// The node configuration the panel pushes to its agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeConfig {
    /// The node the configuration belongs to.
    pub node_id: NodeId,
    /// The operator-facing name.
    pub name: String,
    /// Host or IP the agent listens on.
    pub hostname: String,
    /// The agent's gRPC port.
    pub port: u16,
    /// Scheme the daemon API uses.
    pub scheme: NodeScheme,
    /// Whether the daemon sits behind a TLS-terminating proxy.
    pub behind_proxy: bool,
    /// Port the daemon listens on.
    pub daemon_listen_port: u16,
    /// Port clients reach the daemon on.
    pub daemon_connect_port: u16,
    /// Port the SFTP service listens on.
    pub daemon_sftp_port: u16,
    /// Optional hostname advertised for SFTP.
    pub sftp_alias: Option<String>,
    /// Directory holding server volumes.
    pub base_directory: String,
    /// The data roots derived under the base directory.
    pub data_roots: DataRoots,
    /// The browser-facing data endpoint.
    pub data_endpoint: DataEndpoint,
    /// The host directories the node allows locations inside.
    pub allowed_storage_parents: Vec<String>,
    /// The storage locations defined on the node.
    pub storage_locations: Vec<StorageLocation>,
    /// Upload size limit in bytes; zero uses the node default.
    pub upload_size_bytes: u64,
    /// Whether the node is offered for automatic deployment.
    pub public: bool,
    /// Optional operator description.
    pub description: Option<String>,
    /// Tags used to match deployment requests.
    pub tags: Vec<String>,
    /// The Incus resources the node should hold.
    pub incus: IncusConfig,
}

impl NodeConfig {
    /// Build the pushed configuration from a node's fields.
    #[must_use]
    pub fn from_node(node: &Node) -> Self {
        Self {
            node_id: node.id(),
            name: node.name().to_owned(),
            hostname: node.hostname().to_owned(),
            port: node.port(),
            scheme: node.scheme(),
            behind_proxy: node.is_behind_proxy(),
            daemon_listen_port: node.daemon_listen_port(),
            daemon_connect_port: node.daemon_connect_port(),
            daemon_sftp_port: node.daemon_sftp_port(),
            sftp_alias: node.sftp_alias().map(str::to_owned),
            base_directory: node.base_directory().to_owned(),
            data_roots: DataRoots::derive_checked(node.base_directory()),
            data_endpoint: node.data_endpoint().clone(),
            allowed_storage_parents: node.allowed_storage_parents().to_vec(),
            storage_locations: node.storage_locations().to_vec(),
            upload_size_bytes: node.upload_size_bytes(),
            public: node.is_public(),
            description: node.description().map(str::to_owned),
            tags: node.tags().iter().cloned().collect(),
            incus: node.incus().clone(),
        }
    }
}

/// The data roots derived under a node's base directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataRoots {
    /// Where game server volumes live.
    pub volumes: String,
    /// Where backups live.
    pub backups: String,
    /// Where archives live.
    pub archives: String,
    /// Scratch space.
    pub temp: String,
    /// Where media files live.
    pub media: String,
}

impl DataRoots {
    /// Derive the roots under `base_directory`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the base directory is blank or
    /// not absolute.
    pub fn derive(base_directory: &str) -> Result<Self, DomainError> {
        let base = base_directory.trim();
        if base.is_empty() {
            return Err(DomainError::validation("base_directory", "blank"));
        }
        if !base.starts_with('/') {
            return Err(DomainError::validation(
                "base_directory",
                "must be an absolute path",
            ));
        }
        Ok(Self::derive_checked(base))
    }

    pub(crate) fn derive_checked(base_directory: &str) -> Self {
        let base = base_directory.trim_end_matches('/');
        let join = |name: &str| {
            if base.is_empty() {
                format!("/{name}")
            } else {
                format!("{base}/{name}")
            }
        };
        Self {
            volumes: join("volumes"),
            backups: join("backups"),
            archives: join("archives"),
            temp: join("tmp"),
            media: join("media"),
        }
    }
}

/// How the node's data port presents TLS.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum DataTlsMode {
    /// The agent serves its own certificate and key.
    Certificate {
        /// The certificate path on the node.
        certificate_path: String,
        /// The private key path on the node.
        key_path: String,
    },
    /// A terminator or tunnel in front holds TLS and the agent listens on
    /// loopback.
    External,
}

/// How the panel chooses between a direct data URL and its relay fallback.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelayPolicy {
    /// Try the node directly, relay when the browser cannot reach it.
    #[default]
    Fallback,
    /// Always relay through the panel.
    Always,
    /// Never relay; a direct failure is shown as an error.
    Never,
}

/// The node's browser-facing data endpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataEndpoint {
    /// The public base URL browsers connect to.
    pub public_base_url: String,
    /// A separate public URL for console connections, when hostnames are split.
    #[serde(default)]
    pub console_url: Option<String>,
    /// A separate public URL for file transfers, when hostnames are split.
    #[serde(default)]
    pub files_url: Option<String>,
    /// The address the agent's data listener binds.
    pub listen_address: String,
    /// How the data port presents TLS.
    pub tls: DataTlsMode,
    /// The relay policy for this node.
    #[serde(default)]
    pub relay_policy: RelayPolicy,
}

impl DataEndpoint {
    /// The default data endpoint for a node at `hostname`.
    #[must_use]
    pub fn for_host(hostname: &str) -> Self {
        Self {
            public_base_url: format!("https://{hostname}:7172"),
            console_url: None,
            files_url: None,
            listen_address: "127.0.0.1:7172".to_owned(),
            tls: DataTlsMode::External,
            relay_policy: RelayPolicy::Fallback,
        }
    }

    /// Validate the endpoint's URLs, listen address, and TLS mode.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a URL is blank or not HTTP(S),
    /// the listen address is blank, certificate mode lacks its paths, or
    /// external mode does not listen on loopback.
    pub fn validate(&self) -> Result<(), DomainError> {
        validate_http_url("public_base_url", &self.public_base_url)?;
        if let Some(url) = &self.console_url {
            validate_http_url("console_url", url)?;
        }
        if let Some(url) = &self.files_url {
            validate_http_url("files_url", url)?;
        }
        if self.listen_address.trim().is_empty() {
            return Err(DomainError::validation("listen_address", "blank"));
        }
        match &self.tls {
            DataTlsMode::Certificate {
                certificate_path,
                key_path,
            } => {
                if certificate_path.trim().is_empty() {
                    return Err(DomainError::validation("certificate_path", "blank"));
                }
                if key_path.trim().is_empty() {
                    return Err(DomainError::validation("key_path", "blank"));
                }
            }
            DataTlsMode::External => {
                if !is_loopback_listen(&self.listen_address) {
                    return Err(DomainError::validation(
                        "listen_address",
                        "external TLS mode listens on loopback",
                    ));
                }
            }
        }
        Ok(())
    }
}

impl Default for DataEndpoint {
    fn default() -> Self {
        Self {
            public_base_url: String::new(),
            console_url: None,
            files_url: None,
            listen_address: "127.0.0.1:7172".to_owned(),
            tls: DataTlsMode::External,
            relay_policy: RelayPolicy::Fallback,
        }
    }
}

fn validate_http_url(field: &'static str, url: &str) -> Result<(), DomainError> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err(DomainError::validation(field, "blank"));
    }
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return Err(DomainError::validation(field, "must be an HTTP(S) URL"));
    }
    Ok(())
}

fn is_loopback_listen(address: &str) -> bool {
    let host = address
        .rsplit_once(':')
        .map_or(address, |(host, _port)| host)
        .trim_matches(|character| character == '[' || character == ']');
    host == "localhost" || host == "::1" || host.starts_with("127.")
}

/// A named storage target on a node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageLocation {
    /// The location name.
    pub name: String,
    /// Whether it is a directory or a block source.
    pub kind: StorageLocationKind,
    /// The host directory path for a directory location.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The device-level source for a block location.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// What the location is used for.
    pub purpose: StorageLocationPurpose,
    /// The Incus pool driver, for an instance location.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pool_driver: Option<String>,
}

impl StorageLocation {
    /// Validate the location against the node's allowed storage parents.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank, a directory
    /// path is missing, relative, or outside every allowed parent, a block
    /// source is missing, or an instance location lacks its pool driver.
    pub fn validate(&self, allowed_parents: &[String]) -> Result<(), DomainError> {
        if self.name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        match self.kind {
            StorageLocationKind::Directory => {
                let Some(path) = self
                    .path
                    .as_deref()
                    .map(str::trim)
                    .filter(|path| !path.is_empty())
                else {
                    return Err(DomainError::validation(
                        "path",
                        "a directory location needs a path",
                    ));
                };
                if !path.starts_with('/') {
                    return Err(DomainError::validation("path", "must be an absolute path"));
                }
                if !allowed_parents
                    .iter()
                    .any(|parent| is_inside_parent(path, parent))
                {
                    return Err(DomainError::validation(
                        "path",
                        "outside every allowed storage parent",
                    ));
                }
            }
            StorageLocationKind::Block => {
                if self.purpose != StorageLocationPurpose::InstanceDisks {
                    return Err(DomainError::validation(
                        "purpose",
                        "a block location is only for instance disks",
                    ));
                }
                let has_source = self
                    .source
                    .as_deref()
                    .is_some_and(|source| !source.trim().is_empty());
                if !has_source {
                    return Err(DomainError::validation(
                        "source",
                        "a block location needs a source",
                    ));
                }
            }
        }
        if self.purpose == StorageLocationPurpose::InstanceDisks
            && self
                .pool_driver
                .as_deref()
                .is_none_or(|driver| driver.trim().is_empty())
        {
            return Err(DomainError::validation(
                "pool_driver",
                "an instance location needs a pool driver",
            ));
        }
        Ok(())
    }
}

fn is_inside_parent(path: &str, parent: &str) -> bool {
    let path = path.trim_end_matches('/');
    let parent = parent.trim_end_matches('/');
    path == parent
        || path
            .strip_prefix(parent)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// One Incus storage pool the node should hold.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IncusPoolConfig {
    /// The pool name.
    pub name: String,
    /// The pool driver.
    pub driver: String,
    /// The pool's source, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Pool configuration keys and values.
    #[serde(default)]
    pub configuration: BTreeMap<String, String>,
}

/// One Incus network the node should hold.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IncusNetworkConfig {
    /// The network name.
    pub name: String,
    /// Network configuration keys and values.
    #[serde(default)]
    pub configuration: BTreeMap<String, String>,
}

/// One Incus profile the node should hold.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IncusProfileConfig {
    /// The profile name.
    pub name: String,
    /// Profile configuration keys and values.
    #[serde(default)]
    pub config: BTreeMap<String, String>,
    /// Devices keyed by device name, each with its settings.
    #[serde(default)]
    pub devices: BTreeMap<String, BTreeMap<String, String>>,
}

/// The Incus resources the node should hold.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct IncusConfig {
    /// Desired storage pools.
    #[serde(default)]
    pub pools: Vec<IncusPoolConfig>,
    /// Desired networks.
    #[serde(default)]
    pub networks: Vec<IncusNetworkConfig>,
    /// Desired profiles.
    #[serde(default)]
    pub profiles: Vec<IncusProfileConfig>,
}

impl IncusConfig {
    /// Validate the configured resource names and drivers.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a name or driver is blank.
    pub fn validate(&self) -> Result<(), DomainError> {
        for pool in &self.pools {
            if pool.name.trim().is_empty() {
                return Err(DomainError::validation("incus.pools.name", "blank"));
            }
            if pool.driver.trim().is_empty() {
                return Err(DomainError::validation("incus.pools.driver", "blank"));
            }
        }
        for network in &self.networks {
            if network.name.trim().is_empty() {
                return Err(DomainError::validation("incus.networks.name", "blank"));
            }
        }
        for profile in &self.profiles {
            if profile.name.trim().is_empty() {
                return Err(DomainError::validation("incus.profiles.name", "blank"));
            }
        }
        Ok(())
    }
}

/// A verified node credential and the scope it grants.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeCredentialGrant {
    node_id: NodeId,
    scope: String,
}

impl NodeCredentialGrant {
    /// Build a grant for one node.
    #[must_use]
    pub fn new(node_id: NodeId, scope: impl Into<String>) -> Self {
        Self {
            node_id,
            scope: scope.into(),
        }
    }

    /// The node the credential belongs to.
    #[must_use]
    pub fn node_id(&self) -> NodeId {
        self.node_id
    }

    /// The scope the credential grants.
    #[must_use]
    pub fn scope(&self) -> &str {
        &self.scope
    }

    /// Whether the grant carries `scope`.
    #[must_use]
    pub fn allows(&self, scope: &str) -> bool {
        self.scope == scope
    }
}

/// The panel's long-term hybrid identity as the node services see it.
pub trait PanelIdentityPort: Send + Sync {
    /// The panel's public identity and fingerprint.
    fn public(&self) -> pq_envelope::IdentityPublic;

    /// Sign a node's identity binding with the panel signing key.
    ///
    /// # Errors
    ///
    /// Returns an unavailable error when the panel identity cannot sign.
    fn sign_node_binding(
        &self,
        node_id: &str,
        identity: &pq_envelope::IdentityPublic,
        issued_at_ms: i64,
    ) -> Result<pq_envelope::NodeBinding, DomainError>;

    /// Open a bootstrap message sealed to the panel identity.
    ///
    /// # Errors
    ///
    /// Returns a validation error when the sealed message is invalid or
    /// cannot be opened.
    fn open_bootstrap(
        &self,
        purpose: &str,
        sealed: &pq_envelope::SealedBootstrap,
    ) -> Result<Vec<u8>, DomainError>;
}

/// Signs a node's certificate signing request with the panel's CA.
#[async_trait]
pub trait NodeCertificateAuthority: Send + Sync {
    /// Sign `csr_pem` for `node_name`, returning the certificate PEM.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the CSR cannot be parsed or
    /// signed, and the adapter's own failure when the CA is unavailable.
    async fn sign_node_csr(&self, node_name: &str, csr_pem: &str) -> Result<String, DomainError>;

    /// The CA certificate, PEM encoded, which nodes trust.
    fn ca_pem(&self) -> String;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node::Node;
    use crate::status::NodeStatus;

    fn directory_location(path: &str) -> StorageLocation {
        StorageLocation {
            name: "data".to_owned(),
            kind: StorageLocationKind::Directory,
            path: Some(path.to_owned()),
            source: None,
            purpose: StorageLocationPurpose::GameData,
            pool_driver: None,
        }
    }

    #[test]
    fn data_roots_are_derived_under_the_base_directory() {
        let roots = DataRoots::derive("/srv/leaf").expect("an absolute base directory");

        assert_eq!(roots.volumes, "/srv/leaf/volumes");
        assert_eq!(roots.backups, "/srv/leaf/backups");
        assert_eq!(roots.archives, "/srv/leaf/archives");
        assert_eq!(roots.temp, "/srv/leaf/tmp");
        assert_eq!(roots.media, "/srv/leaf/media");

        let root = DataRoots::derive("/").expect("the root is absolute");
        assert_eq!(root.volumes, "/volumes");
        assert_eq!(root.media, "/media");
    }

    #[test]
    fn a_relative_base_directory_is_rejected() {
        let error = DataRoots::derive("srv/leaf").expect_err("relative base directory");

        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "base_directory"),
            "{error}"
        );
    }

    #[test]
    fn a_directory_location_outside_every_parent_is_rejected() {
        let parents = vec!["/data".to_owned()];
        let outside = directory_location("/etc/leaf");
        let error = outside
            .validate(&parents)
            .expect_err("outside every allowed parent");
        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "path"),
            "{error}"
        );

        directory_location("/data/servers")
            .validate(&parents)
            .expect("inside an allowed parent");
        directory_location("/datax/servers")
            .validate(&parents)
            .expect_err("a sibling prefix is not inside the parent");
    }

    #[test]
    fn a_block_location_needs_no_parent() {
        let block = StorageLocation {
            name: "fast".to_owned(),
            kind: StorageLocationKind::Block,
            path: None,
            source: Some("tank/leaf".to_owned()),
            purpose: StorageLocationPurpose::InstanceDisks,
            pool_driver: Some("zfs".to_owned()),
        };

        block
            .validate(&[])
            .expect("a block location has no parent rule");
    }

    #[test]
    fn a_node_config_carries_the_derived_roots_and_desired_settings() {
        let mut node = Node::new(
            NodeId::new(),
            "node-a".to_owned(),
            "10.0.0.5".to_owned(),
            7171,
            "rack-a".to_owned(),
            NodeStatus::Offline,
        )
        .expect("a valid node");
        node.set_base_directory("/srv/leaf")
            .expect("an absolute base directory");
        node.set_allowed_storage_parents(vec!["/data".to_owned()])
            .expect("valid parents");
        node.set_storage_locations(vec![directory_location("/data/servers")])
            .expect("a location inside the parent");
        node.set_data_endpoint(DataEndpoint {
            public_base_url: "https://node1.example.com".to_owned(),
            console_url: Some("https://console-node1.example.com".to_owned()),
            files_url: None,
            listen_address: "0.0.0.0:7172".to_owned(),
            tls: DataTlsMode::Certificate {
                certificate_path: "/etc/leaf/data.pem".to_owned(),
                key_path: "/etc/leaf/data-key.pem".to_owned(),
            },
            relay_policy: RelayPolicy::Always,
        })
        .expect("a valid endpoint");
        node.set_incus(IncusConfig {
            pools: Vec::new(),
            networks: vec![IncusNetworkConfig {
                name: "leaf-net".to_owned(),
                configuration: BTreeMap::from([("ipv4.nat".to_owned(), "false".to_owned())]),
            }],
            profiles: vec![IncusProfileConfig {
                name: "leaf".to_owned(),
                config: BTreeMap::new(),
                devices: BTreeMap::from([(
                    "eth0".to_owned(),
                    BTreeMap::from([("type".to_owned(), "nic".to_owned())]),
                )]),
            }],
        })
        .expect("valid incus resources");

        let config = NodeConfig::from_node(&node);

        assert_eq!(config.base_directory, "/srv/leaf");
        assert_eq!(config.data_roots.volumes, "/srv/leaf/volumes");
        assert_eq!(config.data_endpoint, *node.data_endpoint());
        assert_eq!(config.allowed_storage_parents, ["/data"]);
        assert_eq!(config.storage_locations, node.storage_locations());
        assert_eq!(config.incus.networks[0].name, "leaf-net");
        assert_eq!(config.incus.profiles[0].name, "leaf");
    }

    #[test]
    fn a_certificate_data_endpoint_needs_its_paths_and_external_listens_on_loopback() {
        let mut endpoint = DataEndpoint::for_host("node-1");
        endpoint.tls = DataTlsMode::Certificate {
            certificate_path: String::new(),
            key_path: "/etc/leaf/data-key.pem".to_owned(),
        };
        assert!(endpoint.validate().is_err());

        let mut external = DataEndpoint::for_host("node-1");
        external.listen_address = "0.0.0.0:7172".to_owned();
        let error = external
            .validate()
            .expect_err("external mode must listen on loopback");
        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "listen_address"),
            "{error}"
        );
    }

    #[test]
    fn location_kinds_and_purposes_parse_and_render() {
        assert_eq!(
            "directory"
                .parse::<StorageLocationKind>()
                .expect("directory"),
            StorageLocationKind::Directory
        );
        assert_eq!(
            "block".parse::<StorageLocationKind>().expect("block"),
            StorageLocationKind::Block
        );
        assert!("device".parse::<StorageLocationKind>().is_err());
        assert_eq!(
            "instance_disks"
                .parse::<StorageLocationPurpose>()
                .expect("instance disks"),
            StorageLocationPurpose::InstanceDisks
        );
        assert_eq!(StorageLocationPurpose::GameData.as_str(), "game_data");
        assert!("garbage".parse::<StorageLocationPurpose>().is_err());
    }

    #[test]
    fn an_instance_location_needs_a_pool_driver_and_a_block_location_needs_instance_disks() {
        let missing_driver = StorageLocation {
            name: "disks".to_owned(),
            kind: StorageLocationKind::Directory,
            path: Some("/data/disks".to_owned()),
            source: None,
            purpose: StorageLocationPurpose::InstanceDisks,
            pool_driver: None,
        };
        let error = missing_driver
            .validate(&["/data".to_owned()])
            .expect_err("instance location needs a driver");
        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "pool_driver"),
            "{error}"
        );

        let block_for_data = StorageLocation {
            name: "fast".to_owned(),
            kind: StorageLocationKind::Block,
            path: None,
            source: Some("tank/leaf".to_owned()),
            purpose: StorageLocationPurpose::GameData,
            pool_driver: Some("zfs".to_owned()),
        };
        let error = block_for_data
            .validate(&[])
            .expect_err("block location is only for instance disks");
        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "purpose"),
            "{error}"
        );
    }

    #[test]
    fn a_node_rejects_locations_outside_its_parents() {
        let mut node = Node::new(
            NodeId::new(),
            "node-a".to_owned(),
            "10.0.0.5".to_owned(),
            7171,
            "rack-a".to_owned(),
            NodeStatus::Offline,
        )
        .expect("a valid node");
        node.set_allowed_storage_parents(vec!["/data".to_owned()])
            .expect("valid parents");

        let error = node
            .set_storage_locations(vec![directory_location("/etc/leaf")])
            .expect_err("outside every parent");

        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "path"),
            "{error}"
        );
    }
}
