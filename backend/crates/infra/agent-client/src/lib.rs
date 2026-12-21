//! `AgentPool`: the panel's `NodeGateway` over tonic clients, one per node.
//!
//! The panel never holds a long-lived channel to a node. A channel is built on
//! the first call for that node, reused while it works, and rebuilt when the
//! agent goes away, so a node restart is invisible to the service layer.

use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;
use domain_nodes::config::NodeConfig;
use domain_nodes::gateway::{
    ConsoleFrame, InstanceRequest, InstanceStats, NodeDiagnostics, NodeGateway, NodeInfo,
    NodeStats, NodeSystemInfo, PowerAction, StoragePoolReading,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use leaf_proto::agent::v1;
use leaf_proto::agent::v1::node_agent_client::NodeAgentClient;
use tokio::sync::Mutex;
mod parity;
use tonic::transport::{Certificate, Channel, ClientTlsConfig, Identity};

/// Where the panel's client certificate and the CA live.
#[derive(Debug, Clone)]
pub struct PkiMaterial {
    /// The CA certificate, PEM encoded.
    pub ca: Certificate,
    /// The panel's client certificate and key, PEM encoded.
    pub identity: Identity,
}

impl PkiMaterial {
    /// Read `ca.pem`, `panel.pem` and `panel-key.pem` from `PKI_DIR`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] naming the file when the material is
    /// missing, so the panel never dials a node without a certificate.
    pub fn load(dir: &Path) -> Result<Self, DomainError> {
        let ca = read(&dir.join("ca.pem"))?;
        let cert = read(&dir.join("panel.pem"))?;
        let key = read(&dir.join("panel-key.pem"))?;

        Ok(Self {
            ca: Certificate::from_pem(ca),
            identity: Identity::from_pem(cert, key),
        })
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
    /// The agent's gRPC port.
    pub port: u16,
    /// The name the node's certificate was issued for.
    pub server_name: String,
}

impl NodeAddress {
    /// The URI tonic dials.
    #[must_use]
    pub fn uri(&self) -> String {
        format!("https://{}:{}", self.host, self.port)
    }
}

/// A connected client, kept until a call fails.
struct Cached {
    client: NodeAgentClient<Channel>,
}

/// The panel's pooled connection to every node agent.
///
/// `lookup` supplies a node's address; the pool never invents one, so the node
/// records stay the source of truth for where a node lives.
pub struct AgentPool {
    material: PkiMaterial,
    lookup: Arc<dyn Fn(NodeId) -> NodeLookup + Send + Sync>,
    connections: Mutex<HashMap<NodeId, Cached>>,
}

/// The address of a node, or why it could not be read.
pub type NodeLookup = std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<Option<NodeAddress>, DomainError>> + Send>,
>;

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
        }
    }

    async fn address(&self, node: NodeId) -> Result<NodeAddress, DomainError> {
        (self.lookup)(node)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))
    }

    /// The cached client for a node, dialling on first use.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the agent cannot be reached.
    pub async fn client(&self, node: NodeId) -> Result<NodeAgentClient<Channel>, DomainError> {
        let mut connections = self.connections.lock().await;

        if let Some(cached) = connections.get(&node) {
            return Ok(cached.client.clone());
        }

        let address = self.address(node).await?;
        let client = self.connect(&address).await?;
        connections.insert(
            node,
            Cached {
                client: client.clone(),
            },
        );

        Ok(client)
    }

    /// Forget a node's connection, so the next call dials again.
    pub async fn forget(&self, node: NodeId) {
        self.connections.lock().await.remove(&node);
    }

    /// How many nodes currently hold a connection; used by tests and metrics.
    pub async fn connected(&self) -> usize {
        self.connections.lock().await.len()
    }

    async fn connect(
        &self,
        address: &NodeAddress,
    ) -> Result<NodeAgentClient<Channel>, DomainError> {
        let tls = ClientTlsConfig::new()
            .ca_certificate(self.material.ca.clone())
            .identity(self.material.identity.clone())
            .domain_name(address.server_name.clone());

        let channel = Channel::from_shared(address.uri())
            .map_err(|error| DomainError::unavailable(format!("node address: {error}")))?
            .tls_config(tls)
            .map_err(|error| DomainError::unavailable(format!("node TLS: {error}")))?
            .connect()
            .await
            .map_err(|error| DomainError::unavailable(format!("node agent: {error}")))?;

        Ok(NodeAgentClient::new(channel))
    }

    /// Run a call, retrying once on a fresh connection.
    ///
    /// A failure on the wire is the only signal the pool gets that the agent
    /// restarted, so it drops the cached channel and tries once more before
    /// reporting the node unavailable.
    pub(crate) async fn call<T, F, Fut>(&self, node: NodeId, call: F) -> Result<T, DomainError>
    where
        F: Fn(NodeAgentClient<Channel>) -> Fut,
        Fut: Future<Output = Result<T, tonic::Status>>,
    {
        self.call_mapped(node, call, unavailable).await
    }

    /// Run a call like [`call`](Self::call), mapping a non-retryable status
    /// through `map` so a caller keeps the agent's error kind.
    pub(crate) async fn call_mapped<T, F, Fut>(
        &self,
        node: NodeId,
        call: F,
        map: impl Fn(NodeId, &tonic::Status) -> DomainError,
    ) -> Result<T, DomainError>
    where
        F: Fn(NodeAgentClient<Channel>) -> Fut,
        Fut: Future<Output = Result<T, tonic::Status>>,
    {
        let client = self.client(node).await?;

        match call(client).await {
            Ok(value) => Ok(value),
            Err(status) if retryable(&status) => {
                self.forget(node).await;
                let client = self.client(node).await?;
                call(client).await.map_err(|error| map(node, &error))
            }
            Err(status) => Err(map(node, &status)),
        }
    }
}

/// Whether a failed call is worth a fresh connection.
fn retryable(status: &tonic::Status) -> bool {
    matches!(
        status.code(),
        tonic::Code::Unavailable | tonic::Code::Unknown | tonic::Code::Cancelled
    )
}

pub(crate) fn unavailable(_node: NodeId, status: &tonic::Status) -> DomainError {
    DomainError::unavailable(status.message().to_owned())
}

/// The failure an instance call reported, as the domain error its status code
/// names: a missing instance stays not found instead of becoming unavailable.
pub(crate) fn instance_error(node: NodeId, status: &tonic::Status) -> DomainError {
    match status.code() {
        tonic::Code::NotFound => DomainError::not_found("instance"),
        tonic::Code::InvalidArgument => {
            DomainError::validation("request", status.message().to_owned())
        }
        tonic::Code::AlreadyExists | tonic::Code::FailedPrecondition => {
            DomainError::conflict(status.message().to_owned())
        }
        tonic::Code::PermissionDenied => DomainError::Forbidden,
        tonic::Code::Unimplemented => DomainError::unsupported(status.message().to_owned()),
        tonic::Code::ResourceExhausted => DomainError::TooManyRequests(status.message().to_owned()),
        _ => unavailable(node, status),
    }
}

/// The failure a node reported, as the domain error the panel records: the
/// node's own message is the reason, without the node id (the server record
/// already names its node).
pub(crate) fn reported_failure(reason: String) -> DomainError {
    DomainError::unavailable(reason)
}

#[async_trait]
impl NodeGateway for AgentPool {
    async fn info(&self, node: NodeId) -> Result<NodeInfo, DomainError> {
        self.call(node, |mut client| async move {
            client
                .get_node_info(v1::NodeInfoRequest {})
                .await
                .map(tonic::Response::into_inner)
        })
        .await
        .map(|info| {
            let software_versions: std::collections::BTreeMap<String, String> =
                info.software_versions.into_iter().collect();
            NodeInfo {
                version: software_versions.get("agent").cloned().unwrap_or_default(),
                supported_kinds: info
                    .kinds
                    .iter()
                    .filter_map(|kind| v1::InstanceKind::try_from(*kind).ok())
                    .map(kind_name)
                    .collect(),
                software_versions,
            }
        })
    }

    async fn stats(&self, node: NodeId) -> Result<NodeStats, DomainError> {
        let mut stream = self
            .call(node, |mut client| async move {
                client
                    .stream_node_stats(v1::NodeStatsRequest {})
                    .await
                    .map(tonic::Response::into_inner)
            })
            .await?;

        let reading = stream
            .message()
            .await
            .map_err(|status| unavailable(node, &status))?
            .ok_or_else(|| DomainError::unavailable("no reading".to_owned()))?;

        Ok(NodeStats {
            load_centi: percent_to_centi(reading.cpu_percent),
            memory_used_mb: reading.memory_used_mb,
            memory_total_mb: reading.memory_total_mb,
            disk_used_gb: reading.disk_used_gb,
            disk_total_gb: reading.disk_total_gb,
            rx_bytes: reading.rx_bytes,
            tx_bytes: reading.tx_bytes,
            storage_pools: reading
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

    async fn system_info(&self, node: NodeId) -> Result<NodeSystemInfo, DomainError> {
        let info = self
            .call(node, |mut client| async move {
                client
                    .get_node_system_info(v1::NodeSystemInfoRequest {})
                    .await
                    .map(tonic::Response::into_inner)
            })
            .await?;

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
        self.call(node, |mut client| async move {
            client
                .list_addresses(v1::ListAddressesRequest {})
                .await
                .map(tonic::Response::into_inner)
        })
        .await
        .map(|response| response.ip_addresses)
    }

    async fn diagnostics(&self, node: NodeId) -> Result<NodeDiagnostics, DomainError> {
        let response = self
            .call(node, |mut client| async move {
                client
                    .collect_diagnostics(v1::CollectDiagnosticsRequest {})
                    .await
                    .map(tonic::Response::into_inner)
            })
            .await?;

        Ok(NodeDiagnostics {
            log_lines: response.log_lines,
            endpoints: response.endpoints.into_iter().collect(),
        })
    }

    async fn update_config(&self, node: NodeId, config: &NodeConfig) -> Result<(), DomainError> {
        let request = v1::UpdateNodeConfigRequest {
            node_id: config.node_id.to_string(),
            name: config.name.clone(),
            hostname: config.hostname.clone(),
            port: i32::from(config.port),
            scheme: config.scheme.as_str().to_owned(),
            behind_proxy: config.behind_proxy,
            daemon_listen_port: i32::from(config.daemon_listen_port),
            daemon_connect_port: i32::from(config.daemon_connect_port),
            daemon_sftp_port: i32::from(config.daemon_sftp_port),
            sftp_alias: config.sftp_alias.clone().unwrap_or_default(),
            base_directory: config.base_directory.clone(),
            upload_size_bytes: i64::try_from(config.upload_size_bytes).unwrap_or(i64::MAX),
            public: config.public,
            description: config.description.clone().unwrap_or_default(),
            tags: config.tags.clone(),
        };

        self.call(node, |mut client| {
            let request = request.clone();
            async move {
                client
                    .update_node_config(request)
                    .await
                    .map(tonic::Response::into_inner)
            }
        })
        .await
        .map(|_response| ())
    }

    async fn create_instance(
        &self,
        node: NodeId,
        request: &InstanceRequest,
    ) -> Result<String, DomainError> {
        let kind = kind_from_name(&request.kind)?;
        let mut extras = std::collections::HashMap::new();
        if request.skip_install_scripts {
            extras.insert("skip_install_scripts".to_owned(), "true".to_owned());
        }
        extras.extend(request.extras.clone());
        let spec = v1::InstanceSpec {
            kind: kind as i32,
            cores: request.cores,
            memory_mb: request.memory_mb,
            disk_gb: request.disk_gb,
            image: request.image.clone(),
            extras,
            template_id: request.template_id.clone().unwrap_or_default(),
            iso_id: request.iso_id.clone().unwrap_or_default(),
        };

        let mut stream = self
            .call_mapped(
                node,
                |mut client| {
                    let spec = spec.clone();

                    async move {
                        client
                            .create_instance(v1::CreateInstanceRequest {
                                server_id: String::new(),
                                spec: Some(spec),
                            })
                            .await
                            .map(tonic::Response::into_inner)
                    }
                },
                instance_error,
            )
            .await?;

        let mut provider_id = None;
        while let Some(message) = stream
            .message()
            .await
            .map_err(|status| instance_error(node, &status))?
        {
            match message.event {
                Some(v1::provision_progress::Event::Success(success)) => {
                    provider_id = Some(success.provider_id);
                }
                Some(v1::provision_progress::Event::Failure(failure)) => {
                    return Err(reported_failure(failure.error));
                }
                Some(v1::provision_progress::Event::Step(_)) | None => {}
            }
        }

        provider_id.ok_or_else(|| {
            DomainError::unavailable("the progress stream ended without success".to_owned())
        })
    }

    async fn delete_instance(
        &self,
        node: NodeId,
        provider_id: &str,
        kind: &str,
    ) -> Result<(), DomainError> {
        let provider_id = provider_id.to_owned();
        let kind = kind.to_owned();

        self.call_mapped(
            node,
            |mut client| {
                let provider_id = provider_id.clone();
                let kind = kind.clone();

                async move {
                    client
                        .delete_instance(v1::DeleteInstanceRequest { provider_id, kind })
                        .await
                        .map(tonic::Response::into_inner)
                }
            },
            instance_error,
        )
        .await
        .map(|_response| ())
    }

    async fn power_instance(
        &self,
        node: NodeId,
        provider_id: &str,
        action: PowerAction,
    ) -> Result<(), DomainError> {
        let provider_id = provider_id.to_owned();
        let action = power_to_proto(action) as i32;

        self.call_mapped(
            node,
            |mut client| {
                let provider_id = provider_id.clone();

                async move {
                    client
                        .power_instance(v1::PowerInstanceRequest {
                            provider_id,
                            action,
                        })
                        .await
                        .map(tonic::Response::into_inner)
                }
            },
            instance_error,
        )
        .await
        .map(|_response| ())
    }

    async fn instance_stats(
        &self,
        node: NodeId,
        provider_id: &str,
    ) -> Result<InstanceStats, DomainError> {
        self.read_instance_stats(node, provider_id).await
    }

    /// Bridge the panel's frame channels onto the agent's console stream.
    ///
    /// One task feeds the outbound half while this call drains the inbound one.
    /// The call returns when either side ends, and the dropped channel closes
    /// the other.
    async fn open_console(
        &self,
        node: NodeId,
        provider_id: &str,
        mut input: tokio::sync::mpsc::UnboundedReceiver<ConsoleFrame>,
        output: tokio::sync::mpsc::UnboundedSender<ConsoleFrame>,
    ) -> Result<(), DomainError> {
        let open = v1::ConsoleInput {
            payload: Some(v1::console_input::Payload::Open(v1::ConsoleOpen {
                provider_id: provider_id.to_owned(),
            })),
        };

        let (outbound, outbound_rx) = tokio::sync::mpsc::unbounded_channel::<v1::ConsoleInput>();
        outbound
            .send(open)
            .map_err(|_| DomainError::unavailable("console closed before it opened"))?;

        let feeder = tokio::spawn(async move {
            while let Some(frame) = input.recv().await {
                let payload = match frame {
                    ConsoleFrame::Input(bytes) => v1::console_input::Payload::Data(bytes),
                    ConsoleFrame::Resize { columns, rows } => {
                        v1::console_input::Payload::Resize(v1::ConsoleSize { columns, rows })
                    }
                    // Output frames only travel towards the browser.
                    ConsoleFrame::Output(_) => continue,
                };

                if outbound
                    .send(v1::ConsoleInput {
                        payload: Some(payload),
                    })
                    .is_err()
                {
                    break;
                }
            }
        });

        // The console request carries a stream, so it cannot be replayed the way
        // `call` replays a unary request; it dials and opens once.
        let request = tokio_stream::wrappers::UnboundedReceiverStream::new(outbound_rx);
        let mut client = self.client(node).await?;
        let mut stream = client
            .console(request)
            .await
            .map_err(|status| {
                feeder.abort();
                instance_error(node, &status)
            })?
            .into_inner();

        loop {
            match stream.message().await {
                Ok(Some(message)) => {
                    if output.send(ConsoleFrame::Output(message.data)).is_err() {
                        break;
                    }
                }
                Ok(None) => break,
                Err(status) => {
                    feeder.abort();
                    return Err(instance_error(node, &status));
                }
            }
        }

        feeder.abort();

        Ok(())
    }

    async fn drain_activity(
        &self,
        node: NodeId,
    ) -> Result<Vec<domain_nodes::NodeActivityRecord>, DomainError> {
        let response = self
            .call(node, |mut client| async move {
                client
                    .drain_activity(v1::DrainActivityRequest {})
                    .await
                    .map(tonic::Response::into_inner)
            })
            .await?;
        Ok(response
            .records
            .into_iter()
            .map(|record| domain_nodes::NodeActivityRecord {
                user: (!record.user.is_empty()).then_some(record.user),
                server: (!record.server.is_empty()).then_some(record.server),
                event: record.event,
                metadata_json: record.metadata_json,
                ip: (!record.ip.is_empty()).then_some(record.ip),
                timestamp: (!record.timestamp.is_empty()).then_some(record.timestamp),
            })
            .collect())
    }
}

impl AgentPool {
    /// Open one instance's stats stream and read its first frame.
    async fn read_instance_stats(
        &self,
        node: NodeId,
        provider_id: &str,
    ) -> Result<InstanceStats, DomainError> {
        let request = v1::InstanceStatsRequest {
            provider_id: provider_id.to_owned(),
        };

        let mut stream = self
            .call_mapped(
                node,
                |mut client| {
                    let request = request.clone();

                    async move {
                        client
                            .stream_instance_stats(request)
                            .await
                            .map(tonic::Response::into_inner)
                    }
                },
                instance_error,
            )
            .await?;

        let reading = stream
            .message()
            .await
            .map_err(|status| instance_error(node, &status))?
            .ok_or_else(|| DomainError::unavailable("no reading".to_owned()))?;

        Ok(InstanceStats {
            cpu_centi: percent_to_centi(reading.cpu_percent),
            memory_used_mb: reading.memory_used_mb,
            memory_limit_mb: reading.memory_limit_mb,
            disk_used_bytes: reading.disk_used_bytes,
            rx_bytes: reading.rx_bytes,
            tx_bytes: reading.tx_bytes,
            guest_ip: (!reading.guest_ip.is_empty()).then_some(reading.guest_ip),
        })
    }
}

/// The protocol kind a panel kind name maps to.
fn kind_from_name(name: &str) -> Result<v1::InstanceKind, DomainError> {
    match name {
        "vm" => Ok(v1::InstanceKind::Vm),
        "container" => Ok(v1::InstanceKind::Container),
        "game" => Ok(v1::InstanceKind::Game),
        other => Err(DomainError::validation(
            "kind",
            format!("the agent does not host `{other}` instances"),
        )),
    }
}

/// The protocol form of a power action.
fn power_to_proto(action: PowerAction) -> v1::PowerAction {
    match action {
        PowerAction::Start => v1::PowerAction::Start,
        PowerAction::Stop => v1::PowerAction::Stop,
        PowerAction::Restart => v1::PowerAction::Restart,
        PowerAction::Kill => v1::PowerAction::ForceStop,
    }
}
fn kind_name(kind: v1::InstanceKind) -> String {
    match kind {
        v1::InstanceKind::Vm => "vm",
        v1::InstanceKind::Container => "container",
        v1::InstanceKind::Game => "game",
        v1::InstanceKind::Unspecified => "unspecified",
    }
    .to_owned()
}

/// The protocol carries a percentage; the port's field is hundredths.
fn percent_to_centi(percent: f64) -> u32 {
    let scaled = (percent * 100.0).clamp(0.0, f64::from(u32::MAX));

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    {
        scaled.round() as u32
    }
}
