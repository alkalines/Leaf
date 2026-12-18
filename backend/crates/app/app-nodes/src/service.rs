//! `NodeService`: node administration and liveness.

use std::sync::Arc;

use domain_audit::{
    AuditContext, AuditDraft, AuditEvent, AuditOutcome, AuditSink, AuditSubject, FieldChange,
};
use domain_nodes::gateway::NodeGateway;
use domain_nodes::{Node, NodeRepository, NodeStatus};
use domain_servers::ServerRepository;
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use serde_json::json;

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
    audit: Arc<dyn AuditSink>,
}

impl NodeService {
    /// Build the service over its ports.
    #[must_use]
    pub fn new(
        nodes: Arc<dyn NodeRepository>,
        servers: Arc<dyn ServerRepository>,
        gateway: Arc<dyn NodeGateway>,
        clock: Arc<dyn Clock>,
        audit: Arc<dyn AuditSink>,
    ) -> Self {
        Self {
            nodes,
            servers,
            gateway,
            clock,
            audit,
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
    pub async fn register(
        &self,
        actor: impl Into<AuditContext>,
        new: NewNode,
    ) -> Result<Node, DomainError> {
        let context = actor.into();
        let node = Node::new(
            NodeId::new(),
            new.name,
            new.hostname,
            new.port,
            new.location,
            NodeStatus::Offline,
        )?;

        self.nodes.create(&node).await?;
        let draft = node_audit_draft(
            &context,
            AuditEvent::AdminNodeCreated,
            self.clock.now(),
            &node,
        )
        .with_properties(json!({
            "name": node.name(),
            "hostname": node.hostname(),
            "port": node.port(),
            "location": node.location(),
        }));
        self.audit.append(&draft).await?;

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
    #[expect(
        clippy::too_many_lines,
        reason = "node updates capture previous values, apply each change, and audit the diffs"
    )]
    pub async fn update(
        &self,
        actor: impl Into<AuditContext>,
        id: NodeId,
        changes: NodeChanges,
    ) -> Result<Node, DomainError> {
        let context = actor.into();
        let mut node = self
            .nodes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;
        let previous_name = node.name().to_owned();
        let previous_hostname = node.hostname().to_owned();
        let previous_port = node.port();
        let previous_location = node.location().to_owned();
        let previous_status = node.status();
        let previous_kinds = node.kinds().to_vec();
        let previous_memory = node.memory_total_mb();
        let previous_disk = node.disk_total_gb();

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
        if changes.memory_total_mb.is_some() || changes.disk_total_gb.is_some() {
            node.set_capacity(
                changes.memory_total_mb.unwrap_or(node.memory_total_mb()),
                changes.disk_total_gb.unwrap_or(node.disk_total_gb()),
            );
        }

        self.nodes.update(&node).await?;
        let at = self.clock.now();
        let status_change = FieldChange::diff(
            "status",
            Some(json!(previous_status.as_str())),
            Some(json!(node.status().as_str())),
        );
        let maintenance = previous_status != node.status()
            && (previous_status == NodeStatus::Maintenance
                || node.status() == NodeStatus::Maintenance);
        if maintenance {
            let mut draft =
                node_audit_draft(&context, AuditEvent::AdminNodeMaintenanceChanged, at, &node)
                    .with_properties(json!({
                        "previous_status": previous_status.as_str(),
                        "status": node.status().as_str(),
                        "cause": "administrator",
                    }));
            if let Some(change) = status_change.clone() {
                draft = draft.with_changes(vec![change]);
            }
            self.audit.append(&draft).await?;
        }
        let mut field_changes = Vec::new();
        if let Some(change) =
            FieldChange::diff("name", Some(json!(previous_name)), Some(json!(node.name())))
        {
            field_changes.push(change);
        }
        if let Some(change) = FieldChange::diff(
            "hostname",
            Some(json!(previous_hostname)),
            Some(json!(node.hostname())),
        ) {
            field_changes.push(change);
        }
        if let Some(change) =
            FieldChange::diff("port", Some(json!(previous_port)), Some(json!(node.port())))
        {
            field_changes.push(change);
        }
        if let Some(change) = FieldChange::diff(
            "location",
            Some(json!(previous_location)),
            Some(json!(node.location())),
        ) {
            field_changes.push(change);
        }
        if let Some(change) = FieldChange::diff(
            "kinds",
            Some(json!(previous_kinds)),
            Some(json!(node.kinds())),
        ) {
            field_changes.push(change);
        }
        if let Some(change) = FieldChange::diff(
            "memory_total_mb",
            Some(json!(previous_memory)),
            Some(json!(node.memory_total_mb())),
        ) {
            field_changes.push(change);
        }
        if let Some(change) = FieldChange::diff(
            "disk_total_gb",
            Some(json!(previous_disk)),
            Some(json!(node.disk_total_gb())),
        ) {
            field_changes.push(change);
        }
        if !maintenance && let Some(change) = status_change {
            field_changes.push(change);
        }
        if !field_changes.is_empty() {
            let draft = node_audit_draft(&context, AuditEvent::AdminNodeUpdated, at, &node)
                .with_changes(field_changes);
            self.audit.append(&draft).await?;
        }

        Ok(node)
    }

    /// Remove a node, which a node still hosting servers refuses.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node and
    /// [`DomainError::Conflict`] while any server still points at it.
    pub async fn remove(
        &self,
        actor: impl Into<AuditContext>,
        id: NodeId,
    ) -> Result<(), DomainError> {
        let context = actor.into();
        let node = self
            .nodes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;

        if !self.servers.list_by_node(id).await?.is_empty() {
            return Err(DomainError::conflict("the node still hosts servers"));
        }

        self.nodes.delete(id).await?;
        let draft = node_audit_draft(
            &context,
            AuditEvent::AdminNodeDeleted,
            self.clock.now(),
            &node,
        )
        .with_properties(json!({
            "name": node.name(),
            "hostname": node.hostname(),
        }));
        self.audit.append(&draft).await?;
        Ok(())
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
        let previous = node.status();

        node.record_heartbeat(self.clock.as_ref());

        if node.status() != NodeStatus::Maintenance {
            node.set_status(NodeStatus::Online);
        }

        self.nodes.update(&node).await?;
        if node.status() != previous {
            let context = AuditContext::system("node-heartbeat", Some("liveness"));
            let draft = node_audit_draft(
                &context,
                AuditEvent::SystemNodeStatusChanged,
                self.clock.now(),
                &node,
            )
            .with_changes(vec![FieldChange::new(
                "status",
                Some(json!(previous.as_str())),
                Some(json!(node.status().as_str())),
            )?])
            .with_properties(json!({
                "previous_status": previous.as_str(),
                "status": node.status().as_str(),
                "cause": "heartbeat",
            }));
            self.audit.append(&draft).await?;
        }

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

/// Build a node-scoped audit draft carrying the node as its subject.
fn node_audit_draft(
    context: &AuditContext,
    event: AuditEvent,
    at: jiff::Timestamp,
    node: &Node,
) -> AuditDraft {
    context
        .draft(event, at)
        .with_outcome(AuditOutcome::Success)
        .with_node(node.id())
        .with_subject(AuditSubject::node(node.id(), Some(node.name().to_owned())))
}
