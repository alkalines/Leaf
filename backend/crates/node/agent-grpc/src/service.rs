//! The `NodeAgent` service: every RPC, over a [`ProviderRegistry`].
//!
//! The service holds no business rules of its own. It reads the request, asks
//! the registry for the provider serving the kind, forwards the call, and maps
//! the answer back to the protocol. Any rule it enforced here would be invisible
//! to the panel's own tests.

use std::collections::BTreeMap;
use std::pin::Pin;
use std::sync::Arc;

use agent_core::provider::ProgressSink;
use agent_core::{
    ConsoleInput, ConsoleSession, ExternalId, InstanceKind, InstanceProvider, InstanceStats,
    NodeStats, ProviderRegistry,
};
use futures::{Stream, StreamExt};
use leaf_kernel::error::DomainError;
use leaf_proto::agent::v1;
use leaf_proto::agent::v1::node_agent_server::NodeAgent;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use crate::mapping::{
    kind_to_proto, power_from_proto, spec_from_proto, state_to_proto, status_from_error,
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

/// The gRPC service the panel calls.
pub struct NodeAgentService {
    registry: Arc<ProviderRegistry>,
    identity: NodeIdentity,
    timing: StreamTiming,
    node_stats: Arc<dyn NodeStatsSource>,
}

impl NodeAgentService {
    /// Build the service over a registry.
    #[must_use]
    pub fn new(
        registry: Arc<ProviderRegistry>,
        identity: NodeIdentity,
        node_stats: Arc<dyn NodeStatsSource>,
    ) -> Self {
        Self {
            registry,
            identity,
            timing: StreamTiming::default(),
            node_stats,
        }
    }

    /// Emit readings faster, for tests and for a node under development.
    #[must_use]
    pub fn with_timing(mut self, timing: StreamTiming) -> Self {
        self.timing = timing;
        self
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
                                error: error.to_string(),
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
                error: error.to_string(),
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
        disk_used_gb: stats.disk_used_gb,
        observed_at_unix_ms: jiff::Timestamp::now().as_millisecond(),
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
        }))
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
                };

                if tx.send(Ok(message)).await.is_err() {
                    break;
                }

                tokio::time::sleep(interval).await;
            }
        });

        Ok(tonic::Response::new(Box::pin(ReceiverStream::new(rx))))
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
        let provider_id = request.into_inner().provider_id;
        let provider = self.provider_for_instance(&provider_id).await?;

        provider
            .delete(&ExternalId::new(provider_id))
            .await
            .map_err(|error| status_from_error(&error))?;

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
}
