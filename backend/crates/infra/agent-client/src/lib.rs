//! `AgentPool`: the panel's `NodeGateway` over the node agent's action
//! endpoint, one pooled HTTPS client per node.
//!
//! The panel never holds a long-lived connection to a node. A client is built
//! on the first call for that node, reused while it works, and rebuilt when the
//! agent goes away, so a node restart is invisible to the service layer. The
//! control endpoint stays mutual-TLS only: the pool loads the panel's client
//! certificate and the CA, and verifies the node certificate against the node's
//! name.

use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use agent_api::{
    ActionError, ActionRequest, ActionResponse, CreateInstanceRequest, DeleteInstanceRequest,
    DrainActivityResponse, InstanceKind, InstanceSpec, NodeConfig as ApiNodeConfig, Operation,
    OperationHandle, OperationOutcome, PowerAction as ApiPowerAction, PowerInstanceRequest,
    WingsConfig,
};
use async_trait::async_trait;
use domain_nodes::config::NodeConfig;
use domain_nodes::gateway::{
    ConsoleFrame, InstanceRequest, InstanceStats, NodeDiagnostics, NodeGateway, NodeInfo,
    NodeStats, NodeSystemInfo, PowerAction, ProgressObserver, StoragePoolReading,
};
use leaf_kernel::clock::{Clock as _, SystemClock};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use pq_envelope::{Envelope, IdentityKeypair, IdentityPublic, Reply, Session, SessionCache};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::sync::Mutex;

mod actions;
mod parity;
mod relay;

/// The panel's certificate material and hybrid identity.
#[derive(Clone)]
pub struct PkiMaterial {
    ca_pem: Vec<u8>,
    identity_pem: Vec<u8>,
    panel_identity: std::sync::Arc<IdentityKeypair>,
}

impl std::fmt::Debug for PkiMaterial {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PkiMaterial")
            .field(
                "panel_fingerprint",
                &self.panel_identity.public().fingerprint(),
            )
            .finish_non_exhaustive()
    }
}

impl PkiMaterial {
    /// Read `ca.pem`, `panel.pem`, `panel-key.pem` and the panel identity from
    /// `PKI_DIR`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] naming the file when the material is
    /// missing, so the panel never dials a node without a certificate or
    /// identity.
    pub fn load(dir: &Path) -> Result<Self, DomainError> {
        let ca_pem = read(&dir.join("ca.pem"))?;
        let cert_pem = read(&dir.join("panel.pem"))?;
        let key_pem = read(&dir.join("panel-key.pem"))?;
        let panel_identity = pki::PanelIdentity::load(dir)
            .map_err(|error| DomainError::unavailable(error.to_string()))?;

        let mut identity_pem = cert_pem;
        identity_pem.push(b'\n');
        identity_pem.extend_from_slice(&key_pem);

        Ok(Self {
            ca_pem,
            identity_pem,
            panel_identity: std::sync::Arc::new(panel_identity.keypair().clone()),
        })
    }

    /// Build material from explicit parts (for tests and alternate key stores).
    #[must_use]
    pub fn from_parts(
        ca_pem: Vec<u8>,
        identity_pem: Vec<u8>,
        panel_identity: IdentityKeypair,
    ) -> Self {
        Self {
            ca_pem,
            identity_pem,
            panel_identity: std::sync::Arc::new(panel_identity),
        }
    }

    /// The panel's hybrid identity keypair.
    #[must_use]
    pub fn panel_identity(&self) -> &IdentityKeypair {
        &self.panel_identity
    }
}

fn read(path: &Path) -> Result<Vec<u8>, DomainError> {
    std::fs::read(path)
        .map_err(|error| DomainError::unavailable(format!("reading {}: {error}", path.display())))
}

/// One node's address, as the pool dials it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeAddress {
    /// Host or IP the agent listens on.
    pub host: String,
    /// The agent's control port.
    pub port: u16,
    /// The name the node's certificate was issued for.
    pub server_name: String,
    /// The browser-facing data endpoint's public base URL.
    pub data_base_url: String,
    /// The address the node's data listener binds, when configured.
    pub data_listen_address: Option<String>,
    /// How the node's data port presents TLS.
    pub data_tls_mode: domain_nodes::DataTlsMode,
    /// The node's active registered identity public keys.
    pub identity: Option<IdentityPublic>,
}

impl NodeAddress {
    /// The URI the control endpoint lives at.
    #[must_use]
    pub fn uri(&self) -> String {
        format!("https://{}:{}", self.server_name, self.port)
    }
}

/// A connected client and the endpoint it posts to, kept until a call fails.
#[derive(Clone)]
struct Cached {
    client: reqwest::Client,
    url: String,
    session_url: String,
}

/// The panel's pooled connection to every node agent.
///
/// `lookup` supplies a node's address; the pool never invents one, so the node
/// records stay the source of truth for where a node lives.
pub struct AgentPool {
    material: PkiMaterial,
    lookup: Arc<dyn Fn(NodeId) -> NodeLookup + Send + Sync>,
    connections: Mutex<HashMap<NodeId, Cached>>,
    sessions: Arc<SessionCache>,
    poll_interval: Duration,
}

/// The address of a node, or why it could not be read.
pub type NodeLookup =
    std::pin::Pin<Box<dyn Future<Output = Result<Option<NodeAddress>, DomainError>> + Send>>;

impl AgentPool {
    /// Build a pool over the panel's certificate material.
    #[must_use]
    pub fn new(
        material: PkiMaterial,
        lookup: Arc<dyn Fn(NodeId) -> NodeLookup + Send + Sync>,
    ) -> Self {
        Self {
            material,
            lookup,
            connections: Mutex::new(HashMap::new()),
            sessions: Arc::new(SessionCache::default()),
            poll_interval: Duration::from_millis(25),
        }
    }

    /// Share an E2EE session cache with the panel HTTP state.
    #[must_use]
    pub fn with_sessions(mut self, sessions: Arc<SessionCache>) -> Self {
        self.sessions = sessions;
        self
    }

    /// The shared E2EE session cache.
    #[must_use]
    pub fn sessions(&self) -> &Arc<SessionCache> {
        &self.sessions
    }

    /// Set how long the pool waits between reads of a running operation.
    ///
    /// Tests use a short interval so an operation is observed without a real
    /// delay; production keeps the default.
    #[must_use]
    pub fn with_poll_interval(mut self, interval: Duration) -> Self {
        self.poll_interval = interval;
        self
    }

    async fn address(&self, node: NodeId) -> Result<NodeAddress, DomainError> {
        (self.lookup)(node)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))
    }

    /// The cached client for a node, dialling on first use.
    async fn connection(&self, node: NodeId) -> Result<Cached, DomainError> {
        let mut connections = self.connections.lock().await;

        if let Some(cached) = connections.get(&node) {
            return Ok(cached.clone());
        }

        let address = self.address(node).await?;
        let cached = self.connect(&address).await?;
        connections.insert(node, cached.clone());

        Ok(cached)
    }

    /// Forget a node's connection and session, so the next call dials and
    /// handshakes again.
    pub async fn forget(&self, node: NodeId) {
        self.connections.lock().await.remove(&node);
        let _ = self.sessions.revoke_node(&node.to_string());
    }

    /// How many nodes currently hold a connection; used by tests and metrics.
    pub async fn connected(&self) -> usize {
        self.connections.lock().await.len()
    }

    async fn connect(&self, address: &NodeAddress) -> Result<Cached, DomainError> {
        let addrs: Vec<std::net::SocketAddr> =
            tokio::net::lookup_host((address.host.as_str(), address.port))
                .await
                .map_err(|error| {
                    DomainError::unavailable(format!("resolving node `{}`: {error}", address.host))
                })?
                .collect();
        if addrs.is_empty() {
            return Err(DomainError::unavailable(format!(
                "resolving node `{}`: no address",
                address.host
            )));
        }

        let ca = reqwest::Certificate::from_pem(&self.material.ca_pem)
            .map_err(|error| DomainError::unavailable(format!("node CA certificate: {error}")))?;
        let identity = reqwest::Identity::from_pem(&self.material.identity_pem)
            .map_err(|error| DomainError::unavailable(format!("panel certificate: {error}")))?;

        // The node certificate names the node, while the record dials the
        // hostname or IP: resolve the certificate name to the dialed address
        // so hostname verification stays on.
        let client = reqwest::Client::builder()
            .add_root_certificate(ca)
            .identity(identity)
            .resolve_to_addrs(&address.server_name, &addrs)
            .build()
            .map_err(|error| DomainError::unavailable(format!("node client: {error}")))?;

        Ok(Cached {
            client,
            url: format!("{}/v1/actions", address.uri()),
            session_url: format!("{}/v1/session", address.uri()),
        })
    }

    /// Post one action inside an E2EE session, retrying once on a fresh
    /// connection and session when the agent restarted or the session expired.
    pub(crate) async fn action<T: Serialize>(
        &self,
        node: NodeId,
        action: &str,
        data: &T,
    ) -> Result<Value, DomainError> {
        let payload = ActionRequest::new(
            action,
            serde_json::to_value(data)
                .map_err(|error| DomainError::validation("action", error.to_string()))?,
        );
        let body = serde_json::to_vec(&payload)
            .map_err(|error| DomainError::validation("action", error.to_string()))?;

        let bytes = match self.post_action_once(node, &body).await {
            Ok(bytes) => bytes,
            Err(error) => {
                self.forget(node).await;
                match self.post_action_once(node, &body).await {
                    Ok(bytes) => bytes,
                    Err(_) => return Err(error),
                }
            }
        };

        decode_answer(action, &bytes)
    }

    async fn session(&self, node: NodeId) -> Result<Arc<Session>, DomainError> {
        let now_ms = SystemClock.now().as_millisecond();
        if let Some(session) = self
            .sessions
            .find_for_node_with_role(&node.to_string(), Some(pq_envelope::Role::Initiator))
            && !session.is_expired(now_ms)
        {
            return Ok(session);
        }
        let address = self.address(node).await?;
        let node_identity = address.identity.clone().ok_or_else(|| {
            DomainError::unavailable("the node has no registered identity; enroll it first")
        })?;
        let cached = self.connection(node).await?;
        let (hello, pending) = pq_envelope::initiate(
            self.material.panel_identity(),
            &node_identity,
            &node.to_string(),
            now_ms,
        )
        .map_err(|error| DomainError::unavailable(error.to_string()))?;
        let response = cached
            .client
            .post(&cached.session_url)
            .json(&hello)
            .send()
            .await
            .map_err(|error| DomainError::unavailable(format!("node E2EE handshake: {error}")))?;
        let status = response.status();
        if !status.is_success() {
            return Err(match status.as_u16() {
                401 | 403 => DomainError::Forbidden,
                _ => {
                    DomainError::unavailable(format!("node E2EE handshake answered HTTP {status}"))
                }
            });
        }
        let reply: Reply = response.json().await.map_err(|error| {
            DomainError::unavailable(format!("reading the node E2EE reply: {error}"))
        })?;
        let now_ms = SystemClock.now().as_millisecond();
        let session = pending
            .finish(&reply, &node_identity, now_ms)
            .map_err(|error| DomainError::unavailable(error.to_string()))?;
        let session = Arc::new(session);
        self.sessions.insert(Arc::clone(&session));
        Ok(session)
    }

    async fn post_action_once(&self, node: NodeId, body: &[u8]) -> Result<Vec<u8>, DomainError> {
        let session = self.session(node).await?;
        let cached = self.connection(node).await?;
        let now_ms = SystemClock.now().as_millisecond();
        let request_id = pq_envelope::new_request_id();
        let envelope = session
            .seal(&request_id, body, now_ms)
            .map_err(|error| DomainError::unavailable(error.to_string()))?;
        let encoded = envelope
            .to_json()
            .map_err(|error| DomainError::unavailable(error.to_string()))?;
        let response = cached
            .client
            .post(&cached.url)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(encoded)
            .send()
            .await
            .map_err(|error| {
                DomainError::unavailable(format!("node agent: {}", error.without_url()))
            })?;
        let status = response.status();
        let bytes = response.bytes().await.map_err(|error| {
            DomainError::unavailable(format!("reading the node answer: {error}"))
        })?;
        if !status.is_success() {
            return Err(match status.as_u16() {
                401 | 403 => DomainError::Forbidden,
                _ => DomainError::unavailable(format!("node agent answered HTTP {status}")),
            });
        }
        let response_envelope = Envelope::from_json(&bytes)
            .map_err(|error| DomainError::unavailable(error.to_string()))?;
        let now_ms = SystemClock.now().as_millisecond();
        let opened = session
            .open_response(&response_envelope, &request_id, now_ms)
            .map_err(|error| DomainError::unavailable(error.to_string()))?;
        Ok(opened.plaintext)
    }

    /// Start one long-running action and return its operation id.
    pub(crate) async fn start_operation<T: Serialize>(
        &self,
        node: NodeId,
        action: &str,
        data: &T,
    ) -> Result<String, DomainError> {
        let value = self.action(node, action, data).await?;
        let handle: OperationHandle = decode(action, value)?;
        Ok(handle.operation_id)
    }

    /// Read an operation until it finishes, forwarding each new step once.
    pub(crate) async fn await_operation(
        &self,
        node: NodeId,
        operation_id: &str,
        progress: Option<&dyn ProgressObserver>,
    ) -> Result<Value, DomainError> {
        let mut seen = 0usize;
        loop {
            let value = self
                .action(
                    node,
                    actions::NODE_OPERATION,
                    &json!({ "operation_id": operation_id }),
                )
                .await?;
            let operation: Operation = decode(actions::NODE_OPERATION, value)?;

            if let Some(observer) = progress {
                for step in operation.steps.iter().skip(seen) {
                    observer.step(&step.message, step.percent);
                }
            }
            seen = seen.max(operation.steps.len());

            if let Some(outcome) = operation.outcome {
                return match outcome {
                    OperationOutcome::Succeeded { data } => Ok(data),
                    OperationOutcome::Failed { error } => Err(action_error_to_domain(&error)),
                };
            }

            tokio::time::sleep(self.poll_interval).await;
        }
    }

    /// Run one long-running action to completion.
    pub(crate) async fn run_operation<T: Serialize>(
        &self,
        node: NodeId,
        action: &str,
        data: &T,
        progress: Option<&dyn ProgressObserver>,
    ) -> Result<Value, DomainError> {
        let operation_id = self.start_operation(node, action, data).await?;
        self.await_operation(node, &operation_id, progress).await
    }

    /// Run one long-running action whose answer carries no data.
    pub(crate) async fn run_operation_unit<T: Serialize>(
        &self,
        node: NodeId,
        action: &str,
        data: &T,
        progress: Option<&dyn ProgressObserver>,
    ) -> Result<(), DomainError> {
        self.run_operation(node, action, data, progress)
            .await
            .map(|_| ())
    }

    /// Run one long-running action that answers a provider id.
    pub(crate) async fn run_operation_for_id<T: Serialize>(
        &self,
        node: NodeId,
        action: &str,
        data: &T,
        progress: Option<&dyn ProgressObserver>,
    ) -> Result<String, DomainError> {
        let value = self.run_operation(node, action, data, progress).await?;
        let provider_id: ProviderId = decode(action, value)?;
        Ok(provider_id.provider_id)
    }
}

#[derive(serde::Deserialize)]
struct ProviderId {
    provider_id: String,
}

fn decode_answer(action: &str, bytes: &[u8]) -> Result<Value, DomainError> {
    let response = ActionResponse::from_json(bytes).map_err(|error| {
        DomainError::unavailable(format!(
            "the node answered `{action}` with an invalid envelope: {error}"
        ))
    })?;
    match response {
        ActionResponse::Success(data) => Ok(data),
        ActionResponse::Failure(error) => Err(action_error_to_domain(&error)),
    }
}

/// Decode one action's payload, reporting a malformed answer as unavailable.
pub(crate) fn decode<T: DeserializeOwned>(action: &str, data: Value) -> Result<T, DomainError> {
    serde_json::from_value(data).map_err(|error| {
        DomainError::unavailable(format!(
            "the node answered `{action}` with an invalid payload: {error}"
        ))
    })
}

/// Map the node's machine-readable error back into the domain's vocabulary.
pub(crate) fn action_error_to_domain(error: &ActionError) -> DomainError {
    error.code().to_domain(error.message())
}

/// The protocol kind a panel kind name maps to.
pub(crate) fn kind_from_name(name: &str) -> Result<InstanceKind, DomainError> {
    name.parse()
}

/// The protocol form of a power action.
fn power_to_api(action: PowerAction) -> ApiPowerAction {
    match action {
        PowerAction::Start => ApiPowerAction::Start,
        PowerAction::Stop => ApiPowerAction::Stop,
        PowerAction::Restart => ApiPowerAction::Restart,
        PowerAction::Kill => ApiPowerAction::ForceStop,
    }
}

/// Convert the panel's desired node configuration into the action contract.
#[expect(
    clippy::too_many_lines,
    reason = "the mapping mirrors the action contract's node configuration fields one to one"
)]
pub(crate) fn to_api_config(config: &NodeConfig) -> ApiNodeConfig {
    let (tls, certificate_path, key_path) = match &config.data_endpoint.tls {
        domain_nodes::DataTlsMode::Certificate {
            certificate_path,
            key_path,
        } => (
            agent_api::DataTlsMode::Certificate,
            Some(certificate_path.clone()),
            Some(key_path.clone()),
        ),
        domain_nodes::DataTlsMode::External => (agent_api::DataTlsMode::External, None, None),
    };
    ApiNodeConfig {
        node_id: config.node_id.to_string(),
        name: config.name.clone(),
        hostname: config.hostname.clone(),
        port: config.port,
        scheme: config.scheme.as_str().to_owned(),
        behind_proxy: config.behind_proxy,
        daemon_listen_port: config.daemon_listen_port,
        daemon_connect_port: config.daemon_connect_port,
        daemon_sftp_port: config.daemon_sftp_port,
        sftp_alias: config.sftp_alias.clone(),
        base_directory: config.base_directory.clone(),
        data_roots: agent_api::DataRoots {
            volumes: config.data_roots.volumes.clone(),
            backups: config.data_roots.backups.clone(),
            archives: config.data_roots.archives.clone(),
            temp: config.data_roots.temp.clone(),
            media: config.data_roots.media.clone(),
        },
        data_endpoint: agent_api::DataEndpoint {
            public_base_url: config.data_endpoint.public_base_url.clone(),
            console_url: config.data_endpoint.console_url.clone(),
            files_url: config.data_endpoint.files_url.clone(),
            listen_address: config.data_endpoint.listen_address.clone(),
            tls,
            certificate_path,
            key_path,
            relay_policy: match config.data_endpoint.relay_policy {
                domain_nodes::RelayPolicy::Fallback => agent_api::RelayPolicy::Fallback,
                domain_nodes::RelayPolicy::Always => agent_api::RelayPolicy::Always,
                domain_nodes::RelayPolicy::Never => agent_api::RelayPolicy::Never,
            },
        },
        allowed_storage_parents: config.allowed_storage_parents.clone(),
        storage_locations: config
            .storage_locations
            .iter()
            .map(|location| agent_api::StorageLocation {
                name: location.name.clone(),
                kind: match location.kind {
                    domain_nodes::StorageLocationKind::Directory => {
                        agent_api::LocationKind::Directory
                    }
                    domain_nodes::StorageLocationKind::Block => agent_api::LocationKind::Block,
                },
                path: location.path.clone(),
                source: location.source.clone(),
                purpose: match location.purpose {
                    domain_nodes::StorageLocationPurpose::InstanceDisks => {
                        agent_api::LocationPurpose::InstanceDisks
                    }
                    domain_nodes::StorageLocationPurpose::GameData => {
                        agent_api::LocationPurpose::GameData
                    }
                    domain_nodes::StorageLocationPurpose::Backups => {
                        agent_api::LocationPurpose::Backups
                    }
                    domain_nodes::StorageLocationPurpose::Archives => {
                        agent_api::LocationPurpose::Archives
                    }
                },
                pool_driver: location.pool_driver.clone(),
            })
            .collect(),
        upload_size_bytes: config.upload_size_bytes,
        public: config.public,
        description: config.description.clone(),
        tags: config.tags.clone(),
        incus: agent_api::IncusConfig {
            pools: config
                .incus
                .pools
                .iter()
                .map(|pool| agent_api::IncusPoolConfig {
                    name: pool.name.clone(),
                    driver: pool.driver.clone(),
                    source: pool.source.clone(),
                    configuration: pool.configuration.clone(),
                })
                .collect(),
            networks: config
                .incus
                .networks
                .iter()
                .map(|network| agent_api::IncusNetworkConfig {
                    name: network.name.clone(),
                    configuration: network.configuration.clone(),
                })
                .collect(),
            profiles: config
                .incus
                .profiles
                .iter()
                .map(|profile| agent_api::IncusProfileConfig {
                    name: profile.name.clone(),
                    config: profile.config.clone(),
                    devices: profile.devices.clone(),
                })
                .collect(),
        },
        wings: WingsConfig::default(),
    }
}

/// The contract carries a percentage; the port's field is hundredths.
pub(crate) fn percent_to_centi(percent: f64) -> u32 {
    let scaled = (percent * 100.0).clamp(0.0, f64::from(u32::MAX));

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the scaled percentage is clamped to the u32 range first"
    )]
    {
        scaled.round() as u32
    }
}

#[async_trait]
impl NodeGateway for AgentPool {
    async fn revoke_sessions(&self, node: NodeId) -> Result<(), DomainError> {
        self.forget(node).await;
        Ok(())
    }

    async fn info(&self, node: NodeId) -> Result<NodeInfo, DomainError> {
        let info: agent_api::NodeInfo = decode(
            actions::NODE_INFO,
            self.action(node, actions::NODE_INFO, &json!({})).await?,
        )?;
        Ok(NodeInfo {
            version: info
                .software_versions
                .get("agent")
                .cloned()
                .unwrap_or_default(),
            supported_kinds: info
                .kinds
                .into_iter()
                .map(|kind| kind.as_str().to_owned())
                .collect(),
            software_versions: info.software_versions,
        })
    }

    async fn stats(&self, node: NodeId) -> Result<NodeStats, DomainError> {
        let stats: agent_api::NodeStats = decode(
            actions::NODE_STATS,
            self.action(node, actions::NODE_STATS, &json!({})).await?,
        )?;
        Ok(NodeStats {
            load_centi: percent_to_centi(stats.cpu_percent),
            memory_used_mb: stats.memory_used_mb,
            memory_total_mb: stats.memory_total_mb,
            disk_used_gb: stats.disk_used_gb,
            disk_total_gb: stats.disk_total_gb,
            rx_bytes: stats.rx_bytes,
            tx_bytes: stats.tx_bytes,
            storage_pools: stats
                .storage_pools
                .into_iter()
                .map(|pool| StoragePoolReading {
                    name: pool.name,
                    total_bytes: pool.total_bytes,
                    used_bytes: pool.used_bytes,
                })
                .collect(),
        })
    }

    async fn status(
        &self,
        node: NodeId,
    ) -> Result<domain_nodes::snapshot::StatusSnapshot, DomainError> {
        let snapshot: agent_api::StatusSnapshot = decode(
            actions::NODE_STATUS,
            self.action(node, actions::NODE_STATUS, &json!({})).await?,
        )?;
        Ok(domain_nodes::snapshot::StatusSnapshot {
            readings: domain_nodes::snapshot::SnapshotReadings {
                cpu_percent: snapshot.readings.cpu_percent,
                memory_used_mb: snapshot.readings.memory_used_mb,
                memory_total_mb: snapshot.readings.memory_total_mb,
                disk_used_gb: snapshot.readings.disk_used_gb,
                disk_total_gb: snapshot.readings.disk_total_gb,
                rx_bytes: snapshot.readings.rx_bytes,
                tx_bytes: snapshot.readings.tx_bytes,
            },
            instances: snapshot
                .instances
                .into_iter()
                .map(|instance| domain_nodes::snapshot::ReportedInstance {
                    provider_id: instance.provider_id,
                    kind: instance.kind.as_str().to_owned(),
                    state: parity::instance_state_from_api(instance.state),
                    uptime_seconds: instance.uptime_seconds,
                    rx_bytes: instance.rx_bytes,
                    tx_bytes: instance.tx_bytes,
                })
                .collect(),
            pools: snapshot
                .pools
                .into_iter()
                .map(|pool| domain_nodes::snapshot::PoolSnapshot {
                    name: pool.name,
                    driver: pool.driver,
                    source: pool.source,
                    total_bytes: pool.total_bytes,
                    used_bytes: pool.used_bytes,
                    free_bytes: pool.free_bytes,
                    configuration: pool.configuration,
                })
                .collect(),
            locations: snapshot
                .locations
                .into_iter()
                .map(|location| domain_nodes::snapshot::LocationSnapshot {
                    name: location.name,
                    kind: match location.kind {
                        agent_api::LocationKind::Directory => {
                            domain_nodes::StorageLocationKind::Directory
                        }
                        agent_api::LocationKind::Block => domain_nodes::StorageLocationKind::Block,
                    },
                    path: location.path,
                    source: location.source,
                    purpose: match location.purpose {
                        agent_api::LocationPurpose::InstanceDisks => {
                            domain_nodes::StorageLocationPurpose::InstanceDisks
                        }
                        agent_api::LocationPurpose::GameData => {
                            domain_nodes::StorageLocationPurpose::GameData
                        }
                        agent_api::LocationPurpose::Backups => {
                            domain_nodes::StorageLocationPurpose::Backups
                        }
                        agent_api::LocationPurpose::Archives => {
                            domain_nodes::StorageLocationPurpose::Archives
                        }
                    },
                    pool_driver: location.pool_driver,
                    total_bytes: location.total_bytes,
                    used_bytes: location.used_bytes,
                    free_bytes: location.free_bytes,
                })
                .collect(),
            firewall: firewall_from_api(snapshot.firewall),
        })
    }

    async fn system_info(&self, node: NodeId) -> Result<NodeSystemInfo, DomainError> {
        let info: agent_api::NodeSystemInfo = decode(
            actions::NODE_SYSTEM_INFO,
            self.action(node, actions::NODE_SYSTEM_INFO, &json!({}))
                .await?,
        )?;
        Ok(NodeSystemInfo {
            hostname: info.hostname,
            os: info.os,
            kernel: info.kernel,
            architecture: info.architecture,
            cpu_model: info.cpu_model,
            cpu_cores: info.cpu_cores,
            memory_total_mb: info.memory_total_mb,
            disk_total_gb: info.disk_total_gb,
        })
    }

    async fn addresses(&self, node: NodeId) -> Result<Vec<String>, DomainError> {
        let list: agent_api::AddressList = decode(
            actions::NODE_ADDRESSES,
            self.action(node, actions::NODE_ADDRESSES, &json!({}))
                .await?,
        )?;
        Ok(list.ip_addresses)
    }

    async fn diagnostics(&self, node: NodeId) -> Result<NodeDiagnostics, DomainError> {
        let diagnostics: agent_api::NodeDiagnostics = decode(
            actions::NODE_DIAGNOSTICS,
            self.action(node, actions::NODE_DIAGNOSTICS, &json!({}))
                .await?,
        )?;
        Ok(NodeDiagnostics {
            log_lines: diagnostics.log_lines,
            endpoints: diagnostics.endpoints,
        })
    }

    async fn update_config(&self, node: NodeId, config: &NodeConfig) -> Result<(), DomainError> {
        let request = to_api_config(config);
        self.action(node, actions::NODE_CONFIGURE, &request)
            .await
            .map(|_| ())
    }

    async fn create_instance(
        &self,
        node: NodeId,
        request: &InstanceRequest,
    ) -> Result<String, DomainError> {
        self.create_instance_with_progress(node, request, None)
            .await
    }

    async fn create_instance_with_progress(
        &self,
        node: NodeId,
        request: &InstanceRequest,
        progress: Option<&dyn ProgressObserver>,
    ) -> Result<String, DomainError> {
        let kind = kind_from_name(&request.kind)?;
        let mut extras = request.extras.clone();
        if request.skip_install_scripts {
            extras.insert("skip_install_scripts".to_owned(), "true".to_owned());
        }
        if let Some(location) = &request.location {
            extras.insert("location".to_owned(), location.clone());
        }
        let body = CreateInstanceRequest {
            server_id: String::new(),
            spec: InstanceSpec {
                kind,
                cores: request.cores,
                memory_mb: request.memory_mb,
                disk_gb: request.disk_gb,
                image: request.image.clone(),
                extras,
                template_id: request.template_id.clone(),
                iso_id: request.iso_id.clone(),
                pool: request.pool.clone(),
            },
        };
        self.run_operation_for_id(node, actions::INSTANCE_CREATE, &body, progress)
            .await
    }

    async fn delete_instance(
        &self,
        node: NodeId,
        provider_id: &str,
        kind: &str,
    ) -> Result<(), DomainError> {
        let kind = if kind.trim().is_empty() {
            None
        } else {
            Some(kind_from_name(kind)?)
        };
        let body = DeleteInstanceRequest {
            provider_id: provider_id.to_owned(),
            kind,
        };
        self.action(node, actions::INSTANCE_DELETE, &body)
            .await
            .map(|_| ())
    }

    async fn power_instance(
        &self,
        node: NodeId,
        provider_id: &str,
        action: PowerAction,
    ) -> Result<(), DomainError> {
        let body = PowerInstanceRequest {
            provider_id: provider_id.to_owned(),
            action: power_to_api(action),
        };
        self.action(node, actions::INSTANCE_POWER, &body)
            .await
            .map(|_| ())
    }

    async fn instance_stats(
        &self,
        node: NodeId,
        provider_id: &str,
    ) -> Result<InstanceStats, DomainError> {
        let stats: agent_api::InstanceStats = decode(
            actions::INSTANCE_STATS,
            self.action(
                node,
                actions::INSTANCE_STATS,
                &json!({ "provider_id": provider_id }),
            )
            .await?,
        )?;
        Ok(InstanceStats {
            cpu_centi: percent_to_centi(stats.cpu_percent),
            memory_used_mb: stats.memory_used_mb,
            memory_limit_mb: stats.memory_limit_mb,
            disk_used_bytes: stats.disk_used_bytes,
            rx_bytes: stats.rx_bytes,
            tx_bytes: stats.tx_bytes,
            guest_ip: stats.guest_ip,
        })
    }

    /// Console bytes travel on the node's data port, not on the action
    /// endpoint; the panel relay opens a data-port E2EE session.
    async fn open_console(
        &self,
        node: NodeId,
        provider_id: &str,
        input: tokio::sync::mpsc::UnboundedReceiver<ConsoleFrame>,
        output: tokio::sync::mpsc::UnboundedSender<ConsoleFrame>,
    ) -> Result<(), DomainError> {
        self.open_console_relay(node, provider_id, input, output)
            .await
    }

    async fn drain_activity(
        &self,
        node: NodeId,
    ) -> Result<Vec<domain_nodes::NodeActivityRecord>, DomainError> {
        let response: DrainActivityResponse = decode(
            actions::NODE_DRAIN_ACTIVITY,
            self.action(node, actions::NODE_DRAIN_ACTIVITY, &json!({}))
                .await?,
        )?;
        Ok(response
            .records
            .into_iter()
            .map(|record| domain_nodes::NodeActivityRecord {
                user: record.user,
                server: record.server,
                event: record.event,
                metadata_json: record.metadata_json,
                ip: record.ip,
                timestamp: record.timestamp,
            })
            .collect())
    }
}

fn firewall_from_api(status: agent_api::FirewallStatus) -> domain_nodes::FirewallStatus {
    domain_nodes::FirewallStatus {
        available: status.available,
        error: status.error.map(|error| error.message().to_owned()),
        instances: status
            .instances
            .into_iter()
            .map(|instance| domain_nodes::InstanceFirewallState {
                provider_id: instance.provider_id,
                kind: instance.kind.as_str().to_owned(),
                public_ip: instance.public_ip,
                public_ipv6: instance.public_ipv6,
                public_ipv6_prefix: instance.public_ipv6_prefix,
                private_cidr: instance.private_cidr,
                private_ip: instance.private_ip,
                private_cidr_v6: instance.private_cidr_v6,
                private_ip_v6: instance.private_ip_v6,
                enabled: instance.enabled,
                public_ports: instance
                    .public_ports
                    .into_iter()
                    .map(|port| domain_nodes::PublicPort {
                        protocol: port.protocol,
                        port: port.port,
                    })
                    .collect(),
                rules: instance
                    .rules
                    .into_iter()
                    .map(|rule| domain_nodes::gateway::FirewallRuleSpec {
                        action: rule.action,
                        protocol: rule.protocol,
                        source: rule.source,
                        destination: rule.destination,
                        ports: rule.ports,
                    })
                    .collect(),
                mappings: instance
                    .mappings
                    .into_iter()
                    .map(|mapping| domain_nodes::DynamicPortMapping {
                        protocol: mapping.protocol,
                        public_port: mapping.public_port,
                        private_port: mapping.private_port,
                        description: mapping.description,
                        expires_at_unix_ms: mapping.expires_at_unix_ms,
                    })
                    .collect(),
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain_nodes::{Node, NodeConfig, NodeStatus};
    use leaf_kernel::id::NodeId;

    fn node() -> Node {
        Node::new(
            NodeId::new(),
            "agent".to_owned(),
            "agent".to_owned(),
            7171,
            "e2e".to_owned(),
            NodeStatus::Offline,
        )
        .expect("a valid node")
    }

    fn round_trip(node: &Node) -> agent_api::NodeConfig {
        let document = serde_json::to_value(to_api_config(&NodeConfig::from_node(node)))
            .expect("the panel serializes its node config");
        serde_json::from_value(document)
            .expect("the agent decodes the panel's node config document")
    }

    #[test]
    fn a_default_node_config_document_round_trips() {
        let node = node();
        let decoded = round_trip(&node);

        assert_eq!(decoded.name, "agent");
        assert_eq!(decoded.hostname, "agent");
        assert_eq!(decoded.port, 7171);
        assert_eq!(decoded.data_endpoint.listen_address, "127.0.0.1:7172");
        assert!(decoded.sftp_alias.is_none());
        assert!(decoded.description.is_none());
    }

    #[test]
    fn a_populated_node_config_document_round_trips() {
        let mut node = node();
        node.set_sftp_alias(Some("sftp.example.com".to_owned()));
        node.set_description(Some("edge node".to_owned()));
        let decoded = round_trip(&node);

        assert_eq!(decoded.sftp_alias.as_deref(), Some("sftp.example.com"));
        assert_eq!(decoded.description.as_deref(), Some("edge node"));
    }
}
