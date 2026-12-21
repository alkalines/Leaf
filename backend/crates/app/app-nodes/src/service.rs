//! `NodeService`: node administration, liveness, configuration, and deployment.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use domain_audit::{
    AuditContext, AuditDraft, AuditEvent, AuditOutcome, AuditSink, AuditSubject, FieldChange,
};
use domain_nodes::gateway::{
    NodeDiagnostics, NodeGateway, NodeStats, NodeSystemGateway, NodeSystemInfo,
};
use domain_nodes::{
    ConfigApplyOutcome, ConfigApplyReport, ConfigFieldError, ConfigFieldErrorKind,
    DesiredConfigDraft, ENROLLMENT_TOKEN_PREFIX, ENROLLMENT_TOKEN_TTL_SECONDS,
    NODE_CREDENTIAL_PREFIX, NODE_CREDENTIAL_TTL_SECONDS, NODE_READ_SCOPE, Node,
    NodeCertificateAuthority, NodeChannelControl, NodeConfig, NodeConfigRevision,
    NodeConfigRevisionRepository, NodeCredentialGrant, NodeObservedState, NodePqPublicKey,
    NodeReadings, NodeRepository, NodeScheme, NodeStatus, REDACTED_VALUE, RevisionApplyStatus,
};
use domain_servers::ServerRepository;
use jiff::Timestamp;
use leaf_kernel::cipher::SecretCipher;
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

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
pub const LIVENESS_WINDOW_SECONDS: i64 = 120;

/// How long an issued node certificate stays valid (24 hours).
pub const NODE_CERTIFICATE_TTL_SECONDS: i64 = 24 * 60 * 60;

/// How early before expiry a node certificate should be rotated: one third of
/// its lifetime.
pub const NODE_CERTIFICATE_ROTATION_WINDOW_SECONDS: i64 = NODE_CERTIFICATE_TTL_SECONDS / 3;

/// How long a signed post-quantum public key object stays valid (24 hours).
pub const NODE_PQ_KEY_TTL_SECONDS: i64 = 24 * 60 * 60;

/// The ports and public URL node configuration and deployment need.
#[derive(Clone)]
pub struct NodeDeploymentPorts {
    /// Signs node certificate requests.
    pub authority: Arc<dyn NodeCertificateAuthority>,
    /// Encrypts credentials stored on the node record.
    pub cipher: Arc<dyn SecretCipher>,
    /// The panel's public base URL, embedded in deployment commands.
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
    /// The node credential, or its redaction marker.
    pub credential: Option<String>,
    /// The credential scope.
    pub credential_scope: Option<String>,
    /// When the credential expires.
    pub credential_expires_at: Option<Timestamp>,
    /// The one-time enrollment token, or its redaction marker.
    pub enrollment_token: Option<String>,
    /// When the enrollment token expires.
    pub enrollment_token_expires_at: Option<Timestamp>,
    /// The CA certificate nodes trust.
    pub ca_certificate: String,
}

/// A copyable deployment command and the credentials it carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeDeployment {
    /// The shell command an operator runs on the node.
    pub command: String,
    /// The panel's public base URL.
    pub panel_url: String,
    /// The node id.
    pub node_id: NodeId,
    /// The node credential.
    pub credential: String,
    /// The credential scope.
    pub credential_scope: String,
    /// When the credential expires.
    pub credential_expires_at: Timestamp,
    /// The one-time enrollment token.
    pub enrollment_token: String,
    /// When the enrollment token expires.
    pub enrollment_expires_at: Timestamp,
}

/// A freshly issued node credential.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeCredential {
    /// The credential secret.
    pub token: String,
    /// The credential scope.
    pub scope: String,
    /// When the credential expires.
    pub expires_at: Timestamp,
}

/// A freshly issued one-time enrollment token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnrollmentToken {
    /// The enrollment token.
    pub token: String,
    /// When the token expires.
    pub expires_at: Timestamp,
}

/// The certificate material returned after signing a node's CSR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnrollmentResult {
    /// The signed node certificate, PEM encoded.
    pub certificate_pem: String,
    /// The CA certificate, PEM encoded.
    pub ca_pem: String,
    /// The certificate serial number, uppercase hex.
    pub serial: String,
    /// The SHA-256 fingerprint of the certificate, lowercase hex.
    pub fingerprint_sha256: String,
    /// When the certificate becomes valid.
    pub not_before: Timestamp,
    /// When the certificate expires.
    pub not_after: Timestamp,
}

/// The outcome of a node update, including any push failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeUpdateOutcome {
    /// The saved node.
    pub node: Node,
    /// Why the configuration could not be pushed, when it failed.
    pub push_error: Option<String>,
}

/// The outcome of saving and pushing a desired configuration revision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigUpdateOutcome {
    /// The node the revision belongs to.
    pub node: Node,
    /// The saved revision with its recorded apply status.
    pub revision: NodeConfigRevision,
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

/// A node's stored observed state with the age of its observation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservedStateReading {
    state: NodeObservedState,
    age: Duration,
}

impl ObservedStateReading {
    /// The observed snapshot the node reported.
    #[must_use]
    pub fn state(&self) -> &NodeObservedState {
        &self.state
    }

    /// When the snapshot was observed.
    #[must_use]
    pub fn observed_at(&self) -> Timestamp {
        self.state.observed_at()
    }

    /// How long ago the snapshot was observed.
    #[must_use]
    pub fn age(&self) -> Duration {
        self.age
    }
}

/// Node administration, liveness, configuration, and deployment.
pub struct NodeService {
    nodes: Arc<dyn NodeRepository>,
    servers: Arc<dyn ServerRepository>,
    gateway: Arc<dyn NodeSystemGateway>,
    clock: Arc<dyn Clock>,
    deployment: Option<NodeDeploymentPorts>,
    audit: Arc<dyn AuditSink>,
    channels: Option<Arc<dyn NodeChannelControl>>,
    config_revisions: Option<Arc<dyn NodeConfigRevisionRepository>>,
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
        let gateway: Arc<dyn NodeSystemGateway> = gateway;
        Self {
            nodes,
            servers,
            gateway,
            clock,
            deployment: Some(deployment),
            audit,
            channels: None,
            config_revisions: None,
        }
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
        let gateway: Arc<dyn NodeSystemGateway> = gateway;
        Self {
            nodes,
            servers,
            gateway,
            clock,
            deployment: None,
            audit,
            channels: None,
            config_revisions: None,
        }
    }

    /// Attach the channel control that evicts a node's active connections when
    /// its credentials or certificate change.
    #[must_use]
    pub fn with_channel_control(mut self, channels: Arc<dyn NodeChannelControl>) -> Self {
        self.channels = Some(channels);
        self
    }

    /// Attach the repository that stores desired configuration revisions.
    #[must_use]
    pub fn with_config_revisions(
        mut self,
        revisions: Arc<dyn NodeConfigRevisionRepository>,
    ) -> Self {
        self.config_revisions = Some(revisions);
        self
    }

    async fn evict_channels(&self, id: NodeId) {
        if let Some(channels) = &self.channels {
            channels.evict(id).await;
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

        self.issue_credential(&mut node)?;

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
        let now = self.clock.now();
        Ok(self
            .nodes
            .list()
            .await?
            .into_iter()
            .map(|node| Self::with_derived_status(node, now))
            .collect())
    }

    /// One node, with its liveness derived from its last report.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node.
    pub async fn get(&self, id: NodeId) -> Result<Node, DomainError> {
        let node = self
            .nodes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;

        Ok(Self::with_derived_status(node, self.clock.now()))
    }

    /// Record a full observed-state snapshot from a node's agent.
    ///
    /// The snapshot is stored with its observation time, liveness and the
    /// capability snapshot refresh, and the node reads online unless it is in
    /// maintenance. Panel business rules, including server status, are never
    /// changed by an observed report.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node and propagates
    /// storage and audit failures.
    pub async fn record_observed_state(
        &self,
        id: NodeId,
        state: NodeObservedState,
    ) -> Result<Node, DomainError> {
        let mut node = self
            .nodes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;
        let previous = node.status();
        let now = self.clock.now();

        node.record_observed_state(state, now);
        self.nodes.update(&node).await?;
        self.audit_status_change(previous, &node, "node-observed-state", "observed-state")
            .await?;

        Ok(Self::with_derived_status(node, now))
    }

    /// The node's stored observed state with the age of its observation.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node and propagates
    /// storage failures.
    pub async fn observed_state(
        &self,
        id: NodeId,
    ) -> Result<Option<ObservedStateReading>, DomainError> {
        let node = self
            .nodes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;
        let Some(state) = node.observed_state() else {
            return Ok(None);
        };
        let age = node.observed_age(self.clock.now()).unwrap_or_default();

        Ok(Some(ObservedStateReading {
            state: state.clone(),
            age,
        }))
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

        let mut view = node.clone();
        view.set_status(node.status_at(at, Self::liveness_window()));
        Ok(NodeUpdateOutcome {
            node: view,
            push_error,
        })
    }

    /// Save a new desired configuration revision and push it to an online node.
    ///
    /// The service assigns the next revision number and computes the document
    /// digest. A concurrent update that took the same number causes one retry
    /// with the next free number; a second conflict is returned. While the
    /// node is offline the revision stays pending and is pushed on reconnect,
    /// so several offline changes coalesce to the latest revision.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node,
    /// [`DomainError::Unavailable`] when no revision repository is attached,
    /// [`DomainError::Conflict`] when two saves race twice, and propagates
    /// storage and audit failures. A push failure is reported in the outcome
    /// and leaves the revision pending.
    pub async fn update_desired_config(
        &self,
        actor: impl Into<AuditContext>,
        id: NodeId,
        draft: DesiredConfigDraft,
    ) -> Result<ConfigUpdateOutcome, DomainError> {
        let context = actor.into();
        let node = self.get(id).await?;
        let at = self.clock.now();
        let revision = self.save_next_revision(id, &draft, at).await?;
        let (revision, push_error) = if node.status() == NodeStatus::Online {
            self.push_revision(&node, revision).await?
        } else {
            (revision, None)
        };

        let draft = node_audit_draft(&context, AuditEvent::AdminNodeUpdated, at, &node)
            .with_properties(json!({
                "config_revision": revision.revision(),
                "config_digest": revision.digest(),
                "config_status": revision.status().as_str(),
                "push_error": push_error.clone(),
            }));
        self.audit.append(&draft).await?;

        Ok(ConfigUpdateOutcome {
            node,
            revision,
            push_error,
        })
    }

    /// Push the latest pending revision to a node.
    ///
    /// Only the newest revision is pushed; earlier pending revisions remain as
    /// history with their applied revision untouched. Returns `None` when the
    /// node has no pending revision.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node,
    /// [`DomainError::Unavailable`] when no revision repository is attached,
    /// and propagates storage failures. A push failure is reported in the
    /// outcome and leaves the revision pending.
    pub async fn push_pending_config(
        &self,
        id: NodeId,
    ) -> Result<Option<ConfigUpdateOutcome>, DomainError> {
        let node = self.get(id).await?;
        let revisions = self.config_revisions.as_ref().ok_or_else(|| {
            DomainError::unavailable("node configuration revisions are not configured")
        })?;
        let Some(latest) = revisions.latest_revision(id).await? else {
            return Ok(None);
        };
        if !latest.status().is_pending() {
            return Ok(None);
        }

        let (revision, push_error) = self.push_revision(&node, latest).await?;
        Ok(Some(ConfigUpdateOutcome {
            node,
            revision,
            push_error,
        }))
    }

    /// The newest desired configuration revision stored for a node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node and propagates
    /// storage failures.
    pub async fn latest_config_revision(
        &self,
        id: NodeId,
    ) -> Result<Option<NodeConfigRevision>, DomainError> {
        self.ensure_exists(id).await?;
        let Some(revisions) = &self.config_revisions else {
            return Ok(None);
        };
        revisions.latest_revision(id).await
    }

    /// Every desired configuration revision stored for a node, oldest first.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node and propagates
    /// storage failures.
    pub async fn config_revisions(
        &self,
        id: NodeId,
    ) -> Result<Vec<NodeConfigRevision>, DomainError> {
        self.ensure_exists(id).await?;
        let Some(revisions) = &self.config_revisions else {
            return Ok(Vec::new());
        };
        revisions.list_revisions(id).await
    }

    /// Save the next numbered revision, retrying once after a CAS conflict.
    async fn save_next_revision(
        &self,
        id: NodeId,
        draft: &DesiredConfigDraft,
        at: Timestamp,
    ) -> Result<NodeConfigRevision, DomainError> {
        let revisions = self.config_revisions.as_ref().ok_or_else(|| {
            DomainError::unavailable("node configuration revisions are not configured")
        })?;
        for attempt in 0..2 {
            let latest = revisions.latest_revision(id).await?;
            let next = latest.map_or(1, |revision| revision.revision().saturating_add(1));
            let saved = NodeConfigRevision::pending(id, draft.document(next), at);
            match revisions.save_revision(&saved).await {
                Ok(()) => return Ok(saved),
                Err(error) if matches!(error, DomainError::Conflict(_)) && attempt == 0 => {}
                Err(error) => return Err(error),
            }
        }
        Err(DomainError::conflict(
            "concurrent node configuration update",
        ))
    }

    /// Push one revision and record the node's apply result or push failure.
    async fn push_revision(
        &self,
        node: &Node,
        revision: NodeConfigRevision,
    ) -> Result<(NodeConfigRevision, Option<String>), DomainError> {
        let revisions = self.config_revisions.as_ref().ok_or_else(|| {
            DomainError::unavailable("node configuration revisions are not configured")
        })?;
        let at = self.clock.now();
        let pushed = match self.node_pq_public_key(node, at).await {
            Ok(public_key) => {
                self.gateway
                    .apply_config(node.id(), revision.document(), &public_key)
                    .await
            }
            Err(error) => Err(error),
        };
        match pushed {
            Ok(report) => {
                let (status, applied_revision, last_error) =
                    apply_report_status(&revision, &report);
                let updated = revisions
                    .record_apply_status(
                        node.id(),
                        revision.revision(),
                        status,
                        applied_revision,
                        last_error,
                        at,
                    )
                    .await?;
                Ok((updated, None))
            }
            Err(error) => {
                let message = error.to_string();
                let updated = revisions
                    .record_apply_status(
                        node.id(),
                        revision.revision(),
                        RevisionApplyStatus::Pending,
                        None,
                        Some(message.clone()),
                        at,
                    )
                    .await?;
                Ok((updated, Some(message)))
            }
        }
    }

    /// Verify and return the node's static post-quantum public key.
    ///
    /// The node's CA-signed object is verified against the node id and the
    /// current time; an unpublished or invalid key refuses the push instead of
    /// falling back to a shared secret.
    async fn node_pq_public_key(
        &self,
        node: &Node,
        now: Timestamp,
    ) -> Result<NodePqPublicKey, DomainError> {
        let object = node.pq_key_object().ok_or_else(|| {
            DomainError::unavailable("the node has no published post-quantum public key")
        })?;
        let bytes = self
            .deployment_ports()?
            .authority
            .verify_pq_public_key(object, &node.id().to_string(), now)
            .await?;
        NodePqPublicKey::from_bytes(bytes)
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
    /// A node that answers refreshes its liveness, readings, and capability
    /// snapshot, unless an administrator parked it in maintenance. A node that
    /// does not answer stores no offline state: its derived status turns
    /// offline once the liveness window passes.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node and propagates
    /// storage and audit failures.
    pub async fn heartbeat(&self, id: NodeId) -> Result<Node, DomainError> {
        let mut node = self
            .nodes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;
        let previous = node.status();

        if self.gateway.info(id).await.is_ok() {
            node.record_report(self.clock.as_ref());
            if let Ok(stats) = self.gateway.stats(id).await {
                node.record_readings(NodeReadings {
                    load_centi: stats.load_centi,
                    memory_used_mb: stats.memory_used_mb,
                    disk_used_gb: stats.disk_used_gb,
                    storage_pools: stats.storage_pools,
                    rx_bytes: stats.rx_bytes,
                    tx_bytes: stats.tx_bytes,
                });
            }
            if let Ok(capabilities) = self.gateway.capabilities(id).await {
                node.record_capabilities(capabilities);
            }
        }

        self.nodes.update(&node).await?;
        self.audit_status_change(previous, &node, "node-heartbeat", "heartbeat")
            .await?;

        let reported = Self::with_derived_status(node, self.clock.now());
        // A reconnected node receives only the latest pending desired revision.
        if reported.status() == NodeStatus::Online && self.config_revisions.is_some() {
            self.push_pending_config(id).await?;
        }

        Ok(reported)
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
        let now = self.clock.now();

        let credential_active = node.has_credential()
            && node
                .credential_expires_at()
                .is_some_and(|expires_at| expires_at > now);
        let credential = if credential_active {
            if include_credentials {
                self.decrypt(node.credential_ciphertext())?
            } else {
                Some(REDACTED_VALUE.to_owned())
            }
        } else {
            None
        };

        let enrollment_active = node.has_enrollment_token()
            && node
                .enrollment_token_expires_at()
                .is_some_and(|expires_at| expires_at > now);
        let enrollment_token = if enrollment_active {
            if include_credentials {
                self.decrypt(node.enrollment_token_ciphertext())?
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
            upload_size_bytes: node.upload_size_bytes(),
            public: node.is_public(),
            description: node.description().map(str::to_owned),
            tags: node.tags().iter().cloned().collect(),
            panel_url: self.deployment_ports()?.panel_url.clone(),
            credential,
            credential_scope: credential_active.then(|| NODE_READ_SCOPE.to_owned()),
            credential_expires_at: if credential_active {
                node.credential_expires_at()
            } else {
                None
            },
            enrollment_token,
            enrollment_token_expires_at: if enrollment_active {
                node.enrollment_token_expires_at()
            } else {
                None
            },
            ca_certificate: self.deployment_ports()?.authority.ca_pem(),
        })
    }

    /// Build the copyable deployment command for a node.
    ///
    /// The command carries the panel URL, the node id, a node-read credential,
    /// and a freshly issued one-time enrollment token.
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
        let now = self.clock.now();

        let credential = match (node.credential_ciphertext(), node.credential_expires_at()) {
            (Some(ciphertext), Some(expires_at)) if expires_at > now => {
                self.deployment_ports()?.cipher.decrypt(ciphertext)?
            }
            _ => self.issue_credential(&mut node)?.token,
        };
        let enrollment = self.issue_enrollment(&mut node)?;
        self.nodes.update(&node).await?;

        let panel_url = self
            .deployment_ports()?
            .panel_url
            .trim_end_matches('/')
            .to_owned();
        let command = format!(
            "leaf-agent enroll --panel-url {panel_url} --node-id {} --credential {credential} \
             --credential-scope {NODE_READ_SCOPE} --enrollment-token {}",
            node.id(),
            enrollment.token
        );
        let credential_expires_at = node
            .credential_expires_at()
            .ok_or_else(|| DomainError::unavailable("node credential expiry"))?;

        Ok(NodeDeployment {
            command,
            panel_url,
            node_id: node.id(),
            credential,
            credential_scope: NODE_READ_SCOPE.to_owned(),
            credential_expires_at,
            enrollment_token: enrollment.token,
            enrollment_expires_at: enrollment.expires_at,
        })
    }

    /// Rotate a node's credential, invalidating the previous one.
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
        let credential = self.issue_credential(&mut node)?;
        self.nodes.update(&node).await?;
        self.evict_channels(id).await;

        Ok(credential)
    }

    /// Issue a fresh one-time enrollment token for a node.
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
        let token = self.issue_enrollment(&mut node)?;
        self.nodes.update(&node).await?;

        Ok(token)
    }

    /// Verify a node credential against the node's stored credential.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node,
    /// [`DomainError::Forbidden`] for a malformed, mismatched, or expired
    /// credential, and propagates cipher failures.
    pub async fn verify_credential(
        &self,
        id: NodeId,
        token: &str,
    ) -> Result<NodeCredentialGrant, DomainError> {
        let node = self
            .nodes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;
        let now = self.clock.now();
        self.verify_credential_for(&node, token, now)?;

        Ok(NodeCredentialGrant::new(id, NODE_READ_SCOPE))
    }

    /// Sign a node's CSR after verifying its one-time enrollment token.
    ///
    /// A successful enrollment consumes the token and records the issued
    /// certificate's fingerprint and expiry on the node; a failed signature
    /// leaves the token usable.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node,
    /// [`DomainError::Forbidden`] for a malformed, mismatched, expired, or
    /// already-used token, and propagates CA, cipher, and storage failures.
    pub async fn enroll(
        &self,
        id: NodeId,
        token: &str,
        csr_pem: &str,
    ) -> Result<EnrollmentResult, DomainError> {
        let mut node = self
            .nodes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;
        let now = self.clock.now();

        if !token.starts_with(ENROLLMENT_TOKEN_PREFIX) {
            return Err(DomainError::Forbidden);
        }
        let Some(ciphertext) = node.enrollment_token_ciphertext() else {
            return Err(DomainError::Forbidden);
        };
        let Some(expires_at) = node.enrollment_token_expires_at() else {
            return Err(DomainError::Forbidden);
        };
        if expires_at <= now {
            return Err(DomainError::Forbidden);
        }
        let stored = self.deployment_ports()?.cipher.decrypt(ciphertext)?;
        if !constant_time_eq(token, &stored) {
            return Err(DomainError::Forbidden);
        }

        let result = self.sign_node_certificate(&mut node, csr_pem, now).await?;
        node.clear_enrollment_token();
        self.nodes.update(&node).await?;
        self.evict_channels(id).await;

        Ok(result)
    }

    /// Rotate a node's certificate using its valid credential.
    ///
    /// The new certificate replaces the recorded fingerprint, so the previous
    /// certificate is refused afterwards, and active channels are evicted.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node,
    /// [`DomainError::Forbidden`] for a missing, mismatched, or expired
    /// credential, and propagates CA and storage failures.
    pub async fn rotate_certificate(
        &self,
        id: NodeId,
        credential: &str,
        csr_pem: &str,
    ) -> Result<EnrollmentResult, DomainError> {
        let mut node = self
            .nodes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;
        let now = self.clock.now();
        self.verify_credential_for(&node, credential, now)?;

        let result = self.sign_node_certificate(&mut node, csr_pem, now).await?;
        self.nodes.update(&node).await?;
        self.evict_channels(id).await;

        Ok(result)
    }

    /// Revoke the node's current certificate and evict its active channels.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node,
    /// [`DomainError::Conflict`] when the node has no certificate, and
    /// propagates CA failures.
    pub async fn revoke_node_certificate(&self, id: NodeId) -> Result<(), DomainError> {
        let node = self
            .nodes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;
        let fingerprint = node
            .certificate_fingerprint()
            .ok_or_else(|| DomainError::conflict("the node has no certificate to revoke"))?
            .to_owned();

        self.deployment_ports()?
            .authority
            .revoke_certificate(&fingerprint)
            .await?;
        self.evict_channels(id).await;

        Ok(())
    }

    /// Publish a node's static post-quantum public key as a signed object.
    ///
    /// Replaces any previously published object, records its expiry on the
    /// node, and evicts active channels so connections use the new key.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node and propagates
    /// CA and storage failures.
    pub async fn publish_pq_public_key(
        &self,
        id: NodeId,
        public_key: &[u8],
    ) -> Result<String, DomainError> {
        let mut node = self
            .nodes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;
        let now = self.clock.now();
        let object_pem = self
            .deployment_ports()?
            .authority
            .sign_pq_public_key(
                &node.id().to_string(),
                public_key,
                now,
                NODE_PQ_KEY_TTL_SECONDS,
            )
            .await?;
        let expires_at = expiry_after(now, NODE_PQ_KEY_TTL_SECONDS)?;
        node.set_pq_key_object(Some(object_pem.clone()), Some(expires_at))?;
        self.nodes.update(&node).await?;
        self.evict_channels(id).await;

        Ok(object_pem)
    }

    /// Check that `presented_cert_pem` is the node's current, unexpired,
    /// unrevoked certificate.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node,
    /// [`DomainError::Forbidden`] when the node has no current certificate, the
    /// presented certificate is another certificate, it has expired, or it has
    /// been revoked.
    pub async fn verify_node_certificate(
        &self,
        id: NodeId,
        presented_cert_pem: &str,
    ) -> Result<(), DomainError> {
        let node = self
            .nodes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;

        verify_node_certificate_fingerprint(
            &node,
            presented_cert_pem,
            self.deployment_ports()?.authority.as_ref(),
            self.clock.now(),
        )
        .await
    }

    /// Sign a CSR for `node`, record the fingerprint and expiry, and return the
    /// result.
    async fn sign_node_certificate(
        &self,
        node: &mut Node,
        csr_pem: &str,
        now: Timestamp,
    ) -> Result<EnrollmentResult, DomainError> {
        let ports = self.deployment_ports()?;
        let issued = ports
            .authority
            .sign_node_csr(node.name(), csr_pem, now, NODE_CERTIFICATE_TTL_SECONDS)
            .await?;
        if ports
            .authority
            .is_revoked(&issued.fingerprint_sha256)
            .await?
        {
            return Err(DomainError::Forbidden);
        }
        node.record_certificate(issued.fingerprint_sha256.clone(), issued.not_after)?;

        Ok(EnrollmentResult {
            certificate_pem: issued.certificate_pem,
            ca_pem: ports.authority.ca_pem(),
            serial: issued.serial,
            fingerprint_sha256: issued.fingerprint_sha256,
            not_before: issued.not_before,
            not_after: issued.not_after,
        })
    }

    /// Verify a node credential against the node's stored credential.
    fn verify_credential_for(
        &self,
        node: &Node,
        token: &str,
        now: Timestamp,
    ) -> Result<(), DomainError> {
        if !token.starts_with(NODE_CREDENTIAL_PREFIX) {
            return Err(DomainError::Forbidden);
        }
        let Some(ciphertext) = node.credential_ciphertext() else {
            return Err(DomainError::Forbidden);
        };
        let Some(expires_at) = node.credential_expires_at() else {
            return Err(DomainError::Forbidden);
        };
        if expires_at <= now {
            return Err(DomainError::Forbidden);
        }
        let stored = self.deployment_ports()?.cipher.decrypt(ciphertext)?;
        if !constant_time_eq(token, &stored) {
            return Err(DomainError::Forbidden);
        }

        Ok(())
    }

    /// Issue and store a new credential for `node`.
    fn issue_credential(&self, node: &mut Node) -> Result<NodeCredential, DomainError> {
        let token = random_token(NODE_CREDENTIAL_PREFIX);
        let expires_at = expiry_after(self.clock.now(), NODE_CREDENTIAL_TTL_SECONDS)?;
        let ciphertext = self.deployment_ports()?.cipher.encrypt(&token)?;
        node.set_credential(ciphertext, expires_at)?;

        Ok(NodeCredential {
            token,
            scope: NODE_READ_SCOPE.to_owned(),
            expires_at,
        })
    }

    /// Issue and store a new one-time enrollment token for `node`.
    fn issue_enrollment(&self, node: &mut Node) -> Result<EnrollmentToken, DomainError> {
        let token = random_token(ENROLLMENT_TOKEN_PREFIX);
        let expires_at = expiry_after(self.clock.now(), ENROLLMENT_TOKEN_TTL_SECONDS)?;
        let ciphertext = self.deployment_ports()?.cipher.encrypt(&token)?;
        node.set_enrollment_token(ciphertext, expires_at)?;

        Ok(EnrollmentToken { token, expires_at })
    }

    /// Decrypt a stored secret, when present.
    fn decrypt(&self, ciphertext: Option<&str>) -> Result<Option<String>, DomainError> {
        match ciphertext {
            Some(text) => self.deployment_ports()?.cipher.decrypt(text).map(Some),
            None => Ok(None),
        }
    }

    /// The liveness window as a duration.
    ///
    /// A node reads offline once its last report is older than this window.
    #[must_use]
    pub fn liveness_window() -> Duration {
        Duration::from_secs(u64::try_from(LIVENESS_WINDOW_SECONDS).unwrap_or(0))
    }

    /// The node as the panel reports it at `now`, with offline derived from
    /// staleness instead of a stored value.
    fn with_derived_status(mut node: Node, now: Timestamp) -> Node {
        let status = node.status_at(now, Self::liveness_window());
        node.set_status(status);
        node
    }

    /// Audit a stored status change caused by a node report.
    async fn audit_status_change(
        &self,
        previous: NodeStatus,
        node: &Node,
        source: &'static str,
        cause: &'static str,
    ) -> Result<(), DomainError> {
        if node.status() == previous {
            return Ok(());
        }
        let context = AuditContext::system(source, Some("liveness"));
        let draft = node_audit_draft(
            &context,
            AuditEvent::SystemNodeStatusChanged,
            self.clock.now(),
            node,
        )
        .with_changes(vec![FieldChange::new(
            "status",
            Some(json!(previous.as_str())),
            Some(json!(node.status().as_str())),
        )?])
        .with_properties(json!({
            "previous_status": previous.as_str(),
            "status": node.status().as_str(),
            "cause": cause,
        }));
        self.audit.append(&draft).await?;
        Ok(())
    }
}

/// Derives the revision status, applied revision, and error text from a
/// node's apply report.
fn apply_report_status(
    revision: &NodeConfigRevision,
    report: &ConfigApplyReport,
) -> (RevisionApplyStatus, Option<u64>, Option<String>) {
    let applied_revision = (report.applied_revision() > 0).then_some(report.applied_revision());
    match report.outcome() {
        ConfigApplyOutcome::Applied | ConfigApplyOutcome::Unchanged => (
            RevisionApplyStatus::Applied,
            Some(revision.revision()),
            None,
        ),
        ConfigApplyOutcome::Rejected { errors } => {
            let restart_fields = report.restart_required_fields();
            let all_restart_required = !restart_fields.is_empty()
                && restart_fields
                    .iter()
                    .all(|error| error.kind() == ConfigFieldErrorKind::RestartRequired)
                && errors
                    .iter()
                    .all(|error| error.kind() == ConfigFieldErrorKind::RestartRequired);
            if all_restart_required {
                let reason = describe_field_errors(restart_fields);
                (
                    RevisionApplyStatus::RestartRequired {
                        reason: reason.clone(),
                    },
                    applied_revision,
                    Some(reason),
                )
            } else {
                let reason = describe_field_errors(errors);
                (
                    RevisionApplyStatus::Failed {
                        reason: reason.clone(),
                    },
                    applied_revision,
                    Some(reason),
                )
            }
        }
        ConfigApplyOutcome::Failed {
            reason, degraded, ..
        } => {
            let degraded_reason = report.subsystem_statuses().first_degraded_reason();
            if !degraded.is_empty() || degraded_reason.is_some() {
                let reason = degraded_reason.map_or_else(|| reason.clone(), str::to_owned);
                (
                    RevisionApplyStatus::Degraded {
                        reason: reason.clone(),
                    },
                    applied_revision,
                    Some(reason),
                )
            } else {
                (
                    RevisionApplyStatus::Failed {
                        reason: reason.clone(),
                    },
                    applied_revision,
                    Some(reason.clone()),
                )
            }
        }
        ConfigApplyOutcome::Stale {
            pushed_revision,
            current_revision,
        } => {
            let reason = format!(
                "stale revision {pushed_revision} rejected; node is at revision {current_revision}"
            );
            (
                RevisionApplyStatus::Failed {
                    reason: reason.clone(),
                },
                Some(*current_revision),
                Some(reason),
            )
        }
    }
}

/// Formats field errors into one human-readable reason.
fn describe_field_errors(errors: &[ConfigFieldError]) -> String {
    if errors.is_empty() {
        return "configuration rejected".to_owned();
    }
    errors
        .iter()
        .map(|error| format!("{}: {}", error.field(), error.reason()))
        .collect::<Vec<_>>()
        .join("; ")
}

/// A fresh random token with its scope prefix.
fn random_token(prefix: &str) -> String {
    let bytes: [u8; 32] = rand::random();
    format!("{prefix}{}", URL_SAFE_NO_PAD.encode(bytes))
}

/// An instant `seconds` after `now`.
fn expiry_after(now: Timestamp, seconds: i64) -> Result<Timestamp, DomainError> {
    Timestamp::from_second(now.as_second() + seconds)
        .map_err(|_| DomainError::unavailable("node credential expiry"))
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

/// Check that `presented_cert_pem` is the node's current, unexpired,
/// unrevoked certificate.
///
/// # Errors
///
/// Returns [`DomainError::Forbidden`] when the node has no current
/// certificate, the presented certificate is another certificate, the
/// certificate has expired, or it has been revoked, and propagates authority
/// failures.
pub async fn verify_node_certificate_fingerprint(
    node: &Node,
    presented_cert_pem: &str,
    authority: &dyn NodeCertificateAuthority,
    now: Timestamp,
) -> Result<(), DomainError> {
    let Some(expected) = node.certificate_fingerprint() else {
        return Err(DomainError::Forbidden);
    };
    let Some(not_after) = node.certificate_not_after() else {
        return Err(DomainError::Forbidden);
    };
    if not_after <= now {
        return Err(DomainError::Forbidden);
    }
    let presented = authority
        .certificate_fingerprint(presented_cert_pem)
        .await
        .map_err(|_| DomainError::Forbidden)?;
    if !constant_time_eq(&presented, expected) {
        return Err(DomainError::Forbidden);
    }
    if authority.is_revoked(&presented).await? {
        return Err(DomainError::Forbidden);
    }

    Ok(())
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
