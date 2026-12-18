//! `NodeService`: node administration and liveness.

use std::sync::Arc;

use domain_nodes::gateway::NodeGateway;
use domain_nodes::{Node, NodeRepository, NodeScheme, NodeStatus};
use domain_servers::ServerRepository;
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;

/// What an administrator supplies to register a node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewNode {
    /// Operator-facing name, unique across the installation.
    pub name: String,
    /// Host or IP the agent listens on.
    pub hostname: String,
    /// The agent's gRPC port.
    pub port: u16,
    /// Operator-facing location label.
    pub location: String,
    /// Scheme the daemon API uses; `None` keeps the default.
    pub scheme: Option<NodeScheme>,
    /// Whether the daemon sits behind a TLS-terminating proxy.
    pub behind_proxy: bool,
    /// Daemon listen port; `None` keeps the default.
    pub daemon_listen_port: Option<u16>,
    /// Daemon connect port; `None` keeps the default.
    pub daemon_connect_port: Option<u16>,
    /// SFTP port; `None` keeps the default.
    pub daemon_sftp_port: Option<u16>,
    /// Optional hostname advertised for SFTP.
    pub sftp_alias: Option<String>,
    /// Directory holding server volumes; `None` keeps the default.
    pub base_directory: Option<String>,
    /// Upload size limit in bytes; `None` keeps the default.
    pub upload_size_bytes: Option<u64>,
    /// Whether the node is offered for automatic deployment.
    pub public: Option<bool>,
    /// Optional operator description.
    pub description: Option<String>,
    /// Tags used to match deployment requests.
    pub tags: Vec<String>,
}

/// What an administrator can change about a node.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NodeChanges {
    /// A new name, when the administrator renames it.
    pub name: Option<String>,
    /// A new hostname.
    pub hostname: Option<String>,
    /// A new port.
    pub port: Option<u16>,
    /// A new location label.
    pub location: Option<String>,
    /// The status an administrator sets, which is how maintenance is entered.
    pub status: Option<NodeStatus>,
    /// The instance kinds the node serves.
    pub kinds: Option<Vec<String>>,
    /// Total memory, in megabytes; zero means unknown.
    pub memory_total_mb: Option<u64>,
    /// Total disk, in gigabytes; zero means unknown.
    pub disk_total_gb: Option<u64>,
    /// Total CPU cores.
    pub cpu_cores: Option<u32>,
    /// CPU overallocation percentage; `-1` means unlimited.
    pub cpu_overallocate_percent: Option<i32>,
    /// Memory overallocation percentage; `-1` means unlimited.
    pub memory_overallocate_percent: Option<i32>,
    /// Disk overallocation percentage; `-1` means unlimited.
    pub disk_overallocate_percent: Option<i32>,
    /// Scheme the daemon API uses.
    pub scheme: Option<NodeScheme>,
    /// Whether the daemon sits behind a TLS-terminating proxy.
    pub behind_proxy: Option<bool>,
    /// Daemon listen port.
    pub daemon_listen_port: Option<u16>,
    /// Daemon connect port.
    pub daemon_connect_port: Option<u16>,
    /// SFTP port.
    pub daemon_sftp_port: Option<u16>,
    /// Optional hostname advertised for SFTP; blank clears it.
    pub sftp_alias: Option<String>,
    /// Directory holding server volumes.
    pub base_directory: Option<String>,
    /// Upload size limit in bytes.
    pub upload_size_bytes: Option<u64>,
    /// Whether the node is offered for automatic deployment.
    pub public: Option<bool>,
    /// Optional operator description; blank clears it.
    pub description: Option<String>,
    /// Tags used to match deployment requests.
    pub tags: Option<Vec<String>>,
}

/// How long a node may stay silent before it reads offline.
///
/// Two minutes is two heartbeat intervals of the agent's own reporting: long
/// enough to survive a restart, short enough that a dead node stops accepting
/// new servers quickly.
pub const LIVENESS_WINDOW_SECONDS: i64 = 120;

/// Node administration and liveness.
pub struct NodeService {
    nodes: Arc<dyn NodeRepository>,
    servers: Arc<dyn ServerRepository>,
    gateway: Arc<dyn NodeGateway>,
    clock: Arc<dyn Clock>,
}

impl NodeService {
    /// Build the service over its ports.
    #[must_use]
    pub fn new(
        nodes: Arc<dyn NodeRepository>,
        servers: Arc<dyn ServerRepository>,
        gateway: Arc<dyn NodeGateway>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            nodes,
            servers,
            gateway,
            clock,
        }
    }

    /// The node repository behind this service, which the HTTP layer reads
    /// directly for listings it does not need to decorate.
    #[must_use]
    pub fn nodes(&self) -> &dyn NodeRepository {
        self.nodes.as_ref()
    }

    /// Register a node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank name or hostname, a zero
    /// port, and [`DomainError::Conflict`] for a name another node holds.
    pub async fn register(&self, new: NewNode) -> Result<Node, DomainError> {
        let mut node = Node::new(
            NodeId::new(),
            new.name,
            new.hostname,
            new.port,
            new.location,
            NodeStatus::Offline,
        )?;
        node.set_behind_proxy(new.behind_proxy);
        if let Some(scheme) = new.scheme {
            node.set_scheme(scheme);
        }
        if let Some(port) = new.daemon_connect_port {
            node.set_daemon_connect_port(port)?;
        }
        if let Some(port) = new.daemon_listen_port {
            node.set_daemon_listen_port(port)?;
        }
        if let Some(port) = new.daemon_sftp_port {
            node.set_daemon_sftp_port(port)?;
        }
        if let Some(alias) = new.sftp_alias {
            node.set_sftp_alias(Some(alias));
        }
        if let Some(directory) = new.base_directory {
            node.set_base_directory(&directory)?;
        }
        if let Some(bytes) = new.upload_size_bytes {
            node.set_upload_size_bytes(bytes);
        }
        if let Some(public) = new.public {
            node.set_public(public);
        }
        if let Some(description) = new.description {
            node.set_description(Some(description));
        }
        node.set_tags(new.tags)?;

        self.nodes.create(&node).await?;

        Ok(node)
    }

    /// Every node.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list(&self) -> Result<Vec<Node>, DomainError> {
        self.nodes.list().await
    }

    /// One node, with its liveness derived from its last report.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node.
    pub async fn get(&self, id: NodeId) -> Result<Node, DomainError> {
        let mut node = self
            .nodes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;

        self.apply_liveness(&mut node);

        Ok(node)
    }

    /// Change what an administrator may change about a node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node and
    /// [`DomainError::Validation`] for a value the node rejects.
    pub async fn update(&self, id: NodeId, changes: NodeChanges) -> Result<Node, DomainError> {
        let mut node = self
            .nodes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;

        if let Some(name) = changes.name {
            node.rename(name)?;
        }
        if let Some(hostname) = changes.hostname {
            node.set_hostname(hostname)?;
        }
        if let Some(port) = changes.port {
            node.set_port(port)?;
        }
        if let Some(location) = changes.location {
            node.set_location(location);
        }
        if let Some(status) = changes.status {
            node.set_status(status);
        }
        if let Some(kinds) = changes.kinds {
            node.set_kinds(kinds);
        }
        if changes.memory_total_mb.is_some()
            || changes.disk_total_gb.is_some()
            || changes.cpu_cores.is_some()
            || changes.cpu_overallocate_percent.is_some()
            || changes.memory_overallocate_percent.is_some()
            || changes.disk_overallocate_percent.is_some()
        {
            node.set_capacity_details(
                changes.cpu_cores.unwrap_or(node.cpu_cores()),
                changes.memory_total_mb.unwrap_or(node.memory_total_mb()),
                changes.disk_total_gb.unwrap_or(node.disk_total_gb()),
                changes
                    .cpu_overallocate_percent
                    .unwrap_or(node.cpu_overallocate_percent()),
                changes
                    .memory_overallocate_percent
                    .unwrap_or(node.memory_overallocate_percent()),
                changes
                    .disk_overallocate_percent
                    .unwrap_or(node.disk_overallocate_percent()),
            )?;
        }
        if let Some(scheme) = changes.scheme {
            node.set_scheme(scheme);
        }
        if let Some(behind_proxy) = changes.behind_proxy {
            node.set_behind_proxy(behind_proxy);
        }
        if let Some(port) = changes.daemon_connect_port {
            node.set_daemon_connect_port(port)?;
        }
        if let Some(port) = changes.daemon_listen_port {
            node.set_daemon_listen_port(port)?;
        }
        if let Some(port) = changes.daemon_sftp_port {
            node.set_daemon_sftp_port(port)?;
        }
        if let Some(alias) = changes.sftp_alias {
            node.set_sftp_alias(Some(alias));
        }
        if let Some(directory) = changes.base_directory {
            node.set_base_directory(&directory)?;
        }
        if let Some(bytes) = changes.upload_size_bytes {
            node.set_upload_size_bytes(bytes);
        }
        if let Some(public) = changes.public {
            node.set_public(public);
        }
        if let Some(description) = changes.description {
            node.set_description(Some(description));
        }
        if let Some(tags) = changes.tags {
            node.set_tags(tags)?;
        }

        self.nodes.update(&node).await?;

        Ok(node)
    }

    /// Nodes that can host a server with the requested resources.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn viable_nodes(
        &self,
        cpu_cores: u32,
        memory_mb: u64,
        disk_gb: u64,
        tags: &[String],
    ) -> Result<Vec<Node>, DomainError> {
        let mut viable = Vec::new();
        for node in self.list().await? {
            if node.status() == NodeStatus::Maintenance || !node.is_public() {
                continue;
            }
            if !tags.iter().all(|tag| node.has_tag(tag)) {
                continue;
            }
            let servers = self.servers.list_by_node(node.id()).await?;
            let allocated_cpu: u32 = servers.iter().map(|server| server.spec().cores()).sum();
            let allocated_memory: u64 =
                servers.iter().map(|server| server.spec().memory_mb()).sum();
            let allocated_disk: u64 = servers.iter().map(|server| server.spec().disk_gb()).sum();
            if node.viable_for(
                cpu_cores,
                memory_mb,
                disk_gb,
                allocated_cpu,
                allocated_memory,
                allocated_disk,
            ) {
                viable.push(node);
            }
        }
        Ok(viable)
    }

    /// Remove a node, which a node still hosting servers refuses.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node and
    /// [`DomainError::Conflict`] while any server still points at it.
    pub async fn remove(&self, id: NodeId) -> Result<(), DomainError> {
        self.nodes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;

        if !self.servers.list_by_node(id).await?.is_empty() {
            return Err(DomainError::conflict("the node still hosts servers"));
        }

        self.nodes.delete(id).await
    }

    /// Record a report from a node's agent.
    ///
    /// The status follows the report: a node that answers is online, unless an
    /// administrator parked it in maintenance, which only they can lift.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node.
    pub async fn heartbeat(&self, id: NodeId) -> Result<Node, DomainError> {
        let mut node = self
            .nodes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;

        node.record_heartbeat(self.clock.as_ref());

        if node.status() != NodeStatus::Maintenance {
            node.set_status(NodeStatus::Online);
        }

        self.nodes.update(&node).await?;

        Ok(node)
    }

    /// Read a node's resource usage.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node and propagates a
    /// failure to reach the agent.
    pub async fn stats(&self, id: NodeId) -> Result<domain_nodes::gateway::NodeStats, DomainError> {
        self.nodes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;

        self.gateway.stats(id).await
    }

    /// Ask the node's agent who it is, which also proves it is reachable.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node and whatever the
    /// gateway reports when the agent does not answer.
    pub async fn probe(&self, id: NodeId) -> Result<domain_nodes::gateway::NodeInfo, DomainError> {
        self.nodes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;

        self.gateway.info(id).await
    }

    /// Whether a node can accept a new server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node.
    pub async fn is_available(&self, id: NodeId) -> Result<bool, DomainError> {
        let node = self.get(id).await?;

        Ok(node.status() == NodeStatus::Online)
    }

    /// Downgrade a node whose last report is older than the liveness window.
    fn apply_liveness(&self, node: &mut Node) {
        let Some(last_seen) = node.last_seen() else {
            return;
        };

        if node.status() != NodeStatus::Online {
            return;
        }

        let age = self.clock.now().as_second() - last_seen.as_second();
        if age > LIVENESS_WINDOW_SECONDS {
            node.set_status(NodeStatus::Offline);
        }
    }
}
