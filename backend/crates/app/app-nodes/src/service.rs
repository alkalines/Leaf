//! `NodeService`: node administration, liveness, configuration, and deployment.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use domain_audit::{
    AuditContext, AuditDraft, AuditEvent, AuditOutcome, AuditSink, AuditSubject, FieldChange,
};
use domain_nodes::gateway::{NodeDiagnostics, NodeGateway, NodeStats, NodeSystemInfo};
use domain_nodes::{
    DataEndpoint, DataRoots, IncusConfig, NODE_SCOPE, NODE_TOKEN_PREFIX, Node,
    NodeCertificateAuthority, NodeConfig, NodeCredentialGrant, NodeIdentity,
    NodeIdentityRepository, NodeRepository, NodeScheme, NodeStatus, PanelIdentityPort,
    REDACTED_VALUE, StorageLocation,
};
use domain_servers::ServerRepository;
use jiff::Timestamp;
use leaf_kernel::cipher::SecretCipher;
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use pq_envelope::{IdentityPublic, NodeBinding, SealedBootstrap};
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
    /// The browser-facing data endpoint; `None` keeps the default.
    pub data_endpoint: Option<DataEndpoint>,
    /// The host directories the node allows locations inside.
    pub allowed_storage_parents: Option<Vec<String>>,
    /// The storage locations defined on the node.
    pub storage_locations: Option<Vec<StorageLocation>>,
    /// The Incus resources the node should hold.
    pub incus: Option<IncusConfig>,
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
    /// The browser-facing data endpoint.
    pub data_endpoint: Option<DataEndpoint>,
    /// The host directories the node allows locations inside.
    pub allowed_storage_parents: Option<Vec<String>>,
    /// The storage locations defined on the node.
    pub storage_locations: Option<Vec<StorageLocation>>,
    /// The Incus resources the node should hold.
    pub incus: Option<IncusConfig>,
}

/// How long a node may stay silent before it reads offline.
///
/// Two minutes is two heartbeat intervals of the agent's own reporting: long
/// enough to survive a restart, short enough that a dead node stops accepting
/// new servers quickly.
pub const LIVENESS_WINDOW_SECONDS: i64 = 120;

/// The ports and public URL node configuration and deployment need.
#[derive(Clone)]
pub struct NodeDeploymentPorts {
    /// Signs node certificate requests.
    pub authority: Arc<dyn NodeCertificateAuthority>,
    /// Encrypts credentials stored on the node record.
    pub cipher: Arc<dyn SecretCipher>,
    /// The panel's long-term hybrid identity, pinned in node configurations.
    pub panel_identity: Arc<dyn PanelIdentityPort>,
    /// The panel's public base URL, embedded in the generated node config.
    pub panel_url: String,
}

/// A node's configuration document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeConfigDocument {
    /// The node id.
    pub id: NodeId,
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
    /// The Incus resources the node should hold.
    pub incus: IncusConfig,
    /// Upload size limit in bytes.
    pub upload_size_bytes: u64,
    /// Whether the node is offered for automatic deployment.
    pub public: bool,
    /// Optional operator description.
    pub description: Option<String>,
    /// Tags used to match deployment requests.
    pub tags: Vec<String>,
    /// The panel's public base URL.
    pub panel_url: String,
    /// The node token secret, or its redaction marker.
    pub credential: Option<String>,
    /// The token scope.
    pub credential_scope: Option<String>,
    /// When the token expires; always absent for a long-lived node token.
    pub credential_expires_at: Option<Timestamp>,
    /// Kept for the existing API shape; node enrollment uses the node token.
    pub enrollment_token: Option<String>,
    /// Kept for the existing API shape; node enrollment uses the node token.
    pub enrollment_token_expires_at: Option<Timestamp>,
    /// The CA certificate nodes trust.
    pub ca_certificate: String,
    /// The panel's pinned hybrid public identity and fingerprint.
    pub panel_identity: IdentityPublic,
    /// The node's active registered identity, when it has enrolled.
    pub identity: Option<NodeIdentity>,
}

/// A node's generated `config.yml` and the token it carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeDeployment {
    /// The rendered `config.yml`.
    pub config_yml: String,
    /// The panel's public base URL.
    pub panel_url: String,
    /// The node id.
    pub node_id: NodeId,
    /// The node token secret.
    pub credential: String,
    /// The credential scope.
    pub credential_scope: String,
}

/// A freshly issued node token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeCredential {
    /// The token secret.
    pub token: String,
    /// The credential scope.
    pub scope: String,
    /// When the token expires; `None` means it stays valid until rotated.
    pub expires_at: Option<Timestamp>,
}

/// A node token returned for enrollment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnrollmentToken {
    /// The node token secret.
    pub token: String,
}

/// The certificate material returned after signing a node's CSR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnrollmentResult {
    /// The signed node certificate, PEM encoded.
    pub certificate_pem: String,
    /// The CA certificate, PEM encoded.
    pub ca_pem: String,
    /// The panel-signed binding of the node's public identity.
    pub binding: NodeBinding,
}

/// The outcome of a node update, including any push failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeUpdateOutcome {
    /// The saved node.
    pub node: Node,
    /// Why the configuration could not be pushed, when it failed.
    pub push_error: Option<String>,
}
/// What an administrator sees when opening a node's overview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeOverview {
    /// The agent's software version.
    pub version: String,
    /// Instance kinds the node serves.
    pub supported_kinds: Vec<String>,
    /// System information about the host.
    pub system_info: NodeSystemInfo,
    /// Resource utilization.
    pub utilization: NodeStats,
    /// IP addresses assigned to the host.
    pub ip_addresses: Vec<String>,
}

/// Node administration, liveness, configuration, and deployment.
pub struct NodeService {
    nodes: Arc<dyn NodeRepository>,
    servers: Arc<dyn ServerRepository>,
    gateway: Arc<dyn NodeGateway>,
    clock: Arc<dyn Clock>,
    deployment: Option<NodeDeploymentPorts>,
    identities: Arc<dyn NodeIdentityRepository>,
    audit: Arc<dyn AuditSink>,
}

/// Identity storage used when a service is built without one, such as the
/// heartbeat loop, which never enrolls or revokes a node.
struct NoIdentities;

#[async_trait::async_trait]
impl NodeIdentityRepository for NoIdentities {
    async fn bind(&self, _identity: &NodeIdentity) -> Result<(), DomainError> {
        Err(DomainError::unavailable(
            "node identities are not configured",
        ))
    }

    async fn find_active(&self, _node_id: NodeId) -> Result<Option<NodeIdentity>, DomainError> {
        Ok(None)
    }

    async fn find_active_by_fingerprint(
        &self,
        _fingerprint: &str,
    ) -> Result<Option<NodeIdentity>, DomainError> {
        Ok(None)
    }

    async fn revoke(&self, _node_id: NodeId, _at: Timestamp) -> Result<(), DomainError> {
        Ok(())
    }

    async fn delete_for_node(&self, _node_id: NodeId) -> Result<(), DomainError> {
        Ok(())
    }

    async fn list_for_node(&self, _node_id: NodeId) -> Result<Vec<NodeIdentity>, DomainError> {
        Ok(Vec::new())
    }
}

impl NodeService {
    /// Build the service over its ports.
    #[must_use]
    pub fn new(
        nodes: Arc<dyn NodeRepository>,
        servers: Arc<dyn ServerRepository>,
        gateway: Arc<dyn NodeGateway>,
        clock: Arc<dyn Clock>,
        deployment: NodeDeploymentPorts,
        audit: Arc<dyn AuditSink>,
    ) -> Self {
        Self {
            nodes,
            servers,
            gateway,
            clock,
            deployment: Some(deployment),
            identities: Arc::new(NoIdentities),
            audit,
        }
    }

    /// Use `identities` for node enrollment and revocation.
    #[must_use]
    pub fn with_identities(mut self, identities: Arc<dyn NodeIdentityRepository>) -> Self {
        self.identities = identities;
        self
    }

    /// Build a service for the heartbeat loop, which never issues credentials.
    #[must_use]
    pub fn for_heartbeat(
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
            deployment: None,
            identities: Arc::new(NoIdentities),
            audit,
        }
    }

    fn deployment_ports(&self) -> Result<&NodeDeploymentPorts, DomainError> {
        self.deployment
            .as_ref()
            .ok_or_else(|| DomainError::unavailable("node deployment is not configured"))
    }

    /// The node repository behind this service, which the HTTP layer reads
    /// directly for listings it does not need to decorate.
    #[must_use]
    pub fn nodes(&self) -> &dyn NodeRepository {
        self.nodes.as_ref()
    }

    /// Register a node and push its desired configuration.
    ///
    /// A failed push still saves the node and reports the failure.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank name or hostname, a zero
    /// port, and [`DomainError::Conflict`] for a name another node holds.
    pub async fn register(
        &self,
        actor: impl Into<AuditContext>,
        new: NewNode,
    ) -> Result<NodeUpdateOutcome, DomainError> {
        let context = actor.into();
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
        if let Some(parents) = new.allowed_storage_parents {
            node.set_allowed_storage_parents(parents)?;
        }
        if let Some(locations) = new.storage_locations {
            node.set_storage_locations(locations)?;
        }
        if let Some(endpoint) = new.data_endpoint {
            node.set_data_endpoint(endpoint)?;
        }
        if let Some(incus) = new.incus {
            node.set_incus(incus)?;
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

        self.issue_token(&mut node)?;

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

        Ok(NodeUpdateOutcome {
            node,
            push_error: None,
        })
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
    ) -> Result<NodeUpdateOutcome, DomainError> {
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
        if let Some(parents) = changes.allowed_storage_parents {
            node.set_allowed_storage_parents(parents)?;
        }
        if let Some(locations) = changes.storage_locations {
            node.set_storage_locations(locations)?;
        }
        if let Some(endpoint) = changes.data_endpoint {
            node.set_data_endpoint(endpoint)?;
        }
        if let Some(incus) = changes.incus {
            node.set_incus(incus)?;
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

        let config = NodeConfig::from_node(&node);
        let push_error = self
            .gateway
            .update_config(id, &config)
            .await
            .err()
            .map(|error| error.to_string());

        Ok(NodeUpdateOutcome { node, push_error })
    }

    /// The storage locations defined on a node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node.
    pub async fn locations(&self, id: NodeId) -> Result<Vec<StorageLocation>, DomainError> {
        let node = self
            .nodes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;
        Ok(node.storage_locations().to_vec())
    }

    /// Add a storage location to a node and push the change.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node,
    /// [`DomainError::Conflict`] for a taken location name, and
    /// [`DomainError::Validation`] when the location is outside every allowed
    /// parent or otherwise invalid.
    pub async fn add_location(
        &self,
        actor: impl Into<AuditContext>,
        id: NodeId,
        location: StorageLocation,
    ) -> Result<NodeUpdateOutcome, DomainError> {
        let node = self
            .nodes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;
        let mut locations = node.storage_locations().to_vec();
        if locations
            .iter()
            .any(|existing| existing.name == location.name)
        {
            return Err(DomainError::conflict("a location with this name exists"));
        }
        locations.push(location);
        self.update(
            actor,
            id,
            NodeChanges {
                storage_locations: Some(locations),
                ..NodeChanges::default()
            },
        )
        .await
    }

    /// Replace one storage location on a node and push the change.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node or location,
    /// [`DomainError::Conflict`] for a taken location name, and
    /// [`DomainError::Validation`] when the location is invalid.
    pub async fn update_location(
        &self,
        actor: impl Into<AuditContext>,
        id: NodeId,
        name: &str,
        location: StorageLocation,
    ) -> Result<NodeUpdateOutcome, DomainError> {
        let node = self
            .nodes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;
        let mut locations = node.storage_locations().to_vec();
        let Some(index) = locations.iter().position(|existing| existing.name == name) else {
            return Err(DomainError::not_found("location"));
        };
        if location.name != name
            && locations
                .iter()
                .any(|existing| existing.name == location.name)
        {
            return Err(DomainError::conflict("a location with this name exists"));
        }
        locations[index] = location;
        self.update(
            actor,
            id,
            NodeChanges {
                storage_locations: Some(locations),
                ..NodeChanges::default()
            },
        )
        .await
    }

    /// Remove one storage location from a node and push the change.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node or location.
    pub async fn remove_location(
        &self,
        actor: impl Into<AuditContext>,
        id: NodeId,
        name: &str,
    ) -> Result<NodeUpdateOutcome, DomainError> {
        let node = self
            .nodes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;
        let mut locations = node.storage_locations().to_vec();
        let before = locations.len();
        locations.retain(|existing| existing.name != name);
        if locations.len() == before {
            return Err(DomainError::not_found("location"));
        }
        self.update(
            actor,
            id,
            NodeChanges {
                storage_locations: Some(locations),
                ..NodeChanges::default()
            },
        )
        .await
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

        self.identities.delete_for_node(id).await?;
        self.gateway.revoke_sessions(id).await?;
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

    /// Probe a node's agent and record the report.
    ///
    /// A node that answers is online, unless an administrator parked it in
    /// maintenance, and its resource readings refresh. A node that does not
    /// answer reads offline; maintenance stays until an administrator lifts it.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node and propagates
    /// storage failures.
    pub async fn heartbeat(&self, id: NodeId) -> Result<Node, DomainError> {
        let mut node = self
            .nodes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;
        let previous = node.status();

        match self.gateway.status(id).await {
            Ok(snapshot) => {
                node.record_report(self.clock.as_ref());
                node.record_snapshot(snapshot);
            }
            Err(_) => node.mark_unreachable(),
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

    /// Probe every node once.
    ///
    /// # Errors
    ///
    /// Returns the first storage failure; an unreachable agent is recorded on
    /// its node rather than failing the sweep.
    pub async fn heartbeat_all(&self) -> Result<(), DomainError> {
        for node in self.nodes.list().await? {
            self.heartbeat(node.id()).await?;
        }

        Ok(())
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

    /// The software versions the node's agent reports, empty when unreachable.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn software_versions(
        &self,
        id: NodeId,
    ) -> Result<BTreeMap<String, String>, DomainError> {
        self.nodes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;

        Ok(self
            .gateway
            .info(id)
            .await
            .map_or_default(|info| info.software_versions))
    }

    /// Read a node's version, system information, utilization, and addresses.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node and
    /// [`DomainError::Unavailable`] when the agent cannot be reached.
    pub async fn overview(&self, id: NodeId) -> Result<NodeOverview, DomainError> {
        self.ensure_exists(id).await?;

        let (info, system_info, utilization, ip_addresses) = futures::future::try_join4(
            self.gateway.info(id),
            self.gateway.system_info(id),
            self.gateway.stats(id),
            self.gateway.addresses(id),
        )
        .await?;

        Ok(NodeOverview {
            version: info.version,
            supported_kinds: info.supported_kinds,
            system_info,
            utilization,
            ip_addresses,
        })
    }

    /// Collect redacted diagnostics from a node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node and
    /// [`DomainError::Unavailable`] when the agent cannot be reached.
    pub async fn diagnostics(&self, id: NodeId) -> Result<NodeDiagnostics, DomainError> {
        self.ensure_exists(id).await?;

        let diagnostics = self.gateway.diagnostics(id).await?;

        Ok(diagnostics.redacted())
    }

    async fn ensure_exists(&self, id: NodeId) -> Result<(), DomainError> {
        self.nodes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;

        Ok(())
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

    /// A node's configuration document.
    ///
    /// Credentials are redacted unless `include_credentials` is set, which the
    /// HTTP layer does only for callers with node update permission.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node and propagates
    /// cipher failures.
    pub async fn configuration(
        &self,
        id: NodeId,
        include_credentials: bool,
    ) -> Result<NodeConfigDocument, DomainError> {
        let node = self.get(id).await?;
        let token_active = node.has_token();
        let credential = if token_active {
            if include_credentials {
                self.decrypt(node.token_ciphertext())?
            } else {
                Some(REDACTED_VALUE.to_owned())
            }
        } else {
            None
        };

        Ok(NodeConfigDocument {
            id: node.id(),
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
            data_roots: node.data_roots(),
            data_endpoint: node.data_endpoint().clone(),
            allowed_storage_parents: node.allowed_storage_parents().to_vec(),
            storage_locations: node.storage_locations().to_vec(),
            incus: node.incus().clone(),
            upload_size_bytes: node.upload_size_bytes(),
            public: node.is_public(),
            description: node.description().map(str::to_owned),
            tags: node.tags().iter().cloned().collect(),
            panel_url: self.deployment_ports()?.panel_url.clone(),
            credential,
            credential_scope: token_active.then(|| NODE_SCOPE.to_owned()),
            credential_expires_at: None,
            enrollment_token: None,
            enrollment_token_expires_at: None,
            ca_certificate: self.deployment_ports()?.authority.ca_pem(),
            panel_identity: self.deployment_ports()?.panel_identity.public(),
            identity: self.identities.find_active(id).await?,
        })
    }

    /// Build the node's generated `config.yml`.
    ///
    /// The file carries the node identity, its long-lived token, the panel URL,
    /// the panel CA certificate, the control bind address, and the PKI
    /// directory. The operator copies it to the node and starts the agent.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node and propagates
    /// cipher or storage failures.
    pub async fn deployment(&self, id: NodeId) -> Result<NodeDeployment, DomainError> {
        let mut node = self
            .nodes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;
        let (credential, changed) =
            if let Some(ciphertext) = node.token_ciphertext().map(str::to_owned) {
                (self.deployment_ports()?.cipher.decrypt(&ciphertext)?, false)
            } else {
                (self.issue_token(&mut node)?.token, true)
            };
        if changed {
            self.nodes.update(&node).await?;
        }

        let panel_url = self
            .deployment_ports()?
            .panel_url
            .trim_end_matches('/')
            .to_owned();
        let ca_certificate = self.deployment_ports()?.authority.ca_pem();
        let panel_identity = self.deployment_ports()?.panel_identity.public();
        let config_yml = render_config_yml(
            &node,
            &credential,
            &panel_url,
            &ca_certificate,
            &panel_identity,
        );

        Ok(NodeDeployment {
            config_yml,
            panel_url,
            node_id: node.id(),
            credential,
            credential_scope: NODE_SCOPE.to_owned(),
        })
    }

    /// Rotate a node's token, invalidating the previous one.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node and propagates
    /// cipher or storage failures.
    pub async fn rotate_credential(&self, id: NodeId) -> Result<NodeCredential, DomainError> {
        let mut node = self
            .nodes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;
        let credential = self.issue_token(&mut node)?;
        self.nodes.update(&node).await?;
        self.identities.revoke(id, self.clock.now()).await?;
        self.gateway.revoke_sessions(id).await?;

        Ok(credential)
    }

    /// Return the node's token for enrollment.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node and propagates
    /// cipher or storage failures.
    pub async fn issue_enrollment_token(&self, id: NodeId) -> Result<EnrollmentToken, DomainError> {
        let mut node = self
            .nodes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;
        let token = if let Some(ciphertext) = node.token_ciphertext().map(str::to_owned) {
            self.deployment_ports()?.cipher.decrypt(&ciphertext)?
        } else {
            let issued = self.issue_token(&mut node)?;
            self.nodes.update(&node).await?;
            issued.token
        };

        Ok(EnrollmentToken { token })
    }

    /// Verify a node token against the node's stored token.
    ///
    /// Accepts `Bearer <token_id>.<token>` and a bare token secret. When a
    /// token id is present it must name this node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node,
    /// [`DomainError::Forbidden`] for a malformed or mismatched token, and
    /// propagates cipher failures.
    pub async fn verify_token(
        &self,
        id: NodeId,
        token: &str,
    ) -> Result<NodeCredentialGrant, DomainError> {
        let node = self
            .nodes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;
        self.verify_token_for_node(&node, token)?;

        Ok(NodeCredentialGrant::new(id, NODE_SCOPE))
    }

    /// Sign a node's CSR and bind its identity public keys when the request
    /// carries the node's valid token.
    ///
    /// Enrollment is repeatable while the token remains valid; binding new
    /// keys revokes the previous active identity.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node,
    /// [`DomainError::Forbidden`] for a malformed or mismatched token, and
    /// propagates CA, cipher, identity, and storage failures.
    pub async fn enroll(
        &self,
        id: NodeId,
        token: &str,
        csr_pem: &str,
        identity: &IdentityPublic,
    ) -> Result<EnrollmentResult, DomainError> {
        let node = self
            .nodes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;
        self.verify_token_for_node(&node, token)?;

        let certificate_pem = self
            .deployment_ports()?
            .authority
            .sign_node_csr(node.name(), csr_pem)
            .await?;
        let now = self.clock.now();
        let bound = NodeIdentity::new(id, identity.clone(), now);
        self.identities.bind(&bound).await?;
        self.gateway.revoke_sessions(id).await?;
        let binding = self.deployment_ports()?.panel_identity.sign_node_binding(
            &id.to_string(),
            identity,
            now.as_millisecond(),
        )?;

        Ok(EnrollmentResult {
            certificate_pem,
            ca_pem: self.deployment_ports()?.authority.ca_pem(),
            binding,
        })
    }

    /// Open a sealed enrollment request, bind the node identity, and seal the
    /// panel's signed response to the node's KEM key.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the sealed request is invalid,
    /// [`DomainError::Forbidden`] for a bad token, and propagates CA, identity,
    /// and storage failures.
    pub async fn enroll_bootstrap(
        &self,
        id: NodeId,
        sealed: &SealedBootstrap,
    ) -> Result<SealedBootstrap, DomainError> {
        let plaintext = self
            .deployment_ports()?
            .panel_identity
            .open_bootstrap(ENROLL_REQUEST_PURPOSE, sealed)?;
        let request: EnrollmentBootstrapRequest = serde_json::from_slice(&plaintext)
            .map_err(|error| DomainError::validation("enrollment", error.to_string()))?;
        let result = self
            .enroll(id, &request.token, &request.csr_pem, &request.identity)
            .await?;
        let response = EnrollmentBootstrapResponse {
            certificate_pem: result.certificate_pem,
            ca_pem: result.ca_pem,
            binding: result.binding,
        };
        let bytes = serde_json::to_vec(&response)
            .map_err(|error| DomainError::unavailable(error.to_string()))?;
        pq_envelope::seal_bootstrap(request.identity.kem(), ENROLL_RESPONSE_PURPOSE, &bytes)
            .map_err(|error| DomainError::unavailable(error.to_string()))
    }

    /// The node's active registered identity, when it has enrolled.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn identity(&self, id: NodeId) -> Result<Option<NodeIdentity>, DomainError> {
        self.identities.find_active(id).await
    }

    fn verify_token_for_node(&self, node: &Node, token: &str) -> Result<(), DomainError> {
        let secret = match token.split_once('.') {
            Some((token_id, secret)) => {
                if token_id != node.id().to_string() && token_id != node.name() {
                    return Err(DomainError::Forbidden);
                }
                secret
            }
            None => token,
        };
        if !secret.starts_with(NODE_TOKEN_PREFIX) {
            return Err(DomainError::Forbidden);
        }
        let Some(ciphertext) = node.token_ciphertext() else {
            return Err(DomainError::Forbidden);
        };
        let stored = self.deployment_ports()?.cipher.decrypt(ciphertext)?;
        if !constant_time_eq(secret, &stored) {
            return Err(DomainError::Forbidden);
        }
        Ok(())
    }

    /// Issue and store a new token for `node`.
    fn issue_token(&self, node: &mut Node) -> Result<NodeCredential, DomainError> {
        let token = random_token(NODE_TOKEN_PREFIX);
        let ciphertext = self.deployment_ports()?.cipher.encrypt(&token)?;
        node.set_token(ciphertext)?;

        Ok(NodeCredential {
            token,
            scope: NODE_SCOPE.to_owned(),
            expires_at: None,
        })
    }

    /// Decrypt a stored secret, when present.
    fn decrypt(&self, ciphertext: Option<&str>) -> Result<Option<String>, DomainError> {
        match ciphertext {
            Some(text) => self.deployment_ports()?.cipher.decrypt(text).map(Some),
            None => Ok(None),
        }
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

/// A fresh random token with its scope prefix.
fn random_token(prefix: &str) -> String {
    let bytes: [u8; 32] = rand::random();
    format!("{prefix}{}", URL_SAFE_NO_PAD.encode(bytes))
}

const ENROLL_REQUEST_PURPOSE: &str = "enroll-request";
const ENROLL_RESPONSE_PURPOSE: &str = "enroll-response";

#[derive(Debug, serde::Deserialize)]
struct EnrollmentBootstrapRequest {
    token: String,
    csr_pem: String,
    identity: IdentityPublic,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct EnrollmentBootstrapResponse {
    certificate_pem: String,
    ca_pem: String,
    binding: NodeBinding,
}

/// Render the node's `config.yml` from its record and token.
fn render_config_yml(
    node: &Node,
    token: &str,
    panel_url: &str,
    ca_certificate: &str,
    panel_identity: &IdentityPublic,
) -> String {
    let mut yaml = String::new();
    let _ = writeln!(yaml, "uuid: {}", node.id());
    let _ = writeln!(yaml, "token_id: {}", node.id());
    let _ = writeln!(yaml, "token: {token}");
    let _ = writeln!(yaml, "remote: {panel_url}");
    yaml.push_str("ca_certificate: |\n");
    for line in ca_certificate.lines() {
        let _ = writeln!(yaml, "  {line}");
    }
    yaml.push_str("panel_identity:\n");
    if let Ok(identity_yaml) = serde_yaml::to_string(panel_identity) {
        for line in identity_yaml.lines() {
            let _ = writeln!(yaml, "  {line}");
        }
    }
    let _ = writeln!(yaml, "api:\n  bind: 0.0.0.0:{}", node.port());
    yaml.push_str("system:\n  pki_dir: /etc/leaf/pki\n");
    yaml
}

/// Compare two secrets without short-circuiting on the first difference.
fn constant_time_eq(left: &str, right: &str) -> bool {
    let left = left.as_bytes();
    let right = right.as_bytes();
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right) {
        diff |= a ^ b;
    }
    diff == 0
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
