//! The node gateway port: the panel's view of the agent on a node.
//!
//! The panel never speaks gRPC itself; `agent-client` implements this port over
//! a tonic client, and tests implement it with a fake.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;
use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use serde::{Deserialize, Serialize};

use crate::config::{NodeConfig, NodePqPublicKey};
use crate::config_revision::{ConfigApplyReport, DesiredNodeConfig};

/// Closes a node's active channels so the next call dials with fresh
/// credentials.
#[async_trait]
pub trait NodeChannelControl: Send + Sync {
    /// Drop every cached channel to `node`.
    async fn evict(&self, node: NodeId);
}

/// The instance kinds a node can host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstanceKind {
    /// An Incus virtual machine.
    Vm,
    /// An Incus container.
    Container,
    /// A game server hosted by Wings.
    Game,
}

impl InstanceKind {
    /// Every kind, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 3] {
        [Self::Vm, Self::Container, Self::Game]
    }

    /// The name the protocol and the logs use.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Vm => "vm",
            Self::Container => "container",
            Self::Game => "game",
        }
    }
}

impl fmt::Display for InstanceKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for InstanceKind {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "vm" => Ok(Self::Vm),
            "container" => Ok(Self::Container),
            "game" => Ok(Self::Game),
            other => Err(DomainError::validation(
                "kind",
                format!("unknown instance kind `{other}`"),
            )),
        }
    }
}

/// The kind and provider id of one instance on a node.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct InstanceRef {
    kind: InstanceKind,
    id: String,
}

impl InstanceRef {
    /// Build a reference, refusing a blank provider id.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when `id` is empty or whitespace.
    pub fn new(kind: InstanceKind, id: impl Into<String>) -> Result<Self, DomainError> {
        let id = id.into();
        if id.trim().is_empty() {
            return Err(DomainError::validation(
                "id",
                "instance id must not be blank",
            ));
        }
        Ok(Self { kind, id })
    }

    /// Build a reference from a kind name and a provider id.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unknown kind or a blank id.
    pub fn parse(kind: &str, id: &str) -> Result<Self, DomainError> {
        let kind: InstanceKind = kind.parse()?;
        Self::new(kind, id)
    }

    /// The instance kind.
    #[must_use]
    pub fn kind(&self) -> InstanceKind {
        self.kind
    }

    /// The provider's identifier for the instance.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }
}

/// Where a capability applies: the node as a whole or one instance kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityScope {
    /// A node-level operation.
    Node,
    /// An operation on instances of one kind.
    Instance(InstanceKind),
}

impl CapabilityScope {
    /// Every scope, in snapshot order.
    #[must_use]
    pub fn all() -> [Self; 4] {
        [
            Self::Node,
            Self::Instance(InstanceKind::Vm),
            Self::Instance(InstanceKind::Container),
            Self::Instance(InstanceKind::Game),
        ]
    }

    /// The stable name the protocol and logs use.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Node => "node",
            Self::Instance(kind) => kind.as_str(),
        }
    }
}

impl fmt::Display for CapabilityScope {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for CapabilityScope {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text == "node" {
            return Ok(Self::Node);
        }
        let kind: InstanceKind = text.parse().map_err(|_| {
            DomainError::validation("scope", format!("unknown capability scope `{text}`"))
        })?;
        Ok(Self::Instance(kind))
    }
}

/// One operation a capability snapshot reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityOperation {
    /// Provision a new instance.
    InstanceCreate,
    /// Remove an instance.
    InstanceDelete,
    /// Power an instance on, off, or restart it.
    InstancePower,
    /// Read an instance's state.
    InstanceStatus,
    /// Read an instance's resource usage.
    InstanceStats,
    /// Attach a live console to an instance.
    Console,
    /// Open a VNC session.
    Vnc,
    /// List, download, and delete templates and ISOs.
    Media,
    /// List the curated OS image catalog.
    OsImages,
    /// Pools, volumes, disk resizing, orphans, SMART, and RAID.
    Storage,
    /// Rebuild, clone, rescue, resize, and migrate.
    Lifecycle,
    /// Firewall, VPC, DHCP, and bandwidth operations.
    Network,
    /// USB and PCI passthrough devices.
    Passthrough,
    /// Run a non-interactive command inside an instance.
    Exec,
    /// Per-instance file operations.
    Files,
    /// Backup archives.
    Backups,
    /// Export and import an instance.
    Transfers,
    /// Node-level per-instance firewall rules.
    Firewall,
    /// Node-level dynamic port mappings.
    DynamicMapping,
    /// Host system information.
    SystemInfo,
    /// Host diagnostics and log lines.
    Diagnostics,
}

impl CapabilityOperation {
    /// Every operation, in snapshot order.
    #[must_use]
    pub fn all() -> [Self; 21] {
        [
            Self::InstanceCreate,
            Self::InstanceDelete,
            Self::InstancePower,
            Self::InstanceStatus,
            Self::InstanceStats,
            Self::Console,
            Self::Vnc,
            Self::Media,
            Self::OsImages,
            Self::Storage,
            Self::Lifecycle,
            Self::Network,
            Self::Passthrough,
            Self::Exec,
            Self::Files,
            Self::Backups,
            Self::Transfers,
            Self::Firewall,
            Self::DynamicMapping,
            Self::SystemInfo,
            Self::Diagnostics,
        ]
    }

    /// The stable `snake_case` name the protocol and logs use.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::InstanceCreate => "instance_create",
            Self::InstanceDelete => "instance_delete",
            Self::InstancePower => "instance_power",
            Self::InstanceStatus => "instance_status",
            Self::InstanceStats => "instance_stats",
            Self::Console => "console",
            Self::Vnc => "vnc",
            Self::Media => "media",
            Self::OsImages => "os_images",
            Self::Storage => "storage",
            Self::Lifecycle => "lifecycle",
            Self::Network => "network",
            Self::Passthrough => "passthrough",
            Self::Exec => "exec",
            Self::Files => "files",
            Self::Backups => "backups",
            Self::Transfers => "transfers",
            Self::Firewall => "firewall",
            Self::DynamicMapping => "dynamic_mapping",
            Self::SystemInfo => "system_info",
            Self::Diagnostics => "diagnostics",
        }
    }
}

impl fmt::Display for CapabilityOperation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for CapabilityOperation {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::all()
            .into_iter()
            .find(|operation| operation.as_str() == text)
            .ok_or_else(|| {
                DomainError::validation(
                    "operation",
                    format!("unknown capability operation `{text}`"),
                )
            })
    }
}

/// What a node can do for one scope and operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityState {
    /// The node has a handler and reports no obstacle.
    Ready,
    /// A handler exists but the operation cannot run right now.
    Unavailable {
        /// Why the operation cannot run.
        reason: String,
    },
    /// No handler serves the operation for this scope.
    Unsupported,
}

impl CapabilityState {
    /// Build an unavailable state, refusing a blank reason.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when `reason` is empty or whitespace.
    pub fn unavailable(reason: impl Into<String>) -> Result<Self, DomainError> {
        let reason = reason.into();
        if reason.trim().is_empty() {
            return Err(DomainError::validation(
                "reason",
                "an unavailable capability needs a reason",
            ));
        }
        Ok(Self::Unavailable { reason })
    }

    /// Whether the operation can run.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        matches!(self, Self::Ready)
    }

    /// Whether no handler serves the operation.
    #[must_use]
    pub fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }

    /// Why the operation is unavailable, when it is.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Unavailable { reason } => Some(reason),
            Self::Ready | Self::Unsupported => None,
        }
    }
}

/// The node's capabilities, keyed by scope and operation.
///
/// Serializes as a list of entries so the snapshot can be stored as JSON;
/// deserializing validates every entry through [`NodeCapabilities::from_entries`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NodeCapabilities {
    entries: BTreeMap<(CapabilityScope, CapabilityOperation), CapabilityState>,
}

/// One capability entry in the stored JSON representation.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CapabilityEntry {
    scope: CapabilityScope,
    operation: CapabilityOperation,
    state: CapabilityState,
}

impl Serialize for NodeCapabilities {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let entries: Vec<CapabilityEntry> = self
            .entries
            .iter()
            .map(|(&(scope, operation), state)| CapabilityEntry {
                scope,
                operation,
                state: state.clone(),
            })
            .collect();
        entries.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for NodeCapabilities {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let entries = Vec::<CapabilityEntry>::deserialize(deserializer)?;
        let mut map = BTreeMap::new();
        for entry in entries {
            if map
                .insert((entry.scope, entry.operation), entry.state)
                .is_some()
            {
                return Err(serde::de::Error::custom("duplicate capability entry"));
            }
        }
        Self::from_entries(map).map_err(serde::de::Error::custom)
    }
}

impl NodeCapabilities {
    /// Build a snapshot from its entries, refusing an unavailable entry with a
    /// blank reason.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when an unavailable entry has no
    /// reason.
    pub fn from_entries(
        entries: BTreeMap<(CapabilityScope, CapabilityOperation), CapabilityState>,
    ) -> Result<Self, DomainError> {
        for state in entries.values() {
            if let CapabilityState::Unavailable { reason } = state
                && reason.trim().is_empty()
            {
                return Err(DomainError::validation(
                    "reason",
                    "an unavailable capability needs a reason",
                ));
            }
        }
        Ok(Self { entries })
    }

    /// The state of one scope and operation.
    #[must_use]
    pub fn get(
        &self,
        scope: CapabilityScope,
        operation: CapabilityOperation,
    ) -> Option<&CapabilityState> {
        self.entries.get(&(scope, operation))
    }

    /// Whether the operation is ready for the scope.
    #[must_use]
    pub fn is_ready(&self, scope: CapabilityScope, operation: CapabilityOperation) -> bool {
        self.get(scope, operation)
            .is_some_and(CapabilityState::is_ready)
    }

    /// Every entry, ordered by scope and operation.
    pub fn iter(
        &self,
    ) -> impl Iterator<Item = (&(CapabilityScope, CapabilityOperation), &CapabilityState)> {
        self.entries.iter()
    }

    /// How many entries the snapshot holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the snapshot has no entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// What the agent reports about itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeInfo {
    /// Agent version, as the node builds it.
    pub version: String,
    /// Instance kinds the node can host (`container`, `vm`, `game`).
    pub supported_kinds: Vec<String>,
    /// Software the node runs, keyed by name (`incus`, `wings`, `agent`).
    pub software_versions: BTreeMap<String, String>,
}

/// A storage pool capacity reported by a node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoragePoolReading {
    /// The pool name.
    pub name: String,
    /// Total capacity in bytes.
    pub total_bytes: u64,
    /// Used capacity in bytes.
    pub used_bytes: u64,
}

/// Resource usage the agent reports for its node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeStats {
    /// CPU load, as hundredths of a percent.
    pub load_centi: u32,
    /// Memory in use, in megabytes.
    pub memory_used_mb: u64,
    /// Total memory, in megabytes.
    pub memory_total_mb: u64,
    /// Disk in use, in gigabytes.
    pub disk_used_gb: u64,
    /// Total disk, in gigabytes.
    pub disk_total_gb: u64,
    /// Bytes received by the node's network interfaces.
    pub rx_bytes: u64,
    /// Bytes transmitted by the node's network interfaces.
    pub tx_bytes: u64,
    /// Storage pool capacities reported by the node.
    pub storage_pools: Vec<StoragePoolReading>,
}

/// System information the agent reports about its host.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct NodeSystemInfo {
    /// The host's name.
    pub hostname: String,
    /// The operating system distribution or name.
    pub os: String,
    /// The kernel version.
    pub kernel: String,
    /// The CPU architecture.
    pub architecture: String,
    /// The CPU model, when reported.
    pub cpu_model: String,
    /// Logical CPU cores.
    pub cpu_cores: u32,
    /// Total memory in megabytes.
    pub memory_total_mb: u64,
    /// Total disk space in gigabytes.
    pub disk_total_gb: u64,
}

/// Recent agent log lines and endpoint information.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct NodeDiagnostics {
    /// Recent log lines, oldest first.
    pub log_lines: Vec<String>,
    /// Endpoint information, keyed by name.
    pub endpoints: BTreeMap<String, String>,
}

impl NodeDiagnostics {
    /// A copy with secrets removed from every line and endpoint value.
    #[must_use]
    pub fn redacted(&self) -> Self {
        Self {
            log_lines: self
                .log_lines
                .iter()
                .map(|line| leaf_kernel::redact::redact_text(line))
                .collect(),
            endpoints: self
                .endpoints
                .iter()
                .map(|(key, value)| (key.clone(), leaf_kernel::redact::redact_entry(key, value)))
                .collect(),
        }
    }
}

/// What a node needs to know to create an instance.
///
/// The port takes plain values rather than the server record: `domain-nodes` and
/// `domain-servers` are siblings, and neither may depend on the other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceRequest {
    /// The instance kind (`vm`, `container`, `game`).
    pub kind: String,
    /// Virtual CPU cores.
    pub cores: u32,
    /// Memory, in megabytes.
    pub memory_mb: u64,
    /// Disk, in gigabytes.
    pub disk_gb: u64,
    /// The image to create it from.
    pub image: String,
    /// The OS template the instance is created from, when one was selected.
    pub template_id: Option<String>,
    /// The ISO the instance is created from, when one was selected.
    pub iso_id: Option<String>,
    /// Whether the node skips the instance's egg install script.
    pub skip_install_scripts: bool,
    /// Provider-specific settings the node's provider reads at creation, such
    /// as the game server's startup command and egg install script.
    pub extras: BTreeMap<String, String>,
}
/// One allocation as the panel sends it in an instance configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceAllocation {
    /// The allocation id.
    pub id: String,
    /// The bound IP address.
    pub ip: String,
    /// The bound port.
    pub port: u16,
    /// Whether this is the primary allocation.
    pub primary: bool,
}

/// One mount as the panel sends it in an instance configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceMount {
    /// The path on the node.
    pub source: String,
    /// The path inside the instance.
    pub target: String,
    /// Whether the instance mounts it read-only.
    pub read_only: bool,
}

/// The full configuration of an instance on its node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceConfiguration {
    /// Virtual CPU cores.
    pub cores: u32,
    /// Memory, in megabytes.
    pub memory_mb: u64,
    /// Disk, in gigabytes.
    pub disk_gb: u64,
    /// The image the instance runs.
    pub image: String,
    /// Environment variables, including the panel's `SERVER_*` values.
    pub environment: BTreeMap<String, String>,
    /// The startup command with placeholders resolved.
    pub startup: String,
    /// The allocations bound to the instance.
    pub allocations: Vec<InstanceAllocation>,
    /// The mounts that apply to the instance.
    pub mounts: Vec<InstanceMount>,
    /// The egg's process configuration as a JSON document.
    pub process_configuration: String,
    /// Provider-specific settings, matching the extras sent at creation.
    pub extras: BTreeMap<String, String>,
}

/// A power operation a caller may request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerAction {
    /// Power on.
    Start,
    /// Power off, waiting for a clean shutdown.
    Stop,
    /// Reboot.
    Restart,
    /// Power off immediately.
    Kill,
}

/// The state of an instance as its node reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstanceState {
    /// The instance is being created.
    Provisioning,
    /// The instance is powered on.
    Running,
    /// The instance is powered off or stopping.
    Stopped,
    /// The node reported an error.
    Error,
    /// The instance is being removed.
    Deleting,
}

/// Resource usage the agent reports for one instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceStats {
    /// CPU in use, as hundredths of one core.
    pub cpu_centi: u32,
    /// Memory in use, in megabytes.
    pub memory_used_mb: u64,
    /// Memory the instance may use, in megabytes.
    pub memory_limit_mb: u64,
    /// Disk in use, in bytes.
    pub disk_used_bytes: u64,
    /// Bytes received by the instance.
    pub rx_bytes: u64,
    /// Bytes transmitted by the instance.
    pub tx_bytes: u64,
    /// The guest IP address, when the provider reports one.
    pub guest_ip: Option<String>,
}

/// One console frame travelling in either direction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsoleFrame {
    /// Bytes the instance printed.
    Output(Vec<u8>),
    /// Bytes the user typed.
    Input(Vec<u8>),
    /// The terminal was resized.
    Resize {
        /// Columns.
        columns: u32,
        /// Rows.
        rows: u32,
    },
}

/// Node-level identity, readings, configuration, and diagnostics.
#[async_trait]
pub trait NodeSystemGateway: Send + Sync {
    /// Ask the agent who it is, which doubles as a reachability check.
    async fn info(&self, node: NodeId) -> Result<NodeInfo, DomainError>;

    /// Read the node's resource usage.
    async fn stats(&self, node: NodeId) -> Result<NodeStats, DomainError>;

    /// Read the node's capability snapshot.
    async fn capabilities(&self, node: NodeId) -> Result<NodeCapabilities, DomainError>;

    /// Push the node's configuration to its agent.
    async fn update_config(&self, node: NodeId, config: &NodeConfig) -> Result<(), DomainError>;

    /// Push a desired configuration revision and return the node's apply report.
    ///
    /// `public_key` is the node's verified static post-quantum public key; the
    /// adapter opens a post-quantum envelope to the node with it. Gateways
    /// that do not carry the configuration apply call yet inherit
    /// [`DomainError::Unsupported`], leaving the revision pending on the panel.
    async fn apply_config(
        &self,
        _node: NodeId,
        _desired: &DesiredNodeConfig,
        _public_key: &NodePqPublicKey,
    ) -> Result<ConfigApplyReport, DomainError> {
        Err(DomainError::unsupported("config apply"))
    }

    /// Read the host's system information.
    async fn system_info(&self, node: NodeId) -> Result<NodeSystemInfo, DomainError>;

    /// Read the host's IP addresses.
    async fn addresses(&self, node: NodeId) -> Result<Vec<String>, DomainError>;

    /// Collect recent log lines and endpoint information from the node.
    async fn diagnostics(&self, node: NodeId) -> Result<NodeDiagnostics, DomainError>;

    /// Drain daemon activity records buffered on the node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the agent cannot be reached.
    async fn drain_activity(&self, _node: NodeId) -> Result<Vec<NodeActivityRecord>, DomainError> {
        Ok(Vec::new())
    }
}

/// Instance lifecycle operations, each addressed by kind and provider id.
#[async_trait]
pub trait NodeInstanceGateway: Send + Sync {
    /// Create the instance a server describes, returning the provider's id.
    async fn create_instance(
        &self,
        node: NodeId,
        request: &InstanceRequest,
    ) -> Result<String, DomainError>;

    /// Remove an instance from the node.
    async fn delete_instance(
        &self,
        node: NodeId,
        instance: &InstanceRef,
    ) -> Result<(), DomainError>;

    /// Apply a power action to an instance.
    async fn power_instance(
        &self,
        node: NodeId,
        instance: &InstanceRef,
        action: PowerAction,
    ) -> Result<(), DomainError>;

    /// Read one instance's resource usage.
    async fn instance_stats(
        &self,
        node: NodeId,
        instance: &InstanceRef,
    ) -> Result<InstanceStats, DomainError>;

    /// Read an instance's state from its node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not report
    /// instance state.
    async fn instance_state(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
    ) -> Result<InstanceState, DomainError> {
        Err(DomainError::unsupported("instance state"))
    }

    /// Attach to an instance's console, driving it until either side closes.
    ///
    /// The port takes channels rather than returning a stream, so the
    /// implementation owns the transport task and the caller only moves frames.
    async fn open_console(
        &self,
        node: NodeId,
        instance: &InstanceRef,
        input: tokio::sync::mpsc::UnboundedReceiver<ConsoleFrame>,
        output: tokio::sync::mpsc::UnboundedSender<ConsoleFrame>,
    ) -> Result<(), DomainError>;
}

/// One daemon activity record reported by a node agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeActivityRecord {
    /// The user id that performed the action, when known.
    pub user: Option<String>,
    /// The server id the event concerns.
    pub server: Option<String>,
    /// The event name.
    pub event: String,
    /// Event-specific metadata encoded as JSON.
    pub metadata_json: String,
    /// The client address, when reported.
    pub ip: Option<String>,
    /// The reported timestamp.
    pub timestamp: Option<String>,
}

/// A media entry a node reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaEntry {
    /// The provider's identifier.
    pub id: String,
    /// The display name.
    pub name: String,
    /// `template` or `iso`.
    pub kind: String,
    /// Whether the node holds a ready copy.
    pub available: bool,
    /// Size in bytes.
    pub size_bytes: u64,
}

/// An operating system image a node can install.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OsImage {
    /// The canonical image alias.
    pub alias: String,
    /// The distribution name.
    pub distribution: String,
    /// The release name.
    pub release: String,
    /// The image variant, empty when the distribution has only one.
    pub variant: String,
    /// The architecture the image targets.
    pub architecture: String,
    /// Whether the image can boot a virtual machine.
    pub vm: bool,
    /// Whether the image can run as a container.
    pub container: bool,
}

/// A pool the node reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PoolInfo {
    /// The pool name.
    pub name: String,
    /// The pool type.
    pub kind: String,
    /// Total capacity in bytes, when known.
    pub total_bytes: Option<u64>,
    /// Used capacity in bytes, when known.
    pub used_bytes: Option<u64>,
}

/// A volume the node reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolumeInfo {
    /// The volume name.
    pub name: String,
    /// The pool holding it.
    pub pool: String,
    /// Size in gigabytes.
    pub size_gb: u64,
    /// The instance it is attached to, when attached.
    pub attached_to: Option<String>,
}

/// The outcome of growing a server disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskResizeOutcome {
    /// The volume size after the grow, in gigabytes.
    pub volume_size_gb: u64,
    /// Why the filesystem resize failed, when it did.
    pub filesystem_error: Option<String>,
}

/// A disk the node holds that no server owns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrphanedDiskInfo {
    /// The provider's identifier.
    pub id: String,
    /// The pool holding it.
    pub pool: String,
    /// Size in gigabytes.
    pub size_gb: u64,
}

/// SMART health for one physical disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmartDiskInfo {
    /// The device identifier.
    pub device: String,
    /// The reported health.
    pub health: String,
}

/// One RAID array on the node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RaidArrayInfo {
    /// The array device.
    pub device: String,
    /// The reported state.
    pub state: String,
}

/// The instance a firewall change applies to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirewallTargetSpec {
    /// The instance kind: `vm`, `container`, or `game`.
    pub kind: String,
    /// The assigned public IPv4 address, when the instance has one.
    pub public_ip: Option<String>,
    /// The assigned individual public IPv6 address, when the instance has one.
    pub public_ipv6: Option<String>,
    /// The delegated public IPv6 router prefix, when the instance has one.
    pub public_ipv6_prefix: Option<String>,
}

/// A firewall rule as the panel sends it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirewallRuleSpec {
    /// `allow` or `deny`.
    pub action: String,
    /// `tcp`, `udp`, `icmp`, or `any`.
    pub protocol: String,
    /// Source address or CIDR.
    pub source: String,
    /// Destination address or CIDR.
    pub destination: String,
    /// Port or port range.
    pub ports: String,
}

/// A temporary port mapping requested for an instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DynamicMappingRequest {
    /// `tcp` or `udp`.
    pub protocol: String,
    /// Port exposed on the public address.
    pub public_port: u16,
    /// Port on the instance's private address.
    pub private_port: u16,
    /// Requested lifetime in seconds.
    pub ttl_seconds: u32,
    /// Optional human-readable description.
    pub description: String,
}

/// A dynamic port mapping active in the node firewall.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DynamicMapping {
    /// `tcp` or `udp`.
    pub protocol: String,
    /// Port exposed on the public address.
    pub public_port: u16,
    /// Port on the instance's private address.
    pub private_port: u16,
    /// Human-readable description.
    pub description: String,
    /// Expiry in milliseconds since the Unix epoch.
    pub expires_at_unix_ms: u64,
}

/// The firewall state of one instance as the node reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceFirewallState {
    /// The assigned public IPv4 address, when the instance has one.
    pub public_ip: Option<String>,
    /// The assigned individual public IPv6 address, when the instance has one.
    pub public_ipv6: Option<String>,
    /// The delegated public IPv6 router prefix, when the instance has one.
    pub public_ipv6_prefix: Option<String>,
    /// The instance's private network in CIDR form.
    pub private_cidr: String,
    /// The instance's private IPv4 address.
    pub private_ip: String,
    /// Whether filtering is enforced; false means bypass mode.
    pub enabled: bool,
    /// The configured rules.
    pub rules: Vec<FirewallRuleSpec>,
    /// Active dynamic mappings.
    pub mappings: Vec<DynamicMapping>,
}

/// Bandwidth counters for one instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BandwidthCounters {
    /// Bytes received.
    pub rx_bytes: u64,
    /// Bytes transmitted.
    pub tx_bytes: u64,
}

/// A VNC session the node opened.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VncSessionInfo {
    /// The host the browser connects to.
    pub host: String,
    /// The VNC port.
    pub port: u16,
    /// The session password.
    pub password: String,
    /// The keymap the session was configured with.
    pub keymap: String,
    /// The websocket path, when the node serves one.
    pub websocket_path: Option<String>,
}

/// A passthrough device the node reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassthroughDeviceInfo {
    /// The node's identifier for the device.
    pub id: String,
    /// The display name.
    pub name: String,
    /// `pci` or `usb`.
    pub kind: String,
    /// The vendor identifier.
    pub vendor: String,
    /// The product identifier.
    pub product: String,
    /// The instance the device is assigned to, when assigned.
    pub assigned_to: Option<String>,
}

/// A clone request as the panel sends it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloneSpec {
    /// The new instance name.
    pub name: String,
    /// Whether to take an internal snapshot for a live clone.
    pub snapshot: bool,
    /// Whether to copy the disks.
    pub include_disks: bool,
    /// An optional destination node.
    pub target_node: Option<String>,
}

/// A migration request as the panel sends it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrateSpec {
    /// The destination node.
    pub target_node: String,
    /// Whether the instance stays running.
    pub live: bool,
    /// Whether only the disks move.
    pub disk_only: bool,
    /// An optional destination pool.
    pub pool: Option<String>,
    /// An optional target disk format.
    pub format: Option<String>,
}

/// A disk migration request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrateDiskSpec {
    /// The source pool.
    pub from_pool: String,
    /// The destination pool.
    pub to_pool: String,
    /// An optional target disk format.
    pub format: Option<String>,
}

/// Media, storage, lifecycle, network, passthrough, exec, files, and backups.
#[async_trait]
pub trait NodeResourceGateway: Send + Sync {
    /// List templates or ISOs.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve media.
    async fn list_media(&self, _node: NodeId, _kind: &str) -> Result<Vec<MediaEntry>, DomainError> {
        Err(DomainError::unsupported("media list"))
    }

    /// List the operating system images a node can install.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not report
    /// operating system images.
    async fn list_os_images(&self, _node: NodeId) -> Result<Vec<OsImage>, DomainError> {
        Err(DomainError::unsupported("os images"))
    }

    /// Delete a template or ISO.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve media.
    async fn delete_media(&self, _node: NodeId, _kind: &str, _id: &str) -> Result<(), DomainError> {
        Err(DomainError::unsupported("media delete"))
    }

    /// Download a template or ISO from a URL, a local file, or an Incus image
    /// alias onto the node.
    ///
    /// `source_kind` names where the source lives: `url`, `file`, or `incus`.
    /// `image_kind` is the virtualization kind the media must back (`vm`,
    /// `container`, or empty when the media serves no single kind, such as an
    /// ISO), so a source that publishes both kinds stores the right image.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve media
    /// downloads.
    #[expect(
        clippy::too_many_arguments,
        reason = "the gateway mirrors the node protocol's download request fields one to one"
    )]
    async fn download_media(
        &self,
        _node: NodeId,
        _kind: &str,
        _id: &str,
        _name: &str,
        _source: &str,
        _source_kind: &str,
        _image_kind: &str,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("media download"))
    }

    /// Create a template from a stopped instance on the node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve
    /// template creation.
    async fn create_template(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _name: &str,
        _description: &str,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("template create"))
    }

    /// Attach an ISO to a server's CD-ROM slot.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve ISOs.
    async fn attach_iso(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _iso_id: &str,
        _slot: &str,
        _boot: bool,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("iso attach"))
    }

    /// Detach the ISO from a server's CD-ROM slot.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve ISOs.
    async fn detach_iso(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _slot: &str,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("iso detach"))
    }

    /// List storage pools.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve storage.
    async fn list_pools(&self, _node: NodeId) -> Result<Vec<PoolInfo>, DomainError> {
        Err(DomainError::unsupported("storage pools"))
    }

    /// Create a volume.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve storage.
    async fn create_volume(
        &self,
        _node: NodeId,
        _pool: &str,
        _name: &str,
        _size_gb: u64,
    ) -> Result<VolumeInfo, DomainError> {
        Err(DomainError::unsupported("volume create"))
    }

    /// Delete a volume.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve storage.
    async fn delete_volume(
        &self,
        _node: NodeId,
        _pool: &str,
        _name: &str,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("volume delete"))
    }

    /// Resize a volume.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve storage.
    async fn resize_volume(
        &self,
        _node: NodeId,
        _pool: &str,
        _name: &str,
        _size_gb: u64,
    ) -> Result<VolumeInfo, DomainError> {
        Err(DomainError::unsupported("volume resize"))
    }

    /// Grow an instance disk.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve storage.
    async fn resize_disk(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _disk: &str,
        _size_gb: u64,
        _resize_filesystem: bool,
    ) -> Result<DiskResizeOutcome, DomainError> {
        Err(DomainError::unsupported("disk resize"))
    }

    /// List orphaned disks.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve storage.
    async fn list_orphaned_disks(
        &self,
        _node: NodeId,
    ) -> Result<Vec<OrphanedDiskInfo>, DomainError> {
        Err(DomainError::unsupported("orphaned disks"))
    }

    /// Remove an orphaned disk.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve storage.
    async fn remove_orphaned_disk(&self, _node: NodeId, _id: &str) -> Result<(), DomainError> {
        Err(DomainError::unsupported("orphaned disk removal"))
    }

    /// List SMART reports.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve storage.
    async fn list_smart(&self, _node: NodeId) -> Result<Vec<SmartDiskInfo>, DomainError> {
        Err(DomainError::unsupported("smart health"))
    }

    /// List RAID arrays.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve storage.
    async fn list_raid(&self, _node: NodeId) -> Result<Vec<RaidArrayInfo>, DomainError> {
        Err(DomainError::unsupported("raid health"))
    }

    /// Rebuild an instance from a template.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve rebuilds.
    async fn rebuild(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _template: &str,
        _root_password: &str,
        _hostname: Option<&str>,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("rebuild"))
    }

    /// Clone an instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve clones.
    async fn clone(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _spec: &CloneSpec,
    ) -> Result<String, DomainError> {
        Err(DomainError::unsupported("clone"))
    }

    /// Enable rescue mode.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve rescue.
    async fn rescue(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _password: &str,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("rescue"))
    }

    /// Disable rescue mode.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve rescue.
    async fn disable_rescue(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("rescue disable"))
    }

    /// Resize an instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve resize.
    async fn resize(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _cores: u32,
        _memory_mb: u64,
        _disk_gb: u64,
        _live: bool,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("resize"))
    }

    /// Migrate an instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve migration.
    async fn migrate(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _spec: &MigrateSpec,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("migrate"))
    }

    /// Migrate an instance disk to another pool.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve disk migration.
    async fn migrate_disk(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _spec: &MigrateDiskSpec,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("disk migrate"))
    }

    /// Change the guest hostname.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve hostname changes.
    async fn set_hostname(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _hostname: &str,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("hostname"))
    }

    /// Change the root password.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve password changes.
    async fn set_root_password(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _password: &str,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("root password"))
    }

    /// Read one instance's bandwidth counters.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve metering.
    async fn bandwidth_usage(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
    ) -> Result<BandwidthCounters, DomainError> {
        Err(DomainError::unsupported("bandwidth metering"))
    }

    /// Apply speed caps to an instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve speed caps.
    async fn apply_speed_caps(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _upload_kbps: u64,
        _download_kbps: u64,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("speed caps"))
    }

    /// Replace an instance's full configuration; applying the same
    /// configuration twice leaves the instance unchanged.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve
    /// configuration updates, or propagates node failures.
    async fn update_instance_config(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _config: &InstanceConfiguration,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("configuration update"))
    }

    /// Run an instance's install script on its node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve
    /// install scripts, or the failure the node reports.
    async fn run_install_script(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("install script"))
    }

    /// Push a suspension state change to the node's instance configuration.
    ///
    /// # Errors
    ///
    /// Propagates node or agent failures.
    async fn set_suspended(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _suspended: bool,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("suspension"))
    }

    /// Read the latest install output for an instance.
    ///
    /// # Errors
    ///
    /// Propagates node or agent failures.
    async fn install_logs(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
    ) -> Result<String, DomainError> {
        Err(DomainError::unsupported("install logs"))
    }

    /// Configure a VPC subnet on a node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve VPCs.
    async fn configure_vpc_subnet(
        &self,
        _node: NodeId,
        _subnet_id: &str,
        _cidr: &str,
        _gateway: &str,
        _dhcp: bool,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("vpc subnet"))
    }

    /// Configure a VPC tunnel on a node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve VPCs.
    async fn configure_vpc_tunnel(
        &self,
        _node: NodeId,
        _peering_id: &str,
        _local_vpc: &str,
        _remote_vpc: &str,
        _endpoint: &str,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("vpc tunnel"))
    }

    /// Rebuild DHCP configuration for a node network.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve DHCP.
    async fn rebuild_dhcp(&self, _node: NodeId, _network: &str) -> Result<(), DomainError> {
        Err(DomainError::unsupported("dhcp rebuild"))
    }

    /// Run one non-interactive command inside an instance and capture its
    /// output.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve
    /// execution.
    async fn exec(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _command: &[String],
    ) -> Result<ExecOutput, DomainError> {
        Err(DomainError::unsupported("exec"))
    }

    /// List one directory of a server's filesystem.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve files.
    async fn list_files(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _path: &str,
    ) -> Result<Vec<FileEntry>, DomainError> {
        Err(DomainError::unsupported("file list"))
    }

    /// Search recursively under a root for entries matching a pattern.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve files.
    async fn search_files(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _path: &str,
        _pattern: &str,
    ) -> Result<Vec<FileEntry>, DomainError> {
        Err(DomainError::unsupported("file search"))
    }

    /// Read a file's bytes and metadata.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve files.
    async fn read_file(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _path: &str,
        _max_bytes: u64,
    ) -> Result<FileContent, DomainError> {
        Err(DomainError::unsupported("file read"))
    }

    /// Create or overwrite a file.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve files.
    async fn write_file(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _path: &str,
        _content: &[u8],
    ) -> Result<FileEntry, DomainError> {
        Err(DomainError::unsupported("file write"))
    }

    /// Create a directory.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve files.
    async fn create_directory(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _path: &str,
    ) -> Result<FileEntry, DomainError> {
        Err(DomainError::unsupported("file directory create"))
    }

    /// Rename or move an entry.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve files.
    async fn rename_file(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _source: &str,
        _destination: &str,
    ) -> Result<FileEntry, DomainError> {
        Err(DomainError::unsupported("file rename"))
    }

    /// Copy an entry.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve files.
    async fn copy_file(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _source: &str,
        _destination: &str,
    ) -> Result<FileEntry, DomainError> {
        Err(DomainError::unsupported("file copy"))
    }

    /// Delete exact paths or wildcard patterns.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve files.
    async fn delete_files(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _paths: &[String],
    ) -> Result<Vec<String>, DomainError> {
        Err(DomainError::unsupported("file delete"))
    }

    /// Change an entry's permission bits.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve files.
    async fn chmod_file(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _path: &str,
        _permissions: &str,
    ) -> Result<FileEntry, DomainError> {
        Err(DomainError::unsupported("file chmod"))
    }

    /// Compress entries into an archive.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve files.
    async fn compress_files(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _destination: &str,
        _sources: &[String],
        _format: &str,
    ) -> Result<FileEntry, DomainError> {
        Err(DomainError::unsupported("file compress"))
    }

    /// Decompress an archive into a directory.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve files.
    async fn decompress_file(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _source: &str,
        _destination: &str,
    ) -> Result<Vec<FileEntry>, DomainError> {
        Err(DomainError::unsupported("file decompress"))
    }

    /// Download a URL into a directory and file name.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve files.
    async fn pull_file(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _url: &str,
        _directory: &str,
        _filename: &str,
        _header: &str,
    ) -> Result<FileEntry, DomainError> {
        Err(DomainError::unsupported("file pull"))
    }

    /// Download a file through a signed transfer token.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve files.
    async fn download_file(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _path: &str,
        _token: &str,
    ) -> Result<Vec<u8>, DomainError> {
        Err(DomainError::unsupported("file download"))
    }

    /// Upload a file through a signed transfer token.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve files.
    async fn upload_file(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _path: &str,
        _content: &[u8],
        _token: &str,
        _max_bytes: u64,
    ) -> Result<FileEntry, DomainError> {
        Err(DomainError::unsupported("file upload"))
    }

    /// Open a VNC session.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve VNC.
    async fn open_vnc(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _keymap: &str,
    ) -> Result<VncSessionInfo, DomainError> {
        Err(DomainError::unsupported("vnc"))
    }

    /// Set the VNC password.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve VNC.
    async fn set_vnc_password(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _password: &str,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("vnc password"))
    }

    /// The VNC keymaps the node supports.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve VNC.
    async fn vnc_keymaps(&self, _node: NodeId) -> Result<Vec<String>, DomainError> {
        Err(DomainError::unsupported("vnc keymaps"))
    }

    /// List passthrough devices.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve passthrough.
    async fn list_passthrough_devices(
        &self,
        _node: NodeId,
    ) -> Result<Vec<PassthroughDeviceInfo>, DomainError> {
        Err(DomainError::unsupported("passthrough devices"))
    }

    /// Attach a passthrough device.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve passthrough.
    async fn attach_passthrough_device(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _device_id: &str,
        _kind: &str,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("passthrough attach"))
    }

    /// Detach a passthrough device.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve passthrough.
    async fn detach_passthrough_device(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _device_id: &str,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("passthrough detach"))
    }

    /// Restore an instance from a backup archive.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve restores.
    async fn restore_backup(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _archive: &str,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("restore backup"))
    }

    /// Create a backup archive in the selected store.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve
    /// backups.
    async fn create_backup(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _spec: &CreateBackupSpec,
    ) -> Result<BackupArchive, DomainError> {
        Err(DomainError::unsupported("backup create"))
    }

    /// Delete a backup archive from its store.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve
    /// backups.
    async fn delete_backup(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _backup_id: &str,
        _store: &BackupStore,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("backup delete"))
    }

    /// Restore a backup archive from its store into the instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve
    /// backups.
    async fn restore_backup_from_store(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _backup_id: &str,
        _store: &BackupStore,
        _truncate: bool,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("backup restore"))
    }

    /// Restore an object from a store location without a recorded backup.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve
    /// backups.
    async fn restore_backup_from_key(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _store: &BackupStore,
        _truncate: bool,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("backup restore from key"))
    }

    /// Restore an archive the node downloads from a public URL.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve
    /// backups.
    async fn restore_backup_from_url(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _url: &str,
        _truncate: bool,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("backup restore from URL"))
    }

    /// Download a backup archive from its store.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve
    /// backup downloads.
    async fn download_backup(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _backup_id: &str,
        _store: &BackupStore,
    ) -> Result<Vec<u8>, DomainError> {
        Err(DomainError::unsupported("backup download"))
    }
}

/// Node-level instance firewall rules and dynamic port mappings.
#[async_trait]
pub trait NodeFirewallGateway: Send + Sync {
    /// Apply firewall rules to an instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve firewalls.
    async fn apply_firewall(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _target: &FirewallTargetSpec,
        _rules: &[FirewallRuleSpec],
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("firewall apply"))
    }

    /// Remove firewall rules from an instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve firewalls.
    async fn remove_firewall(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("firewall remove"))
    }

    /// Read one instance's firewall state.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve firewalls.
    async fn get_instance_firewall(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
    ) -> Result<InstanceFirewallState, DomainError> {
        Err(DomainError::unsupported("firewall state"))
    }

    /// Add or replace a dynamic port mapping.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve dynamic
    /// mappings.
    async fn add_dynamic_mapping(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _request: &DynamicMappingRequest,
    ) -> Result<DynamicMapping, DomainError> {
        Err(DomainError::unsupported("dynamic mapping add"))
    }

    /// Remove a dynamic port mapping.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the node does not serve dynamic
    /// mappings.
    async fn remove_dynamic_mapping(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
        _protocol: &str,
        _public_port: u16,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("dynamic mapping remove"))
    }
}

/// Instance transfer cancellation.
#[async_trait]
pub trait NodeTransferGateway: Send + Sync {
    /// Ask a node to cancel an in-progress transfer.
    ///
    /// # Errors
    ///
    /// Propagates node or agent failures.
    async fn cancel_transfer(
        &self,
        _node: NodeId,
        _instance: &InstanceRef,
    ) -> Result<(), DomainError> {
        Ok(())
    }
}

/// Every node operation, for callers that span the focused gateways.
pub trait NodeGateway:
    NodeSystemGateway
    + NodeInstanceGateway
    + NodeResourceGateway
    + NodeFirewallGateway
    + NodeTransferGateway
    + Send
    + Sync
{
}

impl<T> NodeGateway for T where
    T: NodeSystemGateway
        + NodeInstanceGateway
        + NodeResourceGateway
        + NodeFirewallGateway
        + NodeTransferGateway
        + Send
        + Sync
{
}

/// The outcome of one command run inside an instance on a node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecOutput {
    /// The command's exit code.
    pub exit_code: i32,
    /// What the command wrote to standard output.
    pub stdout: String,
    /// What the command wrote to standard error.
    pub stderr: String,
}

/// One entry in a server's filesystem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    /// The path inside the server root, starting with `/`.
    pub path: String,
    /// The last path component.
    pub name: String,
    /// `file`, `directory`, or `symlink`.
    pub kind: String,
    /// Size in bytes.
    pub size_bytes: u64,
    /// Octal permission text.
    pub permissions: String,
    /// Modification time in milliseconds since the Unix epoch.
    pub modified_at_unix_ms: i64,
    /// Whether the node lets the file manager overwrite the entry.
    pub editable: bool,
}

/// A file's bytes and metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileContent {
    /// The file's bytes.
    pub content: Vec<u8>,
    /// The file's metadata.
    pub entry: FileEntry,
}

/// Where a backup archive lives and how the node reaches it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupStore {
    /// `node_local`, `s3`, or an extension adapter schema.
    pub schema: String,
    /// Adapter-specific configuration.
    pub configuration: BTreeMap<String, String>,
    /// The archive key or path inside the store.
    pub location: String,
}

/// A backup archive as the node reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupArchive {
    /// The panel's backup identifier.
    pub backup_id: String,
    /// `in_progress`, `successful`, or `failed`.
    pub status: String,
    /// Archive size in bytes.
    pub size_bytes: u64,
    /// Archive checksum.
    pub checksum: String,
    /// Where the archive lives inside the store.
    pub location: String,
    /// Completion time in milliseconds since the Unix epoch.
    pub completed_at_unix_ms: i64,
}

/// A backup creation request as the panel sends it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateBackupSpec {
    /// The panel's backup identifier.
    pub backup_id: String,
    /// The display name.
    pub name: String,
    /// Files and patterns to leave out.
    pub ignored_files: Vec<String>,
    /// Whether the archive includes the server configuration.
    pub include_configuration: bool,
    /// The server configuration document, when included.
    pub configuration: Vec<u8>,
    /// The store that receives the archive.
    pub store: BackupStore,
}

/// Run the [`NodeGateway`] contract against one implementation.
///
/// `build` receives the node the implementation should answer for; the same id
/// is then asked for. Any other id must be reported as absent.
pub async fn run_contract(build: impl Fn(NodeId) -> Arc<dyn NodeGateway>) {
    let known = NodeId::new();
    let gateway = build(known);

    reports_info_for_the_known_node(gateway.as_ref(), known).await;
    reports_stats_for_the_known_node(gateway.as_ref(), known).await;
    reports_system_facts_for_the_known_node(gateway.as_ref(), known).await;
    reports_capabilities_for_the_known_node(gateway.as_ref(), known).await;
    runs_instance_operations_for_the_known_node(gateway.as_ref(), known).await;
    fails_for_an_unknown_node(gateway.as_ref(), NodeId::new()).await;
}

async fn reports_info_for_the_known_node(gateway: &dyn NodeGateway, node: NodeId) {
    let info = gateway.info(node).await.expect("the fake knows the node");

    assert_ne!(info.version, "");
    assert!(info.supported_kinds.contains(&"container".to_owned()));
}

async fn reports_stats_for_the_known_node(gateway: &dyn NodeGateway, node: NodeId) {
    let stats = gateway.stats(node).await.expect("the fake knows the node");

    assert!(stats.memory_total_mb >= stats.memory_used_mb);
    assert!(stats.disk_total_gb >= stats.disk_used_gb);
}

async fn reports_system_facts_for_the_known_node(gateway: &dyn NodeGateway, node: NodeId) {
    let system = gateway
        .system_info(node)
        .await
        .expect("the fake knows the node");
    let addresses = gateway
        .addresses(node)
        .await
        .expect("the fake knows the node");
    let diagnostics = gateway
        .diagnostics(node)
        .await
        .expect("the fake knows the node");

    assert_ne!(system.hostname, "");
    assert_ne!(system.os, "");
    assert_ne!(addresses.len(), 0);
    assert_ne!(diagnostics.endpoints.len(), 0);
}

async fn reports_capabilities_for_the_known_node(gateway: &dyn NodeGateway, node: NodeId) {
    let capabilities = gateway
        .capabilities(node)
        .await
        .expect("the fake knows the node");

    assert!(
        capabilities.is_ready(CapabilityScope::Node, CapabilityOperation::SystemInfo),
        "system info is ready"
    );
}

async fn runs_instance_operations_for_the_known_node(gateway: &dyn NodeGateway, node: NodeId) {
    let request = InstanceRequest {
        kind: "container".to_owned(),
        cores: 1,
        memory_mb: 512,
        disk_gb: 5,
        image: "alpine".to_owned(),
        template_id: None,
        iso_id: None,
        skip_install_scripts: false,
        extras: BTreeMap::new(),
    };
    let id = gateway
        .create_instance(node, &request)
        .await
        .expect("the node creates an instance");
    let reference = InstanceRef::new(InstanceKind::Container, id).expect("a provider id");

    gateway
        .instance_state(node, &reference)
        .await
        .expect("the node owns the instance kind and id");
    gateway
        .power_instance(node, &reference, PowerAction::Start)
        .await
        .expect("the node powers the instance");
    gateway
        .delete_instance(node, &reference)
        .await
        .expect("the node removes the instance");
}

async fn fails_for_an_unknown_node(gateway: &dyn NodeGateway, unknown: NodeId) {
    let error = gateway
        .info(unknown)
        .await
        .expect_err("the fake only knows the node it was built for");

    assert!(matches!(error, DomainError::NotFound { .. }), "{error}");

    let error = gateway
        .diagnostics(unknown)
        .await
        .expect_err("the fake only knows the node it was built for");
    assert!(matches!(error, DomainError::NotFound { .. }), "{error}");
}

#[cfg(test)]
mod value_tests {
    use super::*;

    #[test]
    fn instance_ref_refuses_a_blank_id() {
        let error = InstanceRef::new(InstanceKind::Vm, "  ").expect_err("a blank id");

        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "id"),
            "{error}"
        );
    }

    #[test]
    fn instance_kind_rejects_an_unknown_name() {
        let error = "database"
            .parse::<InstanceKind>()
            .expect_err("an unknown kind");

        assert!(error.to_string().contains("database"), "{error}");
    }

    #[test]
    fn instance_kinds_round_trip_through_their_names() {
        for kind in InstanceKind::all() {
            assert_eq!(
                kind.as_str().parse::<InstanceKind>().expect("a known kind"),
                kind
            );
        }
    }

    #[test]
    fn capability_scopes_and_operations_round_trip_through_their_names() {
        for scope in CapabilityScope::all() {
            assert_eq!(
                scope
                    .as_str()
                    .parse::<CapabilityScope>()
                    .expect("a known scope"),
                scope
            );
        }
        for operation in CapabilityOperation::all() {
            assert_eq!(
                operation
                    .as_str()
                    .parse::<CapabilityOperation>()
                    .expect("a known operation"),
                operation
            );
        }
    }

    #[test]
    fn capability_snapshot_refuses_an_unavailable_entry_without_a_reason() {
        let entries = BTreeMap::from([(
            (CapabilityScope::Node, CapabilityOperation::Firewall),
            CapabilityState::Unavailable {
                reason: "  ".to_owned(),
            },
        )]);

        let error = NodeCapabilities::from_entries(entries).expect_err("a blank reason");

        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "reason"),
            "{error}"
        );
    }

    #[test]
    fn capability_snapshot_reads_back_each_entry() {
        let entries = BTreeMap::from([
            (
                (CapabilityScope::Node, CapabilityOperation::SystemInfo),
                CapabilityState::Ready,
            ),
            (
                (
                    CapabilityScope::Instance(InstanceKind::Vm),
                    CapabilityOperation::InstanceCreate,
                ),
                CapabilityState::unavailable("KVM is absent").expect("a reason"),
            ),
            (
                (
                    CapabilityScope::Instance(InstanceKind::Container),
                    CapabilityOperation::InstanceCreate,
                ),
                CapabilityState::Unsupported,
            ),
        ]);
        let snapshot = NodeCapabilities::from_entries(entries).expect("a valid snapshot");

        assert!(snapshot.is_ready(CapabilityScope::Node, CapabilityOperation::SystemInfo));
        assert_eq!(
            snapshot
                .get(
                    CapabilityScope::Instance(InstanceKind::Vm),
                    CapabilityOperation::InstanceCreate
                )
                .and_then(CapabilityState::reason),
            Some("KVM is absent")
        );
        assert!(
            snapshot
                .get(
                    CapabilityScope::Instance(InstanceKind::Container),
                    CapabilityOperation::InstanceCreate
                )
                .is_some_and(CapabilityState::is_unsupported)
        );
        assert_eq!(snapshot.len(), 3);
    }

    #[test]
    fn focused_gateways_are_object_safe() {
        fn system(_: &dyn NodeSystemGateway) {}
        fn instances(_: &dyn NodeInstanceGateway) {}
        fn resources(_: &dyn NodeResourceGateway) {}
        fn firewall(_: &dyn NodeFirewallGateway) {}
        fn transfers(_: &dyn NodeTransferGateway) {}
        fn all(_: &dyn NodeGateway) {}

        let _ = (system, instances, resources, firewall, transfers, all);
    }
}

#[cfg(feature = "fakes")]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::FakeNodeGateway;

    #[tokio::test]
    async fn fake_gateway_honours_the_contract() {
        run_contract(|id| Arc::new(FakeNodeGateway::answering_for(id))).await;
    }

    #[tokio::test]
    async fn fake_gateway_lists_stored_os_images() {
        let node = NodeId::new();
        let gateway = FakeNodeGateway::answering_for(node);
        let images = vec![OsImage {
            alias: "debian/12".to_owned(),
            distribution: "debian".to_owned(),
            release: "bookworm".to_owned(),
            variant: "default".to_owned(),
            architecture: "amd64".to_owned(),
            vm: true,
            container: true,
        }];
        gateway.set_os_images(images.clone());

        assert_eq!(
            gateway.list_os_images(node).await.expect("known node"),
            images
        );
        assert!(matches!(
            gateway.list_os_images(NodeId::new()).await,
            Err(DomainError::NotFound { .. })
        ));
    }

    #[tokio::test]
    async fn fake_gateway_records_instance_kind_and_id() {
        let node = NodeId::new();
        let gateway = FakeNodeGateway::answering_for(node);
        let reference =
            InstanceRef::new(InstanceKind::Container, "ct-1").expect("a valid reference");

        gateway
            .instance_state(node, &reference)
            .await
            .expect("known node");
        gateway
            .power_instance(node, &reference, PowerAction::Start)
            .await
            .expect("known node");

        let recorded = gateway.instance_calls();
        assert!(
            recorded.iter().any(
                |(operation, instance)| operation == "instance_state" && instance == &reference
            ),
            "{recorded:?}"
        );
        assert!(
            recorded.iter().any(
                |(operation, instance)| operation == "power_instance" && instance == &reference
            ),
            "{recorded:?}"
        );
    }
}
