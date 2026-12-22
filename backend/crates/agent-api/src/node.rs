//! Node identity, host facts, readings, desired configuration, storage
//! locations, placement and activity records.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::instance::InstanceKind;

/// Identity of a node: which kinds it hosts, the software it runs and the
/// operations its providers serve.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeInfo {
    /// The node id.
    pub node_id: String,
    /// The instance kinds the node hosts.
    #[serde(default)]
    pub kinds: Vec<InstanceKind>,
    /// Software versions keyed by name (`incus`, `wings`, `agent`).
    #[serde(default)]
    pub software_versions: BTreeMap<String, String>,
    /// Capability names the node's providers serve.
    #[serde(default)]
    pub capabilities: Vec<String>,
}

/// One reading of a node's resource usage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeStats {
    /// CPU load across the node, as a percentage.
    pub cpu_percent: f64,
    /// Memory in use, in megabytes.
    pub memory_used_mb: u64,
    /// Total memory, in megabytes.
    pub memory_total_mb: u64,
    /// Disk in use, in gigabytes.
    pub disk_used_gb: u64,
    /// Total disk, in gigabytes.
    pub disk_total_gb: u64,
    /// When the reading was taken, in milliseconds since the Unix epoch.
    pub observed_at_unix_ms: i64,
    /// Bytes received by the node's interfaces.
    pub rx_bytes: u64,
    /// Bytes transmitted by the node's interfaces.
    pub tx_bytes: u64,
    /// Storage pool capacities reported by the node.
    #[serde(default)]
    pub storage_pools: Vec<StoragePoolUsage>,
}

/// One storage pool capacity reported by the node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoragePoolUsage {
    /// The pool name.
    pub name: String,
    /// Total capacity in bytes.
    pub total_bytes: u64,
    /// Used capacity in bytes.
    pub used_bytes: u64,
}

/// System information about the host the agent runs on.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct NodeSystemInfo {
    /// The host's name.
    #[serde(default)]
    pub hostname: String,
    /// The operating system distribution or name.
    #[serde(default)]
    pub os: String,
    /// The kernel version.
    #[serde(default)]
    pub kernel: String,
    /// The CPU architecture.
    #[serde(default)]
    pub architecture: String,
    /// The CPU model, when the host reports one.
    #[serde(default)]
    pub cpu_model: String,
    /// Logical CPU cores.
    #[serde(default)]
    pub cpu_cores: u32,
    /// Total memory in megabytes.
    #[serde(default)]
    pub memory_total_mb: u64,
    /// Total disk space in gigabytes.
    #[serde(default)]
    pub disk_total_gb: u64,
}

/// Recent agent log lines and endpoint information, with secrets redacted.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct NodeDiagnostics {
    /// Recent log lines, oldest first.
    #[serde(default)]
    pub log_lines: Vec<String>,
    /// Endpoint information keyed by name.
    #[serde(default)]
    pub endpoints: BTreeMap<String, String>,
}

/// The IP addresses assigned to the host.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AddressList {
    /// The addresses.
    #[serde(default)]
    pub ip_addresses: Vec<String>,
}

/// One daemon activity record buffered by a provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityRecord {
    /// The user the event names, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    /// The server the event concerns, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    /// The event name.
    pub event: String,
    /// Event-specific metadata as JSON.
    #[serde(default)]
    pub metadata_json: String,
    /// The client address, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ip: Option<String>,
    /// The reported timestamp, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<String>,
}

/// The activity records drained from a node.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DrainActivityResponse {
    /// The records.
    #[serde(default)]
    pub records: Vec<ActivityRecord>,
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

/// How the node's data port presents TLS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DataTlsMode {
    /// The agent serves its own certificate and key.
    Certificate,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub console_url: Option<String>,
    /// A separate public URL for file transfers, when hostnames are split.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files_url: Option<String>,
    /// The address the agent's data listener binds.
    pub listen_address: String,
    /// How the data port presents TLS.
    pub tls: DataTlsMode,
    /// The certificate path in certificate mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certificate_path: Option<String>,
    /// The key path in certificate mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_path: Option<String>,
    /// The relay policy for this node.
    #[serde(default)]
    pub relay_policy: RelayPolicy,
}

/// Whether a storage location is a directory or a block device-level source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocationKind {
    /// A directory inside an allowed parent.
    Directory,
    /// A ZFS dataset, LVM volume group, or Ceph pool.
    Block,
}

/// What a storage location is used for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocationPurpose {
    /// Instance root disks.
    InstanceDisks,
    /// Game server data directories.
    GameData,
    /// Backup archives.
    Backups,
    /// Transfer archives.
    Archives,
}

/// A named storage target on a node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageLocation {
    /// The location name.
    pub name: String,
    /// Whether it is a directory or a block source.
    pub kind: LocationKind,
    /// The host directory path for a directory location.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The device-level source for a block location.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// What the location is used for.
    pub purpose: LocationPurpose,
    /// The Incus pool driver for an instance location.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pool_driver: Option<String>,
}

/// Where a server lives on its node.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Placement {
    /// The Incus pool of a VM or container root disk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pool: Option<String>,
    /// The storage location of a game server's data directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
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

/// The Wings settings the agent renders into Wings' configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WingsConfig {
    /// The loopback API address Wings listens on.
    #[serde(default = "default_wings_api")]
    pub api_address: String,
    /// Additional Wings settings keyed by name.
    #[serde(default)]
    pub settings: BTreeMap<String, String>,
}

fn default_wings_api() -> String {
    "127.0.0.1:8082".to_owned()
}

impl Default for WingsConfig {
    fn default() -> Self {
        Self {
            api_address: default_wings_api(),
            settings: BTreeMap::new(),
        }
    }
}

/// The node's desired configuration document pushed by the panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeConfig {
    /// The node id.
    pub node_id: String,
    /// The node's display name.
    pub name: String,
    /// The node's hostname.
    pub hostname: String,
    /// The control port.
    pub port: u16,
    /// The scheme the control endpoint speaks.
    pub scheme: String,
    /// Whether the node is behind a proxy.
    #[serde(default)]
    pub behind_proxy: bool,
    /// The Wings daemon listen port.
    pub daemon_listen_port: u16,
    /// The Wings daemon connect port.
    pub daemon_connect_port: u16,
    /// The SFTP port.
    pub daemon_sftp_port: u16,
    /// The SFTP alias shown to users.
    #[serde(default)]
    pub sftp_alias: Option<String>,
    /// The absolute host base directory the data roots live under.
    pub base_directory: String,
    /// The data roots derived under the base directory.
    pub data_roots: DataRoots,
    /// The browser-facing data endpoint.
    pub data_endpoint: DataEndpoint,
    /// The host directories the node allows locations inside.
    #[serde(default)]
    pub allowed_storage_parents: Vec<String>,
    /// The storage locations defined on the node.
    #[serde(default)]
    pub storage_locations: Vec<StorageLocation>,
    /// The upload size limit in bytes.
    #[serde(default)]
    pub upload_size_bytes: u64,
    /// Whether the node is public.
    #[serde(default)]
    pub public: bool,
    /// A free-form description.
    #[serde(default)]
    pub description: Option<String>,
    /// Free-form tags.
    #[serde(default)]
    pub tags: Vec<String>,
    /// The desired Incus resources.
    #[serde(default)]
    pub incus: IncusConfig,
    /// The desired Wings settings.
    #[serde(default)]
    pub wings: WingsConfig,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn node_info_and_stats_round_trip() {
        let info = NodeInfo {
            node_id: "node-1".to_owned(),
            kinds: vec![
                InstanceKind::Vm,
                InstanceKind::Container,
                InstanceKind::Game,
            ],
            software_versions: BTreeMap::from([("incus".to_owned(), "6.0".to_owned())]),
            capabilities: vec!["media".to_owned()],
        };
        let decoded: NodeInfo =
            serde_json::from_value(serde_json::to_value(&info).expect("encoded")).expect("decoded");
        assert_eq!(decoded, info);

        let stats = NodeStats {
            cpu_percent: 12.5,
            memory_used_mb: 1024,
            memory_total_mb: 8192,
            disk_used_gb: 10,
            disk_total_gb: 100,
            observed_at_unix_ms: 1_700_000_000_000,
            rx_bytes: 10,
            tx_bytes: 20,
            storage_pools: vec![StoragePoolUsage {
                name: "local".to_owned(),
                total_bytes: 100,
                used_bytes: 10,
            }],
        };
        let decoded: NodeStats =
            serde_json::from_value(serde_json::to_value(&stats).expect("encoded"))
                .expect("decoded");
        assert_eq!(decoded, stats);
    }

    #[test]
    fn system_info_and_diagnostics_default_their_optional_fields() {
        let info: NodeSystemInfo =
            serde_json::from_value(json!({ "hostname": "node-1" })).expect("decoded");
        assert_eq!(info.hostname, "node-1");
        assert_eq!(info.cpu_cores, 0);
        let diagnostics = NodeDiagnostics {
            log_lines: vec!["ready".to_owned()],
            endpoints: BTreeMap::from([("control".to_owned(), "0.0.0.0:7171".to_owned())]),
        };
        let decoded: NodeDiagnostics =
            serde_json::from_value(serde_json::to_value(&diagnostics).expect("encoded"))
                .expect("decoded");
        assert_eq!(decoded, diagnostics);
    }

    #[test]
    fn a_data_endpoint_round_trips_in_certificate_and_external_modes() {
        let endpoint = DataEndpoint {
            public_base_url: "https://node1.example.com".to_owned(),
            console_url: Some("https://console-node1.example.com".to_owned()),
            files_url: None,
            listen_address: "0.0.0.0:7172".to_owned(),
            tls: DataTlsMode::Certificate,
            certificate_path: Some("/etc/leaf/pki/data.pem".to_owned()),
            key_path: Some("/etc/leaf/pki/data-key.pem".to_owned()),
            relay_policy: RelayPolicy::Fallback,
        };
        let encoded = serde_json::to_value(&endpoint).expect("encoded");
        assert_eq!(encoded["tls"], "certificate");
        assert_eq!(encoded["relay_policy"], "fallback");
        assert!(encoded.get("files_url").is_none());
        let decoded: DataEndpoint = serde_json::from_value(encoded).expect("decoded");
        assert_eq!(decoded, endpoint);

        let external = DataEndpoint {
            public_base_url: "https://node1.example.com".to_owned(),
            console_url: None,
            files_url: None,
            listen_address: "127.0.0.1:7172".to_owned(),
            tls: DataTlsMode::External,
            certificate_path: None,
            key_path: None,
            relay_policy: RelayPolicy::Never,
        };
        let decoded: DataEndpoint =
            serde_json::from_value(serde_json::to_value(&external).expect("encoded"))
                .expect("decoded");
        assert_eq!(decoded, external);
    }

    #[test]
    fn directory_and_block_locations_round_trip() {
        let directory = StorageLocation {
            name: "data".to_owned(),
            kind: LocationKind::Directory,
            path: Some("/data/servers".to_owned()),
            source: None,
            purpose: LocationPurpose::GameData,
            pool_driver: None,
        };
        let encoded = serde_json::to_value(&directory).expect("encoded");
        assert_eq!(encoded["kind"], "directory");
        assert_eq!(encoded["purpose"], "game_data");
        assert!(encoded.get("source").is_none());
        let decoded: StorageLocation = serde_json::from_value(encoded).expect("decoded");
        assert_eq!(decoded, directory);

        let block = StorageLocation {
            name: "fast".to_owned(),
            kind: LocationKind::Block,
            path: None,
            source: Some("tank/leaf".to_owned()),
            purpose: LocationPurpose::InstanceDisks,
            pool_driver: Some("zfs".to_owned()),
        };
        let decoded: StorageLocation =
            serde_json::from_value(serde_json::to_value(&block).expect("encoded"))
                .expect("decoded");
        assert_eq!(decoded, block);
    }

    #[test]
    fn placement_round_trips_with_either_or_both_fields() {
        let placement = Placement {
            pool: Some("fast".to_owned()),
            location: Some("data".to_owned()),
        };
        let decoded: Placement =
            serde_json::from_value(serde_json::to_value(&placement).expect("encoded"))
                .expect("decoded");
        assert_eq!(decoded, placement);
        let empty = Placement::default();
        let encoded = serde_json::to_value(&empty).expect("encoded");
        assert_eq!(encoded, json!({}));
    }

    #[test]
    fn a_node_config_round_trips_with_its_incus_resources() {
        let config = NodeConfig {
            node_id: "node-1".to_owned(),
            name: "Node 1".to_owned(),
            hostname: "node1.example.com".to_owned(),
            port: 7171,
            scheme: "https".to_owned(),
            behind_proxy: false,
            daemon_listen_port: 8080,
            daemon_connect_port: 8080,
            daemon_sftp_port: 2022,
            sftp_alias: Some("node1.example.com".to_owned()),
            base_directory: "/data".to_owned(),
            data_roots: DataRoots {
                volumes: "/data/volumes".to_owned(),
                backups: "/data/backups".to_owned(),
                archives: "/data/archives".to_owned(),
                temp: "/data/tmp".to_owned(),
                media: "/data/media".to_owned(),
            },
            data_endpoint: DataEndpoint {
                public_base_url: "https://node1.example.com".to_owned(),
                console_url: None,
                files_url: None,
                listen_address: "127.0.0.1:7172".to_owned(),
                tls: DataTlsMode::External,
                certificate_path: None,
                key_path: None,
                relay_policy: RelayPolicy::Fallback,
            },
            allowed_storage_parents: vec!["/data".to_owned()],
            storage_locations: Vec::new(),
            upload_size_bytes: 1024,
            public: true,
            description: Some("primary".to_owned()),
            tags: vec!["ssd".to_owned()],
            incus: IncusConfig {
                pools: vec![IncusPoolConfig {
                    name: "leaf".to_owned(),
                    driver: "dir".to_owned(),
                    source: Some("/var/lib/incus/disks/leaf".to_owned()),
                    configuration: BTreeMap::from([("size".to_owned(), "100GiB".to_owned())]),
                }],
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
            },
            wings: WingsConfig::default(),
        };
        let decoded: NodeConfig =
            serde_json::from_value(serde_json::to_value(&config).expect("encoded"))
                .expect("decoded");
        assert_eq!(decoded, config);
    }

    #[test]
    fn activity_records_round_trip_with_optional_fields() {
        let response = DrainActivityResponse {
            records: vec![ActivityRecord {
                user: None,
                server: Some("leaf-1".to_owned()),
                event: "server:start".to_owned(),
                metadata_json: "{}".to_owned(),
                ip: None,
                timestamp: None,
            }],
        };
        let encoded = serde_json::to_value(&response).expect("encoded");
        assert!(encoded["records"][0].get("user").is_none());
        let decoded: DrainActivityResponse = serde_json::from_value(encoded).expect("decoded");
        assert_eq!(decoded, response);
    }
}
