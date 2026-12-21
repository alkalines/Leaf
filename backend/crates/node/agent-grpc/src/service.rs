//! The `NodeAgent` service: every RPC, over a [`ProviderRegistry`].
//!
//! The service holds no business rules of its own. It reads the request, asks
//! the registry for the provider serving the kind, forwards the call, and maps
//! the answer back to the protocol. Any rule it enforced here would be invisible
//! to the panel's own tests.

use std::collections::BTreeMap;
use std::pin::Pin;
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

use agent_core::provider::ProgressSink;
use agent_core::{
    ConsoleInput, ConsoleSession, DEFAULT_UPLOAD_LIMIT_BYTES, ExternalId, InstanceFirewallProvider,
    InstanceKind, InstanceProvider, InstanceStats, NodeDiagnostics, NodeStats, NodeSystemInfo,
    ProviderRegistry, TransferVerifier,
};
use futures::{Stream, StreamExt};
use leaf_kernel::error::DomainError;
use leaf_proto::agent::v1;
use leaf_proto::agent::v1::node_agent_server::NodeAgent;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use crate::mapping::{
    failure_message, kind_to_proto, power_from_proto, spec_from_proto, state_to_proto,
    status_from_error, status_from_file_error,
};

/// The node identity the agent answers with.
#[derive(Debug, Clone)]
pub struct NodeIdentity {
    /// The node this agent runs on.
    pub node_id: String,
    /// Software the node runs, keyed by name.
    pub software_versions: BTreeMap<String, String>,
}

/// How often the stats streams emit a reading.
#[derive(Debug, Clone, Copy)]
pub struct StreamTiming {
    /// Delay between readings.
    pub interval: std::time::Duration,
}

impl Default for StreamTiming {
    fn default() -> Self {
        Self {
            interval: std::time::Duration::from_secs(1),
        }
    }
}

/// A source of node-level readings, so the service stays testable.
pub trait NodeStatsSource: Send + Sync {
    /// Read the node once.
    fn read(&self) -> NodeStats;
}

impl<F> NodeStatsSource for F
where
    F: Fn() -> NodeStats + Send + Sync,
{
    fn read(&self) -> NodeStats {
        self()
    }
}

/// A source of host system facts, IP addresses, and diagnostics.
pub trait NodeSystemSource: Send + Sync {
    /// System information about the host.
    fn system_info(&self) -> NodeSystemInfo;
    /// IP addresses assigned to the host.
    fn addresses(&self) -> Vec<String>;
    /// Recent log lines and endpoint information.
    fn diagnostics(&self) -> NodeDiagnostics;
}

/// The gRPC service the panel calls.
pub struct NodeAgentService {
    registry: Arc<ProviderRegistry>,
    identity: NodeIdentity,
    timing: StreamTiming,
    node_stats: Arc<dyn NodeStatsSource>,
    system: Arc<dyn NodeSystemSource>,
    transfers: Option<Arc<TransferVerifier>>,
    firewall: Option<Arc<dyn InstanceFirewallProvider>>,
    node_config: Arc<RwLock<Option<v1::UpdateNodeConfigRequest>>>,
    upload_limit_bytes: Arc<AtomicU64>,
}

impl NodeAgentService {
    /// Build the service over a registry.
    #[must_use]
    pub fn new(
        registry: Arc<ProviderRegistry>,
        identity: NodeIdentity,
        node_stats: Arc<dyn NodeStatsSource>,
        system: Arc<dyn NodeSystemSource>,
    ) -> Self {
        Self {
            registry,
            identity,
            timing: StreamTiming::default(),
            node_stats,
            system,
            transfers: None,
            firewall: None,
            node_config: Arc::new(RwLock::new(None)),
            upload_limit_bytes: Arc::new(AtomicU64::new(DEFAULT_UPLOAD_LIMIT_BYTES)),
        }
    }

    /// Attach the node-level instance firewall provider.
    #[must_use]
    pub fn with_firewall(mut self, firewall: Arc<dyn InstanceFirewallProvider>) -> Self {
        self.firewall = Some(firewall);
        self
    }

    /// The attached instance firewall provider, when any.
    #[must_use]
    pub(crate) fn firewall_ref(&self) -> Option<&Arc<dyn InstanceFirewallProvider>> {
        self.firewall.as_ref()
    }
    /// Cap regular file uploads at `bytes`; zero keeps the node default.
    #[must_use]
    pub fn with_upload_limit_bytes(self, bytes: u64) -> Self {
        if bytes > 0 {
            self.upload_limit_bytes.store(bytes, Ordering::Relaxed);
        }
        self
    }
    /// The node's upload size limit in bytes.
    #[must_use]
    pub(crate) fn upload_limit_bytes(&self) -> u64 {
        self.upload_limit_bytes.load(Ordering::Relaxed)
    }
    /// Attach the verifier that guards signed file transfers.
    #[must_use]
    pub fn with_transfer_verifier(mut self, verifier: Arc<TransferVerifier>) -> Self {
        self.transfers = Some(verifier);
        self
    }
    /// Emit readings faster, for tests and for a node under development.
    #[must_use]
    pub fn with_timing(mut self, timing: StreamTiming) -> Self {
        self.timing = timing;
        self
    }

    /// The provider registry behind this service.
    #[must_use]
    pub fn registry_ref(&self) -> &ProviderRegistry {
        &self.registry
    }

    /// The configuration most recently pushed by the panel, when any.
    ///
    /// # Panics
    ///
    /// Panics only if the config lock was poisoned by a panicking writer.
    #[must_use]
    pub fn node_config(&self) -> Option<v1::UpdateNodeConfigRequest> {
        self.node_config
            .read()
            .expect("the node config lock is not poisoned")
            .clone()
    }
    /// The verifier that guards signed file transfers.
    ///
    /// # Errors
    ///
    /// Returns `PERMISSION_DENIED` when the agent has no transfer signing key.
    pub(crate) fn transfer_verifier(&self) -> Result<&TransferVerifier, tonic::Status> {
        self.transfers.as_deref().ok_or_else(|| {
            status_from_file_error(&agent_core::FileError::TransferRefused(
                "the agent has no file transfer signing key".to_owned(),
            ))
        })
    }

    fn provider_for_kind(
        &self,
        kind: InstanceKind,
    ) -> Result<Arc<dyn InstanceProvider>, tonic::Status> {
        self.registry
            .for_kind(kind)
            .map_err(|error| status_from_error(&error))
    }

    async fn provider_for_instance(
        &self,
        provider_id: &str,
    ) -> Result<Arc<dyn InstanceProvider>, tonic::Status> {
        self.registry
            .for_instance(&ExternalId::new(provider_id))
            .await
            .map_err(|error| status_from_error(&error))
    }

    /// Attach a console and bridge the request stream to the provider's session.
    ///
    /// Separate from the RPC so any stream can drive it in a test.
    ///
    /// # Errors
    ///
    /// Returns [`tonic::Status`] when no provider knows the instance.
    pub async fn open_console<S>(
        &self,
        provider_id: String,
        inputs: S,
    ) -> Result<impl Stream<Item = Result<v1::ConsoleOutput, tonic::Status>> + 'static, tonic::Status>
    where
        S: Stream<Item = Result<v1::ConsoleInput, tonic::Status>> + Send + Unpin + 'static,
    {
        let provider = self.provider_for_instance(&provider_id).await?;
        let ConsoleSession { output, input } = provider
            .console(&ExternalId::new(&provider_id))
            .await
            .map_err(|error| status_from_error(&error))?;

        let (tx, rx) = mpsc::channel::<Result<v1::ConsoleOutput, tonic::Status>>(16);

        tokio::spawn(async move {
            let mut inputs = inputs;
            let mut output = output;

            loop {
                tokio::select! {
                    message = inputs.next() => {
                        match message {
                            Some(Ok(message)) => {
                                let Some(console_message) = console_input_from_proto(message) else {
                                    continue;
                                };
                                if input.send(console_message).await.is_err() {
                                    break;
                                }
                            }
                            Some(Err(status)) => {
                                let _ = tx.send(Err(status)).await;
                                break;
                            }
                            None => break,
                        }
                    }
                    chunk = output.next() => {
                        match chunk {
                            Some(bytes) => {
                                if tx.send(Ok(v1::ConsoleOutput { data: bytes })).await.is_err() {
                                    break;
                                }
                            }
                            None => break,
                        }
                    }
                }
            }
        });

        Ok(ReceiverStream::new(rx))
    }

    /// Start a provisioning run and stream its progress.
    ///
    /// The work happens in the background, so the caller gets the stream before
    /// the provider finishes; the last message is always success or failure.
    ///
    /// # Errors
    ///
    /// Returns [`tonic::Status`] for a missing spec, an invalid spec, or a kind
    /// no provider serves.
    pub fn start_create(
        &self,
        request: &v1::CreateInstanceRequest,
    ) -> Result<
        impl Stream<Item = Result<v1::ProvisionProgress, tonic::Status>> + 'static,
        tonic::Status,
    > {
        let spec = request
            .spec
            .as_ref()
            .ok_or_else(|| tonic::Status::invalid_argument("a create request needs a spec"))
            .and_then(|spec| spec_from_proto(spec).map_err(|error| status_from_error(&error)))?;

        let provider = self.provider_for_kind(spec.kind())?;
        let (tx, rx) = mpsc::channel::<Result<v1::ProvisionProgress, tonic::Status>>(16);

        tokio::spawn(async move {
            let sink: Box<dyn ProgressSink> = Box::new(ProtoProgressSink { sender: tx.clone() });

            if let Err(error) = provider.create(spec, sink).await {
                let _ = tx
                    .send(Ok(v1::ProvisionProgress {
                        event: Some(v1::provision_progress::Event::Failure(
                            v1::provision_progress::Failure {
                                error: failure_message(&error),
                            },
                        )),
                    }))
                    .await;
            }
        });

        Ok(ReceiverStream::new(rx))
    }
}

/// Turns a provider's progress into the protocol's messages.
struct ProtoProgressSink {
    sender: mpsc::Sender<Result<v1::ProvisionProgress, tonic::Status>>,
}

impl ProtoProgressSink {
    async fn send(&self, event: v1::provision_progress::Event) {
        let _ = self
            .sender
            .send(Ok(v1::ProvisionProgress { event: Some(event) }))
            .await;
    }
}

#[async_trait::async_trait]
impl ProgressSink for ProtoProgressSink {
    async fn step(&mut self, message: &str, percent: Option<u32>) {
        self.send(v1::provision_progress::Event::Step(
            v1::provision_progress::Step {
                message: message.to_owned(),
                percent,
            },
        ))
        .await;
    }

    async fn succeeded(&mut self, id: &ExternalId) {
        self.send(v1::provision_progress::Event::Success(
            v1::provision_progress::Success {
                provider_id: id.as_str().to_owned(),
            },
        ))
        .await;
    }

    async fn failed(&mut self, error: &DomainError) {
        self.send(v1::provision_progress::Event::Failure(
            v1::provision_progress::Failure {
                error: failure_message(error),
            },
        ))
        .await;
    }
}

/// The console traffic a message carries. `Open` only ever appears first, so it
/// maps to nothing here.
fn console_input_from_proto(message: v1::ConsoleInput) -> Option<ConsoleInput> {
    match message.payload? {
        v1::console_input::Payload::Data(data) => Some(ConsoleInput::Data(data)),
        v1::console_input::Payload::Resize(size) => Some(ConsoleInput::Resize {
            columns: size.columns,
            rows: size.rows,
        }),
        v1::console_input::Payload::Open(_) => None,
    }
}

fn instance_stats_to_proto(stats: &InstanceStats) -> v1::InstanceStats {
    v1::InstanceStats {
        provider_id: stats.provider_id.clone(),
        cpu_percent: stats.cpu_percent,
        memory_used_mb: stats.memory_used_mb,
        memory_limit_mb: stats.memory_limit_mb,
        disk_used_bytes: stats.disk_used_bytes,
        observed_at_unix_ms: jiff::Timestamp::now().as_millisecond(),
        rx_bytes: stats.rx_bytes,
        tx_bytes: stats.tx_bytes,
        guest_ip: stats.guest_ip.clone().unwrap_or_default(),
    }
}

#[async_trait::async_trait]
impl NodeAgent for NodeAgentService {
    async fn get_node_info(
        &self,
        _request: tonic::Request<v1::NodeInfoRequest>,
    ) -> Result<tonic::Response<v1::NodeInfo>, tonic::Status> {
        let kinds: Vec<i32> = self
            .registry
            .kinds()
            .iter()
            .map(|kind| kind_to_proto(*kind) as i32)
            .collect();

        Ok(tonic::Response::new(v1::NodeInfo {
            node_id: self.identity.node_id.clone(),
            kinds,
            software_versions: self
                .identity
                .software_versions
                .clone()
                .into_iter()
                .collect(),
            capabilities: self
                .registry
                .capabilities()
                .into_iter()
                .map(str::to_owned)
                .collect(),
        }))
    }

    async fn update_node_config(
        &self,
        request: tonic::Request<v1::UpdateNodeConfigRequest>,
    ) -> Result<tonic::Response<v1::UpdateNodeConfigResponse>, tonic::Status> {
        let config = request.into_inner();
        if config.node_id.trim().is_empty() {
            return Err(tonic::Status::invalid_argument("node_id is required"));
        }
        if let Ok(bytes) = u64::try_from(config.upload_size_bytes)
            && bytes > 0
        {
            self.upload_limit_bytes.store(bytes, Ordering::Relaxed);
        }
        *self
            .node_config
            .write()
            .expect("the node config lock is not poisoned") = Some(config);

        Ok(tonic::Response::new(v1::UpdateNodeConfigResponse {}))
    }

    type StreamNodeStatsStream =
        Pin<Box<dyn Stream<Item = Result<v1::NodeStats, tonic::Status>> + Send>>;

    async fn stream_node_stats(
        &self,
        _request: tonic::Request<v1::NodeStatsRequest>,
    ) -> Result<tonic::Response<Self::StreamNodeStatsStream>, tonic::Status> {
        let (tx, rx) = mpsc::channel(4);
        let node_stats = Arc::clone(&self.node_stats);
        let interval = self.timing.interval;

        tokio::spawn(async move {
            loop {
                let reading = node_stats.read();
                let message = v1::NodeStats {
                    cpu_percent: reading.cpu_percent,
                    memory_used_mb: reading.memory_used_mb,
                    memory_total_mb: reading.memory_total_mb,
                    disk_used_gb: reading.disk_used_gb,
                    disk_total_gb: reading.disk_total_gb,
                    observed_at_unix_ms: jiff::Timestamp::now().as_millisecond(),
                    rx_bytes: reading.rx_bytes,
                    tx_bytes: reading.tx_bytes,
                    storage_pools: reading
                        .storage_pools
                        .iter()
                        .map(|pool| v1::StoragePoolUsage {
                            name: pool.name.clone(),
                            total_bytes: pool.total_bytes,
                            used_bytes: pool.used_bytes,
                        })
                        .collect(),
                };

                if tx.send(Ok(message)).await.is_err() {
                    break;
                }

                tokio::time::sleep(interval).await;
            }
        });

        Ok(tonic::Response::new(Box::pin(ReceiverStream::new(rx))))
    }

    async fn get_node_system_info(
        &self,
        _request: tonic::Request<v1::NodeSystemInfoRequest>,
    ) -> Result<tonic::Response<v1::NodeSystemInfo>, tonic::Status> {
        let info = self.system.system_info();

        Ok(tonic::Response::new(v1::NodeSystemInfo {
            hostname: info.hostname,
            os: info.os,
            kernel: info.kernel,
            architecture: info.architecture,
            cpu_cores: info.cpu_cores,
            memory_total_mb: info.memory_total_mb,
            disk_total_gb: info.disk_total_gb,
            cpu_model: info.cpu_model,
        }))
    }

    async fn list_addresses(
        &self,
        _request: tonic::Request<v1::ListAddressesRequest>,
    ) -> Result<tonic::Response<v1::ListAddressesResponse>, tonic::Status> {
        Ok(tonic::Response::new(v1::ListAddressesResponse {
            ip_addresses: self.system.addresses(),
        }))
    }

    async fn collect_diagnostics(
        &self,
        _request: tonic::Request<v1::CollectDiagnosticsRequest>,
    ) -> Result<tonic::Response<v1::CollectDiagnosticsResponse>, tonic::Status> {
        let diagnostics = self.system.diagnostics().redacted();

        Ok(tonic::Response::new(v1::CollectDiagnosticsResponse {
            log_lines: diagnostics.log_lines,
            endpoints: diagnostics.endpoints.into_iter().collect(),
        }))
    }

    type StreamInstanceStatsStream =
        Pin<Box<dyn Stream<Item = Result<v1::InstanceStats, tonic::Status>> + Send>>;

    async fn stream_instance_stats(
        &self,
        request: tonic::Request<v1::InstanceStatsRequest>,
    ) -> Result<tonic::Response<Self::StreamInstanceStatsStream>, tonic::Status> {
        let provider_id = request.into_inner().provider_id;
        let provider = self.provider_for_instance(&provider_id).await?;
        let interval = self.timing.interval;

        let (tx, rx) = mpsc::channel(4);

        tokio::spawn(async move {
            let id = ExternalId::new(provider_id);

            loop {
                match provider.stats(&id).await {
                    Ok(stats) => {
                        if tx.send(Ok(instance_stats_to_proto(&stats))).await.is_err() {
                            break;
                        }
                    }
                    Err(error) => {
                        let _ = tx.send(Err(status_from_error(&error))).await;
                        break;
                    }
                }

                tokio::time::sleep(interval).await;
            }
        });

        Ok(tonic::Response::new(Box::pin(ReceiverStream::new(rx))))
    }

    type CreateInstanceStream =
        Pin<Box<dyn Stream<Item = Result<v1::ProvisionProgress, tonic::Status>> + Send>>;

    async fn create_instance(
        &self,
        request: tonic::Request<v1::CreateInstanceRequest>,
    ) -> Result<tonic::Response<Self::CreateInstanceStream>, tonic::Status> {
        let request = request.into_inner();
        let stream = self.start_create(&request)?;

        Ok(tonic::Response::new(Box::pin(stream)))
    }

    async fn delete_instance(
        &self,
        request: tonic::Request<v1::DeleteInstanceRequest>,
    ) -> Result<tonic::Response<v1::DeleteInstanceResponse>, tonic::Status> {
        let request = request.into_inner();
        let provider_id = request.provider_id;
        let id = ExternalId::new(&provider_id);

        let provider = if request.kind.is_empty() {
            match self.registry.for_instance(&id).await {
                Ok(provider) => Some(provider),
                Err(DomainError::NotFound { .. }) => None,
                Err(error) => return Err(status_from_error(&error)),
            }
        } else {
            let kind =
                InstanceKind::from_str(&request.kind).map_err(|error| status_from_error(&error))?;
            if self.registry.kinds().contains(&kind) {
                match self.registry.for_kind(kind) {
                    Ok(provider) => Some(provider),
                    Err(DomainError::NotFound { .. }) => None,
                    Err(error) => return Err(status_from_error(&error)),
                }
            } else {
                None
            }
        };

        if let Some(provider) = provider {
            match provider.delete(&id).await {
                Ok(()) | Err(DomainError::NotFound { .. }) => {}
                Err(error) => return Err(status_from_error(&error)),
            }
        }

        if let Some(firewall) = self.firewall_ref() {
            let _ = firewall.remove_instance(&provider_id).await;
        }

        Ok(tonic::Response::new(v1::DeleteInstanceResponse {}))
    }

    async fn power_instance(
        &self,
        request: tonic::Request<v1::PowerInstanceRequest>,
    ) -> Result<tonic::Response<v1::PowerInstanceResponse>, tonic::Status> {
        let request = request.into_inner();
        let action = power_from_proto(request.action).map_err(|error| status_from_error(&error))?;
        let provider = self.provider_for_instance(&request.provider_id).await?;

        provider
            .power(&ExternalId::new(request.provider_id), action)
            .await
            .map_err(|error| status_from_error(&error))?;

        Ok(tonic::Response::new(v1::PowerInstanceResponse {}))
    }

    async fn get_instance_state(
        &self,
        request: tonic::Request<v1::GetInstanceStateRequest>,
    ) -> Result<tonic::Response<v1::InstanceStateResponse>, tonic::Status> {
        let provider_id = request.into_inner().provider_id;
        let provider = self.provider_for_instance(&provider_id).await?;

        let state = provider
            .status(&ExternalId::new(&provider_id))
            .await
            .map_err(|error| status_from_error(&error))?;

        Ok(tonic::Response::new(v1::InstanceStateResponse {
            provider_id,
            state: state_to_proto(state) as i32,
            error_reason: String::new(),
        }))
    }

    type ConsoleStream =
        Pin<Box<dyn Stream<Item = Result<v1::ConsoleOutput, tonic::Status>> + Send>>;

    async fn console(
        &self,
        request: tonic::Request<tonic::Streaming<v1::ConsoleInput>>,
    ) -> Result<tonic::Response<Self::ConsoleStream>, tonic::Status> {
        let mut inputs = request.into_inner();

        // The first message names the instance; the rest is console traffic.
        let first = inputs.next().await.ok_or_else(|| {
            tonic::Status::invalid_argument("a console stream needs an instance")
        })??;

        let provider_id = match first.payload {
            Some(v1::console_input::Payload::Open(open)) => open.provider_id,
            _ => {
                return Err(tonic::Status::invalid_argument(
                    "the first console message must open an instance",
                ));
            }
        };

        let stream = self.open_console(provider_id, inputs).await?;

        Ok(tonic::Response::new(Box::pin(stream)))
    }

    type DownloadMediaStream = crate::parity::ProgressStream;
    type CreateTemplateStream = crate::parity::ProgressStream;
    type RebuildStream = crate::parity::ProgressStream;
    type CloneStream = crate::parity::ProgressStream;
    type ResizeStream = crate::parity::ProgressStream;
    type MigrateStream = crate::parity::ProgressStream;
    type ExportInstanceStream = crate::parity::TransferStream;
    type ImportInstanceStream = crate::parity::TransferStream;
    type RunInstallScriptStream = crate::parity::ProgressStream;
    type CreateBackupStream = crate::parity::BackupStream;

    async fn list_media(
        &self,
        request: tonic::Request<v1::ListMediaRequest>,
    ) -> Result<tonic::Response<v1::ListMediaResponse>, tonic::Status> {
        self.parity_list_media(request.into_inner()).await
    }

    async fn list_os_images(
        &self,
        request: tonic::Request<v1::ListOsImagesRequest>,
    ) -> Result<tonic::Response<v1::ListOsImagesResponse>, tonic::Status> {
        self.parity_list_os_images(request.into_inner()).await
    }

    async fn download_media(
        &self,
        request: tonic::Request<v1::DownloadMediaRequest>,
    ) -> Result<tonic::Response<Self::DownloadMediaStream>, tonic::Status> {
        self.parity_download_media(request.into_inner())
    }

    async fn delete_media(
        &self,
        request: tonic::Request<v1::DeleteMediaRequest>,
    ) -> Result<tonic::Response<v1::DeleteMediaResponse>, tonic::Status> {
        self.parity_delete_media(request.into_inner()).await
    }

    async fn create_template(
        &self,
        request: tonic::Request<v1::CreateTemplateRequest>,
    ) -> Result<tonic::Response<Self::CreateTemplateStream>, tonic::Status> {
        self.parity_create_template(request.into_inner()).await
    }

    async fn attach_iso(
        &self,
        request: tonic::Request<v1::AttachIsoRequest>,
    ) -> Result<tonic::Response<v1::AttachIsoResponse>, tonic::Status> {
        self.parity_attach_iso(request.into_inner()).await
    }

    async fn detach_iso(
        &self,
        request: tonic::Request<v1::DetachIsoRequest>,
    ) -> Result<tonic::Response<v1::DetachIsoResponse>, tonic::Status> {
        self.parity_detach_iso(request.into_inner()).await
    }

    async fn list_pools(
        &self,
        _request: tonic::Request<v1::ListPoolsRequest>,
    ) -> Result<tonic::Response<v1::ListPoolsResponse>, tonic::Status> {
        self.parity_list_pools().await
    }

    async fn create_volume(
        &self,
        request: tonic::Request<v1::CreateVolumeRequest>,
    ) -> Result<tonic::Response<v1::VolumeResponse>, tonic::Status> {
        self.parity_create_volume(request.into_inner()).await
    }

    async fn delete_volume(
        &self,
        request: tonic::Request<v1::DeleteVolumeRequest>,
    ) -> Result<tonic::Response<v1::DeleteVolumeResponse>, tonic::Status> {
        self.parity_delete_volume(request.into_inner()).await
    }

    async fn resize_volume(
        &self,
        request: tonic::Request<v1::ResizeVolumeRequest>,
    ) -> Result<tonic::Response<v1::VolumeResponse>, tonic::Status> {
        self.parity_resize_volume(request.into_inner()).await
    }

    async fn resize_disk(
        &self,
        request: tonic::Request<v1::ResizeDiskRequest>,
    ) -> Result<tonic::Response<v1::ResizeDiskResponse>, tonic::Status> {
        self.parity_resize_disk(request.into_inner()).await
    }

    async fn list_orphaned_disks(
        &self,
        _request: tonic::Request<v1::ListOrphanedDisksRequest>,
    ) -> Result<tonic::Response<v1::ListOrphanedDisksResponse>, tonic::Status> {
        self.parity_list_orphaned_disks().await
    }

    async fn remove_orphaned_disk(
        &self,
        request: tonic::Request<v1::RemoveOrphanedDiskRequest>,
    ) -> Result<tonic::Response<v1::RemoveOrphanedDiskResponse>, tonic::Status> {
        self.parity_remove_orphaned_disk(request.into_inner()).await
    }

    async fn list_smart(
        &self,
        _request: tonic::Request<v1::ListSmartRequest>,
    ) -> Result<tonic::Response<v1::ListSmartResponse>, tonic::Status> {
        self.parity_list_smart().await
    }

    async fn list_raid(
        &self,
        _request: tonic::Request<v1::ListRaidRequest>,
    ) -> Result<tonic::Response<v1::ListRaidResponse>, tonic::Status> {
        self.parity_list_raid().await
    }

    async fn rebuild(
        &self,
        request: tonic::Request<v1::RebuildRequest>,
    ) -> Result<tonic::Response<Self::RebuildStream>, tonic::Status> {
        self.parity_rebuild(request.into_inner()).await
    }

    async fn clone(
        &self,
        request: tonic::Request<v1::CloneRequest>,
    ) -> Result<tonic::Response<Self::CloneStream>, tonic::Status> {
        self.parity_clone(request.into_inner()).await
    }

    async fn rescue(
        &self,
        request: tonic::Request<v1::RescueRequest>,
    ) -> Result<tonic::Response<v1::RescueResponse>, tonic::Status> {
        self.parity_rescue(request.into_inner()).await
    }

    async fn disable_rescue(
        &self,
        request: tonic::Request<v1::DisableRescueRequest>,
    ) -> Result<tonic::Response<v1::DisableRescueResponse>, tonic::Status> {
        self.parity_disable_rescue(request.into_inner()).await
    }

    async fn resize(
        &self,
        request: tonic::Request<v1::ResizeRequest>,
    ) -> Result<tonic::Response<Self::ResizeStream>, tonic::Status> {
        self.parity_resize(request.into_inner()).await
    }

    async fn migrate(
        &self,
        request: tonic::Request<v1::MigrateRequest>,
    ) -> Result<tonic::Response<Self::MigrateStream>, tonic::Status> {
        self.parity_migrate(request.into_inner()).await
    }

    async fn migrate_disk(
        &self,
        request: tonic::Request<v1::MigrateDiskRequest>,
    ) -> Result<tonic::Response<v1::MigrateDiskResponse>, tonic::Status> {
        self.parity_migrate_disk(request.into_inner()).await
    }

    async fn cancel_transfer(
        &self,
        request: tonic::Request<v1::CancelTransferRequest>,
    ) -> Result<tonic::Response<v1::CancelTransferResponse>, tonic::Status> {
        self.parity_cancel_transfer(request.into_inner()).await
    }

    async fn export_instance(
        &self,
        request: tonic::Request<v1::ExportInstanceRequest>,
    ) -> Result<tonic::Response<Self::ExportInstanceStream>, tonic::Status> {
        self.parity_export_instance(request.into_inner()).await
    }

    async fn import_instance(
        &self,
        request: tonic::Request<v1::ImportInstanceRequest>,
    ) -> Result<tonic::Response<Self::ImportInstanceStream>, tonic::Status> {
        self.parity_import_instance(request.into_inner()).await
    }

    async fn set_hostname(
        &self,
        request: tonic::Request<v1::SetHostnameRequest>,
    ) -> Result<tonic::Response<v1::SetHostnameResponse>, tonic::Status> {
        self.parity_set_hostname(request.into_inner()).await
    }

    async fn set_root_password(
        &self,
        request: tonic::Request<v1::SetRootPasswordRequest>,
    ) -> Result<tonic::Response<v1::SetRootPasswordResponse>, tonic::Status> {
        self.parity_set_root_password(request.into_inner()).await
    }

    async fn update_instance_config(
        &self,
        request: tonic::Request<v1::UpdateInstanceConfigRequest>,
    ) -> Result<tonic::Response<v1::UpdateInstanceConfigResponse>, tonic::Status> {
        self.parity_update_instance_config(request.into_inner())
            .await
    }

    async fn run_install_script(
        &self,
        request: tonic::Request<v1::RunInstallScriptRequest>,
    ) -> Result<tonic::Response<Self::RunInstallScriptStream>, tonic::Status> {
        self.parity_run_install_script(request.into_inner()).await
    }

    async fn set_instance_suspended(
        &self,
        request: tonic::Request<v1::SetInstanceSuspendedRequest>,
    ) -> Result<tonic::Response<v1::SetInstanceSuspendedResponse>, tonic::Status> {
        self.parity_set_instance_suspended(request.into_inner())
            .await
    }

    async fn get_install_logs(
        &self,
        request: tonic::Request<v1::GetInstallLogsRequest>,
    ) -> Result<tonic::Response<v1::GetInstallLogsResponse>, tonic::Status> {
        self.parity_get_install_logs(request.into_inner()).await
    }

    async fn restore_backup(
        &self,
        request: tonic::Request<v1::RestoreBackupRequest>,
    ) -> Result<tonic::Response<v1::RestoreBackupResponse>, tonic::Status> {
        self.parity_restore_backup(request.into_inner()).await
    }

    async fn apply_firewall(
        &self,
        request: tonic::Request<v1::ApplyFirewallRequest>,
    ) -> Result<tonic::Response<v1::ApplyFirewallResponse>, tonic::Status> {
        self.parity_apply_firewall(request.into_inner()).await
    }

    async fn remove_firewall(
        &self,
        request: tonic::Request<v1::RemoveFirewallRequest>,
    ) -> Result<tonic::Response<v1::RemoveFirewallResponse>, tonic::Status> {
        self.parity_remove_firewall(request.into_inner()).await
    }

    async fn get_instance_firewall(
        &self,
        request: tonic::Request<v1::GetInstanceFirewallRequest>,
    ) -> Result<tonic::Response<v1::InstanceFirewallState>, tonic::Status> {
        self.parity_get_instance_firewall(request.into_inner())
            .await
    }

    async fn add_dynamic_mapping(
        &self,
        request: tonic::Request<v1::AddDynamicMappingRequest>,
    ) -> Result<tonic::Response<v1::AddDynamicMappingResponse>, tonic::Status> {
        self.parity_add_dynamic_mapping(request.into_inner()).await
    }

    async fn remove_dynamic_mapping(
        &self,
        request: tonic::Request<v1::RemoveDynamicMappingRequest>,
    ) -> Result<tonic::Response<v1::RemoveDynamicMappingResponse>, tonic::Status> {
        self.parity_remove_dynamic_mapping(request.into_inner())
            .await
    }

    async fn configure_vpc_subnet(
        &self,
        request: tonic::Request<v1::ConfigureVpcSubnetRequest>,
    ) -> Result<tonic::Response<v1::ConfigureVpcSubnetResponse>, tonic::Status> {
        self.parity_configure_vpc_subnet(request.into_inner()).await
    }

    async fn configure_vpc_tunnel(
        &self,
        request: tonic::Request<v1::ConfigureVpcTunnelRequest>,
    ) -> Result<tonic::Response<v1::ConfigureVpcTunnelResponse>, tonic::Status> {
        self.parity_configure_vpc_tunnel(request.into_inner()).await
    }

    async fn rebuild_dhcp(
        &self,
        request: tonic::Request<v1::RebuildDhcpRequest>,
    ) -> Result<tonic::Response<v1::RebuildDhcpResponse>, tonic::Status> {
        self.parity_rebuild_dhcp(request.into_inner()).await
    }

    async fn get_bandwidth_usage(
        &self,
        request: tonic::Request<v1::GetBandwidthUsageRequest>,
    ) -> Result<tonic::Response<v1::GetBandwidthUsageResponse>, tonic::Status> {
        self.parity_get_bandwidth_usage(request.into_inner()).await
    }

    async fn apply_speed_caps(
        &self,
        request: tonic::Request<v1::ApplySpeedCapsRequest>,
    ) -> Result<tonic::Response<v1::ApplySpeedCapsResponse>, tonic::Status> {
        self.parity_apply_speed_caps(request.into_inner()).await
    }

    async fn open_vnc(
        &self,
        request: tonic::Request<v1::OpenVncRequest>,
    ) -> Result<tonic::Response<v1::VncSessionResponse>, tonic::Status> {
        self.parity_open_vnc(request.into_inner()).await
    }

    async fn set_vnc_password(
        &self,
        request: tonic::Request<v1::SetVncPasswordRequest>,
    ) -> Result<tonic::Response<v1::SetVncPasswordResponse>, tonic::Status> {
        self.parity_set_vnc_password(request.into_inner()).await
    }

    async fn list_vnc_keymaps(
        &self,
        _request: tonic::Request<v1::ListVncKeymapsRequest>,
    ) -> Result<tonic::Response<v1::ListVncKeymapsResponse>, tonic::Status> {
        self.parity_list_vnc_keymaps()
    }

    async fn list_passthrough_devices(
        &self,
        _request: tonic::Request<v1::ListPassthroughDevicesRequest>,
    ) -> Result<tonic::Response<v1::ListPassthroughDevicesResponse>, tonic::Status> {
        self.parity_list_passthrough_devices().await
    }

    async fn attach_passthrough_device(
        &self,
        request: tonic::Request<v1::AttachPassthroughDeviceRequest>,
    ) -> Result<tonic::Response<v1::AttachPassthroughDeviceResponse>, tonic::Status> {
        self.parity_attach_passthrough_device(request.into_inner())
            .await
    }

    async fn detach_passthrough_device(
        &self,
        request: tonic::Request<v1::DetachPassthroughDeviceRequest>,
    ) -> Result<tonic::Response<v1::DetachPassthroughDeviceResponse>, tonic::Status> {
        self.parity_detach_passthrough_device(request.into_inner())
            .await
    }

    async fn exec_instance(
        &self,
        request: tonic::Request<v1::ExecInstanceRequest>,
    ) -> Result<tonic::Response<v1::ExecInstanceResponse>, tonic::Status> {
        self.parity_exec_instance(request.into_inner()).await
    }

    async fn list_files(
        &self,
        request: tonic::Request<v1::ListFilesRequest>,
    ) -> Result<tonic::Response<v1::ListFilesResponse>, tonic::Status> {
        self.parity_list_files(request.into_inner()).await
    }

    async fn search_files(
        &self,
        request: tonic::Request<v1::SearchFilesRequest>,
    ) -> Result<tonic::Response<v1::SearchFilesResponse>, tonic::Status> {
        self.parity_search_files(request.into_inner()).await
    }

    async fn read_file(
        &self,
        request: tonic::Request<v1::ReadFileRequest>,
    ) -> Result<tonic::Response<v1::ReadFileResponse>, tonic::Status> {
        self.parity_read_file(request.into_inner()).await
    }

    async fn write_file(
        &self,
        request: tonic::Request<v1::WriteFileRequest>,
    ) -> Result<tonic::Response<v1::WriteFileResponse>, tonic::Status> {
        self.parity_write_file(request.into_inner()).await
    }

    async fn create_directory(
        &self,
        request: tonic::Request<v1::CreateDirectoryRequest>,
    ) -> Result<tonic::Response<v1::CreateDirectoryResponse>, tonic::Status> {
        self.parity_create_directory(request.into_inner()).await
    }

    async fn rename_file(
        &self,
        request: tonic::Request<v1::RenameFileRequest>,
    ) -> Result<tonic::Response<v1::RenameFileResponse>, tonic::Status> {
        self.parity_rename_file(request.into_inner()).await
    }

    async fn copy_file(
        &self,
        request: tonic::Request<v1::CopyFileRequest>,
    ) -> Result<tonic::Response<v1::CopyFileResponse>, tonic::Status> {
        self.parity_copy_file(request.into_inner()).await
    }

    async fn delete_files(
        &self,
        request: tonic::Request<v1::DeleteFilesRequest>,
    ) -> Result<tonic::Response<v1::DeleteFilesResponse>, tonic::Status> {
        self.parity_delete_files(request.into_inner()).await
    }

    async fn chmod_file(
        &self,
        request: tonic::Request<v1::ChmodFileRequest>,
    ) -> Result<tonic::Response<v1::ChmodFileResponse>, tonic::Status> {
        self.parity_chmod_file(request.into_inner()).await
    }

    async fn compress_files(
        &self,
        request: tonic::Request<v1::CompressFilesRequest>,
    ) -> Result<tonic::Response<v1::CompressFilesResponse>, tonic::Status> {
        self.parity_compress_files(request.into_inner()).await
    }

    async fn decompress_file(
        &self,
        request: tonic::Request<v1::DecompressFileRequest>,
    ) -> Result<tonic::Response<v1::DecompressFileResponse>, tonic::Status> {
        self.parity_decompress_file(request.into_inner()).await
    }

    async fn pull_file(
        &self,
        request: tonic::Request<v1::PullFileRequest>,
    ) -> Result<tonic::Response<v1::PullFileResponse>, tonic::Status> {
        self.parity_pull_file(request.into_inner()).await
    }

    async fn download_file(
        &self,
        request: tonic::Request<v1::DownloadFileRequest>,
    ) -> Result<tonic::Response<v1::DownloadFileResponse>, tonic::Status> {
        self.parity_download_file(request.into_inner()).await
    }

    async fn upload_file(
        &self,
        request: tonic::Request<v1::UploadFileRequest>,
    ) -> Result<tonic::Response<v1::UploadFileResponse>, tonic::Status> {
        self.parity_upload_file(request.into_inner()).await
    }

    async fn create_backup(
        &self,
        request: tonic::Request<v1::CreateBackupRequest>,
    ) -> Result<tonic::Response<Self::CreateBackupStream>, tonic::Status> {
        self.parity_create_backup(request.into_inner()).await
    }

    async fn delete_backup(
        &self,
        request: tonic::Request<v1::DeleteBackupRequest>,
    ) -> Result<tonic::Response<v1::DeleteBackupResponse>, tonic::Status> {
        self.parity_delete_backup(request.into_inner()).await
    }

    async fn download_backup(
        &self,
        request: tonic::Request<v1::DownloadBackupRequest>,
    ) -> Result<tonic::Response<v1::DownloadBackupResponse>, tonic::Status> {
        self.parity_download_backup(request.into_inner()).await
    }

    async fn drain_activity(
        &self,
        _request: tonic::Request<v1::DrainActivityRequest>,
    ) -> Result<tonic::Response<v1::DrainActivityResponse>, tonic::Status> {
        let records = self
            .registry
            .drain_activity()
            .into_iter()
            .map(|record| v1::ActivityRecord {
                user: record.user.unwrap_or_default(),
                server: record.server.unwrap_or_default(),
                event: record.event,
                metadata_json: record.metadata_json,
                ip: record.ip.unwrap_or_default(),
                timestamp: record.timestamp.unwrap_or_default(),
            })
            .collect();
        Ok(tonic::Response::new(v1::DrainActivityResponse { records }))
    }
}
