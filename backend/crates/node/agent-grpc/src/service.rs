//! The `NodeAgent` service: every RPC, over a [`ProviderRegistry`].
//!
//! The service holds no business rules of its own. It reads the request, asks
//! the registry for the provider serving the kind, forwards the call, and maps
//! the answer back to the protocol. Any rule it enforced here would be invisible
//! to the panel's own tests.

use std::collections::BTreeMap;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::Duration;

use agent_core::observed_state::{
    BootId, FirewallEnforcement, NodeHealth, ObservedState, ObservedStateTracker,
};
use agent_core::{
    CapabilityOperation, CapabilityScope, CapabilitySnapshot, CapabilityState, ConsoleInput,
    ConsoleSession, DEFAULT_RESYNC_INTERVAL, DEFAULT_UPLOAD_LIMIT_BYTES, ExternalId,
    FileTunnelAttachment, InstanceFirewallProvider, InstanceKind, InstanceRef, InstanceStats,
    NodeDiagnostics, NodeEventHub, NodeGrantAuthority, NodeRuntime, NodeStats, NodeSystemInfo,
    OperationError, OperationLedger, ProviderRegistry, TransferTunnelAttachment, TunnelAttachments,
    TunnelKind, TunnelLimits, TunnelManager,
};
use futures::{Stream, StreamExt};
use leaf_kernel::clock::{Clock, SystemClock};
use leaf_kernel::error::DomainError;
use leaf_kernel::grants::GrantPublicKey;
use leaf_proto::agent::v1;
use leaf_proto::agent::v1::node_agent_server::NodeAgent;
use node_config::ApplyEngine;
use node_transport::ExporterBinding;
use pq_envelope::{NodePublicKey, NodeStaticKey};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use crate::mapping::{
    capability_snapshot_to_proto, instance_ref_from_proto, kind_to_proto, power_from_proto,
    spec_from_proto, state_to_proto, status_from_error,
};
use crate::operations::{
    Mutation, MutationRecorder, MutationStart, MutationStream, begin_mutation, replay_stream,
    run_stream, run_unary,
};

use crate::config::NodeConfigApply;
pub(crate) use crate::envelope::exporter_from_request;
use crate::observed::ObservedStateSource;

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
    runtime: Arc<NodeRuntime>,
    identity: NodeIdentity,
    timing: StreamTiming,
    node_stats: Arc<dyn NodeStatsSource>,
    system: Arc<dyn NodeSystemSource>,
    node_config: Arc<RwLock<Option<v1::UpdateNodeConfigRequest>>>,
    upload_limit_bytes: Arc<AtomicU64>,
    operations: Arc<OperationLedger>,
    clock: Arc<dyn Clock>,
    tunnels: TunnelManager,
    grant_authority: Option<Arc<NodeGrantAuthority>>,
    events: Arc<NodeEventHub>,
    session_control: Arc<agent_core::SessionControlHub>,
    pq_key: Arc<OnceLock<Arc<NodeStaticKey>>>,
    vnc_endpoint: Option<(String, u16)>,
    observed: OnceLock<ObservedStateSource>,
    config_apply: Option<Arc<dyn NodeConfigApply>>,
    resync_interval: Duration,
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
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        Self {
            registry: Arc::clone(&registry),
            runtime: Arc::new(NodeRuntime::new(registry)),
            identity,
            timing: StreamTiming::default(),
            node_stats,
            system,
            node_config: Arc::new(RwLock::new(None)),
            upload_limit_bytes: Arc::new(AtomicU64::new(DEFAULT_UPLOAD_LIMIT_BYTES)),
            operations: Arc::new(OperationLedger::in_memory()),
            tunnels: TunnelManager::new(Arc::clone(&clock)),
            grant_authority: None,
            events: Arc::new(NodeEventHub::new()),
            session_control: Arc::new(agent_core::SessionControlHub::new()),
            clock,
            pq_key: Arc::new(OnceLock::new()),
            vnc_endpoint: None,
            observed: OnceLock::new(),
            config_apply: None,
            resync_interval: DEFAULT_RESYNC_INTERVAL,
        }
    }

    /// Build the service over a prepared runtime.
    #[must_use]
    pub fn with_runtime(mut self, runtime: Arc<NodeRuntime>) -> Self {
        self.runtime = runtime;
        self
    }

    /// Attach the node-level instance firewall provider.
    #[must_use]
    pub fn with_firewall(mut self, firewall: Arc<dyn InstanceFirewallProvider>) -> Self {
        self.runtime = Arc::new(self.runtime.as_ref().clone().with_firewall(firewall));
        self
    }

    /// Replace the operation ledger that deduplicates mutating requests.
    #[must_use]
    pub fn with_operation_ledger(mut self, ledger: Arc<OperationLedger>) -> Self {
        self.operations = ledger;
        self
    }

    /// Persist operation outcomes in the file at `path`.
    ///
    /// # Errors
    ///
    /// Returns [`OperationError`] when the file cannot be opened or parsed.
    pub fn with_operation_store_path(
        mut self,
        path: impl AsRef<Path>,
    ) -> Result<Self, OperationError> {
        self.operations = Arc::new(OperationLedger::open_file(path.as_ref())?);
        Ok(self)
    }

    /// Use `clock` for operation deadlines, record timestamps, and tunnel
    /// audit times.
    #[must_use]
    pub fn with_clock(mut self, clock: Arc<dyn Clock>) -> Self {
        self.tunnels = self.tunnels.with_clock(Arc::clone(&clock));
        self.clock = clock;
        self
    }

    /// Replace the tunnel manager envelope streams open through.
    #[must_use]
    pub fn with_tunnel_manager(mut self, manager: TunnelManager) -> Self {
        self.tunnels = manager;
        self
    }

    /// Open tunnel attachments from `attachments`.
    #[must_use]
    pub fn with_tunnel_attachments(mut self, attachments: TunnelAttachments) -> Self {
        self.tunnels = self.tunnels.with_attachments(attachments);
        self
    }

    /// Share the direct-session control hub used by the VNC and SFTP
    /// endpoints for panel consultation and revocation.
    #[must_use]
    pub fn with_session_control(mut self, hub: Arc<agent_core::SessionControlHub>) -> Self {
        self.session_control = hub;
        self
    }

    /// The direct-session control hub this service shares with endpoints.
    #[must_use]
    pub fn session_control(&self) -> Arc<agent_core::SessionControlHub> {
        Arc::clone(&self.session_control)
    }

    /// Set the node's authenticated VNC endpoint returned to the panel.
    #[must_use]
    pub fn with_vnc_endpoint(mut self, host: String, port: u16) -> Self {
        self.vnc_endpoint = Some((host, port));
        self
    }

    pub(crate) fn vnc_endpoint(&self) -> Option<&(String, u16)> {
        self.vnc_endpoint.as_ref()
    }

    /// Apply `limits` to every tunnel stream.
    #[must_use]
    pub fn with_tunnel_limits(mut self, limits: TunnelLimits) -> Self {
        self.tunnels = self.tunnels.with_limits(limits);
        self
    }

    /// Verify tunnel capabilities with the panel's public grant key for this
    /// node. Without a key every tunnel open is refused.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the key is not a valid
    /// Ed25519 public key.
    pub fn with_grant_public_key(mut self, key: GrantPublicKey) -> Result<Self, DomainError> {
        let authority = Arc::new(NodeGrantAuthority::for_node(
            key,
            self.identity.node_id.clone(),
        )?);
        self.tunnels = self.tunnels.with_authority(Arc::clone(&authority));
        self.grant_authority = Some(authority);
        Ok(self)
    }

    /// Register the node's file tunnel attachment over the provider registry
    /// and the node's live upload limit.
    #[must_use]
    pub fn with_file_tunnel_attachment(mut self) -> Self {
        let attachment = FileTunnelAttachment::new(
            Arc::clone(&self.registry),
            Arc::clone(&self.upload_limit_bytes),
        );
        self.tunnels = self
            .tunnels
            .with_attachment(TunnelKind::File, Arc::new(attachment));
        self
    }

    /// Set the node's static post-quantum key used for envelope handshakes.
    ///
    /// Without this, the first envelope handshake generates one lazily.
    #[must_use]
    pub fn with_pq_key(self, key: NodeStaticKey) -> Self {
        let _ = self.pq_key.set(Arc::new(key));
        self
    }

    /// The node's static post-quantum public key.
    #[must_use]
    pub fn pq_public_key(&self) -> NodePublicKey {
        self.pq_key().public_key()
    }

    fn pq_key(&self) -> &NodeStaticKey {
        self.pq_key
            .get_or_init(|| Arc::new(NodeStaticKey::generate()))
    }

    /// Stream observed state from `tracker`.
    ///
    /// Without this, the service builds a default tracker at the first
    /// observed-state request from the runtime's capabilities and the node
    /// identity.
    #[must_use]
    pub fn with_observed_state(self, tracker: Arc<ObservedStateTracker>) -> Self {
        let _ = self.observed.set(ObservedStateSource::new(tracker));
        self
    }

    /// Apply pushed node configuration revisions through `apply`.
    ///
    /// Without this, an `ApplyConfig` control is answered with a structured
    /// failed result instead of being accepted.
    #[must_use]
    pub fn with_config_apply(mut self, apply: Arc<dyn NodeConfigApply>) -> Self {
        self.config_apply = Some(apply);
        self
    }

    /// Apply pushed node configuration revisions through the `node-config`
    /// engine.
    #[must_use]
    pub fn with_config_engine(self, engine: Arc<ApplyEngine>) -> Self {
        self.with_config_apply(engine)
    }

    /// How often a subscribed panel receives a periodic full snapshot.
    ///
    /// Zero keeps the default interval.
    #[must_use]
    pub fn with_resync_interval(mut self, interval: Duration) -> Self {
        if !interval.is_zero() {
            self.resync_interval = interval;
        }
        self
    }

    /// The observed-state source this service streams from.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn observed_state_source(&self) -> ObservedStateSource {
        self.observed_source().clone()
    }

    fn observed_source(&self) -> &ObservedStateSource {
        self.observed.get_or_init(|| {
            let tracker = default_observed_tracker(&self.runtime, &self.identity);
            ObservedStateSource::new(Arc::new(tracker))
        })
    }

    /// Serve one envelope stream over `incoming`.
    ///
    /// # Errors
    ///
    /// Returns [`tonic::Status`] when the handshake frame is missing, malformed,
    /// or fails to verify against the node's static key and TLS exporter.
    pub(crate) async fn serve_envelope<S>(
        &self,
        exporter: &ExporterBinding,
        incoming: S,
    ) -> Result<
        impl Stream<Item = Result<v1::EnvelopeFrame, tonic::Status>> + Send + use<S>,
        tonic::Status,
    >
    where
        S: Stream<Item = Result<v1::EnvelopeFrame, tonic::Status>> + Send + 'static,
    {
        crate::envelope::serve(
            self.pq_key(),
            crate::envelope::EnvelopeContext {
                runtime: &self.runtime,
                tunnels: &self.tunnels,
                session_control: Some(&self.session_control),
                events: Some(&self.events),
                observed: self.observed_source(),
                config: self.config_apply.as_ref(),
                resync_interval: self.resync_interval,
                clock: &self.clock,
                exporter,
            },
            incoming,
        )
        .await
    }

    /// The node runtime behind this service.
    #[must_use]
    pub(crate) fn runtime(&self) -> &NodeRuntime {
        &self.runtime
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
    /// Register the node's transfer tunnel attachment over the provider
    /// registry and the node event hub.
    #[must_use]
    pub fn with_transfer_tunnel_attachment(mut self) -> Self {
        let attachment = TransferTunnelAttachment::new(
            Arc::clone(&self.registry),
            Arc::clone(&self.events) as Arc<dyn agent_core::TransferEventSink>,
        );
        self.tunnels = self
            .tunnels
            .with_attachment(TunnelKind::Transfer, Arc::new(attachment));
        self
    }
    /// The node event hub transfer callbacks publish through.
    #[must_use]
    pub fn event_hub(&self) -> Arc<NodeEventHub> {
        Arc::clone(&self.events)
    }

    /// Share a durable node event outbox with the shim and transfer sinks.
    #[must_use]
    pub fn with_event_hub(mut self, hub: Arc<NodeEventHub>) -> Self {
        self.events = hub;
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

    /// Run a unary mutation through the deduplication gate.
    async fn run_mutation<M, R, F, Fut>(
        &self,
        request: M,
        work: F,
    ) -> Result<tonic::Response<R>, tonic::Status>
    where
        M: Mutation,
        R: prost::Message + Default,
        F: FnOnce(M) -> Fut,
        Fut: Future<Output = Result<R, tonic::Status>>,
    {
        run_unary(&self.operations, &self.clock, request, work).await
    }

    /// Run a server-streaming mutation through the deduplication gate.
    async fn run_stream_mutation<M, R, S, F, Fut>(
        &self,
        request: M,
        work: F,
    ) -> Result<tonic::Response<MutationStream<R>>, tonic::Status>
    where
        M: Mutation,
        R: prost::Message + Default + 'static,
        S: Stream<Item = Result<R, tonic::Status>> + Send + 'static,
        F: FnOnce(M, MutationRecorder) -> Fut,
        Fut: Future<Output = Result<S, tonic::Status>>,
    {
        run_stream(&self.operations, &self.clock, request, work).await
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
    /// The public-only authority that verifies panel grants.
    ///
    /// # Errors
    ///
    /// Returns `PERMISSION_DENIED` when the agent has no panel grant key.
    pub(crate) fn grant_authority(&self) -> Result<&NodeGrantAuthority, tonic::Status> {
        self.grant_authority
            .as_deref()
            .ok_or_else(|| status_from_error(&DomainError::Forbidden))
    }

    /// The service clock used to check grant expiry.
    #[must_use]
    pub(crate) fn now(&self) -> jiff::Timestamp {
        self.clock.now()
    }

    /// Refuse an operation whose capability is unavailable or unsupported.
    fn check_capability(
        &self,
        scope: CapabilityScope,
        operation: CapabilityOperation,
    ) -> Result<(), tonic::Status> {
        match self.runtime.capabilities().get(scope, operation) {
            Some(CapabilityState::Ready) | None => Ok(()),
            Some(CapabilityState::Unavailable { reason }) => {
                Err(status_from_error(&DomainError::unavailable(reason.clone())))
            }
            Some(CapabilityState::Unsupported) => {
                let name = match scope {
                    CapabilityScope::Instance(kind) => {
                        format!("{} for {kind}", operation.as_str())
                    }
                    CapabilityScope::Node => operation.as_str().to_owned(),
                };
                Err(status_from_error(&DomainError::unsupported(name)))
            }
        }
    }

    fn check_instance_capability(
        &self,
        kind: InstanceKind,
        operation: CapabilityOperation,
    ) -> Result<(), tonic::Status> {
        self.check_capability(CapabilityScope::Instance(kind), operation)
    }

    /// The instance a request addresses: the typed `instance` field when set,
    /// otherwise the legacy provider id and optional legacy kind name.
    async fn request_instance(
        &self,
        instance: Option<&v1::InstanceRef>,
        legacy_provider_id: &str,
        legacy_kind: Option<&str>,
    ) -> Result<InstanceRef, tonic::Status> {
        if let Some(instance) = instance {
            return instance_ref_from_proto(instance).map_err(|error| status_from_error(&error));
        }
        let id = ExternalId::new(legacy_provider_id);
        let kind = match legacy_kind {
            Some(kind) if !kind.trim().is_empty() => {
                InstanceKind::from_str(kind).map_err(|error| status_from_error(&error))?
            }
            _ => {
                let provider = self
                    .registry
                    .for_instance(&id)
                    .await
                    .map_err(|error| status_from_error(&error))?;
                provider
                    .kinds()
                    .first()
                    .copied()
                    .ok_or_else(|| status_from_error(&DomainError::not_found("instance")))?
            }
        };
        InstanceRef::new(kind, id).map_err(|error| status_from_error(&error))
    }

    /// Resolve an instance-addressed request and check its capability.
    pub(crate) async fn typed_instance(
        &self,
        operation: CapabilityOperation,
        instance: Option<&v1::InstanceRef>,
        legacy_provider_id: &str,
    ) -> Result<InstanceRef, tonic::Status> {
        let reference = self
            .request_instance(instance, legacy_provider_id, None)
            .await?;
        self.check_instance_capability(reference.kind(), operation)?;
        Ok(reference)
    }

    /// Resolve an instance-addressed request for a registry-dispatched handler,
    /// checking its capability and that the kind's provider owns the id.
    pub(crate) async fn owned_reference(
        &self,
        operation: CapabilityOperation,
        instance: Option<&v1::InstanceRef>,
        legacy_provider_id: &str,
    ) -> Result<InstanceRef, tonic::Status> {
        let reference = self
            .typed_instance(operation, instance, legacy_provider_id)
            .await?;
        if instance.is_some() {
            self.runtime
                .instances()
                .status(reference.clone())
                .await
                .map_err(|error| status_from_error(&error))?;
        }
        Ok(reference)
    }

    /// Resolve an instance-addressed request for a registry-dispatched
    /// handler, checking its capability and that the kind's provider owns the
    /// id.
    pub(crate) async fn owned_instance(
        &self,
        operation: CapabilityOperation,
        instance: Option<&v1::InstanceRef>,
        legacy_provider_id: &str,
    ) -> Result<ExternalId, tonic::Status> {
        self.owned_reference(operation, instance, legacy_provider_id)
            .await
            .map(InstanceRef::into_id)
    }

    /// Verify a typed instance reference's local ownership without a capability
    /// check, for handlers that dispatch by provider id.
    pub(crate) async fn verify_instance_if_typed(
        &self,
        instance: Option<&v1::InstanceRef>,
    ) -> Result<(), tonic::Status> {
        if let Some(instance) = instance {
            let reference =
                instance_ref_from_proto(instance).map_err(|error| status_from_error(&error))?;
            self.runtime
                .instances()
                .status(reference)
                .await
                .map_err(|error| status_from_error(&error))?;
        }
        Ok(())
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
        let instance = self.request_instance(None, &provider_id, None).await?;
        self.open_console_ref(instance, inputs).await
    }

    /// Attach a console to a typed instance reference after checking ownership
    /// and the console capability.
    ///
    /// # Errors
    ///
    /// Returns [`tonic::Status`] when the reference's provider does not own the
    /// instance or does not serve consoles.
    pub async fn open_console_ref<S>(
        &self,
        instance: InstanceRef,
        inputs: S,
    ) -> Result<impl Stream<Item = Result<v1::ConsoleOutput, tonic::Status>> + 'static, tonic::Status>
    where
        S: Stream<Item = Result<v1::ConsoleInput, tonic::Status>> + Send + Unpin + 'static,
    {
        self.check_instance_capability(instance.kind(), CapabilityOperation::Console)?;
        let ConsoleSession { output, input } = self
            .runtime
            .instances()
            .console(instance)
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
    ) -> Result<crate::parity::ProgressStream, tonic::Status> {
        let recorder = match begin_mutation(&self.operations, self.clock.as_ref(), request)? {
            MutationStart::Replay(outcome) => {
                return replay_stream::<v1::ProvisionProgress>(outcome);
            }
            MutationStart::Proceed(id) => {
                MutationRecorder::new(Arc::clone(&self.operations), Arc::clone(&self.clock), id)
            }
        };

        let prepared = request
            .spec
            .as_ref()
            .ok_or_else(|| tonic::Status::invalid_argument("a create request needs a spec"))
            .and_then(|spec| spec_from_proto(spec).map_err(|error| status_from_error(&error)))
            .and_then(|spec| {
                self.check_instance_capability(spec.kind(), CapabilityOperation::InstanceCreate)?;
                Ok(spec)
            });

        let spec = match prepared {
            Ok(spec) => spec,
            Err(status) => {
                recorder.fail(&status);
                return Err(status);
            }
        };

        let runtime = self.runtime.clone();
        Ok(Self::spawn_progress(recorder, move |progress| async move {
            runtime.instances().create(spec, progress).await.map(Some)
        }))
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
            .runtime
            .system()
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
            capability_snapshot: Some(capability_snapshot_to_proto(&self.runtime.capabilities())),
        }))
    }

    async fn get_capabilities(
        &self,
        _request: tonic::Request<v1::GetCapabilitiesRequest>,
    ) -> Result<tonic::Response<v1::CapabilitySnapshot>, tonic::Status> {
        Ok(tonic::Response::new(capability_snapshot_to_proto(
            &self.runtime.capabilities(),
        )))
    }

    async fn update_node_config(
        &self,
        request: tonic::Request<v1::UpdateNodeConfigRequest>,
    ) -> Result<tonic::Response<v1::UpdateNodeConfigResponse>, tonic::Status> {
        let config = request.into_inner();
        self.run_mutation(config, |config| async move {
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

            Ok(v1::UpdateNodeConfigResponse {})
        })
        .await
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
        self.check_capability(CapabilityScope::Node, CapabilityOperation::SystemInfo)?;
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
        self.check_capability(CapabilityScope::Node, CapabilityOperation::Diagnostics)?;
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
        let request = request.into_inner();
        let instance = self
            .typed_instance(
                CapabilityOperation::InstanceStats,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let runtime = self.runtime.clone();
        let interval = self.timing.interval;

        let (tx, rx) = mpsc::channel(4);

        tokio::spawn(async move {
            loop {
                match runtime.instances().stats(instance.clone()).await {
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

        Ok(tonic::Response::new(stream))
    }

    async fn delete_instance(
        &self,
        request: tonic::Request<v1::DeleteInstanceRequest>,
    ) -> Result<tonic::Response<v1::DeleteInstanceResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            let provider_id = request.instance.as_ref().map_or_else(
                || request.provider_id.clone(),
                |instance| instance.provider_id.clone(),
            );

            if let Some(instance) = request.instance.as_ref() {
                let reference =
                    instance_ref_from_proto(instance).map_err(|error| status_from_error(&error))?;
                self.check_instance_capability(
                    reference.kind(),
                    CapabilityOperation::InstanceDelete,
                )?;
                self.runtime
                    .instances()
                    .delete(reference)
                    .await
                    .map_err(|error| status_from_error(&error))?;
            } else {
                let id = ExternalId::new(&request.provider_id);
                let kind = if request.kind.is_empty() {
                    match self.registry.for_instance(&id).await {
                        Ok(provider) => provider.kinds().first().copied(),
                        Err(DomainError::NotFound { .. }) => None,
                        Err(error) => return Err(status_from_error(&error)),
                    }
                } else {
                    let kind = InstanceKind::from_str(&request.kind)
                        .map_err(|error| status_from_error(&error))?;
                    self.runtime
                        .system()
                        .kinds()
                        .contains(&kind)
                        .then_some(kind)
                };

                if let Some(kind) = kind {
                    let reference =
                        InstanceRef::new(kind, id).map_err(|error| status_from_error(&error))?;
                    match self.runtime.instances().delete(reference).await {
                        Ok(()) | Err(DomainError::NotFound { .. }) => {}
                        Err(error) => return Err(status_from_error(&error)),
                    }
                }
            }

            let _ = self.runtime.firewall().remove(&provider_id).await;

            Ok(v1::DeleteInstanceResponse {})
        })
        .await
    }

    async fn power_instance(
        &self,
        request: tonic::Request<v1::PowerInstanceRequest>,
    ) -> Result<tonic::Response<v1::PowerInstanceResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            let action =
                power_from_proto(request.action).map_err(|error| status_from_error(&error))?;
            let reference = self
                .typed_instance(
                    CapabilityOperation::InstancePower,
                    request.instance.as_ref(),
                    &request.provider_id,
                )
                .await?;

            self.runtime
                .instances()
                .power(reference, action)
                .await
                .map_err(|error| status_from_error(&error))?;

            Ok(v1::PowerInstanceResponse {})
        })
        .await
    }

    async fn get_instance_state(
        &self,
        request: tonic::Request<v1::GetInstanceStateRequest>,
    ) -> Result<tonic::Response<v1::InstanceStateResponse>, tonic::Status> {
        let request = request.into_inner();
        let reference = self
            .typed_instance(
                CapabilityOperation::InstanceStatus,
                request.instance.as_ref(),
                &request.provider_id,
            )
            .await?;
        let provider_id = reference.id().as_str().to_owned();

        let state = self
            .runtime
            .instances()
            .status(reference)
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

        let Some(v1::console_input::Payload::Open(open)) = first.payload else {
            return Err(tonic::Status::invalid_argument(
                "the first console message must open an instance",
            ));
        };
        let reference = self
            .request_instance(open.instance.as_ref(), &open.provider_id, None)
            .await?;

        let stream = self.open_console_ref(reference, inputs).await?;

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
        let request = request.into_inner();
        self.run_stream_mutation(request, |request, recorder| async move {
            self.parity_download_media(request, recorder)
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn delete_media(
        &self,
        request: tonic::Request<v1::DeleteMediaRequest>,
    ) -> Result<tonic::Response<v1::DeleteMediaResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_delete_media(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn create_template(
        &self,
        request: tonic::Request<v1::CreateTemplateRequest>,
    ) -> Result<tonic::Response<Self::CreateTemplateStream>, tonic::Status> {
        let request = request.into_inner();
        self.run_stream_mutation(request, |request, recorder| async move {
            self.parity_create_template(request, recorder)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn attach_iso(
        &self,
        request: tonic::Request<v1::AttachIsoRequest>,
    ) -> Result<tonic::Response<v1::AttachIsoResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_attach_iso(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn detach_iso(
        &self,
        request: tonic::Request<v1::DetachIsoRequest>,
    ) -> Result<tonic::Response<v1::DetachIsoResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_detach_iso(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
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
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_create_volume(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn delete_volume(
        &self,
        request: tonic::Request<v1::DeleteVolumeRequest>,
    ) -> Result<tonic::Response<v1::DeleteVolumeResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_delete_volume(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn resize_volume(
        &self,
        request: tonic::Request<v1::ResizeVolumeRequest>,
    ) -> Result<tonic::Response<v1::VolumeResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_resize_volume(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn resize_disk(
        &self,
        request: tonic::Request<v1::ResizeDiskRequest>,
    ) -> Result<tonic::Response<v1::ResizeDiskResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_resize_disk(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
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
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_remove_orphaned_disk(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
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
        let request = request.into_inner();
        self.run_stream_mutation(request, |request, recorder| async move {
            self.parity_rebuild(request, recorder)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn clone(
        &self,
        request: tonic::Request<v1::CloneRequest>,
    ) -> Result<tonic::Response<Self::CloneStream>, tonic::Status> {
        let request = request.into_inner();
        self.run_stream_mutation(request, |request, recorder| async move {
            self.parity_clone(request, recorder)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn rescue(
        &self,
        request: tonic::Request<v1::RescueRequest>,
    ) -> Result<tonic::Response<v1::RescueResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_rescue(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn disable_rescue(
        &self,
        request: tonic::Request<v1::DisableRescueRequest>,
    ) -> Result<tonic::Response<v1::DisableRescueResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_disable_rescue(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn resize(
        &self,
        request: tonic::Request<v1::ResizeRequest>,
    ) -> Result<tonic::Response<Self::ResizeStream>, tonic::Status> {
        let request = request.into_inner();
        self.run_stream_mutation(request, |request, recorder| async move {
            self.parity_resize(request, recorder)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn migrate(
        &self,
        request: tonic::Request<v1::MigrateRequest>,
    ) -> Result<tonic::Response<Self::MigrateStream>, tonic::Status> {
        let request = request.into_inner();
        self.run_stream_mutation(request, |request, recorder| async move {
            self.parity_migrate(request, recorder)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn migrate_disk(
        &self,
        request: tonic::Request<v1::MigrateDiskRequest>,
    ) -> Result<tonic::Response<v1::MigrateDiskResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_migrate_disk(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn cancel_transfer(
        &self,
        request: tonic::Request<v1::CancelTransferRequest>,
    ) -> Result<tonic::Response<v1::CancelTransferResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_cancel_transfer(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn export_instance(
        &self,
        request: tonic::Request<v1::ExportInstanceRequest>,
    ) -> Result<tonic::Response<Self::ExportInstanceStream>, tonic::Status> {
        let request = request.into_inner();
        self.run_stream_mutation(request, |request, recorder| async move {
            self.parity_export_instance(request, recorder)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn import_instance(
        &self,
        request: tonic::Request<v1::ImportInstanceRequest>,
    ) -> Result<tonic::Response<Self::ImportInstanceStream>, tonic::Status> {
        let request = request.into_inner();
        self.run_stream_mutation(request, |request, recorder| async move {
            self.parity_import_instance(request, recorder)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn set_hostname(
        &self,
        request: tonic::Request<v1::SetHostnameRequest>,
    ) -> Result<tonic::Response<v1::SetHostnameResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_set_hostname(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn set_root_password(
        &self,
        request: tonic::Request<v1::SetRootPasswordRequest>,
    ) -> Result<tonic::Response<v1::SetRootPasswordResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_set_root_password(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn update_instance_config(
        &self,
        request: tonic::Request<v1::UpdateInstanceConfigRequest>,
    ) -> Result<tonic::Response<v1::UpdateInstanceConfigResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_update_instance_config(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn run_install_script(
        &self,
        request: tonic::Request<v1::RunInstallScriptRequest>,
    ) -> Result<tonic::Response<Self::RunInstallScriptStream>, tonic::Status> {
        let request = request.into_inner();
        self.run_stream_mutation(request, |request, recorder| async move {
            self.parity_run_install_script(request, recorder)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn set_instance_suspended(
        &self,
        request: tonic::Request<v1::SetInstanceSuspendedRequest>,
    ) -> Result<tonic::Response<v1::SetInstanceSuspendedResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_set_instance_suspended(request)
                .await
                .map(tonic::Response::into_inner)
        })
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
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_restore_backup(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn apply_firewall(
        &self,
        request: tonic::Request<v1::ApplyFirewallRequest>,
    ) -> Result<tonic::Response<v1::ApplyFirewallResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_apply_firewall(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn remove_firewall(
        &self,
        request: tonic::Request<v1::RemoveFirewallRequest>,
    ) -> Result<tonic::Response<v1::RemoveFirewallResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_remove_firewall(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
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
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_add_dynamic_mapping(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn remove_dynamic_mapping(
        &self,
        request: tonic::Request<v1::RemoveDynamicMappingRequest>,
    ) -> Result<tonic::Response<v1::RemoveDynamicMappingResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_remove_dynamic_mapping(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn configure_vpc_subnet(
        &self,
        request: tonic::Request<v1::ConfigureVpcSubnetRequest>,
    ) -> Result<tonic::Response<v1::ConfigureVpcSubnetResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_configure_vpc_subnet(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn configure_vpc_tunnel(
        &self,
        request: tonic::Request<v1::ConfigureVpcTunnelRequest>,
    ) -> Result<tonic::Response<v1::ConfigureVpcTunnelResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_configure_vpc_tunnel(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn rebuild_dhcp(
        &self,
        request: tonic::Request<v1::RebuildDhcpRequest>,
    ) -> Result<tonic::Response<v1::RebuildDhcpResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_rebuild_dhcp(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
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
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_apply_speed_caps(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn open_vnc(
        &self,
        request: tonic::Request<v1::OpenVncRequest>,
    ) -> Result<tonic::Response<v1::VncSessionResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_open_vnc(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn set_vnc_password(
        &self,
        request: tonic::Request<v1::SetVncPasswordRequest>,
    ) -> Result<tonic::Response<v1::SetVncPasswordResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_set_vnc_password(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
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
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_attach_passthrough_device(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn detach_passthrough_device(
        &self,
        request: tonic::Request<v1::DetachPassthroughDeviceRequest>,
    ) -> Result<tonic::Response<v1::DetachPassthroughDeviceResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_detach_passthrough_device(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn exec_instance(
        &self,
        request: tonic::Request<v1::ExecInstanceRequest>,
    ) -> Result<tonic::Response<v1::ExecInstanceResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_exec_instance(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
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
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_write_file(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn create_directory(
        &self,
        request: tonic::Request<v1::CreateDirectoryRequest>,
    ) -> Result<tonic::Response<v1::CreateDirectoryResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_create_directory(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn rename_file(
        &self,
        request: tonic::Request<v1::RenameFileRequest>,
    ) -> Result<tonic::Response<v1::RenameFileResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_rename_file(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn copy_file(
        &self,
        request: tonic::Request<v1::CopyFileRequest>,
    ) -> Result<tonic::Response<v1::CopyFileResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_copy_file(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn delete_files(
        &self,
        request: tonic::Request<v1::DeleteFilesRequest>,
    ) -> Result<tonic::Response<v1::DeleteFilesResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_delete_files(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn chmod_file(
        &self,
        request: tonic::Request<v1::ChmodFileRequest>,
    ) -> Result<tonic::Response<v1::ChmodFileResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_chmod_file(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn compress_files(
        &self,
        request: tonic::Request<v1::CompressFilesRequest>,
    ) -> Result<tonic::Response<v1::CompressFilesResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_compress_files(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn decompress_file(
        &self,
        request: tonic::Request<v1::DecompressFileRequest>,
    ) -> Result<tonic::Response<v1::DecompressFileResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_decompress_file(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn pull_file(
        &self,
        request: tonic::Request<v1::PullFileRequest>,
    ) -> Result<tonic::Response<v1::PullFileResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_pull_file(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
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
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_upload_file(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn create_backup(
        &self,
        request: tonic::Request<v1::CreateBackupRequest>,
    ) -> Result<tonic::Response<Self::CreateBackupStream>, tonic::Status> {
        let request = request.into_inner();
        self.run_stream_mutation(request, |request, recorder| async move {
            self.parity_create_backup(request, recorder)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
    }

    async fn delete_backup(
        &self,
        request: tonic::Request<v1::DeleteBackupRequest>,
    ) -> Result<tonic::Response<v1::DeleteBackupResponse>, tonic::Status> {
        let request = request.into_inner();
        self.run_mutation(request, |request| async move {
            self.parity_delete_backup(request)
                .await
                .map(tonic::Response::into_inner)
        })
        .await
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

    type EnvelopeStream =
        Pin<Box<dyn Stream<Item = Result<v1::EnvelopeFrame, tonic::Status>> + Send>>;

    async fn envelope(
        &self,
        request: tonic::Request<tonic::Streaming<v1::EnvelopeFrame>>,
    ) -> Result<tonic::Response<Self::EnvelopeStream>, tonic::Status> {
        let exporter = exporter_from_request(&request)?;
        let stream = self.serve_envelope(&exporter, request.into_inner()).await?;
        Ok(tonic::Response::new(Box::pin(stream)))
    }
}

/// The tracker a service streams from when none was injected.
fn default_observed_tracker(
    runtime: &NodeRuntime,
    identity: &NodeIdentity,
) -> ObservedStateTracker {
    let boot_id = BootId::generate();
    let capabilities = runtime.capabilities();
    let firewall = firewall_enforcement(&capabilities);
    let state = match ObservedState::new(
        boot_id.clone(),
        NodeHealth::Healthy,
        identity.software_versions.clone(),
        capabilities,
        Vec::new(),
        firewall,
        None,
        Vec::new(),
    ) {
        Ok(state) => state,
        Err(error) => {
            tracing::error!(%error, "building the default observed state failed");
            ObservedState::healthy(
                boot_id.clone(),
                identity.software_versions.clone(),
                runtime.capabilities(),
                FirewallEnforcement::Unavailable {
                    reason: "observed state is unavailable".to_owned(),
                },
            )
        }
    };
    ObservedStateTracker::new(boot_id, state)
}

/// Report firewall enforcement from the node firewall capability.
fn firewall_enforcement(capabilities: &CapabilitySnapshot) -> FirewallEnforcement {
    match capabilities.get(CapabilityScope::Node, CapabilityOperation::Firewall) {
        Some(CapabilityState::Ready) => FirewallEnforcement::Enforced,
        Some(CapabilityState::Unavailable { reason }) if !reason.trim().is_empty() => {
            FirewallEnforcement::Unavailable {
                reason: reason.clone(),
            }
        }
        Some(CapabilityState::Unavailable { .. } | CapabilityState::Unsupported) | None => {
            FirewallEnforcement::Unavailable {
                reason: "firewall enforcement is unavailable".to_owned(),
            }
        }
    }
}
