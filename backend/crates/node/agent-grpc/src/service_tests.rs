//! Every RPC, exercised in memory against the mock provider.
//!
//! The tests call the generated trait's methods directly rather than through a
//! socket: the service is the unit under test, and a loopback server would only
//! add timing.

use std::collections::BTreeMap;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use crate::{NodeAgentService, NodeIdentity, NodeSystemSource, StreamTiming};
use agent_core::tunnel::ManualTimers;
use agent_core::{
    CapabilityOperation, CapabilityScope, CapabilityState, ExternalId, InstanceKind,
    InstanceProvider, InstanceSpec, MockProvider, NodeDiagnostics, NodeRuntime, NodeSystemInfo,
    ProviderRegistry, ReadinessOverlay, TunnelAttachment, TunnelAttachments, TunnelKind,
    TunnelLimits, TunnelManager, TunnelRequest, TunnelStream,
};
use ed25519_dalek::SigningKey;
use futures::{Stream, StreamExt};
use leaf_kernel::clock::FixedClock;
use leaf_kernel::grants::{GrantClaims, GrantInstance, GrantPublicKey};
use leaf_proto::agent::v1;
use leaf_proto::agent::v1::node_agent_server::NodeAgent;
use node_protocol::event::{EventAckPayload, NodeEventEnvelope};
use node_protocol::transfer::{TransferCallbackPayload, TransferCallbackPhase};
use node_protocol::tunnel::{
    TunnelClosePayload, TunnelInstanceRef, TunnelOpenPayload, TunnelOpenedPayload,
    TunnelRejectedPayload, TunnelRevokedPayload,
};
use node_protocol::{BinaryFrame, ControlKind, ControlMessage, ProtocolMessage};
use node_transport::{ExporterBinding, PeerIdentity};
use pq_envelope::{
    ContentType, EnvelopeSession, HandshakeReply, NodePublicKey, NodeStaticKey, begin_handshake,
};
use serde_json::json;
use tokio::sync::mpsc;

use crate::mapping::{kind_to_proto, state_to_proto};

/// A far-future deadline for operations that are expected to run.
const FAR_FUTURE_UNIX_MS: i64 = 4_102_444_800_000;

/// The node upload cap these tests configure.
const UPLOAD_LIMIT_BYTES: u64 = 1024;

/// A fresh operation context for a test request.
#[expect(
    clippy::unnecessary_wraps,
    reason = "every request literal assigns the Option field directly"
)]
fn operation() -> Option<v1::OperationContext> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    Some(v1::OperationContext {
        operation_id: format!("test-op-{id}"),
        deadline_unix_ms: FAR_FUTURE_UNIX_MS,
    })
}

fn file_grant_token(
    instance: &str,
    path: &str,
    action: &str,
    expires_at: i64,
    max_size: Option<u64>,
) -> String {
    let mut claims = GrantClaims::new(
        agent_core::NODE_GRANT_AUDIENCE,
        "node-1",
        action,
        expires_at.saturating_sub(300),
        expires_at,
    )
    .expect("a valid file grant")
    .with_instance(GrantInstance::new("container", instance).expect("a valid instance"))
    .with_resource(path)
    .expect("a valid path")
    .single_use();
    if let Some(max_size) = max_size {
        claims = claims.with_max_size(max_size);
    }
    claims.sign(&grant_signing_key()).expect("signs")
}

fn transfer_grant_token(
    instance: &str,
    action: &str,
    transfer_id: &str,
    expires_at: i64,
) -> String {
    GrantClaims::new(
        agent_core::NODE_GRANT_AUDIENCE,
        "node-1",
        action,
        expires_at.saturating_sub(300),
        expires_at,
    )
    .expect("a valid transfer grant")
    .with_instance(GrantInstance::new("vm", instance).expect("a valid instance"))
    .with_resource(transfer_id)
    .expect("a valid transfer id")
    .single_use()
    .sign(&grant_signing_key())
    .expect("signs")
}

async fn transfer_archive<S>(stream: &mut S) -> Vec<u8>
where
    S: futures::Stream<Item = Result<v1::TransferProgress, tonic::Status>> + Unpin,
{
    let mut archive = None;
    while let Some(message) = stream.next().await {
        match message.expect("progress").event.expect("an event") {
            v1::transfer_progress::Event::Completed(completed) => {
                archive = Some(completed.archive);
            }
            v1::transfer_progress::Event::Failed(failed) => {
                panic!("transfer failed: {}", failed.error);
            }
            v1::transfer_progress::Event::Step(_) => {}
        }
    }
    archive.expect("the stream ends in completion")
}

async fn transfer_failure<S>(stream: &mut S) -> String
where
    S: futures::Stream<Item = Result<v1::TransferProgress, tonic::Status>> + Unpin,
{
    while let Some(message) = stream.next().await {
        match message.expect("progress").event.expect("an event") {
            v1::transfer_progress::Event::Failed(failed) => return failed.error,
            v1::transfer_progress::Event::Completed(_) => {
                panic!("the transfer succeeded unexpectedly");
            }
            v1::transfer_progress::Event::Step(_) => {}
        }
    }
    panic!("the stream ended without a failure");
}

fn live_expiry() -> i64 {
    jiff::Timestamp::now().as_second() + 300
}

#[derive(Debug, Clone)]
struct TestSystem {
    info: NodeSystemInfo,
    addresses: Vec<String>,
    diagnostics: NodeDiagnostics,
}

impl Default for TestSystem {
    fn default() -> Self {
        Self {
            info: NodeSystemInfo {
                hostname: "node-1.example.com".to_owned(),
                os: "Linux".to_owned(),
                kernel: "6.8.0".to_owned(),
                architecture: "x86_64".to_owned(),
                cpu_model: "Test CPU".to_owned(),
                cpu_cores: 4,
                memory_total_mb: 8_192,
                disk_total_gb: 200,
            },
            addresses: vec!["10.0.0.5".to_owned(), "203.0.113.5".to_owned()],
            diagnostics: NodeDiagnostics {
                log_lines: vec![
                    "agent started".to_owned(),
                    "signed_url_secret=super-secret".to_owned(),
                ],
                endpoints: [
                    ("grpc_bind".to_owned(), "0.0.0.0:7171".to_owned()),
                    ("signed_url_secret".to_owned(), "top-secret".to_owned()),
                ]
                .into_iter()
                .collect(),
            },
        }
    }
}

impl NodeSystemSource for TestSystem {
    fn system_info(&self) -> NodeSystemInfo {
        self.info.clone()
    }

    fn addresses(&self) -> Vec<String> {
        self.addresses.clone()
    }

    fn diagnostics(&self) -> NodeDiagnostics {
        self.diagnostics.clone()
    }
}

fn service_with(provider: MockProvider) -> NodeAgentService {
    service_over(Arc::new(provider))
}

fn service_over(provider: Arc<MockProvider>) -> NodeAgentService {
    let mut registry = ProviderRegistry::new();
    registry
        .register_with_capabilities(provider)
        .expect("a free kind");

    service_from_registry(Arc::new(registry))
}

fn service() -> NodeAgentService {
    service_with(MockProvider::every_kind())
}

fn service_from_registry(registry: Arc<ProviderRegistry>) -> NodeAgentService {
    NodeAgentService::new(
        registry,
        NodeIdentity {
            node_id: "node-1".to_owned(),
            software_versions: [("agent".to_owned(), "0.1.0".to_owned())]
                .into_iter()
                .collect::<BTreeMap<_, _>>(),
        },
        Arc::new(|| agent_core::NodeStats {
            cpu_percent: 10.0,
            memory_used_mb: 2_000,
            memory_total_mb: 8_000,
            disk_used_gb: 40,
            disk_total_gb: 200,
            rx_bytes: 1_024,
            tx_bytes: 2_048,
            storage_pools: vec![agent_core::StoragePoolUsage {
                name: "default".to_owned(),
                total_bytes: 100_000,
                used_bytes: 40_000,
            }],
        }),
        Arc::new(TestSystem::default()),
    )
    .with_grant_public_key(grant_public_key(&grant_signing_key()))
    .expect("a valid grant key")
    .with_upload_limit_bytes(UPLOAD_LIMIT_BYTES)
    .with_timing(StreamTiming {
        interval: Duration::from_millis(5),
    })
}

fn service_over_runtime(registry: Arc<ProviderRegistry>, runtime: NodeRuntime) -> NodeAgentService {
    service_from_registry(registry).with_runtime(Arc::new(runtime))
}

fn service_with_vm_and_container() -> (NodeAgentService, Arc<CountingProvider>) {
    let vm = Arc::new(CountingProvider::new(Arc::new(MockProvider::serving(&[
        InstanceKind::Vm,
    ]))));
    let container = Arc::new(CountingProvider::new(Arc::new(MockProvider::serving(&[
        InstanceKind::Container,
    ]))));
    let mut registry = ProviderRegistry::new();
    registry.register(vm).expect("a free kind");
    registry
        .register(Arc::clone(&container))
        .expect("a free kind");
    (service_from_registry(Arc::new(registry)), container)
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "every request literal assigns the Option field directly"
)]
fn instance_ref(kind: InstanceKind, provider_id: &str) -> Option<v1::InstanceRef> {
    Some(v1::InstanceRef {
        kind: kind_to_proto(kind) as i32,
        provider_id: provider_id.to_owned(),
    })
}

fn capability_entry<'a>(
    snapshot: &'a v1::CapabilitySnapshot,
    scope: &str,
    operation: &str,
) -> &'a v1::CapabilityEntry {
    snapshot
        .entries
        .iter()
        .find(|entry| entry.scope == scope && entry.operation == operation)
        .unwrap_or_else(|| panic!("missing capability {scope} {operation}"))
}

fn create_request(kind: InstanceKind) -> v1::CreateInstanceRequest {
    v1::CreateInstanceRequest {
        server_id: "server-1".to_owned(),
        spec: Some(v1::InstanceSpec {
            kind: kind_to_proto(kind) as i32,
            cores: 1,
            memory_mb: 512,
            disk_gb: 5,
            image: "alpine".to_owned(),
            extras: BTreeMap::new(),
            template_id: String::new(),
            iso_id: String::new(),
        }),
        operation: operation(),
    }
}

async fn created_id(service: &NodeAgentService, kind: InstanceKind) -> String {
    created_id_for(service, create_request(kind)).await
}

async fn created_id_for(service: &NodeAgentService, request: v1::CreateInstanceRequest) -> String {
    let mut stream = service
        .create_instance(tonic::Request::new(request))
        .await
        .expect("the mock serves the kind")
        .into_inner();

    let mut provider_id = None;
    while let Some(message) = stream.next().await {
        if let v1::provision_progress::Event::Success(success) =
            message.expect("progress").event.expect("an event")
        {
            provider_id = Some(success.provider_id);
        }
    }

    provider_id.expect("the stream ends in success")
}

#[tokio::test]
async fn node_info_names_the_kinds_the_node_hosts() {
    let response = service()
        .get_node_info(tonic::Request::new(v1::NodeInfoRequest {}))
        .await
        .expect("the service answers")
        .into_inner();

    assert_eq!(response.node_id, "node-1");
    assert_eq!(response.kinds.len(), InstanceKind::all().len());
    assert_eq!(response.software_versions["agent"], "0.1.0");
}

#[tokio::test]
async fn node_info_reports_the_kinds_a_limited_registry_serves() {
    let service = service_with(MockProvider::serving(&[InstanceKind::Game]));

    let response = service
        .get_node_info(tonic::Request::new(v1::NodeInfoRequest {}))
        .await
        .expect("the service answers")
        .into_inner();

    assert_eq!(response.kinds, [v1::InstanceKind::Game as i32]);
}

#[tokio::test]
async fn node_stats_stream_repeats_readings() {
    let mut stream = service()
        .stream_node_stats(tonic::Request::new(v1::NodeStatsRequest {}))
        .await
        .expect("the stream opens")
        .into_inner();

    let first = stream.next().await.expect("a reading").expect("no error");
    let second = stream
        .next()
        .await
        .expect("a second reading")
        .expect("no error");

    assert_eq!(first.memory_total_mb, 8_000);
    assert_eq!(first.rx_bytes, 1_024);
    assert_eq!(first.tx_bytes, 2_048);
    assert_eq!(first.storage_pools.len(), 1);
    assert_eq!(first.storage_pools[0].name, "default");
    assert_eq!(second.memory_used_mb, 2_000);
}

#[tokio::test]
async fn node_system_info_reports_host_facts() {
    let response = service()
        .get_node_system_info(tonic::Request::new(v1::NodeSystemInfoRequest {}))
        .await
        .expect("the service answers")
        .into_inner();

    assert_eq!(response.hostname, "node-1.example.com");
    assert_eq!(response.os, "Linux");
    assert_eq!(response.kernel, "6.8.0");
    assert_eq!(response.architecture, "x86_64");
    assert_eq!(response.cpu_model, "Test CPU");
    assert_eq!(response.cpu_cores, 4);
    assert_eq!(response.memory_total_mb, 8_192);
    assert_eq!(response.disk_total_gb, 200);
}

#[tokio::test]
async fn list_addresses_returns_the_hosts_ip_addresses() {
    let response = service()
        .list_addresses(tonic::Request::new(v1::ListAddressesRequest {}))
        .await
        .expect("the service answers")
        .into_inner();

    assert_eq!(response.ip_addresses, ["10.0.0.5", "203.0.113.5"]);
}

#[tokio::test]
async fn diagnostics_are_redacted_before_leaving_the_agent() {
    let response = service()
        .collect_diagnostics(tonic::Request::new(v1::CollectDiagnosticsRequest {}))
        .await
        .expect("the service answers")
        .into_inner();

    assert_eq!(response.log_lines[0], "agent started");
    assert!(
        !response.log_lines[1].contains("super-secret"),
        "{}",
        response.log_lines[1]
    );
    assert_eq!(response.endpoints["grpc_bind"], "0.0.0.0:7171");
    assert_eq!(response.endpoints["signed_url_secret"], "[redacted]");
}

#[tokio::test]
async fn creation_streams_progress_and_ends_in_success() {
    let service = service();
    let mut stream = service
        .create_instance(tonic::Request::new(create_request(InstanceKind::Game)))
        .await
        .expect("the mock serves games")
        .into_inner();

    let mut steps = 0;
    let mut success = None;
    while let Some(message) = stream.next().await {
        match message.expect("progress").event.expect("an event") {
            v1::provision_progress::Event::Step(_) => steps += 1,
            v1::provision_progress::Event::Success(finished) => {
                success = Some(finished.provider_id);
            }
            v1::provision_progress::Event::Failure(failure) => panic!("{}", failure.error),
        }
    }

    assert!(steps > 0, "the mock reports steps before finishing");
    assert!(
        success
            .expect("the stream ends in success")
            .starts_with("mock-")
    );
}

#[tokio::test]
async fn a_kind_no_provider_serves_is_refused_by_name() {
    let service = service_with(MockProvider::serving(&[InstanceKind::Vm]));

    let Err(status) = service
        .create_instance(tonic::Request::new(create_request(InstanceKind::Game)))
        .await
    else {
        panic!("the mock serves VMs only");
    };

    assert_eq!(status.code(), tonic::Code::Unimplemented);
    assert!(status.message().contains("game"), "{status}");
}

#[tokio::test]
async fn instance_stats_stream_repeats_readings_for_a_created_instance() {
    let service = service();
    let provider_id = created_id(&service, InstanceKind::Container).await;

    let mut stream = service
        .stream_instance_stats(tonic::Request::new(v1::InstanceStatsRequest {
            provider_id: provider_id.clone(),
            instance: None,
        }))
        .await
        .expect("the instance exists")
        .into_inner();

    let first = stream.next().await.expect("a reading").expect("no error");
    let second = stream
        .next()
        .await
        .expect("a second reading")
        .expect("no error");

    assert_eq!(first.provider_id, provider_id);
    assert_eq!(first.memory_limit_mb, 512);
    assert_eq!(first.rx_bytes, 1_024);
    assert_eq!(first.tx_bytes, 2_048);
    assert_eq!(second.disk_used_bytes, 2 * 1024 * 1024 * 1024);
}

#[tokio::test]
async fn instance_state_reports_running_after_creation() {
    let service = service();
    let provider_id = created_id(&service, InstanceKind::Container).await;

    let response = service
        .get_instance_state(tonic::Request::new(v1::GetInstanceStateRequest {
            provider_id: provider_id.clone(),
            instance: None,
        }))
        .await
        .expect("the instance exists")
        .into_inner();

    assert_eq!(response.provider_id, provider_id);
    assert_eq!(
        response.state,
        state_to_proto(agent_core::InstanceState::Running) as i32
    );
}

#[tokio::test]
async fn power_stops_then_starts_the_instance() {
    let service = service();
    let provider_id = created_id(&service, InstanceKind::Container).await;

    service
        .power_instance(tonic::Request::new(v1::PowerInstanceRequest {
            provider_id: provider_id.clone(),
            action: v1::PowerAction::Stop as i32,
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("a running instance stops");

    let stopped = service
        .get_instance_state(tonic::Request::new(v1::GetInstanceStateRequest {
            provider_id: provider_id.clone(),
            instance: None,
        }))
        .await
        .expect("the instance exists")
        .into_inner();
    assert_eq!(
        stopped.state,
        state_to_proto(agent_core::InstanceState::Stopped) as i32
    );

    service
        .power_instance(tonic::Request::new(v1::PowerInstanceRequest {
            provider_id,
            action: v1::PowerAction::Start as i32,
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("a stopped instance starts");
}

#[tokio::test]
async fn an_unknown_power_action_is_refused() {
    let service = service();
    let provider_id = created_id(&service, InstanceKind::Container).await;

    let status = service
        .power_instance(tonic::Request::new(v1::PowerInstanceRequest {
            provider_id,
            action: 0,
            operation: operation(),
            instance: None,
        }))
        .await
        .expect_err("zero is not an action");

    assert_eq!(status.code(), tonic::Code::InvalidArgument);
}

#[tokio::test]
async fn delete_removes_the_instance() {
    let service = service();
    let provider_id = created_id(&service, InstanceKind::Vm).await;

    service
        .delete_instance(tonic::Request::new(v1::DeleteInstanceRequest {
            provider_id: provider_id.clone(),
            kind: String::new(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("the instance exists");

    let status = service
        .get_instance_state(tonic::Request::new(v1::GetInstanceStateRequest {
            provider_id,
            instance: None,
        }))
        .await
        .expect_err("the instance is gone");

    assert_eq!(status.code(), tonic::Code::NotFound);
}

#[tokio::test]
async fn delete_with_kind_resolves_the_provider_and_removes_the_instance() {
    let service = service();
    let provider_id = created_id(&service, InstanceKind::Container).await;

    service
        .delete_instance(tonic::Request::new(v1::DeleteInstanceRequest {
            provider_id: provider_id.clone(),
            kind: "container".to_owned(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("the instance exists");

    let status = service
        .get_instance_state(tonic::Request::new(v1::GetInstanceStateRequest {
            provider_id,
            instance: None,
        }))
        .await
        .expect_err("the instance is gone");

    assert_eq!(status.code(), tonic::Code::NotFound);
}

#[tokio::test]
async fn deleting_an_unknown_instance_is_idempotent() {
    let service = service();

    for kind in ["", "vm"] {
        service
            .delete_instance(tonic::Request::new(v1::DeleteInstanceRequest {
                provider_id: "no-such-instance".to_owned(),
                kind: kind.to_owned(),
                operation: operation(),
                instance: None,
            }))
            .await
            .unwrap_or_else(|error| panic!("missing instance with kind `{kind}`: {error}"));
    }

    let provider_id = created_id(&service, InstanceKind::Vm).await;
    for attempt in 0..2 {
        service
            .delete_instance(tonic::Request::new(v1::DeleteInstanceRequest {
                provider_id: provider_id.clone(),
                kind: "vm".to_owned(),
                operation: operation(),
                instance: None,
            }))
            .await
            .unwrap_or_else(|error| panic!("delete attempt {attempt}: {error}"));
    }
}

#[tokio::test]
async fn deleting_an_instance_no_provider_serves_is_idempotent() {
    let service = service_with(MockProvider::serving(&[InstanceKind::Vm]));

    service
        .delete_instance(tonic::Request::new(v1::DeleteInstanceRequest {
            provider_id: "game-1".to_owned(),
            kind: "game".to_owned(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("a kind no provider serves has nothing to delete");
}

#[tokio::test]
async fn delete_with_an_invalid_kind_is_refused() {
    let service = service();

    let status = service
        .delete_instance(tonic::Request::new(v1::DeleteInstanceRequest {
            provider_id: "mock-0".to_owned(),
            kind: "database".to_owned(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect_err("database is not an instance kind");

    assert_eq!(status.code(), tonic::Code::InvalidArgument);
}

#[tokio::test]
async fn delete_clears_the_instance_firewall() {
    let service = service().with_firewall(Arc::new(agent_core::MockInstanceFirewall::default()));
    let provider_id = created_id(&service, InstanceKind::Vm).await;

    service
        .apply_firewall(tonic::Request::new(v1::ApplyFirewallRequest {
            provider_id: provider_id.clone(),
            rules: Vec::new(),
            kind: v1::InstanceKind::Vm as i32,
            public_ip: "203.0.113.10".to_owned(),
            public_ipv6: String::new(),
            public_ipv6_prefix: String::new(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("rules apply");
    service
        .get_instance_firewall(tonic::Request::new(v1::GetInstanceFirewallRequest {
            provider_id: provider_id.clone(),
            instance: None,
        }))
        .await
        .expect("the firewall state exists");

    service
        .delete_instance(tonic::Request::new(v1::DeleteInstanceRequest {
            provider_id: provider_id.clone(),
            kind: "vm".to_owned(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("the instance exists");

    let status = service
        .get_instance_firewall(tonic::Request::new(v1::GetInstanceFirewallRequest {
            provider_id,
            instance: None,
        }))
        .await
        .expect_err("the firewall state is cleared");

    assert_eq!(status.code(), tonic::Code::NotFound);
}

#[tokio::test]
async fn console_echoes_what_the_panel_sends() {
    let service = service();
    let provider_id = created_id(&service, InstanceKind::Container).await;

    let (input_tx, input_rx) = tokio::sync::mpsc::channel(4);
    input_tx
        .send(Ok(v1::ConsoleInput {
            payload: Some(v1::console_input::Payload::Open(v1::ConsoleOpen {
                provider_id: provider_id.clone(),
                instance: None,
            })),
        }))
        .await
        .expect("the bridge is open");

    let mut inputs = tokio_stream::wrappers::ReceiverStream::new(input_rx);
    let first = inputs.next().await.expect("the open message");

    let provider_id = match first.expect("the message").payload {
        Some(v1::console_input::Payload::Open(open)) => open.provider_id,
        other => panic!("expected an open message, got {other:?}"),
    };

    input_tx
        .send(Ok(v1::ConsoleInput {
            payload: Some(v1::console_input::Payload::Data(b"hello\n".to_vec())),
        }))
        .await
        .expect("the bridge is open");

    let mut output = Box::pin(
        service
            .open_console(provider_id, inputs)
            .await
            .expect("the console opens"),
    );

    let echoed = output
        .next()
        .await
        .expect("the mock echoes")
        .expect("no error");

    // The mock echoes terminal-ready: the same text with a CRLF line ending.
    assert_eq!(echoed.data, b"hello\r\n");
}

#[tokio::test]
async fn a_console_for_an_unknown_instance_is_refused() {
    let service = service();
    let (input_tx, input_rx) = tokio::sync::mpsc::channel(1);
    drop(input_tx);

    let status = service
        .open_console(
            "no-such-instance".to_owned(),
            tokio_stream::wrappers::ReceiverStream::new(input_rx),
        )
        .await
        .err()
        .expect("the instance does not exist");

    assert_eq!(status.code(), tonic::Code::NotFound);
}

#[tokio::test]
async fn a_create_request_without_a_spec_is_refused() {
    let service = service();

    let Err(status) = service
        .create_instance(tonic::Request::new(v1::CreateInstanceRequest {
            server_id: "server-1".to_owned(),
            spec: None,
            operation: operation(),
        }))
        .await
    else {
        panic!("a create needs a spec");
    };

    assert_eq!(status.code(), tonic::Code::InvalidArgument);
}

#[tokio::test]
async fn a_spec_with_a_zero_core_count_is_refused() {
    let service = service();
    let mut request = create_request(InstanceKind::Container);
    request.spec.as_mut().expect("a spec").cores = 0;

    let Err(status) = service.create_instance(tonic::Request::new(request)).await else {
        panic!("zero cores is invalid");
    };

    assert_eq!(status.code(), tonic::Code::InvalidArgument);
}

#[tokio::test]
async fn every_kind_the_mock_serves_creates() {
    for kind in InstanceKind::all() {
        let service = service();
        let provider_id = created_id(&service, kind).await;

        assert!(provider_id.starts_with("mock-"), "{kind}: {provider_id}");
    }
}

#[tokio::test]
async fn template_and_iso_selections_reach_the_provider_spec() {
    let provider = Arc::new(MockProvider::every_kind());
    let service = service_over(provider.clone());
    let mut request = create_request(InstanceKind::Container);
    let spec = request.spec.as_mut().expect("a spec");
    spec.template_id = "template-1".to_owned();
    spec.iso_id = "iso-1".to_owned();

    let provider_id = created_id_for(&service, request).await;
    let stored = provider
        .spec_of(&ExternalId::new(provider_id))
        .expect("the provider kept the instance");

    assert_eq!(stored.template_id(), Some("template-1"));
    assert_eq!(stored.iso_id(), Some("iso-1"));
}

#[tokio::test]
async fn a_spec_with_an_unknown_kind_is_refused() {
    let service = service();
    let mut request = create_request(InstanceKind::Container);
    request.spec.as_mut().expect("a spec").kind = 99;

    let Err(status) = service.create_instance(tonic::Request::new(request)).await else {
        panic!("99 is not a kind");
    };

    assert_eq!(status.code(), tonic::Code::InvalidArgument);
}

#[tokio::test]
async fn the_create_stream_is_also_reachable_through_start_create() {
    let service = service();
    let mut stream = service
        .start_create(&create_request(InstanceKind::Game))
        .expect("the mock serves games");

    let mut saw_success = false;
    while let Some(message) = stream.next().await {
        if matches!(
            message.expect("progress").event,
            Some(v1::provision_progress::Event::Success(_))
        ) {
            saw_success = true;
        }
    }

    assert!(saw_success);
}

#[tokio::test]
async fn node_info_reports_the_capabilities_the_mock_serves() {
    let info = service()
        .get_node_info(tonic::Request::new(v1::NodeInfoRequest {}))
        .await
        .expect("the service answers")
        .into_inner();

    assert!(info.capabilities.iter().any(|cap| cap == "media"));
    assert!(info.capabilities.iter().any(|cap| cap == "storage"));
}

#[tokio::test]
async fn list_media_reports_templates_and_isos() {
    let service = service();
    let templates = service
        .list_media(tonic::Request::new(v1::ListMediaRequest {
            kind: v1::MediaKind::Template as i32,
        }))
        .await
        .expect("templates are listed")
        .into_inner();
    assert_ne!(templates.entries.len(), 0);

    let isos = service
        .list_media(tonic::Request::new(v1::ListMediaRequest {
            kind: v1::MediaKind::Iso as i32,
        }))
        .await
        .expect("isos are listed")
        .into_inner();
    assert_ne!(isos.entries.len(), 0);
}

#[tokio::test]
async fn list_os_images_returns_the_mock_catalog() {
    let images = service()
        .list_os_images(tonic::Request::new(v1::ListOsImagesRequest {}))
        .await
        .expect("os images are listed")
        .into_inner()
        .images;

    assert_ne!(images.len(), 0);
    for alias in ["debian/12", "ubuntu/24.04/cloud", "alpine/3.22"] {
        let image = images
            .iter()
            .find(|image| image.alias == alias)
            .unwrap_or_else(|| panic!("missing {alias}"));
        assert_eq!(image.architecture, "amd64");
        assert!(image.vm);
        assert!(image.container);
    }
}

#[tokio::test]
async fn list_pools_reports_capacity() {
    let pools = service()
        .list_pools(tonic::Request::new(v1::ListPoolsRequest {}))
        .await
        .expect("pools are listed")
        .into_inner();

    assert_ne!(pools.pools.len(), 0);
    let pool = &pools.pools[0];
    assert!(pool.total_bytes.is_some());
    assert!(pool.used_bytes.is_some());
}

#[tokio::test]
async fn rebuild_streams_progress_for_a_created_instance() {
    let service = service();
    let id = created_id(&service, InstanceKind::Vm).await;
    let mut stream = service
        .rebuild(tonic::Request::new(v1::RebuildRequest {
            provider_id: id,
            template: "alpine".to_owned(),
            root_password: "secret".to_owned(),
            hostname: String::new(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("rebuild starts")
        .into_inner();

    let mut saw_success = false;
    while let Some(message) = stream.next().await {
        if matches!(
            message.expect("progress").event,
            Some(v1::provision_progress::Event::Success(_))
        ) {
            saw_success = true;
        }
    }
    assert!(saw_success);
}

#[tokio::test]
async fn forced_stop_is_a_distinct_power_action() {
    let service = service();
    let id = created_id(&service, InstanceKind::Vm).await;
    service
        .power_instance(tonic::Request::new(v1::PowerInstanceRequest {
            provider_id: id.clone(),
            action: v1::PowerAction::ForceStop as i32,
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("forced stop succeeds");

    let state = service
        .get_instance_state(tonic::Request::new(v1::GetInstanceStateRequest {
            provider_id: id,
            instance: None,
        }))
        .await
        .expect("state reads")
        .into_inner();
    assert_eq!(
        state.state,
        state_to_proto(agent_core::InstanceState::Stopped) as i32
    );
}

#[tokio::test]
async fn an_unsupported_operation_is_unimplemented() {
    let mut registry = ProviderRegistry::new();
    registry
        .register(Arc::new(MockProvider::every_kind()))
        .expect("a free kind");
    let service = NodeAgentService::new(
        Arc::new(registry),
        NodeIdentity {
            node_id: "node-1".to_owned(),
            software_versions: BTreeMap::new(),
        },
        Arc::new(|| agent_core::NodeStats {
            cpu_percent: 0.0,
            memory_used_mb: 0,
            memory_total_mb: 0,
            disk_used_gb: 0,
            disk_total_gb: 0,
            rx_bytes: 0,
            tx_bytes: 0,
            storage_pools: Vec::new(),
        }),
        Arc::new(TestSystem::default()),
    );
    let id = created_id(&service, InstanceKind::Vm).await;

    let status = service
        .attach_iso(tonic::Request::new(v1::AttachIsoRequest {
            provider_id: id,
            iso_id: "missing-iso".to_owned(),
            slot: "primary".to_owned(),
            boot: false,
            operation: operation(),
            instance: None,
        }))
        .await
        .expect_err("a plain provider does not serve iso attachment");

    assert_eq!(status.code(), tonic::Code::Unimplemented);
}

#[tokio::test]
async fn open_vnc_returns_a_session_with_keymap() {
    let service = service();
    let id = created_id(&service, InstanceKind::Vm).await;
    let session = service
        .open_vnc(tonic::Request::new(v1::OpenVncRequest {
            provider_id: id,
            keymap: "de-de".to_owned(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("vnc opens")
        .into_inner();

    assert_eq!(session.keymap, "de-de");
    assert!(session.port > 0);
}

#[tokio::test]
async fn cancel_transfer_discards_an_active_transfer_and_rejects_unknown_instances() {
    let service = service();
    let id = created_id(&service, InstanceKind::Container).await;

    service
        .cancel_transfer(tonic::Request::new(v1::CancelTransferRequest {
            provider_id: id,
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("the mock cancels an active transfer");

    let status = service
        .cancel_transfer(tonic::Request::new(v1::CancelTransferRequest {
            provider_id: "mock-missing".to_owned(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect_err("an unknown instance cannot be cancelled");

    assert_eq!(status.code(), tonic::Code::NotFound);
}

#[tokio::test]
async fn files_round_trip_through_the_service() {
    let service = service();
    let id = created_id(&service, InstanceKind::Container).await;

    service
        .create_directory(tonic::Request::new(v1::CreateDirectoryRequest {
            provider_id: id.clone(),
            path: "/dir".to_owned(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("the mock creates a directory");

    let written = service
        .write_file(tonic::Request::new(v1::WriteFileRequest {
            provider_id: id.clone(),
            path: "/dir/motd.txt".to_owned(),
            content: b"hello".to_vec(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("the mock writes the file")
        .into_inner();
    let entry = written.entry.expect("a written entry");
    assert_eq!(entry.path, "/dir/motd.txt");
    assert_eq!(entry.kind, v1::FileKind::File as i32);
    assert_eq!(entry.size_bytes, 5);

    let read = service
        .read_file(tonic::Request::new(v1::ReadFileRequest {
            provider_id: id.clone(),
            path: "/dir/motd.txt".to_owned(),
            max_bytes: 1024,
            instance: None,
        }))
        .await
        .expect("the mock reads the file")
        .into_inner();
    assert_eq!(read.content, b"hello");

    let listed = service
        .list_files(tonic::Request::new(v1::ListFilesRequest {
            provider_id: id.clone(),
            path: "/dir".to_owned(),
            instance: None,
        }))
        .await
        .expect("the mock lists the directory")
        .into_inner();
    assert_eq!(listed.entries.len(), 1);
    assert_eq!(listed.entries[0].name, "motd.txt");

    let found = service
        .search_files(tonic::Request::new(v1::SearchFilesRequest {
            provider_id: id.clone(),
            path: "/".to_owned(),
            pattern: "motd".to_owned(),
            instance: None,
        }))
        .await
        .expect("the mock searches")
        .into_inner();
    assert_eq!(found.entries.len(), 1);

    service
        .rename_file(tonic::Request::new(v1::RenameFileRequest {
            provider_id: id.clone(),
            source: "/dir/motd.txt".to_owned(),
            destination: "/dir/renamed.txt".to_owned(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("the mock renames the file");
    service
        .copy_file(tonic::Request::new(v1::CopyFileRequest {
            provider_id: id.clone(),
            source: "/dir/renamed.txt".to_owned(),
            destination: "/dir/copied.txt".to_owned(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("the mock copies the file");
}
#[tokio::test]
async fn regular_upload_is_capped_by_the_node_upload_limit() {
    let service = service();
    let id = created_id(&service, InstanceKind::Container).await;
    let too_big = vec![b'x'; usize::try_from(UPLOAD_LIMIT_BYTES).expect("fits") + 1];

    let status = service
        .write_file(tonic::Request::new(v1::WriteFileRequest {
            provider_id: id.clone(),
            path: "/big.txt".to_owned(),
            content: too_big,
            operation: operation(),
            instance: None,
        }))
        .await
        .expect_err("the node upload limit refuses the file");

    assert_eq!(status.code(), tonic::Code::ResourceExhausted);
}

#[tokio::test]
async fn node_config_upload_limit_caps_regular_uploads() {
    let service = service();
    let id = created_id(&service, InstanceKind::Container).await;
    service
        .update_node_config(tonic::Request::new(v1::UpdateNodeConfigRequest {
            node_id: "node-1".to_owned(),
            upload_size_bytes: 4,
            operation: operation(),
            ..v1::UpdateNodeConfigRequest::default()
        }))
        .await
        .expect("the agent accepts the configuration");

    let status = service
        .write_file(tonic::Request::new(v1::WriteFileRequest {
            provider_id: id.clone(),
            path: "/small.txt".to_owned(),
            content: b"12345".to_vec(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect_err("the pushed limit refuses the file");

    assert_eq!(status.code(), tonic::Code::ResourceExhausted);
}

#[tokio::test]
async fn chmod_and_archive_round_trip_through_the_service() {
    let service = service();
    let id = created_id(&service, InstanceKind::Container).await;
    service
        .create_directory(tonic::Request::new(v1::CreateDirectoryRequest {
            provider_id: id.clone(),
            path: "/dir".to_owned(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("the mock creates a directory");
    service
        .write_file(tonic::Request::new(v1::WriteFileRequest {
            provider_id: id.clone(),
            path: "/dir/copied.txt".to_owned(),
            content: b"hello".to_vec(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("the mock writes the file");

    let chmodded = service
        .chmod_file(tonic::Request::new(v1::ChmodFileRequest {
            provider_id: id.clone(),
            path: "/dir/copied.txt".to_owned(),
            permissions: "600".to_owned(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("the mock changes the mode")
        .into_inner();
    assert_eq!(chmodded.entry.expect("an entry").permissions, "600");

    service
        .compress_files(tonic::Request::new(v1::CompressFilesRequest {
            provider_id: id.clone(),
            destination: "/bundle.tar.gz".to_owned(),
            sources: vec!["/dir/copied.txt".to_owned()],
            format: "tar.gz".to_owned(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("the mock compresses the file");
    service
        .create_directory(tonic::Request::new(v1::CreateDirectoryRequest {
            provider_id: id.clone(),
            path: "/out".to_owned(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("the mock creates the destination");
    let extracted = service
        .decompress_file(tonic::Request::new(v1::DecompressFileRequest {
            provider_id: id.clone(),
            source: "/bundle.tar.gz".to_owned(),
            destination: "/out".to_owned(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("the mock decompresses the archive")
        .into_inner();
    assert_eq!(extracted.entries.len(), 1);
    assert_eq!(extracted.entries[0].path, "/out/copied.txt");
}

#[tokio::test]
async fn delete_pull_and_transfer_round_trip_through_the_service() {
    let service = service();
    let id = created_id(&service, InstanceKind::Container).await;
    service
        .create_directory(tonic::Request::new(v1::CreateDirectoryRequest {
            provider_id: id.clone(),
            path: "/dir".to_owned(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("the mock creates a directory");
    for name in ["a.log", "b.log", "keep.txt"] {
        service
            .write_file(tonic::Request::new(v1::WriteFileRequest {
                provider_id: id.clone(),
                path: format!("/dir/{name}"),
                content: name.as_bytes().to_vec(),
                operation: operation(),
                instance: None,
            }))
            .await
            .expect("the mock writes a file");
    }

    let deleted = service
        .delete_files(tonic::Request::new(v1::DeleteFilesRequest {
            provider_id: id.clone(),
            paths: vec!["/dir/*.log".to_owned()],
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("the mock deletes the wildcard")
        .into_inner();
    assert_eq!(deleted.deleted.len(), 2);

    let pulled = service
        .pull_file(tonic::Request::new(v1::PullFileRequest {
            provider_id: id.clone(),
            url: "https://example.test/file.bin".to_owned(),
            directory: "/".to_owned(),
            filename: "pulled.bin".to_owned(),
            header: String::new(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("the mock pulls the URL")
        .into_inner();
    assert_eq!(pulled.entry.expect("an entry").path, "/pulled.bin");

    let upload_token = file_grant_token(
        &id,
        "/upload.txt",
        "file.upload",
        live_expiry(),
        Some(1_024),
    );
    service
        .upload_file(tonic::Request::new(v1::UploadFileRequest {
            provider_id: id.clone(),
            path: "/upload.txt".to_owned(),
            token: upload_token,
            content: b"signed".to_vec(),
            max_bytes: 1024,
            operation: operation(),
            instance: instance_ref(InstanceKind::Container, &id),
        }))
        .await
        .expect("the mock accepts the upload");
    let download_token = file_grant_token(&id, "/upload.txt", "file.download", live_expiry(), None);
    let downloaded = service
        .download_file(tonic::Request::new(v1::DownloadFileRequest {
            provider_id: id.clone(),
            path: "/upload.txt".to_owned(),
            token: download_token,
            instance: instance_ref(InstanceKind::Container, &id),
        }))
        .await
        .expect("the mock downloads the upload")
        .into_inner();
    assert_eq!(downloaded.content, b"signed");
}

#[tokio::test]
async fn signed_transfer_tokens_are_verified_before_touching_files() {
    let service = service();
    let id = created_id(&service, InstanceKind::Container).await;
    service
        .write_file(tonic::Request::new(v1::WriteFileRequest {
            provider_id: id.clone(),
            path: "/world.txt".to_owned(),
            content: b"world".to_vec(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("the mock writes the file");

    let download = file_grant_token(&id, "/world.txt", "file.download", live_expiry(), None);
    let downloaded = service
        .download_file(tonic::Request::new(v1::DownloadFileRequest {
            provider_id: id.clone(),
            path: "/world.txt".to_owned(),
            token: download.clone(),
            instance: instance_ref(InstanceKind::Container, &id),
        }))
        .await
        .expect("a live download token downloads the file")
        .into_inner();
    assert_eq!(downloaded.content, b"world");

    let expired = file_grant_token(&id, "/world.txt", "file.download", 0, None);
    let status = service
        .download_file(tonic::Request::new(v1::DownloadFileRequest {
            provider_id: id.clone(),
            path: "/world.txt".to_owned(),
            token: expired,
            instance: instance_ref(InstanceKind::Container, &id),
        }))
        .await
        .expect_err("an expired token is refused");
    assert_eq!(status.code(), tonic::Code::PermissionDenied);

    let upload = file_grant_token(
        &id,
        "/upload.txt",
        "file.upload",
        live_expiry(),
        Some(1_024),
    );
    let status = service
        .download_file(tonic::Request::new(v1::DownloadFileRequest {
            provider_id: id.clone(),
            path: "/world.txt".to_owned(),
            token: upload.clone(),
            instance: instance_ref(InstanceKind::Container, &id),
        }))
        .await
        .expect_err("an upload token cannot download");
    assert_eq!(status.code(), tonic::Code::PermissionDenied);

    let status = service
        .upload_file(tonic::Request::new(v1::UploadFileRequest {
            provider_id: id.clone(),
            path: "/upload.txt".to_owned(),
            token: download.clone(),
            content: b"body".to_vec(),
            max_bytes: 0,
            operation: operation(),
            instance: instance_ref(InstanceKind::Container, &id),
        }))
        .await
        .expect_err("a download token cannot upload");
    assert_eq!(status.code(), tonic::Code::PermissionDenied);
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the scoped grant scenario exercises instance, path, tampering, and size checks in one flow"
)]
async fn signed_transfer_tokens_are_scoped_and_capped_by_the_node_limit() {
    let service = service();
    let id = created_id(&service, InstanceKind::Container).await;
    service
        .write_file(tonic::Request::new(v1::WriteFileRequest {
            provider_id: id.clone(),
            path: "/world.txt".to_owned(),
            content: b"world".to_vec(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("the mock writes the file");
    let download = file_grant_token(&id, "/world.txt", "file.download", live_expiry(), None);

    let other_instance = file_grant_token(
        "another-instance",
        "/world.txt",
        "file.download",
        live_expiry(),
        None,
    );
    let status = service
        .download_file(tonic::Request::new(v1::DownloadFileRequest {
            provider_id: id.clone(),
            path: "/world.txt".to_owned(),
            token: other_instance,
            instance: instance_ref(InstanceKind::Container, &id),
        }))
        .await
        .expect_err("a token for another instance is refused");
    assert_eq!(status.code(), tonic::Code::PermissionDenied);

    let other_path = file_grant_token(&id, "/other.txt", "file.download", live_expiry(), None);
    let status = service
        .download_file(tonic::Request::new(v1::DownloadFileRequest {
            provider_id: id.clone(),
            path: "/world.txt".to_owned(),
            token: other_path,
            instance: instance_ref(InstanceKind::Container, &id),
        }))
        .await
        .expect_err("a token for another path is refused");
    assert_eq!(status.code(), tonic::Code::PermissionDenied);

    let mut altered = download.into_bytes();
    let last = altered.last_mut().expect("a non-empty token");
    *last = if *last == b'A' { b'B' } else { b'A' };
    let altered = String::from_utf8(altered).expect("ascii");
    let status = service
        .download_file(tonic::Request::new(v1::DownloadFileRequest {
            provider_id: id.clone(),
            path: "/world.txt".to_owned(),
            token: altered,
            instance: instance_ref(InstanceKind::Container, &id),
        }))
        .await
        .expect_err("an altered token is refused");
    assert_eq!(status.code(), tonic::Code::PermissionDenied);

    let big = file_grant_token(
        &id,
        "/big.bin",
        "file.upload",
        live_expiry(),
        Some(UPLOAD_LIMIT_BYTES + 100),
    );
    let status = service
        .upload_file(tonic::Request::new(v1::UploadFileRequest {
            provider_id: id.clone(),
            path: "/big.bin".to_owned(),
            token: big,
            content: vec![b'x'; usize::try_from(UPLOAD_LIMIT_BYTES + 1).expect("fits")],
            max_bytes: 0,
            operation: operation(),
            instance: instance_ref(InstanceKind::Container, &id),
        }))
        .await
        .expect_err("an upload above the node limit is refused");
    assert_eq!(status.code(), tonic::Code::ResourceExhausted);

    let status = service
        .read_file(tonic::Request::new(v1::ReadFileRequest {
            provider_id: id.clone(),
            path: "/big.bin".to_owned(),
            max_bytes: 1024,
            instance: None,
        }))
        .await
        .expect_err("the refused upload stored nothing");
    assert_eq!(status.code(), tonic::Code::NotFound);

    let upload = file_grant_token(
        &id,
        "/upload.txt",
        "file.upload",
        live_expiry(),
        Some(1_024),
    );
    service
        .upload_file(tonic::Request::new(v1::UploadFileRequest {
            provider_id: id.clone(),
            path: "/upload.txt".to_owned(),
            token: upload,
            content: b"ok".to_vec(),
            max_bytes: 0,
            operation: operation(),
            instance: instance_ref(InstanceKind::Container, &id),
        }))
        .await
        .expect("a live upload token within the limit stores the file");
}

#[tokio::test]
async fn file_failures_map_to_distinct_statuses() {
    let service = service();
    let id = created_id(&service, InstanceKind::Container).await;
    service
        .write_file(tonic::Request::new(v1::WriteFileRequest {
            provider_id: id.clone(),
            path: "/large.txt".to_owned(),
            content: b"0123456789".to_vec(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("the mock writes the file");

    let status = service
        .read_file(tonic::Request::new(v1::ReadFileRequest {
            provider_id: id.clone(),
            path: "/../escape".to_owned(),
            max_bytes: 1024,
            instance: None,
        }))
        .await
        .expect_err("traversal is refused");
    assert_eq!(status.code(), tonic::Code::InvalidArgument);

    let status = service
        .read_file(tonic::Request::new(v1::ReadFileRequest {
            provider_id: id.clone(),
            path: "/missing.txt".to_owned(),
            max_bytes: 1024,
            instance: None,
        }))
        .await
        .expect_err("a missing file is refused");
    assert_eq!(status.code(), tonic::Code::NotFound);

    let status = service
        .read_file(tonic::Request::new(v1::ReadFileRequest {
            provider_id: id.clone(),
            path: "/large.txt".to_owned(),
            max_bytes: 4,
            instance: None,
        }))
        .await
        .expect_err("a file above the edit limit is refused");
    assert_eq!(status.code(), tonic::Code::ResourceExhausted);

    let status = service
        .create_directory(tonic::Request::new(v1::CreateDirectoryRequest {
            provider_id: id.clone(),
            path: "/large.txt".to_owned(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect_err("an existing entry is refused");
    assert_eq!(status.code(), tonic::Code::AlreadyExists);

    let status = service
        .chmod_file(tonic::Request::new(v1::ChmodFileRequest {
            provider_id: id.clone(),
            path: "/large.txt".to_owned(),
            permissions: "999".to_owned(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect_err("a malformed mode is refused");
    assert_eq!(status.code(), tonic::Code::InvalidArgument);

    let status = service
        .download_file(tonic::Request::new(v1::DownloadFileRequest {
            provider_id: id.clone(),
            path: "/large.txt".to_owned(),
            token: String::new(),
            instance: instance_ref(InstanceKind::Container, &id),
        }))
        .await
        .expect_err("a download needs a token");
    assert_eq!(status.code(), tonic::Code::PermissionDenied);

    let upload = file_grant_token(&id, "/upload.txt", "file.upload", live_expiry(), Some(100));
    let status = service
        .upload_file(tonic::Request::new(v1::UploadFileRequest {
            provider_id: id.clone(),
            path: "/upload.txt".to_owned(),
            token: upload,
            content: b"0123456789".to_vec(),
            max_bytes: 4,
            operation: operation(),
            instance: instance_ref(InstanceKind::Container, &id),
        }))
        .await
        .expect_err("an oversized upload is refused");
    assert_eq!(status.code(), tonic::Code::ResourceExhausted);
}

#[tokio::test]
async fn backups_stream_completion_and_round_trip_through_the_service() {
    let service = service();
    let id = created_id(&service, InstanceKind::Container).await;
    let store = v1::BackupStore {
        schema: "node_local".to_owned(),
        configuration: BTreeMap::new(),
        location: String::new(),
    };

    let mut stream = service
        .create_backup(tonic::Request::new(v1::CreateBackupRequest {
            provider_id: id.clone(),
            backup_id: "backup-1".to_owned(),
            name: "nightly".to_owned(),
            ignored_files: vec!["*.log".to_owned()],
            include_configuration: true,
            configuration: b"{}".to_vec(),
            store: Some(store.clone()),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("the mock starts the backup")
        .into_inner();

    let mut steps = 0;
    let mut completed = None;
    while let Some(message) = stream.next().await {
        match message.expect("progress").event.expect("an event") {
            v1::backup_progress::Event::Step(_) => steps += 1,
            v1::backup_progress::Event::Completed(done) => completed = Some(done),
            v1::backup_progress::Event::Failed(failure) => {
                panic!("backup failed: {}", failure.error);
            }
        }
    }
    assert!(steps > 0);
    let done = completed.expect("a completed event");
    assert_eq!(done.backup_id, "backup-1");
    assert_eq!(done.status, v1::BackupStatus::Successful as i32);
    assert!(done.size_bytes > 0);
    assert_ne!(done.checksum, "");
    assert_ne!(done.location, "");

    let stored = v1::BackupStore {
        location: done.location.clone(),
        ..store
    };
    service
        .restore_backup(tonic::Request::new(v1::RestoreBackupRequest {
            provider_id: id.clone(),
            archive: String::new(),
            truncate: true,
            backup_id: "backup-1".to_owned(),
            store: Some(stored.clone()),
            url: String::new(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("the mock restores the backup");
    service
        .restore_backup(tonic::Request::new(v1::RestoreBackupRequest {
            provider_id: id.clone(),
            archive: "/backups/archive.tar.gz".to_owned(),
            truncate: false,
            backup_id: String::new(),
            store: None,
            url: String::new(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("an archive-only restore uses the lifecycle provider");

    service
        .delete_backup(tonic::Request::new(v1::DeleteBackupRequest {
            provider_id: id.clone(),
            backup_id: "backup-1".to_owned(),
            store: Some(stored.clone()),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("the mock deletes the backup");
    let status = service
        .delete_backup(tonic::Request::new(v1::DeleteBackupRequest {
            provider_id: id.clone(),
            backup_id: "backup-1".to_owned(),
            store: Some(stored),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect_err("a deleted backup is gone");
    assert_eq!(status.code(), tonic::Code::NotFound);
}

#[tokio::test]
async fn direct_key_and_url_restores_round_trip_through_the_service() {
    let service = service();
    let id = created_id(&service, InstanceKind::Container).await;
    let store = v1::BackupStore {
        schema: "s3".to_owned(),
        configuration: BTreeMap::new(),
        location: "keys/a.tar.gz".to_owned(),
    };

    service
        .restore_backup(tonic::Request::new(v1::RestoreBackupRequest {
            provider_id: id.clone(),
            archive: String::new(),
            truncate: true,
            backup_id: String::new(),
            store: Some(store),
            url: String::new(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("a direct store key restore uses the backup provider");
    service
        .restore_backup(tonic::Request::new(v1::RestoreBackupRequest {
            provider_id: id.clone(),
            archive: String::new(),
            truncate: false,
            backup_id: String::new(),
            store: None,
            url: "https://example.com/a.tar.gz".to_owned(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("a URL restore uses the backup provider");
}

#[tokio::test]
async fn invalid_backup_requests_and_unsupported_providers_are_reported() {
    let service = service();
    let id = created_id(&service, InstanceKind::Container).await;

    let status = service
        .create_backup(tonic::Request::new(v1::CreateBackupRequest {
            provider_id: id.clone(),
            backup_id: "backup-1".to_owned(),
            name: "nightly".to_owned(),
            ignored_files: Vec::new(),
            include_configuration: false,
            configuration: Vec::new(),
            store: None,
            operation: operation(),
            instance: None,
        }))
        .await
        .err()
        .expect("a backup needs a store");
    assert_eq!(status.code(), tonic::Code::InvalidArgument);

    let status = service
        .create_backup(tonic::Request::new(v1::CreateBackupRequest {
            provider_id: id.clone(),
            backup_id: "backup-1".to_owned(),
            name: "nightly".to_owned(),
            ignored_files: Vec::new(),
            include_configuration: false,
            configuration: Vec::new(),
            store: Some(v1::BackupStore {
                schema: " ".to_owned(),
                configuration: BTreeMap::new(),
                location: String::new(),
            }),
            operation: operation(),
            instance: None,
        }))
        .await
        .err()
        .expect("a backup store needs a schema");
    assert_eq!(status.code(), tonic::Code::InvalidArgument);

    let mut registry = ProviderRegistry::new();
    registry
        .register(Arc::new(MockProvider::every_kind()))
        .expect("a free kind");
    let plain = NodeAgentService::new(
        Arc::new(registry),
        NodeIdentity {
            node_id: "node-1".to_owned(),
            software_versions: BTreeMap::new(),
        },
        Arc::new(|| agent_core::NodeStats {
            cpu_percent: 0.0,
            memory_used_mb: 0,
            memory_total_mb: 0,
            disk_used_gb: 0,
            disk_total_gb: 0,
            rx_bytes: 0,
            tx_bytes: 0,
            storage_pools: Vec::new(),
        }),
        Arc::new(TestSystem::default()),
    );
    let plain_id = created_id(&plain, InstanceKind::Container).await;

    let status = plain
        .list_files(tonic::Request::new(v1::ListFilesRequest {
            provider_id: plain_id.clone(),
            path: "/".to_owned(),
            instance: None,
        }))
        .await
        .expect_err("a plain provider does not serve files");
    assert_eq!(status.code(), tonic::Code::Unimplemented);

    let status = plain
        .create_backup(tonic::Request::new(v1::CreateBackupRequest {
            provider_id: plain_id,
            backup_id: "backup-1".to_owned(),
            name: "nightly".to_owned(),
            ignored_files: Vec::new(),
            include_configuration: false,
            configuration: Vec::new(),
            store: Some(v1::BackupStore {
                schema: "node_local".to_owned(),
                configuration: BTreeMap::new(),
                location: String::new(),
            }),
            operation: operation(),
            instance: None,
        }))
        .await
        .err()
        .expect("a plain provider does not serve backups");
    assert_eq!(status.code(), tonic::Code::Unimplemented);
}

/// The spec the tests create with, for a caller that wants the same defaults.
#[allow(dead_code)]
fn default_spec() -> InstanceSpec {
    InstanceSpec::new(
        InstanceKind::Container,
        1,
        512,
        5,
        "alpine",
        std::collections::BTreeMap::new(),
    )
    .expect("a valid spec")
}

#[tokio::test]
async fn update_node_config_stores_the_pushed_configuration() {
    let service = service();
    let request = v1::UpdateNodeConfigRequest {
        node_id: "node-1".to_owned(),
        name: "node-a".to_owned(),
        hostname: "10.0.0.5".to_owned(),
        port: 7171,
        scheme: "https".to_owned(),
        behind_proxy: false,
        daemon_listen_port: 8080,
        daemon_connect_port: 8080,
        daemon_sftp_port: 2022,
        sftp_alias: "play.example.com".to_owned(),
        base_directory: "/srv/leaf".to_owned(),
        upload_size_bytes: 1024,
        public: true,
        description: "EU node".to_owned(),
        tags: vec!["eu".to_owned(), "web".to_owned()],
        operation: operation(),
    };

    service
        .update_node_config(tonic::Request::new(request.clone()))
        .await
        .expect("the agent accepts the configuration");

    assert_eq!(service.node_config(), Some(request));
}

#[tokio::test]
async fn update_node_config_requires_a_node_id() {
    let status = service()
        .update_node_config(tonic::Request::new(v1::UpdateNodeConfigRequest {
            node_id: String::new(),
            operation: operation(),
            ..v1::UpdateNodeConfigRequest::default()
        }))
        .await
        .expect_err("a blank node id is refused");

    assert_eq!(status.code(), tonic::Code::InvalidArgument);
}

#[tokio::test]
async fn transfer_exports_from_one_node_and_imports_on_another() {
    let source = service();
    let target = service();
    let id = created_id(&source, InstanceKind::Container).await;
    source
        .write_file(tonic::Request::new(v1::WriteFileRequest {
            provider_id: id.clone(),
            path: "/data.txt".to_owned(),
            content: b"payload".to_vec(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("the mock writes the file");
    let export_credential =
        transfer_grant_token(&id, "transfer.export", "transfer-1", live_expiry());
    let import_credential =
        transfer_grant_token(&id, "transfer.import", "transfer-1", live_expiry());

    let mut export = source
        .export_instance(tonic::Request::new(v1::ExportInstanceRequest {
            provider_id: id.clone(),
            source_node: "node-a".to_owned(),
            target_node: "node-b".to_owned(),
            allocations: vec!["alloc-1".to_owned()],
            credential: export_credential,
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("the mock exports")
        .into_inner();
    let archive = transfer_archive(&mut export).await;
    assert_ne!(archive, Vec::<u8>::new());

    let mut import = target
        .import_instance(tonic::Request::new(v1::ImportInstanceRequest {
            provider_id: id.clone(),
            source_node: "node-a".to_owned(),
            target_node: "node-b".to_owned(),
            allocations: vec!["alloc-1".to_owned()],
            credential: import_credential,
            archive,
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("the mock imports")
        .into_inner();
    assert_eq!(transfer_archive(&mut import).await, Vec::<u8>::new());

    let state = target
        .get_instance_state(tonic::Request::new(v1::GetInstanceStateRequest {
            provider_id: id.clone(),
            instance: None,
        }))
        .await
        .expect("the imported instance exists")
        .into_inner();
    assert_eq!(
        state.state,
        state_to_proto(agent_core::InstanceState::Running) as i32
    );
    let read = target
        .read_file(tonic::Request::new(v1::ReadFileRequest {
            provider_id: id,
            path: "/data.txt".to_owned(),
            max_bytes: 1024,
            instance: None,
        }))
        .await
        .expect("the file moved with the instance")
        .into_inner();
    assert_eq!(read.content, b"payload");
}

#[tokio::test]
async fn export_failures_report_the_reason() {
    let service = service_with(MockProvider::every_kind().with_export_failure("disk full"));
    let id = created_id(&service, InstanceKind::Container).await;
    let credential = transfer_grant_token(&id, "transfer.export", "transfer-1", live_expiry());

    let mut export = service
        .export_instance(tonic::Request::new(v1::ExportInstanceRequest {
            provider_id: id,
            source_node: "node-a".to_owned(),
            target_node: "node-b".to_owned(),
            allocations: vec![],
            credential,
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("the export starts")
        .into_inner();

    let failure = transfer_failure(&mut export).await;
    assert!(failure.contains("disk full"), "{failure}");
}

#[tokio::test]
async fn transfer_grants_must_be_live_scoped_single_use_and_panel_signed() {
    let service = service();
    let id = created_id(&service, InstanceKind::Container).await;
    let export_request = |credential: String| {
        tonic::Request::new(v1::ExportInstanceRequest {
            provider_id: id.clone(),
            source_node: "node-a".to_owned(),
            target_node: "node-b".to_owned(),
            allocations: vec!["alloc-1".to_owned()],
            credential,
            operation: operation(),
            instance: None,
        })
    };
    let live = live_expiry();

    let expired = transfer_grant_token(&id, "transfer.export", "transfer-1", live - 1_000);
    let Err(status) = service.export_instance(export_request(expired)).await else {
        panic!("an expired grant is refused");
    };
    assert_eq!(status.code(), tonic::Code::PermissionDenied);

    let other_instance = transfer_grant_token("mock-other", "transfer.export", "transfer-1", live);
    let Err(status) = service
        .export_instance(export_request(other_instance))
        .await
    else {
        panic!("a grant for another instance is refused");
    };
    assert_eq!(status.code(), tonic::Code::PermissionDenied);

    let wrong_action = transfer_grant_token(&id, "transfer.import", "transfer-1", live);
    let Err(status) = service.export_instance(export_request(wrong_action)).await else {
        panic!("a grant for another action is refused");
    };
    assert_eq!(status.code(), tonic::Code::PermissionDenied);

    let foreign_key = SigningKey::from_bytes(&[9; 32]);
    let foreign = GrantClaims::new(
        agent_core::NODE_GRANT_AUDIENCE,
        "node-1",
        "transfer.export",
        live - 300,
        live,
    )
    .expect("valid claims")
    .with_instance(GrantInstance::new("container", &id).expect("valid instance"))
    .with_resource("transfer-1")
    .expect("valid resource")
    .single_use()
    .sign(&foreign_key)
    .expect("signs");
    let Err(status) = service.export_instance(export_request(foreign)).await else {
        panic!("a foreign signature is refused");
    };
    assert_eq!(status.code(), tonic::Code::PermissionDenied);

    let replayable = transfer_grant_token(&id, "transfer.export", "transfer-1", live);
    let mut first = service
        .export_instance(export_request(replayable.clone()))
        .await
        .expect("the live grant is accepted")
        .into_inner();
    let _ = transfer_archive(&mut first).await;
    let Err(status) = service.export_instance(export_request(replayable)).await else {
        panic!("a replayed grant is refused");
    };
    assert_eq!(status.code(), tonic::Code::PermissionDenied);

    let expired_import = transfer_grant_token(&id, "transfer.import", "transfer-1", live - 1_000);
    let Err(status) = service
        .import_instance(tonic::Request::new(v1::ImportInstanceRequest {
            provider_id: id,
            source_node: "node-a".to_owned(),
            target_node: "node-b".to_owned(),
            allocations: vec!["alloc-1".to_owned()],
            credential: expired_import,
            archive: Vec::new(),
            operation: operation(),
            instance: None,
        }))
        .await
    else {
        panic!("an expired import grant is refused");
    };
    assert_eq!(status.code(), tonic::Code::PermissionDenied);
}
fn config_request(provider_id: &str, memory_mb: u64) -> v1::UpdateInstanceConfigRequest {
    v1::UpdateInstanceConfigRequest {
        provider_id: provider_id.to_owned(),
        cores: 2,
        memory_mb,
        disk_gb: 10,
        image: "alpine".to_owned(),
        environment: [("SERVER_MEMORY".to_owned(), memory_mb.to_string())]
            .into_iter()
            .collect(),
        startup: "java -jar server.jar".to_owned(),
        allocations: vec![v1::InstanceAllocation {
            id: "allocation-1".to_owned(),
            ip: "10.0.0.5".to_owned(),
            port: 25565,
            primary: true,
        }],
        mounts: vec![v1::InstanceMount {
            source: "/srv/data".to_owned(),
            target: "/data".to_owned(),
            read_only: false,
        }],
        process_configuration: r#"{"startup":{"done":["Done"]}}"#.to_owned(),
        extras: [("name".to_owned(), "mine".to_owned())]
            .into_iter()
            .collect(),
        operation: operation(),
        instance: None,
    }
}

#[tokio::test]
async fn configuration_update_applies_memory_limit_and_is_idempotent() {
    let mock = Arc::new(MockProvider::every_kind());
    let service = service_over(mock.clone());
    let id = created_id(&service, InstanceKind::Container).await;
    let request = config_request(&id, 2048);

    service
        .update_instance_config(tonic::Request::new(request.clone()))
        .await
        .expect("the agent applies the configuration");

    let mut stream = service
        .stream_instance_stats(tonic::Request::new(v1::InstanceStatsRequest {
            provider_id: id.clone(),
            instance: None,
        }))
        .await
        .expect("the stats stream opens")
        .into_inner();
    let reading = stream.next().await.expect("a reading").expect("no error");
    assert_eq!(reading.memory_limit_mb, 2048);

    service
        .update_instance_config(tonic::Request::new(request))
        .await
        .expect("re-applying the same configuration succeeds");
    let external = agent_core::provider::ExternalId::new(id);
    assert_eq!(
        mock.config_applications(&external),
        1,
        "the second application does not change the instance further"
    );
    let stored = mock.configuration_of(&external).expect("the configuration");
    assert_eq!(stored.startup, "java -jar server.jar");
    assert_eq!(stored.environment["SERVER_MEMORY"], "2048");
    assert_eq!(stored.allocations[0].port, 25565);
    assert_eq!(stored.mounts[0].source, "/srv/data");
    assert!(stored.process_configuration.contains("Done"));
    assert_eq!(stored.extras["name"], "mine");
}

#[tokio::test]
async fn invalid_configuration_is_rejected() {
    let service = service();
    let id = created_id(&service, InstanceKind::Container).await;
    let request = config_request(&id, 0);

    let status = service
        .update_instance_config(tonic::Request::new(request))
        .await
        .expect_err("zero memory is invalid");

    assert_eq!(status.code(), tonic::Code::InvalidArgument);
}

#[tokio::test]
async fn install_script_runs_and_install_logs_are_returned() {
    let service = service();
    let id = created_id(&service, InstanceKind::Game).await;

    let mut stream = service
        .run_install_script(tonic::Request::new(v1::RunInstallScriptRequest {
            provider_id: id.clone(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("the agent starts the install")
        .into_inner();
    let mut steps = 0;
    let mut succeeded = false;
    while let Some(message) = stream.next().await {
        match message.expect("progress").event.expect("an event") {
            v1::provision_progress::Event::Step(_) => steps += 1,
            v1::provision_progress::Event::Success(_) => succeeded = true,
            v1::provision_progress::Event::Failure(failure) => {
                panic!("the install failed: {}", failure.error);
            }
        }
    }
    assert!(steps > 0, "the install reports progress");
    assert!(succeeded, "the stream ends in success");

    let logs = service
        .get_install_logs(tonic::Request::new(v1::GetInstallLogsRequest {
            provider_id: id,
            instance: None,
        }))
        .await
        .expect("the agent returns the install logs")
        .into_inner();
    assert!(logs.logs.contains("install script ran"), "{}", logs.logs);
}

#[tokio::test]
async fn suspension_reaches_the_provider() {
    let mock = Arc::new(MockProvider::every_kind());
    let service = service_over(mock.clone());
    let id = created_id(&service, InstanceKind::Game).await;
    let external = agent_core::provider::ExternalId::new(id.clone());

    service
        .set_instance_suspended(tonic::Request::new(v1::SetInstanceSuspendedRequest {
            provider_id: id.clone(),
            suspended: true,
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("the agent suspends the instance");
    assert!(mock.is_suspended(&external));

    service
        .set_instance_suspended(tonic::Request::new(v1::SetInstanceSuspendedRequest {
            provider_id: id,
            suspended: false,
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("the agent clears the suspension");
    assert!(!mock.is_suspended(&external));
}

#[tokio::test]
async fn backup_download_returns_the_stored_archive() {
    let service = service();
    let id = created_id(&service, InstanceKind::Container).await;
    let store = v1::BackupStore {
        schema: "node_local".to_owned(),
        configuration: BTreeMap::new(),
        location: String::new(),
    };
    let mut stream = service
        .create_backup(tonic::Request::new(v1::CreateBackupRequest {
            provider_id: id.clone(),
            backup_id: "backup-1".to_owned(),
            name: "nightly".to_owned(),
            ignored_files: Vec::new(),
            include_configuration: false,
            configuration: Vec::new(),
            store: Some(store),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("the mock starts the backup")
        .into_inner();
    let mut location = None;
    while let Some(message) = stream.next().await {
        if let v1::backup_progress::Event::Completed(done) =
            message.expect("progress").event.expect("an event")
        {
            location = Some(done.location);
        }
    }
    let stored = v1::BackupStore {
        schema: "node_local".to_owned(),
        configuration: BTreeMap::new(),
        location: location.expect("a completed backup"),
    };

    let response = service
        .download_backup(tonic::Request::new(v1::DownloadBackupRequest {
            provider_id: id,
            backup_id: "backup-1".to_owned(),
            store: Some(stored),
            instance: None,
        }))
        .await
        .expect("the agent downloads the archive")
        .into_inner();
    assert!(
        response.content.starts_with(b"mock-backup:"),
        "{:?}",
        response.content
    );
}

#[tokio::test]
async fn firewall_rules_state_and_mappings_round_trip() {
    let service = service().with_firewall(Arc::new(agent_core::MockInstanceFirewall::default()));
    let rules = vec![v1::FirewallRuleSpec {
        action: "allow".to_owned(),
        protocol: "tcp".to_owned(),
        source: "0.0.0.0/0".to_owned(),
        destination: "0.0.0.0/0".to_owned(),
        ports: "3389".to_owned(),
    }];
    service
        .apply_firewall(tonic::Request::new(v1::ApplyFirewallRequest {
            provider_id: "vm-1".to_owned(),
            rules,
            kind: v1::InstanceKind::Vm as i32,
            public_ip: "203.0.113.10".to_owned(),
            public_ipv6: "2001:db8::10".to_owned(),
            public_ipv6_prefix: "2001:db8:1:2::/64".to_owned(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("rules apply");
    let state = service
        .get_instance_firewall(tonic::Request::new(v1::GetInstanceFirewallRequest {
            provider_id: "vm-1".to_owned(),
            instance: None,
        }))
        .await
        .expect("state")
        .into_inner();
    assert!(state.enabled);
    assert_eq!(state.public_ip, "203.0.113.10");
    assert_eq!(state.public_ipv6, "2001:db8::10");
    assert_eq!(state.public_ipv6_prefix, "2001:db8:1:2::/64");
    assert!(state.private_cidr.starts_with("10.100."));
    assert!(state.private_ip.starts_with("10.100."));
    assert!(state.private_cidr_v6.starts_with("fd64:"));
    assert!(state.private_ip_v6.starts_with("fd64:"));
    assert!(state.private_ip_v6.ends_with("::2"));

    let mapping = service
        .add_dynamic_mapping(tonic::Request::new(v1::AddDynamicMappingRequest {
            provider_id: "vm-1".to_owned(),
            protocol: "udp".to_owned(),
            public_port: 51820,
            private_port: 51820,
            ttl_seconds: 60,
            description: "wireguard".to_owned(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("mapping")
        .into_inner()
        .mapping
        .expect("a mapping");
    assert_eq!(mapping.public_port, 51820);
    service
        .remove_dynamic_mapping(tonic::Request::new(v1::RemoveDynamicMappingRequest {
            provider_id: "vm-1".to_owned(),
            protocol: "udp".to_owned(),
            public_port: 51820,
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("removed");
    service
        .remove_firewall(tonic::Request::new(v1::RemoveFirewallRequest {
            provider_id: "vm-1".to_owned(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("bypass");
    let state = service
        .get_instance_firewall(tonic::Request::new(v1::GetInstanceFirewallRequest {
            provider_id: "vm-1".to_owned(),
            instance: None,
        }))
        .await
        .expect("state")
        .into_inner();
    assert!(!state.enabled);
    assert_eq!(state.rules, Vec::new());
}

#[tokio::test]
async fn firewall_requests_validate_kind_and_addresses() {
    let service = service().with_firewall(Arc::new(agent_core::MockInstanceFirewall::default()));
    let error = service
        .apply_firewall(tonic::Request::new(v1::ApplyFirewallRequest {
            provider_id: "vm-1".to_owned(),
            rules: Vec::new(),
            kind: v1::InstanceKind::Unspecified as i32,
            public_ip: String::new(),
            public_ipv6: String::new(),
            public_ipv6_prefix: String::new(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect_err("kind is required");
    assert_eq!(error.code(), tonic::Code::InvalidArgument);

    let error = service
        .apply_firewall(tonic::Request::new(v1::ApplyFirewallRequest {
            provider_id: "vm-1".to_owned(),
            rules: Vec::new(),
            kind: v1::InstanceKind::Vm as i32,
            public_ip: "not-an-ip".to_owned(),
            public_ipv6: String::new(),
            public_ipv6_prefix: String::new(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect_err("address is validated");
    assert_eq!(error.code(), tonic::Code::InvalidArgument);

    let error = service
        .apply_firewall(tonic::Request::new(v1::ApplyFirewallRequest {
            provider_id: "vm-1".to_owned(),
            rules: Vec::new(),
            kind: v1::InstanceKind::Vm as i32,
            public_ip: String::new(),
            public_ipv6: "not-an-ipv6".to_owned(),
            public_ipv6_prefix: String::new(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect_err("ipv6 address is validated");
    assert_eq!(error.code(), tonic::Code::InvalidArgument);

    let error = service
        .apply_firewall(tonic::Request::new(v1::ApplyFirewallRequest {
            provider_id: "vm-1".to_owned(),
            rules: Vec::new(),
            kind: v1::InstanceKind::Vm as i32,
            public_ip: String::new(),
            public_ipv6: String::new(),
            public_ipv6_prefix: "2001:db8::/129".to_owned(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect_err("ipv6 prefix is validated");
    assert_eq!(error.code(), tonic::Code::InvalidArgument);
}

#[tokio::test]
async fn unavailable_node_firewall_maps_to_unavailable() {
    struct UnavailableFirewall;

    #[async_trait::async_trait]
    impl agent_core::InstanceFirewallProvider for UnavailableFirewall {
        async fn apply_rules(
            &self,
            _target: &agent_core::InstanceFirewallTarget,
            _rules: &[agent_core::network::FirewallRuleSpec],
        ) -> Result<(), leaf_kernel::error::DomainError> {
            Err(leaf_kernel::error::DomainError::unavailable(
                "node firewall (nft missing)",
            ))
        }

        async fn bypass(&self, _provider_id: &str) -> Result<(), leaf_kernel::error::DomainError> {
            Err(leaf_kernel::error::DomainError::unavailable(
                "node firewall (nft missing)",
            ))
        }

        async fn state(
            &self,
            _provider_id: &str,
        ) -> Result<agent_core::InstanceFirewallState, leaf_kernel::error::DomainError> {
            Err(leaf_kernel::error::DomainError::unavailable(
                "node firewall (nft missing)",
            ))
        }

        async fn add_mapping(
            &self,
            _provider_id: &str,
            _request: &agent_core::DynamicMappingRequest,
        ) -> Result<agent_core::DynamicMapping, leaf_kernel::error::DomainError> {
            Err(leaf_kernel::error::DomainError::unavailable(
                "node firewall (nft missing)",
            ))
        }

        async fn remove_mapping(
            &self,
            _provider_id: &str,
            _protocol: &str,
            _public_port: u16,
        ) -> Result<(), leaf_kernel::error::DomainError> {
            Err(leaf_kernel::error::DomainError::unavailable(
                "node firewall (nft missing)",
            ))
        }

        async fn remove_instance(
            &self,
            _provider_id: &str,
        ) -> Result<(), leaf_kernel::error::DomainError> {
            Err(leaf_kernel::error::DomainError::unavailable(
                "node firewall (nft missing)",
            ))
        }
        async fn find_instance(
            &self,
            _private_ip: std::net::Ipv4Addr,
        ) -> Result<Option<agent_core::InstanceFirewallState>, leaf_kernel::error::DomainError>
        {
            Err(leaf_kernel::error::DomainError::unavailable(
                "node firewall (nft missing)",
            ))
        }
    }

    let service = service().with_firewall(Arc::new(UnavailableFirewall));
    let error = service
        .apply_firewall(tonic::Request::new(v1::ApplyFirewallRequest {
            provider_id: "vm-1".to_owned(),
            rules: Vec::new(),
            kind: v1::InstanceKind::Vm as i32,
            public_ip: "203.0.113.10".to_owned(),
            public_ipv6: String::new(),
            public_ipv6_prefix: String::new(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect_err("nft unavailable");
    assert_eq!(error.code(), tonic::Code::Unavailable);
    assert!(error.message().contains("nft missing"), "{error}");
}

/// A provider that counts the mutating calls the service forwards.
struct CountingProvider {
    inner: Arc<MockProvider>,
    creates: AtomicUsize,
    deletes: AtomicUsize,
    powers: AtomicUsize,
    statuses: AtomicUsize,
    consoles: AtomicUsize,
    fail_power: bool,
}

impl CountingProvider {
    fn new(inner: Arc<MockProvider>) -> Self {
        Self {
            inner,
            creates: AtomicUsize::new(0),
            deletes: AtomicUsize::new(0),
            powers: AtomicUsize::new(0),
            statuses: AtomicUsize::new(0),
            consoles: AtomicUsize::new(0),
            fail_power: false,
        }
    }

    fn with_failing_power(inner: Arc<MockProvider>) -> Self {
        Self {
            fail_power: true,
            ..Self::new(inner)
        }
    }
}

#[async_trait::async_trait]
impl InstanceProvider for CountingProvider {
    fn kinds(&self) -> &[InstanceKind] {
        self.inner.kinds()
    }

    async fn create(
        &self,
        spec: InstanceSpec,
        progress: Box<dyn agent_core::ProgressSink>,
    ) -> Result<ExternalId, leaf_kernel::error::DomainError> {
        self.creates.fetch_add(1, Ordering::Relaxed);
        self.inner.create(spec, progress).await
    }

    async fn delete(&self, id: &ExternalId) -> Result<(), leaf_kernel::error::DomainError> {
        self.deletes.fetch_add(1, Ordering::Relaxed);
        self.inner.delete(id).await
    }

    async fn power(
        &self,
        id: &ExternalId,
        action: agent_core::PowerAction,
    ) -> Result<(), leaf_kernel::error::DomainError> {
        self.powers.fetch_add(1, Ordering::Relaxed);
        if self.fail_power {
            return Err(leaf_kernel::error::DomainError::conflict("power locked"));
        }
        self.inner.power(id, action).await
    }

    async fn status(
        &self,
        id: &ExternalId,
    ) -> Result<agent_core::InstanceState, leaf_kernel::error::DomainError> {
        self.statuses.fetch_add(1, Ordering::Relaxed);
        self.inner.status(id).await
    }

    async fn stats(
        &self,
        id: &ExternalId,
    ) -> Result<agent_core::InstanceStats, leaf_kernel::error::DomainError> {
        self.inner.stats(id).await
    }

    async fn console(
        &self,
        id: &ExternalId,
    ) -> Result<agent_core::ConsoleSession, leaf_kernel::error::DomainError> {
        self.consoles.fetch_add(1, Ordering::Relaxed);
        self.inner.console(id).await
    }
}

fn service_with_provider<P>(provider: Arc<P>) -> NodeAgentService
where
    P: InstanceProvider + 'static,
{
    let mut registry = ProviderRegistry::new();
    registry.register(provider).expect("a free kind");
    NodeAgentService::new(
        Arc::new(registry),
        NodeIdentity {
            node_id: "node-1".to_owned(),
            software_versions: [("agent".to_owned(), "0.1.0".to_owned())]
                .into_iter()
                .collect::<BTreeMap<_, _>>(),
        },
        Arc::new(|| agent_core::NodeStats {
            cpu_percent: 10.0,
            memory_used_mb: 2_000,
            memory_total_mb: 8_000,
            disk_used_gb: 40,
            disk_total_gb: 200,
            rx_bytes: 1_024,
            tx_bytes: 2_048,
            storage_pools: Vec::new(),
        }),
        Arc::new(TestSystem::default()),
    )
    .with_upload_limit_bytes(UPLOAD_LIMIT_BYTES)
    .with_timing(StreamTiming {
        interval: Duration::from_millis(1),
    })
}

const TEST_INSTANT: &str = "2026-12-21T10:00:00Z";

fn fixed_clock() -> Arc<FixedClock> {
    let at: jiff::Timestamp = TEST_INSTANT.parse().expect("a timestamp");
    Arc::new(FixedClock::new(at))
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "every request literal assigns the Option field directly"
)]
fn operation_with(id: &str, offset_ms: i64) -> Option<v1::OperationContext> {
    let at: jiff::Timestamp = TEST_INSTANT.parse().expect("a timestamp");
    Some(v1::OperationContext {
        operation_id: id.to_owned(),
        deadline_unix_ms: at.as_millisecond() + offset_ms,
    })
}

fn create_request_with(
    kind: InstanceKind,
    operation: Option<v1::OperationContext>,
) -> v1::CreateInstanceRequest {
    let mut request = create_request(kind);
    request.operation = operation;
    request
}

#[tokio::test]
async fn a_retried_create_replays_the_recorded_outcome_without_creating_twice() {
    let provider = Arc::new(CountingProvider::new(Arc::new(MockProvider::every_kind())));
    let service = service_with_provider(provider.clone()).with_clock(fixed_clock());
    let request = create_request_with(InstanceKind::Game, operation_with("op-create", 60_000));

    let first = created_id_for(&service, request.clone()).await;
    assert_eq!(provider.creates.load(Ordering::Relaxed), 1);

    let retry = created_id_for(&service, request).await;
    assert_eq!(retry, first);
    assert_eq!(provider.creates.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn a_changed_payload_under_a_seen_operation_id_conflicts() {
    let provider = Arc::new(CountingProvider::new(Arc::new(MockProvider::every_kind())));
    let service = service_with_provider(provider.clone()).with_clock(fixed_clock());
    let first = create_request_with(InstanceKind::Game, operation_with("op-conflict", 60_000));
    created_id_for(&service, first).await;

    let mut changed =
        create_request_with(InstanceKind::Game, operation_with("op-conflict", 60_000));
    changed.spec.as_mut().expect("a spec").memory_mb += 1;

    let Err(status) = service.create_instance(tonic::Request::new(changed)).await else {
        panic!("a changed payload is a conflict");
    };
    assert_eq!(status.code(), tonic::Code::AlreadyExists);
    assert_eq!(provider.creates.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn an_expired_operation_is_refused_without_running() {
    let provider = Arc::new(CountingProvider::new(Arc::new(MockProvider::every_kind())));
    let service = service_with_provider(provider.clone()).with_clock(fixed_clock());
    let request = create_request_with(InstanceKind::Game, operation_with("op-expired", -1_000));

    let Err(status) = service.create_instance(tonic::Request::new(request)).await else {
        panic!("an expired operation is refused");
    };
    assert_eq!(status.code(), tonic::Code::DeadlineExceeded);
    assert_eq!(provider.creates.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn a_mutating_request_without_an_operation_context_is_refused() {
    let provider = Arc::new(CountingProvider::new(Arc::new(MockProvider::every_kind())));
    let service = service_with_provider(provider.clone()).with_clock(fixed_clock());

    let Err(status) = service
        .create_instance(tonic::Request::new(create_request_with(
            InstanceKind::Game,
            None,
        )))
        .await
    else {
        panic!("a create without an operation context is refused");
    };
    assert_eq!(status.code(), tonic::Code::InvalidArgument);

    let Err(status) = service
        .power_instance(tonic::Request::new(v1::PowerInstanceRequest {
            provider_id: "mock-0".to_owned(),
            action: v1::PowerAction::Start as i32,
            operation: None,
            instance: None,
        }))
        .await
    else {
        panic!("a power without an operation context is refused");
    };
    assert_eq!(status.code(), tonic::Code::InvalidArgument);

    let Err(status) = service
        .update_node_config(tonic::Request::new(v1::UpdateNodeConfigRequest {
            node_id: "node-1".to_owned(),
            operation: Some(v1::OperationContext {
                operation_id: String::new(),
                deadline_unix_ms: FAR_FUTURE_UNIX_MS,
            }),
            ..v1::UpdateNodeConfigRequest::default()
        }))
        .await
    else {
        panic!("a blank operation id is refused");
    };
    assert_eq!(status.code(), tonic::Code::InvalidArgument);
    assert_eq!(provider.creates.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn delete_and_power_retries_replay_their_recorded_outcomes() {
    let provider = Arc::new(CountingProvider::new(Arc::new(MockProvider::every_kind())));
    let service = service_with_provider(provider.clone()).with_clock(fixed_clock());
    let id = created_id_for(
        &service,
        create_request_with(InstanceKind::Vm, operation_with("op-setup-power", 60_000)),
    )
    .await;

    let power = v1::PowerInstanceRequest {
        provider_id: id.clone(),
        action: v1::PowerAction::Stop as i32,
        operation: operation_with("op-power", 60_000),
        instance: None,
    };
    service
        .power_instance(tonic::Request::new(power.clone()))
        .await
        .expect("the first power runs");
    assert_eq!(provider.powers.load(Ordering::Relaxed), 1);

    service
        .power_instance(tonic::Request::new(power))
        .await
        .expect("the retry replays the recorded outcome");
    assert_eq!(provider.powers.load(Ordering::Relaxed), 1);

    let delete = v1::DeleteInstanceRequest {
        provider_id: id,
        kind: "vm".to_owned(),
        operation: operation_with("op-delete", 60_000),
        instance: None,
    };
    service
        .delete_instance(tonic::Request::new(delete.clone()))
        .await
        .expect("the first delete runs");
    assert_eq!(provider.deletes.load(Ordering::Relaxed), 1);

    service
        .delete_instance(tonic::Request::new(delete))
        .await
        .expect("the delete retry replays the recorded outcome");
    assert_eq!(provider.deletes.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn a_recorded_failure_is_replayed_with_its_status() {
    let provider = Arc::new(CountingProvider::with_failing_power(Arc::new(
        MockProvider::every_kind(),
    )));
    let service = service_with_provider(provider.clone()).with_clock(fixed_clock());
    let id = created_id_for(
        &service,
        create_request_with(InstanceKind::Vm, operation_with("op-setup-fail", 60_000)),
    )
    .await;

    let request = v1::PowerInstanceRequest {
        provider_id: id,
        action: v1::PowerAction::Stop as i32,
        operation: operation_with("op-power-fail", 60_000),
        instance: None,
    };
    let Err(first) = service
        .power_instance(tonic::Request::new(request.clone()))
        .await
    else {
        panic!("the provider refuses");
    };
    assert_eq!(first.code(), tonic::Code::FailedPrecondition);
    assert_eq!(provider.powers.load(Ordering::Relaxed), 1);

    let Err(retry) = service.power_instance(tonic::Request::new(request)).await else {
        panic!("the retry replays the failure");
    };
    assert_eq!(retry.code(), tonic::Code::FailedPrecondition);
    assert_eq!(retry.message(), first.message());
    assert_eq!(provider.powers.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn a_recorded_outcome_survives_a_service_restart() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let path = directory.path().join("operations.json");
    let provider = Arc::new(CountingProvider::new(Arc::new(MockProvider::every_kind())));
    let first = service_with_provider(provider.clone())
        .with_clock(fixed_clock())
        .with_operation_store_path(&path)
        .expect("the store opens");
    let request = create_request_with(InstanceKind::Game, operation_with("op-restart", 60_000));
    let id = created_id_for(&first, request.clone()).await;
    assert_eq!(provider.creates.load(Ordering::Relaxed), 1);

    let restarted = service_with_provider(provider.clone())
        .with_clock(fixed_clock())
        .with_operation_store_path(&path)
        .expect("the store reopens");
    let retried = created_id_for(&restarted, request).await;
    assert_eq!(retried, id);
    assert_eq!(provider.creates.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn capabilities_report_every_scope_and_operation_with_state_and_reason() {
    let snapshot = service()
        .get_capabilities(tonic::Request::new(v1::GetCapabilitiesRequest {}))
        .await
        .expect("the service answers")
        .into_inner();

    assert_eq!(
        snapshot.entries.len(),
        CapabilityScope::all().len() * CapabilityOperation::all().len()
    );
    for scope in CapabilityScope::all() {
        for operation in CapabilityOperation::all() {
            assert!(
                snapshot
                    .entries
                    .iter()
                    .any(|entry| entry.scope == scope.as_str()
                        && entry.operation == operation.as_str()),
                "missing {} {}",
                scope.as_str(),
                operation.as_str()
            );
        }
    }

    let vm_create = capability_entry(&snapshot, "vm", "instance_create");
    assert_eq!(vm_create.state, v1::CapabilityState::Ready as i32);
    assert_eq!(vm_create.reason, "");
    let firewall = capability_entry(&snapshot, "node", "firewall");
    assert_eq!(firewall.state, v1::CapabilityState::Unavailable as i32);
    assert_ne!(firewall.reason, "");

    let limited = service_with(MockProvider::serving(&[InstanceKind::Vm]))
        .get_capabilities(tonic::Request::new(v1::GetCapabilitiesRequest {}))
        .await
        .expect("the service answers")
        .into_inner();
    let container_create = capability_entry(&limited, "container", "instance_create");
    assert_eq!(
        container_create.state,
        v1::CapabilityState::Unsupported as i32
    );
    let node_create = capability_entry(&limited, "node", "instance_create");
    assert_eq!(node_create.state, v1::CapabilityState::Unsupported as i32);
}

#[tokio::test]
async fn an_unavailable_capability_carries_its_reason_for_its_kind_only() {
    let mut registry = ProviderRegistry::new();
    registry
        .register_with_capabilities(Arc::new(MockProvider::every_kind()))
        .expect("a free kind");
    let registry = Arc::new(registry);
    let overlay = ReadinessOverlay::new().mark(
        CapabilityScope::Instance(InstanceKind::Vm),
        CapabilityOperation::InstanceCreate,
        "KVM is not available",
    );
    let runtime = NodeRuntime::new(Arc::clone(&registry)).with_readiness(Arc::new(overlay));
    let service = service_over_runtime(registry, runtime);

    let snapshot = service
        .get_capabilities(tonic::Request::new(v1::GetCapabilitiesRequest {}))
        .await
        .expect("the service answers")
        .into_inner();
    let vm_create = capability_entry(&snapshot, "vm", "instance_create");
    assert_eq!(vm_create.state, v1::CapabilityState::Unavailable as i32);
    assert_eq!(vm_create.reason, "KVM is not available");
    let container_create = capability_entry(&snapshot, "container", "instance_create");
    assert_eq!(container_create.state, v1::CapabilityState::Ready as i32);
    assert_eq!(container_create.reason, "");
}

#[tokio::test]
async fn an_unavailable_capability_refuses_the_call_with_its_reason() {
    let mut registry = ProviderRegistry::new();
    registry
        .register_with_capabilities(Arc::new(MockProvider::every_kind()))
        .expect("a free kind");
    let registry = Arc::new(registry);
    let overlay = ReadinessOverlay::new().mark(
        CapabilityScope::Instance(InstanceKind::Vm),
        CapabilityOperation::InstanceCreate,
        "KVM is not available",
    );
    let runtime = NodeRuntime::new(Arc::clone(&registry)).with_readiness(Arc::new(overlay));
    let service = service_over_runtime(registry, runtime);

    let Err(status) = service
        .create_instance(tonic::Request::new(create_request(InstanceKind::Vm)))
        .await
    else {
        panic!("VM creation is unavailable");
    };
    assert_eq!(status.code(), tonic::Code::Unavailable);
    assert_eq!(status.message(), "KVM is not available");

    let container_id = created_id(&service, InstanceKind::Container).await;
    assert!(container_id.starts_with("mock-"));
}

#[tokio::test]
async fn node_info_carries_the_capability_snapshot_and_keeps_capability_names() {
    let service = service();
    let info = service
        .get_node_info(tonic::Request::new(v1::NodeInfoRequest {}))
        .await
        .expect("the service answers")
        .into_inner();
    let snapshot = service
        .get_capabilities(tonic::Request::new(v1::GetCapabilitiesRequest {}))
        .await
        .expect("the service answers")
        .into_inner();

    assert_eq!(info.capability_snapshot, Some(snapshot));
    assert!(info.capabilities.iter().any(|name| name == "media"));
    assert!(info.capabilities.iter().any(|name| name == "storage"));
}

#[tokio::test]
async fn instance_operations_reject_a_wrong_kind_without_reaching_its_provider() {
    let (service, container) = service_with_vm_and_container();
    let container_id = created_id(&service, InstanceKind::Container).await;
    assert_eq!(container.creates.load(Ordering::Relaxed), 1);

    let container_statuses = container.statuses.load(Ordering::Relaxed);
    let error = service
        .get_instance_state(tonic::Request::new(v1::GetInstanceStateRequest {
            provider_id: container_id.clone(),
            instance: instance_ref(InstanceKind::Vm, &container_id),
        }))
        .await
        .expect_err("a VM provider does not own a container id");
    assert_eq!(error.code(), tonic::Code::NotFound);
    assert_eq!(
        container.statuses.load(Ordering::Relaxed),
        container_statuses
    );

    let error = service
        .delete_instance(tonic::Request::new(v1::DeleteInstanceRequest {
            provider_id: container_id.clone(),
            kind: String::new(),
            operation: operation(),
            instance: instance_ref(InstanceKind::Vm, &container_id),
        }))
        .await
        .expect_err("a VM provider does not own a container id");
    assert_eq!(error.code(), tonic::Code::NotFound);
    assert_eq!(container.deletes.load(Ordering::Relaxed), 0);

    let error = service
        .power_instance(tonic::Request::new(v1::PowerInstanceRequest {
            provider_id: container_id.clone(),
            action: v1::PowerAction::Start as i32,
            operation: operation(),
            instance: instance_ref(InstanceKind::Vm, &container_id),
        }))
        .await
        .expect_err("a VM provider does not own a container id");
    assert_eq!(error.code(), tonic::Code::NotFound);
    assert_eq!(container.powers.load(Ordering::Relaxed), 0);

    let reference =
        agent_core::InstanceRef::new(InstanceKind::Vm, ExternalId::new(container_id.clone()))
            .expect("a reference");
    let (input_tx, input_rx) = tokio::sync::mpsc::channel(1);
    drop(input_tx);
    let error = service
        .open_console_ref(
            reference,
            tokio_stream::wrappers::ReceiverStream::new(input_rx),
        )
        .await
        .err()
        .expect("a VM provider does not own a container id");
    assert_eq!(error.code(), tonic::Code::NotFound);
    assert_eq!(container.consoles.load(Ordering::Relaxed), 0);

    let error = service
        .get_instance_state(tonic::Request::new(v1::GetInstanceStateRequest {
            provider_id: container_id.clone(),
            instance: Some(v1::InstanceRef {
                kind: v1::InstanceKind::Unspecified as i32,
                provider_id: container_id,
            }),
        }))
        .await
        .expect_err("an unspecified kind is refused");
    assert_eq!(error.code(), tonic::Code::InvalidArgument);
}

#[tokio::test]
async fn instance_operations_reach_the_provider_for_their_kind() {
    let (service, container) = service_with_vm_and_container();
    let container_id = created_id(&service, InstanceKind::Container).await;

    let state = service
        .get_instance_state(tonic::Request::new(v1::GetInstanceStateRequest {
            provider_id: String::new(),
            instance: instance_ref(InstanceKind::Container, &container_id),
        }))
        .await
        .expect("the container exists")
        .into_inner();
    assert_eq!(state.provider_id, container_id);
    assert_eq!(
        state.state,
        state_to_proto(agent_core::InstanceState::Running) as i32
    );

    service
        .power_instance(tonic::Request::new(v1::PowerInstanceRequest {
            provider_id: container_id.clone(),
            action: v1::PowerAction::Start as i32,
            operation: operation(),
            instance: instance_ref(InstanceKind::Container, &container_id),
        }))
        .await
        .expect("the container starts");
    assert_eq!(container.powers.load(Ordering::Relaxed), 1);

    let reference = agent_core::InstanceRef::new(
        InstanceKind::Container,
        ExternalId::new(container_id.clone()),
    )
    .expect("a reference");
    let (input_tx, input_rx) = tokio::sync::mpsc::channel(1);
    drop(input_tx);
    let _console = service
        .open_console_ref(
            reference,
            tokio_stream::wrappers::ReceiverStream::new(input_rx),
        )
        .await
        .expect("the console opens");
    assert_eq!(container.consoles.load(Ordering::Relaxed), 1);

    service
        .delete_instance(tonic::Request::new(v1::DeleteInstanceRequest {
            provider_id: container_id.clone(),
            kind: String::new(),
            operation: operation(),
            instance: instance_ref(InstanceKind::Container, &container_id),
        }))
        .await
        .expect("the container is removed");
    assert_eq!(container.deletes.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn an_unsupported_provider_capability_maps_to_unimplemented() {
    let service = service_with_provider(Arc::new(MockProvider::every_kind()));
    let id = created_id(&service, InstanceKind::Container).await;

    let error = service
        .list_files(tonic::Request::new(v1::ListFilesRequest {
            provider_id: id.clone(),
            path: "/".to_owned(),
            instance: instance_ref(InstanceKind::Container, &id),
        }))
        .await
        .expect_err("a plain provider has no file operations");

    assert_eq!(error.code(), tonic::Code::Unimplemented);
}

/// A client-side envelope peer wired to the service's streaming handler.
struct EnvelopePeer {
    outgoing: mpsc::Sender<Result<v1::EnvelopeFrame, tonic::Status>>,
    incoming:
        std::pin::Pin<Box<dyn Stream<Item = Result<v1::EnvelopeFrame, tonic::Status>> + Send>>,
    session: EnvelopeSession,
}

impl EnvelopePeer {
    async fn send_record(&self, record: Vec<u8>) {
        self.outgoing
            .send(Ok(envelope_frame(v1::envelope_frame::Payload::Record(
                record,
            ))))
            .await
            .expect("the server stream is open");
    }

    async fn send_control(&mut self, message: &ControlMessage) {
        let encoded = message.encode().expect("encodes");
        let record = self
            .session
            .seal(ContentType::ControlJson, None, &encoded)
            .expect("seals");
        self.send_record(record).await;
    }

    async fn send_raw_control(&mut self, bytes: &[u8]) {
        let record = self
            .session
            .seal(ContentType::ControlJson, None, bytes)
            .expect("seals");
        self.send_record(record).await;
    }

    async fn send_binary(&mut self, frame: &BinaryFrame) {
        let record = self
            .session
            .seal(ContentType::BinaryFrame, None, &frame.encode())
            .expect("seals");
        self.send_record(record).await;
    }

    async fn recv(&mut self) -> Result<Option<ProtocolMessage>, tonic::Status> {
        let Some(frame) = self.incoming.next().await else {
            return Ok(None);
        };
        let Some(v1::envelope_frame::Payload::Record(record)) = frame?.payload else {
            return Err(tonic::Status::internal("the node sent a non-record frame"));
        };
        let opened = self
            .session
            .open(&record)
            .map_err(|error| tonic::Status::data_loss(error.to_string()))?;
        match opened.content_type {
            ContentType::ControlJson => {
                let message = ControlMessage::decode(&opened.plaintext)
                    .map_err(|error| tonic::Status::data_loss(error.to_string()))?;
                Ok(Some(ProtocolMessage::Control(message)))
            }
            ContentType::BinaryFrame => {
                let frame = BinaryFrame::decode(&opened.plaintext)
                    .map_err(|error| tonic::Status::data_loss(error.to_string()))?;
                Ok(Some(ProtocolMessage::Binary(frame)))
            }
        }
    }
}

fn envelope_frame(payload: v1::envelope_frame::Payload) -> v1::EnvelopeFrame {
    v1::EnvelopeFrame {
        payload: Some(payload),
    }
}

fn test_exporter() -> ExporterBinding {
    ExporterBinding {
        bytes: [7u8; 32],
        peer: PeerIdentity {
            name: "panel".to_owned(),
            fingerprint_sha256: "00".repeat(32),
        },
        negotiated_group: node_transport::REQUIRED_GROUP.to_owned(),
    }
}

async fn open_peer(
    service: &NodeAgentService,
    exporter: &ExporterBinding,
    public_key: &NodePublicKey,
) -> EnvelopePeer {
    let (outgoing, outgoing_rx) = mpsc::channel(8);
    let (init, pending) = begin_handshake(public_key, &exporter.bytes).expect("begins");
    outgoing
        .send(Ok(envelope_frame(
            v1::envelope_frame::Payload::HandshakeInit(v1::EnvelopeHandshakeInit {
                ephemeral_public: init.ephemeral_public,
                static_ciphertext: init.static_ciphertext,
            }),
        )))
        .await
        .expect("sends the handshake init");

    let incoming = service
        .serve_envelope(
            exporter,
            tokio_stream::wrappers::ReceiverStream::new(outgoing_rx),
        )
        .await
        .expect("the handshake is accepted");
    let mut incoming: std::pin::Pin<
        Box<dyn Stream<Item = Result<v1::EnvelopeFrame, tonic::Status>> + Send>,
    > = Box::pin(incoming);
    let reply = incoming
        .next()
        .await
        .expect("a handshake reply frame")
        .expect("a handshake reply");
    let Some(v1::envelope_frame::Payload::HandshakeReply(reply)) = reply.payload else {
        panic!("the node must answer with a handshake reply");
    };
    let session = pending
        .finish(
            &HandshakeReply {
                ephemeral_ciphertext: reply.ephemeral_ciphertext,
            },
            &exporter.bytes,
        )
        .expect("finishes the handshake");

    EnvelopePeer {
        outgoing,
        incoming,
        session,
    }
}

#[test]
fn envelope_requires_a_tls_exporter_extension() {
    let exporter = test_exporter();
    let mut request = tonic::Request::new(());
    let status = crate::service::exporter_from_request(&request).expect_err("no exporter");
    assert_eq!(status.code(), tonic::Code::FailedPrecondition);

    request.extensions_mut().insert(exporter.clone());
    assert_eq!(
        crate::service::exporter_from_request(&request).expect("an exporter"),
        exporter
    );
}

#[tokio::test]
async fn envelope_handler_refuses_a_request_without_an_exporter_extension() {
    let streaming = tonic::codec::Streaming::new_request(
        tonic_prost::ProstDecoder::<v1::EnvelopeFrame>::default(),
        tonic::body::Body::empty(),
        None,
        None,
    );
    let outcome = service().envelope(tonic::Request::new(streaming)).await;
    let Err(status) = outcome else {
        panic!("a request without the exporter context must be refused");
    };
    assert_eq!(status.code(), tonic::Code::FailedPrecondition);
}

#[tokio::test]
async fn envelope_handshake_and_capabilities_round_trip() {
    let key = NodeStaticKey::generate();
    let expected = key.public_key();
    let service = service().with_pq_key(key);
    assert_eq!(service.pq_public_key(), expected);
    let exporter = test_exporter();
    let mut peer = open_peer(&service, &exporter, &expected).await;

    let request =
        ControlMessage::new(ControlKind::GetCapabilities, json!({})).expect("valid control");
    peer.send_control(&request).await;
    let ProtocolMessage::Control(response) = peer
        .recv()
        .await
        .expect("a response")
        .expect("a control message")
    else {
        panic!("capabilities travel as a control message");
    };
    assert_eq!(response.kind(), ControlKind::Capabilities);
    let entries = response.payload()["entries"]
        .as_array()
        .expect("an entries array");
    let snapshot = service.runtime().capabilities();
    assert_eq!(entries.len(), snapshot.len());
    for ((scope, operation), state) in snapshot.iter() {
        let entry = entries
            .iter()
            .find(|entry| {
                entry["scope"] == scope.as_str() && entry["operation"] == operation.as_str()
            })
            .unwrap_or_else(|| panic!("missing {} {}", scope.as_str(), operation.as_str()));
        let expected_state = match state {
            CapabilityState::Ready => "ready",
            CapabilityState::Unavailable { .. } => "unavailable",
            CapabilityState::Unsupported => "unsupported",
        };
        assert_eq!(entry["state"], expected_state);
        assert_eq!(entry["reason"], state.reason().unwrap_or(""));
    }
    let firewall = entries
        .iter()
        .find(|entry| entry["scope"] == "node" && entry["operation"] == "firewall")
        .expect("a firewall entry");
    assert_eq!(firewall["state"], "unavailable");
    assert_ne!(firewall["reason"], "");
}

#[tokio::test]
async fn envelope_binary_frame_is_answered_with_an_error_naming_the_stream() {
    let service = service();
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let mut peer = open_peer(&service, &exporter, &public_key).await;

    let frame = BinaryFrame::new(42, 0, false, b"raw console bytes".to_vec()).expect("valid frame");
    peer.send_binary(&frame).await;
    let ProtocolMessage::Control(response) = peer
        .recv()
        .await
        .expect("a response")
        .expect("a control message")
    else {
        panic!("the refusal is a control message, not an echo of the frame");
    };
    assert_eq!(response.kind(), ControlKind::Error);
    assert_eq!(response.payload()["code"], "unknown_stream");
    let message = response.payload()["message"].as_str().expect("a message");
    assert!(message.contains("42"), "{message}");
}

#[tokio::test]
async fn envelope_unsupported_control_kinds_return_an_error_and_acks_stay_silent() {
    let service = service();
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let mut peer = open_peer(&service, &exporter, &public_key).await;

    let unsupported = ControlMessage::new(ControlKind::Event, json!({})).expect("valid control");
    peer.send_control(&unsupported).await;
    let ProtocolMessage::Control(error) = peer
        .recv()
        .await
        .expect("a response")
        .expect("a control message")
    else {
        panic!("an unsupported control kind is refused with a control message");
    };
    assert_eq!(error.kind(), ControlKind::Error);
    assert_eq!(error.payload()["code"], "unsupported");
    let message = error.payload()["message"].as_str().expect("a message");
    assert!(message.contains("event"), "{message}");

    let ack = ControlMessage::new(ControlKind::EventAck, json!({ "event_id": "e1" }))
        .expect("valid control");
    peer.send_control(&ack).await;
    let request =
        ControlMessage::new(ControlKind::GetCapabilities, json!({})).expect("valid control");
    peer.send_control(&request).await;
    let ProtocolMessage::Control(next) = peer
        .recv()
        .await
        .expect("a response")
        .expect("a control message")
    else {
        panic!("capabilities travel as a control message");
    };
    assert_eq!(
        next.kind(),
        ControlKind::Capabilities,
        "an acknowledgement must not produce a response"
    );
}

#[tokio::test]
async fn envelope_tampered_record_closes_the_stream() {
    let service = service();
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let mut peer = open_peer(&service, &exporter, &public_key).await;

    let request =
        ControlMessage::new(ControlKind::GetCapabilities, json!({})).expect("valid control");
    let mut record = peer
        .session
        .seal(
            ContentType::ControlJson,
            None,
            &request.encode().expect("encodes"),
        )
        .expect("seals");
    let last = record.len() - 1;
    record[last] ^= 0xff;
    peer.send_record(record).await;

    let status = peer
        .incoming
        .next()
        .await
        .expect("an error frame")
        .expect_err("a tampered record closes the stream");
    assert_eq!(status.code(), tonic::Code::Unauthenticated);
    assert!(
        peer.incoming.next().await.is_none(),
        "the stream closes without processing another frame"
    );
}

#[tokio::test]
async fn envelope_wrong_version_control_message_closes_the_stream() {
    let service = service();
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let mut peer = open_peer(&service, &exporter, &public_key).await;

    let request =
        ControlMessage::new(ControlKind::GetCapabilities, json!({})).expect("valid control");
    let encoded = String::from_utf8(request.encode().expect("encodes")).expect("UTF-8");
    let wrong_version = encoded.replace("\"version\":1", "\"version\":99");
    assert_ne!(wrong_version, encoded);
    peer.send_raw_control(wrong_version.as_bytes()).await;

    let status = peer
        .incoming
        .next()
        .await
        .expect("an error frame")
        .expect_err("a wrong protocol version closes the stream");
    assert_eq!(status.code(), tonic::Code::Aborted);
}

#[tokio::test]
async fn envelope_first_frame_must_be_a_handshake_init() {
    let service = service();
    let exporter = test_exporter();
    let (outgoing, outgoing_rx) = mpsc::channel(4);
    outgoing
        .send(Ok(envelope_frame(v1::envelope_frame::Payload::Record(
            vec![1, 2, 3],
        ))))
        .await
        .expect("sends a record first");

    let outcome = service
        .serve_envelope(
            &exporter,
            tokio_stream::wrappers::ReceiverStream::new(outgoing_rx),
        )
        .await;
    let Err(status) = outcome else {
        panic!("a record before the handshake must be refused");
    };
    assert_eq!(status.code(), tonic::Code::InvalidArgument);
}

#[tokio::test]
async fn envelope_handshake_with_a_foreign_node_key_fails_on_the_first_record() {
    let service = service();
    let exporter = test_exporter();
    let foreign = NodeStaticKey::generate();
    let foreign_public = foreign.public_key();
    assert_ne!(foreign_public, service.pq_public_key());
    let mut peer = open_peer(&service, &exporter, &foreign_public).await;

    let request =
        ControlMessage::new(ControlKind::GetCapabilities, json!({})).expect("valid control");
    peer.send_control(&request).await;
    let status = peer
        .incoming
        .next()
        .await
        .expect("an error frame")
        .expect_err("a mismatched node key closes the stream");
    assert_eq!(status.code(), tonic::Code::Unauthenticated);
}

/// A fake local tunnel attachment for the envelope tests.
#[derive(Clone, Default)]
struct TunnelFake {
    output: Arc<Mutex<Vec<mpsc::Sender<Vec<u8>>>>>,
    input: Arc<Mutex<Vec<mpsc::Receiver<Vec<u8>>>>>,
    requests: Arc<Mutex<Vec<TunnelRequest>>>,
    closes: Arc<AtomicUsize>,
}

impl TunnelFake {
    fn opened(&self) -> usize {
        self.requests.lock().expect("not poisoned").len()
    }

    fn closes(&self) -> usize {
        self.closes.load(Ordering::SeqCst)
    }

    fn take_output(&self) -> mpsc::Sender<Vec<u8>> {
        self.output.lock().expect("not poisoned").remove(0)
    }

    fn take_input(&self) -> mpsc::Receiver<Vec<u8>> {
        self.input.lock().expect("not poisoned").remove(0)
    }
}

#[async_trait::async_trait]
impl TunnelAttachment for TunnelFake {
    async fn open(
        &self,
        request: &TunnelRequest,
        _action: &str,
        limits: &TunnelLimits,
    ) -> Result<Box<dyn TunnelStream>, leaf_kernel::error::DomainError> {
        self.requests
            .lock()
            .expect("not poisoned")
            .push(request.clone());
        let (output_tx, output_rx) = mpsc::channel(16);
        let (input_tx, input_rx) = mpsc::channel(limits.max_in_flight_frames().max(1));
        self.output.lock().expect("not poisoned").push(output_tx);
        self.input.lock().expect("not poisoned").push(input_rx);
        Ok(Box::new(TunnelFakeStream {
            output: Some(output_rx),
            input: Some(input_tx),
            closes: Arc::clone(&self.closes),
        }))
    }
}

struct TunnelFakeStream {
    output: Option<mpsc::Receiver<Vec<u8>>>,
    input: Option<mpsc::Sender<Vec<u8>>>,
    closes: Arc<AtomicUsize>,
}

#[async_trait::async_trait]
impl TunnelStream for TunnelFakeStream {
    fn take_output(&mut self) -> Pin<Box<dyn Stream<Item = Vec<u8>> + Send>> {
        let output = self.output.take().expect("output is taken once");
        Box::pin(futures::stream::unfold(output, |mut output| async move {
            output.recv().await.map(|chunk| (chunk, output))
        }))
    }

    fn take_input(&mut self) -> mpsc::Sender<Vec<u8>> {
        self.input.take().expect("input is taken once")
    }

    async fn close(&mut self) {
        self.closes.fetch_add(1, Ordering::SeqCst);
    }
}

fn grant_signing_key() -> SigningKey {
    SigningKey::from_bytes(&[7; 32])
}

fn grant_public_key(key: &SigningKey) -> GrantPublicKey {
    GrantPublicKey::from_bytes(key.verifying_key().to_bytes())
}

fn tunnel_claims(
    kind: TunnelKind,
    instance: Option<&GrantInstance>,
    expires_offset_seconds: i64,
) -> GrantClaims {
    let now = jiff::Timestamp::now().as_second();
    let mut claims = GrantClaims::new(
        agent_core::NODE_GRANT_AUDIENCE,
        "node-1",
        kind.action(),
        now - 60,
        now + expires_offset_seconds,
    )
    .expect("valid claims")
    .single_use();
    if let Some(instance) = instance {
        claims = claims.with_instance(instance.clone());
    }
    claims
}

fn tunnel_grant(
    key: &SigningKey,
    kind: TunnelKind,
    instance: Option<&GrantInstance>,
    expires_offset_seconds: i64,
) -> String {
    tunnel_claims(kind, instance, expires_offset_seconds)
        .sign(key)
        .expect("signs")
}

fn tunnel_open_control(stream_id: u32, kind: TunnelKind, token: &str) -> ControlMessage {
    let payload = TunnelOpenPayload::new(stream_id, kind, token).expect("valid payload");
    ControlMessage::from_payload(ControlKind::TunnelOpen, &payload).expect("valid control")
}

fn tunnel_close_control(stream_id: u32) -> ControlMessage {
    let payload = TunnelClosePayload::panel(stream_id).expect("valid payload");
    ControlMessage::from_payload(ControlKind::TunnelClose, &payload).expect("valid control")
}

fn tunnel_service(key: &SigningKey, attachment: &TunnelFake) -> NodeAgentService {
    service()
        .with_tunnel_attachments(
            TunnelAttachments::new().with(TunnelKind::Console, Arc::new(attachment.clone())),
        )
        .with_grant_public_key(grant_public_key(key))
        .expect("a valid grant key")
}

async fn recv_control(peer: &mut EnvelopePeer) -> ControlMessage {
    match peer.recv().await.expect("a response").expect("a message") {
        ProtocolMessage::Control(message) => message,
        ProtocolMessage::Binary(_) => panic!("expected a control message"),
    }
}

async fn recv_binary(peer: &mut EnvelopePeer) -> BinaryFrame {
    match peer.recv().await.expect("a response").expect("a message") {
        ProtocolMessage::Binary(frame) => frame,
        ProtocolMessage::Control(message) => {
            panic!("expected a binary frame, got {}", message.kind().as_str())
        }
    }
}

#[tokio::test]
async fn envelope_tunnel_carries_frames_both_ways_and_closes() {
    let key = grant_signing_key();
    let attachment = TunnelFake::default();
    let service = tunnel_service(&key, &attachment);
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let mut peer = open_peer(&service, &exporter, &public_key).await;
    let token = tunnel_grant(&key, TunnelKind::Console, None, 300);

    peer.send_control(&tunnel_open_control(5, TunnelKind::Console, &token))
        .await;
    let opened = recv_control(&mut peer).await;
    assert_eq!(opened.kind(), ControlKind::TunnelOpened);
    assert_eq!(
        opened
            .payload_as::<TunnelOpenedPayload>()
            .expect("typed opened")
            .stream_id(),
        5
    );
    assert_eq!(attachment.opened(), 1);

    let output = attachment.take_output();
    output.send(b"hello".to_vec()).await.expect("sends output");
    let frame = recv_binary(&mut peer).await;
    assert_eq!(frame.stream_id(), 5);
    assert_eq!(frame.sequence(), 0);
    assert!(!frame.is_end());
    assert_eq!(frame.data(), b"hello");

    let mut input = attachment.take_input();
    peer.send_binary(&BinaryFrame::new(5, 0, false, b"typed".to_vec()).expect("valid frame"))
        .await;
    assert_eq!(input.recv().await.expect("a chunk"), b"typed");

    output.send(b"world".to_vec()).await.expect("sends output");
    let frame = recv_binary(&mut peer).await;
    assert_eq!(frame.sequence(), 1);
    assert_eq!(frame.data(), b"world");

    peer.send_control(&tunnel_close_control(5)).await;
    let end = recv_binary(&mut peer).await;
    assert!(end.is_end());
    assert_eq!(end.stream_id(), 5);
    assert_eq!(end.sequence(), 2);
    assert_eq!(attachment.closes(), 1);
}

#[tokio::test]
async fn envelope_tunnel_refuses_an_expired_capability_without_opening_an_attachment() {
    let key = grant_signing_key();
    let attachment = TunnelFake::default();
    let service = tunnel_service(&key, &attachment);
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let mut peer = open_peer(&service, &exporter, &public_key).await;
    let token = tunnel_grant(&key, TunnelKind::Console, None, -10);

    peer.send_control(&tunnel_open_control(5, TunnelKind::Console, &token))
        .await;
    let rejected = recv_control(&mut peer).await;
    assert_eq!(rejected.kind(), ControlKind::TunnelRejected);
    let payload = rejected
        .payload_as::<TunnelRejectedPayload>()
        .expect("typed rejection");
    assert_eq!(payload.stream_id(), 5);
    assert_eq!(payload.code(), "unauthorized");
    assert_eq!(attachment.opened(), 0);
}

#[tokio::test]
async fn envelope_tunnel_refuses_a_replayed_capability() {
    let key = grant_signing_key();
    let attachment = TunnelFake::default();
    let service = tunnel_service(&key, &attachment);
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let mut peer = open_peer(&service, &exporter, &public_key).await;
    let token = tunnel_grant(&key, TunnelKind::Console, None, 300);

    peer.send_control(&tunnel_open_control(5, TunnelKind::Console, &token))
        .await;
    assert_eq!(
        recv_control(&mut peer).await.kind(),
        ControlKind::TunnelOpened
    );
    peer.send_control(&tunnel_open_control(6, TunnelKind::Console, &token))
        .await;
    let rejected = recv_control(&mut peer).await;
    assert_eq!(rejected.kind(), ControlKind::TunnelRejected);
    assert_eq!(rejected.payload()["code"], "unauthorized");
    assert_eq!(attachment.opened(), 1);
}

#[tokio::test]
async fn envelope_tunnel_reports_an_unavailable_attachment() {
    let key = grant_signing_key();
    let service = service()
        .with_tunnel_attachments(TunnelAttachments::new())
        .with_grant_public_key(grant_public_key(&key))
        .expect("a valid grant key");
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let mut peer = open_peer(&service, &exporter, &public_key).await;
    let token = tunnel_grant(&key, TunnelKind::Console, None, 300);

    peer.send_control(&tunnel_open_control(5, TunnelKind::Console, &token))
        .await;
    let rejected = recv_control(&mut peer).await;
    assert_eq!(rejected.kind(), ControlKind::TunnelRejected);
    assert_eq!(rejected.payload()["code"], "attachment_unavailable");
}

#[tokio::test]
async fn envelope_tunnel_rejects_a_malformed_open_payload() {
    let key = grant_signing_key();
    let attachment = TunnelFake::default();
    let service = tunnel_service(&key, &attachment);
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let mut peer = open_peer(&service, &exporter, &public_key).await;

    let malformed = ControlMessage::new(ControlKind::TunnelOpen, json!({})).expect("valid control");
    peer.send_control(&malformed).await;
    let error = recv_control(&mut peer).await;
    assert_eq!(error.kind(), ControlKind::Error);
    assert_eq!(error.payload()["code"], "malformed");
    assert_eq!(attachment.opened(), 0);
}

#[tokio::test]
async fn envelope_tunnel_revocation_closes_the_active_stream() {
    let key = grant_signing_key();
    let attachment = TunnelFake::default();
    let service = tunnel_service(&key, &attachment);
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let mut peer = open_peer(&service, &exporter, &public_key).await;
    let claims = tunnel_claims(TunnelKind::Console, None, 300);
    let capability_id = claims.id().to_string();
    let token = claims.sign(&key).expect("signs");

    peer.send_control(&tunnel_open_control(5, TunnelKind::Console, &token))
        .await;
    assert_eq!(
        recv_control(&mut peer).await.kind(),
        ControlKind::TunnelOpened
    );

    let revoked = TunnelRevokedPayload::capability(&capability_id).expect("valid revocation");
    peer.send_control(
        &ControlMessage::from_payload(ControlKind::TunnelRevoked, &revoked).expect("valid control"),
    )
    .await;
    let end = recv_binary(&mut peer).await;
    assert!(end.is_end());
    let close = recv_control(&mut peer).await;
    assert_eq!(close.kind(), ControlKind::TunnelClose);
    let payload = close
        .payload_as::<TunnelClosePayload>()
        .expect("typed close");
    assert_eq!(payload.stream_id(), 5);
    assert_eq!(payload.code(), Some("revoked"));
    assert_eq!(attachment.closes(), 1);

    peer.send_binary(&BinaryFrame::new(5, 0, false, b"late".to_vec()).expect("valid frame"))
        .await;
    let error = recv_control(&mut peer).await;
    assert_eq!(error.kind(), ControlKind::Error);
    assert_eq!(error.payload()["code"], "unknown_stream");
    let message = error.payload()["message"].as_str().expect("a message");
    assert!(message.contains('5'), "{message}");
}

#[tokio::test]
async fn envelope_tunnel_revocation_by_instance_closes_the_active_stream() {
    let key = grant_signing_key();
    let attachment = TunnelFake::default();
    let service = tunnel_service(&key, &attachment);
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let mut peer = open_peer(&service, &exporter, &public_key).await;
    let instance = GrantInstance::new("vm", "leaf-a").expect("valid instance");
    let token = tunnel_grant(&key, TunnelKind::Console, Some(&instance), 300);
    let wire_instance = TunnelInstanceRef::new("vm", "leaf-a").expect("valid wire instance");
    let open = TunnelOpenPayload::new(5, TunnelKind::Console, &token)
        .expect("valid open")
        .with_instance(wire_instance.clone());

    peer.send_control(
        &ControlMessage::from_payload(ControlKind::TunnelOpen, &open).expect("control"),
    )
    .await;
    assert_eq!(
        recv_control(&mut peer).await.kind(),
        ControlKind::TunnelOpened
    );

    let revoked = TunnelRevokedPayload::for_instance(wire_instance);
    peer.send_control(
        &ControlMessage::from_payload(ControlKind::TunnelRevoked, &revoked).expect("control"),
    )
    .await;
    assert!(recv_binary(&mut peer).await.is_end());
    let close = recv_control(&mut peer).await;
    assert_eq!(close.kind(), ControlKind::TunnelClose);
    assert_eq!(close.payload()["code"], "revoked");
}

#[tokio::test]
async fn envelope_tunnel_limit_closes_the_stream_with_a_reason() {
    let key = grant_signing_key();
    let attachment = TunnelFake::default();
    let limits = TunnelLimits::default()
        .with_max_stream_bytes(4)
        .expect("valid bound");
    let service = tunnel_service(&key, &attachment).with_tunnel_limits(limits);
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let mut peer = open_peer(&service, &exporter, &public_key).await;
    let token = tunnel_grant(&key, TunnelKind::Console, None, 300);

    peer.send_control(&tunnel_open_control(5, TunnelKind::Console, &token))
        .await;
    assert_eq!(
        recv_control(&mut peer).await.kind(),
        ControlKind::TunnelOpened
    );
    let output = attachment.take_output();
    output
        .send(b"too much data".to_vec())
        .await
        .expect("sends output");

    let end = recv_binary(&mut peer).await;
    assert!(end.is_end());
    let close = recv_control(&mut peer).await;
    assert_eq!(close.kind(), ControlKind::TunnelClose);
    assert_eq!(close.payload()["code"], "limit_exceeded");
    assert_eq!(attachment.closes(), 1);
}

#[tokio::test]
async fn envelope_tunnel_splits_input_to_the_frame_limit() {
    let key = grant_signing_key();
    let attachment = TunnelFake::default();
    let limits = TunnelLimits::default()
        .with_max_frame_bytes(4)
        .expect("valid bound");
    let service = tunnel_service(&key, &attachment).with_tunnel_limits(limits);
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let mut peer = open_peer(&service, &exporter, &public_key).await;
    let token = tunnel_grant(&key, TunnelKind::Console, None, 300);

    peer.send_control(&tunnel_open_control(5, TunnelKind::Console, &token))
        .await;
    assert_eq!(
        recv_control(&mut peer).await.kind(),
        ControlKind::TunnelOpened
    );
    let mut input = attachment.take_input();
    peer.send_binary(&BinaryFrame::new(5, 0, false, b"abcdefgh".to_vec()).expect("valid frame"))
        .await;

    assert_eq!(input.recv().await.expect("a chunk"), b"abcd");
    assert_eq!(input.recv().await.expect("a chunk"), b"efgh");
}

#[tokio::test]
async fn envelope_tunnel_idle_timeout_closes_the_stream_with_a_reason() {
    let key = grant_signing_key();
    let attachment = TunnelFake::default();
    let limits = TunnelLimits::default()
        .with_idle_timeout(Duration::from_secs(10))
        .expect("valid bound")
        .with_absolute_timeout(Duration::from_secs(3_600))
        .expect("valid bound");
    let clock = FixedClock::new(jiff::Timestamp::now());
    let timers = Arc::new(ManualTimers::new(Arc::new(clock.clone())));
    let manager = TunnelManager::new(Arc::new(clock.clone()))
        .with_attachments(
            TunnelAttachments::new().with(TunnelKind::Console, Arc::new(attachment.clone())),
        )
        .with_limits(limits)
        .with_timers(timers.clone());
    let service = service()
        .with_tunnel_manager(manager)
        .with_grant_public_key(grant_public_key(&key))
        .expect("a valid grant key");
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let mut peer = open_peer(&service, &exporter, &public_key).await;
    let token = tunnel_grant(&key, TunnelKind::Console, None, 300);

    peer.send_control(&tunnel_open_control(5, TunnelKind::Console, &token))
        .await;
    assert_eq!(
        recv_control(&mut peer).await.kind(),
        ControlKind::TunnelOpened
    );
    tokio::task::yield_now().await;

    clock.advance(11);
    timers.wake();
    let end = recv_binary(&mut peer).await;
    assert!(end.is_end());
    let close = recv_control(&mut peer).await;
    assert_eq!(close.kind(), ControlKind::TunnelClose);
    assert_eq!(close.payload()["code"], "idle_timeout");
    assert_eq!(attachment.closes(), 1);
}

fn file_tunnel_claims(action: &str, instance: &GrantInstance, path: &str, max_size: u64) -> String {
    let expires = live_expiry();
    GrantClaims::new(
        agent_core::NODE_GRANT_AUDIENCE,
        "node-1",
        action,
        expires - 300,
        expires,
    )
    .expect("valid claims")
    .with_instance(instance.clone())
    .with_resource(path)
    .expect("a valid path")
    .with_max_size(max_size)
    .single_use()
    .sign(&grant_signing_key())
    .expect("signs")
}

fn file_open_control(
    stream_id: u32,
    token: &str,
    instance: &GrantInstance,
    path: &str,
    size: u64,
) -> ControlMessage {
    let instance =
        TunnelInstanceRef::new(instance.kind(), instance.id()).expect("valid wire instance");
    let payload = TunnelOpenPayload::new(stream_id, TunnelKind::File, token)
        .expect("valid open")
        .with_instance(instance)
        .with_resource(path)
        .expect("valid resource")
        .with_size(size);
    ControlMessage::from_payload(ControlKind::TunnelOpen, &payload).expect("valid control")
}

#[tokio::test]
async fn envelope_tunnel_file_upload_commits_on_the_end_frame() {
    let service = service().with_file_tunnel_attachment();
    let id = created_id(&service, InstanceKind::Container).await;
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let mut peer = open_peer(&service, &exporter, &public_key).await;
    let instance = GrantInstance::new("container", &id).expect("valid instance");
    let token = file_tunnel_claims("file.upload", &instance, "/uploaded.txt", 1_024);

    peer.send_control(&file_open_control(
        5,
        &token,
        &instance,
        "/uploaded.txt",
        1_024,
    ))
    .await;
    assert_eq!(
        recv_control(&mut peer).await.kind(),
        ControlKind::TunnelOpened
    );
    peer.send_binary(&BinaryFrame::new(5, 0, false, b"hello".to_vec()).expect("valid frame"))
        .await;
    peer.send_binary(&BinaryFrame::new(5, 1, true, Vec::new()).expect("valid end frame"))
        .await;

    let status = recv_binary(&mut peer).await;
    assert!(!status.is_end());
    let status: serde_json::Value = serde_json::from_slice(status.data()).expect("a status frame");
    assert_eq!(status["ok"], true);
    assert!(recv_binary(&mut peer).await.is_end());

    let read = service
        .read_file(tonic::Request::new(v1::ReadFileRequest {
            provider_id: id.clone(),
            path: "/uploaded.txt".to_owned(),
            max_bytes: 1_024,
            instance: instance_ref(InstanceKind::Container, &id),
        }))
        .await
        .expect("reads the uploaded file")
        .into_inner();
    assert_eq!(read.content, b"hello");
}

#[tokio::test]
async fn envelope_tunnel_file_download_streams_bounded_frames() {
    let service = service().with_file_tunnel_attachment().with_tunnel_limits(
        TunnelLimits::default()
            .with_max_frame_bytes(4)
            .expect("valid frame bound"),
    );
    let id = created_id(&service, InstanceKind::Container).await;
    service
        .write_file(tonic::Request::new(v1::WriteFileRequest {
            provider_id: id.clone(),
            path: "/download.txt".to_owned(),
            content: b"abcdefghij".to_vec(),
            operation: operation(),
            instance: None,
        }))
        .await
        .expect("writes the file");
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let mut peer = open_peer(&service, &exporter, &public_key).await;
    let instance = GrantInstance::new("container", &id).expect("valid instance");
    let token = file_tunnel_claims("file.download", &instance, "/download.txt", 1_024);

    peer.send_control(&file_open_control(
        5,
        &token,
        &instance,
        "/download.txt",
        1_024,
    ))
    .await;
    assert_eq!(
        recv_control(&mut peer).await.kind(),
        ControlKind::TunnelOpened
    );
    let mut content = Vec::new();
    loop {
        let frame = recv_binary(&mut peer).await;
        assert!(frame.data().len() <= 4, "each frame is bounded");
        if frame.is_end() {
            break;
        }
        content.extend_from_slice(frame.data());
    }
    assert_eq!(content, b"abcdefghij");
}

use agent_core::CapabilitySnapshot as CoreCapabilitySnapshot;
use agent_core::observed_state::{
    AppliedConfigState, AppliedConfigStatus, BootId, FirewallEnforcement, NodeHealth,
    ObservedChange, ObservedDataRoot, ObservedInstance, ObservedLifecycle, ObservedState,
    ObservedStateTracker,
};
use node_protocol::observed_state::{
    NodeHealthDto, ObservedDeltaDto, PullStateSnapshotPayload, StateAckPayload, StateDeltaPayload,
    StateSnapshotPayload, SubscribeObservedStatePayload,
};

const OBSERVED_BOOT_A: &str = "00000000-0000-4000-8000-000000000001";
const OBSERVED_BOOT_B: &str = "00000000-0000-4000-8000-000000000002";

fn observed_at(second: i64) -> jiff::Timestamp {
    jiff::Timestamp::from_second(second).expect("a valid timestamp")
}

fn observed_boot(text: &str) -> BootId {
    BootId::parse(text).expect("a valid boot id")
}

fn observed_initial_state(boot_id: &BootId, capabilities: CoreCapabilitySnapshot) -> ObservedState {
    ObservedState::new(
        boot_id.clone(),
        NodeHealth::Healthy,
        BTreeMap::from([("agent".to_owned(), "0.1.0".to_owned())]),
        capabilities,
        vec![ObservedDataRoot::new("volumes", true, true, 1_000, 400, None).expect("a root")],
        FirewallEnforcement::Enforced,
        Some(
            AppliedConfigState::new(3, "digest-3", AppliedConfigStatus::Applied).expect("a config"),
        ),
        vec![
            ObservedInstance::new(
                "leaf-a",
                InstanceKind::Vm,
                ObservedLifecycle::Running,
                observed_at(1),
            )
            .expect("an instance"),
        ],
    )
    .expect("a valid observed state")
}

fn observed_tracker(
    boot_text: &str,
    capabilities: CoreCapabilitySnapshot,
    capacity: usize,
) -> Arc<ObservedStateTracker> {
    let boot_id = observed_boot(boot_text);
    Arc::new(
        ObservedStateTracker::new(
            boot_id.clone(),
            observed_initial_state(&boot_id, capabilities),
        )
        .with_journal_capacity(capacity),
    )
}

async fn subscribe_observed(
    peer: &mut EnvelopePeer,
    boot_id: Option<&str>,
    acked_revision: Option<u64>,
) {
    let payload =
        SubscribeObservedStatePayload::new(boot_id, acked_revision).expect("a valid subscribe");
    let message = ControlMessage::from_payload(ControlKind::SubscribeObservedState, &payload)
        .expect("a control message");
    peer.send_control(&message).await;
}

#[tokio::test]
async fn envelope_subscribe_sends_a_snapshot_then_ordered_deltas() {
    let base = service();
    let tracker = observed_tracker(OBSERVED_BOOT_A, base.runtime().capabilities(), 1_024);
    let service = base.with_observed_state(Arc::clone(&tracker));
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let mut peer = open_peer(&service, &exporter, &public_key).await;

    subscribe_observed(&mut peer, None, None).await;
    let snapshot = recv_control(&mut peer).await;
    assert_eq!(snapshot.kind(), ControlKind::StateSnapshot);
    let payload = snapshot
        .payload_as::<StateSnapshotPayload>()
        .expect("a typed snapshot");
    assert_eq!(payload.boot_id(), OBSERVED_BOOT_A);
    assert_eq!(payload.revision(), 0);
    assert_eq!(
        payload.state().capabilities().len(),
        service.runtime().capabilities().len()
    );
    assert_eq!(payload.state().instances().len(), 1);
    assert_eq!(payload.state().data_roots().len(), 1);
    assert_eq!(
        payload
            .state()
            .applied_config()
            .map(node_protocol::observed_state::AppliedConfigDto::revision),
        Some(3)
    );

    let first = tracker.record(
        ObservedChange::health_changed(NodeHealth::Degraded {
            reason: "disk pressure".to_owned(),
        }),
        observed_at(1),
    );
    let second = tracker.record(
        ObservedChange::instance_upserted(
            ObservedInstance::new(
                "leaf-b",
                InstanceKind::Vm,
                ObservedLifecycle::Starting,
                observed_at(2),
            )
            .expect("an instance"),
        ),
        observed_at(2),
    );

    let delta = recv_control(&mut peer).await;
    assert_eq!(delta.kind(), ControlKind::StateDelta);
    let typed = delta
        .payload_as::<StateDeltaPayload>()
        .expect("a typed delta");
    assert_eq!(typed.boot_id(), OBSERVED_BOOT_A);
    assert_eq!(typed.delta().revision(), first.revision());
    assert!(matches!(
        typed.delta(),
        ObservedDeltaDto::HealthChanged { .. }
    ));

    let delta = recv_control(&mut peer).await;
    let typed = delta
        .payload_as::<StateDeltaPayload>()
        .expect("a typed delta");
    assert_eq!(typed.delta().revision(), second.revision());
    assert!(matches!(
        typed.delta(),
        ObservedDeltaDto::InstanceUpserted { .. }
    ));
}

#[tokio::test]
async fn envelope_subscribe_replays_unacknowledged_deltas_in_order() {
    let base = service();
    let tracker = observed_tracker(OBSERVED_BOOT_A, base.runtime().capabilities(), 1_024);
    for index in 1..=3 {
        tracker.record(
            ObservedChange::health_changed(NodeHealth::Degraded {
                reason: format!("degraded {index}"),
            }),
            observed_at(index),
        );
    }
    let service = base.with_observed_state(Arc::clone(&tracker));
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let mut peer = open_peer(&service, &exporter, &public_key).await;

    subscribe_observed(&mut peer, Some(OBSERVED_BOOT_A), Some(1)).await;
    for expected in [2, 3] {
        let message = recv_control(&mut peer).await;
        assert_eq!(
            message.kind(),
            ControlKind::StateDelta,
            "a reconnect within the journal replays deltas instead of a snapshot"
        );
        let payload = message
            .payload_as::<StateDeltaPayload>()
            .expect("a typed delta");
        assert_eq!(payload.delta().revision(), expected);
    }

    let fourth = tracker.record(
        ObservedChange::health_changed(NodeHealth::Healthy),
        observed_at(10),
    );
    let message = recv_control(&mut peer).await;
    let payload = message
        .payload_as::<StateDeltaPayload>()
        .expect("a typed delta");
    assert_eq!(payload.delta().revision(), fourth.revision());
}

#[tokio::test]
async fn envelope_subscribe_at_the_acked_revision_sends_no_replay() {
    let base = service();
    let tracker = observed_tracker(OBSERVED_BOOT_A, base.runtime().capabilities(), 1_024);
    for index in 1..=2 {
        tracker.record(
            ObservedChange::health_changed(NodeHealth::Degraded {
                reason: format!("degraded {index}"),
            }),
            observed_at(index),
        );
    }
    let service = base.with_observed_state(Arc::clone(&tracker));
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let mut peer = open_peer(&service, &exporter, &public_key).await;

    subscribe_observed(&mut peer, Some(OBSERVED_BOOT_A), Some(2)).await;
    let third = tracker.record(
        ObservedChange::health_changed(NodeHealth::Healthy),
        observed_at(10),
    );
    let message = recv_control(&mut peer).await;
    assert_eq!(message.kind(), ControlKind::StateDelta);
    let payload = message
        .payload_as::<StateDeltaPayload>()
        .expect("a typed delta");
    assert_eq!(payload.delta().revision(), third.revision());
}

#[tokio::test]
async fn envelope_subscribe_older_than_the_journal_sends_a_fresh_snapshot() {
    let base = service();
    let tracker = observed_tracker(OBSERVED_BOOT_A, base.runtime().capabilities(), 2);
    for index in 1..=4 {
        tracker.record(
            ObservedChange::health_changed(NodeHealth::Degraded {
                reason: format!("degraded {index}"),
            }),
            observed_at(index),
        );
    }
    let service = base.with_observed_state(Arc::clone(&tracker));
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let mut peer = open_peer(&service, &exporter, &public_key).await;

    subscribe_observed(&mut peer, Some(OBSERVED_BOOT_A), Some(1)).await;
    let message = recv_control(&mut peer).await;
    assert_eq!(message.kind(), ControlKind::StateSnapshot);
    let payload = message
        .payload_as::<StateSnapshotPayload>()
        .expect("a typed snapshot");
    assert_eq!(payload.revision(), 4);
}

#[tokio::test]
async fn envelope_subscribe_with_a_foreign_boot_id_sends_a_fresh_snapshot() {
    let base = service();
    let tracker = observed_tracker(OBSERVED_BOOT_A, base.runtime().capabilities(), 1_024);
    tracker.record(
        ObservedChange::health_changed(NodeHealth::Degraded {
            reason: "disk".to_owned(),
        }),
        observed_at(1),
    );
    let service = base.with_observed_state(Arc::clone(&tracker));
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let mut peer = open_peer(&service, &exporter, &public_key).await;

    subscribe_observed(&mut peer, Some(OBSERVED_BOOT_B), Some(1)).await;
    let message = recv_control(&mut peer).await;
    assert_eq!(message.kind(), ControlKind::StateSnapshot);
    let payload = message
        .payload_as::<StateSnapshotPayload>()
        .expect("a typed snapshot");
    assert_eq!(payload.boot_id(), OBSERVED_BOOT_A);
    assert_eq!(payload.revision(), 1);
}

#[tokio::test]
async fn envelope_boot_id_change_mid_subscription_sends_a_fresh_snapshot() {
    let base = service();
    let tracker_a = observed_tracker(OBSERVED_BOOT_A, base.runtime().capabilities(), 1_024);
    let service = base.with_observed_state(Arc::clone(&tracker_a));
    let source = service.observed_state_source();
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let mut peer = open_peer(&service, &exporter, &public_key).await;

    subscribe_observed(&mut peer, None, None).await;
    let snapshot = recv_control(&mut peer).await;
    let payload = snapshot
        .payload_as::<StateSnapshotPayload>()
        .expect("a typed snapshot");
    assert_eq!(payload.boot_id(), OBSERVED_BOOT_A);

    let tracker_b = observed_tracker(OBSERVED_BOOT_B, service.runtime().capabilities(), 1_024);
    source.replace(Arc::clone(&tracker_b));

    let snapshot = recv_control(&mut peer).await;
    assert_eq!(snapshot.kind(), ControlKind::StateSnapshot);
    let payload = snapshot
        .payload_as::<StateSnapshotPayload>()
        .expect("a typed snapshot");
    assert_eq!(payload.boot_id(), OBSERVED_BOOT_B);
    assert_eq!(payload.revision(), 0);

    tracker_b.record(
        ObservedChange::health_changed(NodeHealth::Degraded {
            reason: "fresh boot".to_owned(),
        }),
        observed_at(5),
    );
    let delta = recv_control(&mut peer).await;
    assert_eq!(delta.kind(), ControlKind::StateDelta);
    let payload = delta
        .payload_as::<StateDeltaPayload>()
        .expect("a typed delta");
    assert_eq!(payload.boot_id(), OBSERVED_BOOT_B);
    assert_eq!(payload.delta().revision(), 1);
}

#[tokio::test]
async fn envelope_pull_state_snapshot_returns_the_current_state_and_revision() {
    let base = service();
    let tracker = observed_tracker(OBSERVED_BOOT_A, base.runtime().capabilities(), 1_024);
    tracker.record(
        ObservedChange::health_changed(NodeHealth::Unhealthy {
            reason: "no providers".to_owned(),
        }),
        observed_at(1),
    );
    tracker.record(
        ObservedChange::instance_upserted(
            ObservedInstance::new(
                "leaf-b",
                InstanceKind::Vm,
                ObservedLifecycle::Stopped,
                observed_at(2),
            )
            .expect("an instance"),
        ),
        observed_at(2),
    );
    let service = base.with_observed_state(Arc::clone(&tracker));
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let mut peer = open_peer(&service, &exporter, &public_key).await;

    let pull = ControlMessage::from_payload(
        ControlKind::PullStateSnapshot,
        &PullStateSnapshotPayload::new(),
    )
    .expect("a control message");
    peer.send_control(&pull).await;

    let message = recv_control(&mut peer).await;
    assert_eq!(message.kind(), ControlKind::StateSnapshot);
    let payload = message
        .payload_as::<StateSnapshotPayload>()
        .expect("a typed snapshot");
    assert_eq!(payload.boot_id(), OBSERVED_BOOT_A);
    assert_eq!(payload.revision(), 2);
    assert_eq!(payload.state().instances().len(), 2);
    assert!(matches!(
        payload.state().health(),
        NodeHealthDto::Unhealthy { .. }
    ));
}

#[tokio::test]
async fn envelope_periodic_resync_sends_a_fresh_snapshot() {
    let base = service();
    let clock = FixedClock::new(observed_at(0));
    let boot_id = observed_boot(OBSERVED_BOOT_A);
    let tracker = Arc::new(
        ObservedStateTracker::new(
            boot_id.clone(),
            observed_initial_state(&boot_id, base.runtime().capabilities()),
        )
        .with_resync_interval(Duration::from_secs(1)),
    );
    let service = base
        .with_observed_state(Arc::clone(&tracker))
        .with_clock(Arc::new(clock.clone()))
        .with_resync_interval(Duration::from_millis(10));
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let mut peer = open_peer(&service, &exporter, &public_key).await;

    subscribe_observed(&mut peer, None, None).await;
    let snapshot = recv_control(&mut peer).await;
    assert_eq!(snapshot.kind(), ControlKind::StateSnapshot);

    let delta = tracker.record(
        ObservedChange::health_changed(NodeHealth::Degraded {
            reason: "disk".to_owned(),
        }),
        observed_at(1),
    );
    let message = recv_control(&mut peer).await;
    let payload = message
        .payload_as::<StateDeltaPayload>()
        .expect("a typed delta");
    assert_eq!(payload.delta().revision(), delta.revision());

    clock.advance(1);
    let message = tokio::time::timeout(Duration::from_secs(1), recv_control(&mut peer))
        .await
        .expect("a periodic resync arrives");
    assert_eq!(message.kind(), ControlKind::StateSnapshot);
    let payload = message
        .payload_as::<StateSnapshotPayload>()
        .expect("a typed snapshot");
    assert_eq!(payload.revision(), delta.revision());
}

#[tokio::test]
async fn envelope_new_subscribe_replaces_the_previous_subscription() {
    let base = service();
    let tracker = observed_tracker(OBSERVED_BOOT_A, base.runtime().capabilities(), 1_024);
    let service = base.with_observed_state(Arc::clone(&tracker));
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let mut peer = open_peer(&service, &exporter, &public_key).await;

    subscribe_observed(&mut peer, None, None).await;
    assert_eq!(
        recv_control(&mut peer).await.kind(),
        ControlKind::StateSnapshot
    );

    tracker.record(
        ObservedChange::health_changed(NodeHealth::Degraded {
            reason: "first".to_owned(),
        }),
        observed_at(1),
    );
    let message = recv_control(&mut peer).await;
    let payload = message
        .payload_as::<StateDeltaPayload>()
        .expect("a typed delta");
    assert_eq!(payload.delta().revision(), 1);

    subscribe_observed(&mut peer, Some(OBSERVED_BOOT_B), None).await;
    let message = recv_control(&mut peer).await;
    assert_eq!(message.kind(), ControlKind::StateSnapshot);
    let payload = message
        .payload_as::<StateSnapshotPayload>()
        .expect("a typed snapshot");
    assert_eq!(payload.revision(), 1);

    tracker.record(
        ObservedChange::health_changed(NodeHealth::Degraded {
            reason: "second".to_owned(),
        }),
        observed_at(2),
    );
    let message = recv_control(&mut peer).await;
    let payload = message
        .payload_as::<StateDeltaPayload>()
        .expect("a typed delta");
    assert_eq!(payload.delta().revision(), 2);

    tracker.record(
        ObservedChange::health_changed(NodeHealth::Degraded {
            reason: "third".to_owned(),
        }),
        observed_at(3),
    );
    let message = recv_control(&mut peer).await;
    let payload = message
        .payload_as::<StateDeltaPayload>()
        .expect("a typed delta");
    assert_eq!(
        payload.delta().revision(),
        3,
        "the replaced subscription must not deliver duplicates"
    );
}

#[tokio::test]
async fn envelope_state_ack_accepts_only_the_current_boot_and_past_revisions() {
    let base = service();
    let tracker = observed_tracker(OBSERVED_BOOT_A, base.runtime().capabilities(), 1_024);
    tracker.record(
        ObservedChange::health_changed(NodeHealth::Healthy),
        observed_at(1),
    );
    tracker.record(
        ObservedChange::health_changed(NodeHealth::Healthy),
        observed_at(2),
    );
    let service = base.with_observed_state(Arc::clone(&tracker));
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let mut peer = open_peer(&service, &exporter, &public_key).await;

    for (boot_id, revision) in [
        (OBSERVED_BOOT_A, 2),
        (OBSERVED_BOOT_B, 2),
        (OBSERVED_BOOT_A, 99),
        (OBSERVED_BOOT_A, 1),
    ] {
        let ack = StateAckPayload::new(boot_id, revision).expect("a valid ack");
        let message =
            ControlMessage::from_payload(ControlKind::StateAck, &ack).expect("a control message");
        peer.send_control(&message).await;
    }

    let request =
        ControlMessage::new(ControlKind::GetCapabilities, json!({})).expect("valid control");
    peer.send_control(&request).await;
    let response = recv_control(&mut peer).await;
    assert_eq!(
        response.kind(),
        ControlKind::Capabilities,
        "state acknowledgements stay silent"
    );
    assert_eq!(tracker.acked_revision(), Some(2));
}

#[tokio::test]
async fn envelope_observed_state_payloads_refuse_malformed_shapes() {
    let base = service();
    let tracker = observed_tracker(OBSERVED_BOOT_A, base.runtime().capabilities(), 1_024);
    let service = base.with_observed_state(Arc::clone(&tracker));
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let mut peer = open_peer(&service, &exporter, &public_key).await;

    let malformed_subscribe = ControlMessage::new(
        ControlKind::SubscribeObservedState,
        json!({ "unexpected": true }),
    )
    .expect("a control message");
    peer.send_control(&malformed_subscribe).await;
    let error = recv_control(&mut peer).await;
    assert_eq!(error.kind(), ControlKind::Error);
    assert_eq!(error.payload()["code"], "malformed");

    let malformed_pull =
        ControlMessage::new(ControlKind::PullStateSnapshot, json!({ "extra": true }))
            .expect("a control message");
    peer.send_control(&malformed_pull).await;
    let error = recv_control(&mut peer).await;
    assert_eq!(error.kind(), ControlKind::Error);
    assert_eq!(error.payload()["code"], "malformed");

    let malformed_ack =
        ControlMessage::new(ControlKind::StateAck, json!({ "boot_id": OBSERVED_BOOT_A }))
            .expect("a control message");
    peer.send_control(&malformed_ack).await;
    let error = recv_control(&mut peer).await;
    assert_eq!(error.kind(), ControlKind::Error);
    assert_eq!(error.payload()["code"], "malformed");
}

#[tokio::test]
async fn envelope_default_service_answers_subscribe_with_runtime_capabilities() {
    let service = service();
    let expected = service.runtime().capabilities();
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let mut peer = open_peer(&service, &exporter, &public_key).await;

    subscribe_observed(&mut peer, None, None).await;
    let message = recv_control(&mut peer).await;
    assert_eq!(message.kind(), ControlKind::StateSnapshot);
    let payload = message
        .payload_as::<StateSnapshotPayload>()
        .expect("a typed snapshot");
    assert!(BootId::parse(payload.boot_id()).is_ok());
    assert_eq!(payload.revision(), 0);
    assert_eq!(payload.state().capabilities().len(), expected.len());
    assert_eq!(payload.state().instances().len(), 0);
    assert!(payload.state().applied_config().is_none());
}

use async_trait::async_trait;
use node_config::{
    ApplyEngine, BootstrapConfig, ConfigHandle, DataRoot, DataRootPurpose, DesiredConfig,
    FeaturesConfig, FirewallConfig, FirewallToggles, NetworkSpec, NodeConfigStore, PoolSpec,
    Subsystem, SubsystemApplier, SubsystemAppliers, SubsystemFailure, UpnpConfig,
};
use node_protocol::config::{
    ApplyConfigOutcomeDto, ApplyConfigPayload, ApplyConfigResultPayload, DataRootDto,
    DataRootPurposeDto, DesiredConfigDto, FeaturesConfigDto, FieldErrorKindDto, FirewallConfigDto,
    FirewallTogglesDto, NetworkSpecDto, PoolSpecDto, SubsystemDto, SubsystemResultStatusDto,
    UpnpConfigDto,
};
use tempfile::TempDir;

fn config_timestamp() -> jiff::Timestamp {
    jiff::Timestamp::from_second(1_800_000_000).expect("a valid timestamp")
}

struct CountingApplier {
    calls: Arc<AtomicUsize>,
    failure: Option<String>,
}

#[async_trait]
impl SubsystemApplier for CountingApplier {
    async fn apply(
        &self,
        _desired: &DesiredConfig,
        _previous: Option<&DesiredConfig>,
    ) -> Result<(), SubsystemFailure> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        match &self.failure {
            Some(reason) => Err(SubsystemFailure::new(reason.clone())),
            None => Ok(()),
        }
    }

    async fn rollback(&self, _previous: Option<&DesiredConfig>) -> Result<(), SubsystemFailure> {
        Ok(())
    }
}

fn all_appliers(failing: Option<(Subsystem, &str)>) -> (SubsystemAppliers, Arc<AtomicUsize>) {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut appliers = SubsystemAppliers::new();
    for subsystem in Subsystem::ALL {
        let failure = failing
            .filter(|(failed, _)| *failed == subsystem)
            .map(|(_, reason)| reason.to_owned());
        appliers = appliers.with(
            subsystem,
            Arc::new(CountingApplier {
                calls: Arc::clone(&calls),
                failure,
            }),
        );
    }
    (appliers, calls)
}

fn seeded_config_engine(
    dir: &TempDir,
    seed: Option<DesiredConfig>,
    failing: Option<(Subsystem, &str)>,
) -> (ConfigHandle, Arc<ApplyEngine>, Arc<AtomicUsize>) {
    let store = Arc::new(
        NodeConfigStore::open_or_init(dir.path().join("config.yml"), BootstrapConfig::default())
            .expect("the store opens"),
    );
    if let Some(seed) = seed {
        store
            .apply_desired(seed, config_timestamp())
            .expect("the seed revision applies");
    }
    let handle = ConfigHandle::new(store.snapshot());
    let (appliers, calls) = all_appliers(failing);
    let engine = Arc::new(ApplyEngine::new(store, appliers).with_config_handle(handle.clone()));
    (handle, engine, calls)
}

fn node_desired(revision: u64, root: &str, pool_driver: &str) -> DesiredConfig {
    DesiredConfig::new(
        revision,
        vec![DataRoot::new("volumes", root, vec![DataRootPurpose::Volumes], None).expect("a root")],
        vec![PoolSpec::new("default", "volumes", pool_driver).expect("a pool")],
        vec![
            NetworkSpec::new(
                "private",
                "10.10.0.0/24".parse().expect("a CIDR"),
                Some("10.10.0.1".parse().expect("a gateway")),
            )
            .expect("a network"),
        ],
        FirewallConfig::new("eth0", true, FirewallToggles::new(true, true)).expect("a firewall"),
        FeaturesConfig::new(UpnpConfig::new(false, 60).expect("valid UPnP settings")),
    )
    .expect("a valid desired document")
}

fn config_dto(root: &str, pool_driver: &str) -> DesiredConfigDto {
    DesiredConfigDto::new(
        vec![
            DataRootDto::new("volumes", root, vec![DataRootPurposeDto::Volumes], None)
                .expect("a root"),
        ],
        vec![PoolSpecDto::new("default", "volumes", pool_driver).expect("a pool")],
        vec![
            NetworkSpecDto::new("private", "10.10.0.0/24", Some("10.10.0.1".to_owned()))
                .expect("a network"),
        ],
        FirewallConfigDto::new("eth0", true, FirewallTogglesDto::new(true, true))
            .expect("a firewall"),
        FeaturesConfigDto::new(UpnpConfigDto::new(false, 60)),
    )
}

async fn apply_config_message(
    service: &NodeAgentService,
    payload: &ApplyConfigPayload,
) -> ApplyConfigResultPayload {
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let mut peer = open_peer(service, &exporter, &public_key).await;
    let message =
        ControlMessage::from_payload(ControlKind::ApplyConfig, payload).expect("a control message");
    peer.send_control(&message).await;
    let response = recv_control(&mut peer).await;
    assert_eq!(response.kind(), ControlKind::ApplyConfigResult);
    response
        .payload_as::<ApplyConfigResultPayload>()
        .expect("a typed apply result")
}

#[tokio::test]
async fn envelope_apply_config_applies_a_valid_revision_and_updates_the_handle() {
    let dir = TempDir::new().expect("a temp dir");
    let (handle, engine, calls) = seeded_config_engine(&dir, None, None);
    let service = service()
        .with_config_engine(engine)
        .with_clock(Arc::new(FixedClock::new(config_timestamp())));
    let digest = node_desired(2, "/srv/volumes", "dir").digest();
    let payload = ApplyConfigPayload::new(2, digest.clone(), config_dto("/srv/volumes", "dir"));

    let result = apply_config_message(&service, &payload).await;

    assert_eq!(result.outcome(), ApplyConfigOutcomeDto::Applied);
    assert_eq!(result.revision(), 2);
    assert_eq!(result.digest(), digest);
    assert_eq!(result.applied_revision(), Some(2));
    assert_eq!(result.subsystems().len(), Subsystem::ALL.len());
    assert!(
        result
            .subsystems()
            .iter()
            .all(|entry| entry.status() == SubsystemResultStatusDto::Applied)
    );
    assert_eq!(result.field_errors().to_vec(), Vec::new());
    assert_eq!(
        result.restart_required_fields().to_vec(),
        Vec::<String>::new()
    );
    assert_eq!(result.current_revision(), None);
    assert!(!result.new_exposure_refused());
    assert_eq!(calls.load(Ordering::SeqCst), Subsystem::ALL.len());
    assert_eq!(handle.revision(), 2);
    assert_eq!(handle.current().applied_digest(), digest);
}

#[tokio::test]
async fn envelope_apply_config_repeating_the_applied_revision_is_unchanged() {
    let dir = TempDir::new().expect("a temp dir");
    let seed = node_desired(2, "/srv/volumes", "dir");
    let digest = seed.digest();
    let (handle, engine, calls) = seeded_config_engine(&dir, Some(seed), None);
    let service = service()
        .with_config_engine(engine)
        .with_clock(Arc::new(FixedClock::new(config_timestamp())));
    let payload = ApplyConfigPayload::new(2, digest, config_dto("/srv/volumes", "dir"));

    let result = apply_config_message(&service, &payload).await;

    assert_eq!(result.outcome(), ApplyConfigOutcomeDto::Unchanged);
    assert_eq!(result.applied_revision(), Some(2));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(handle.revision(), 2);
}

#[tokio::test]
async fn envelope_apply_config_rejects_a_stale_revision_with_the_current_revision() {
    let dir = TempDir::new().expect("a temp dir");
    let (handle, engine, calls) =
        seeded_config_engine(&dir, Some(node_desired(3, "/srv/volumes", "dir")), None);
    let service = service()
        .with_config_engine(engine)
        .with_clock(Arc::new(FixedClock::new(config_timestamp())));
    let digest = node_desired(2, "/srv/volumes", "dir").digest();
    let payload = ApplyConfigPayload::new(2, digest, config_dto("/srv/volumes", "dir"));

    let result = apply_config_message(&service, &payload).await;

    assert_eq!(result.outcome(), ApplyConfigOutcomeDto::Conflict);
    assert_eq!(result.current_revision(), Some(3));
    assert_eq!(result.applied_revision(), Some(3));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(handle.revision(), 3);
}

#[tokio::test]
async fn envelope_apply_config_rejects_an_invalid_document_and_keeps_the_previous_config() {
    let dir = TempDir::new().expect("a temp dir");
    let (handle, engine, calls) =
        seeded_config_engine(&dir, Some(node_desired(1, "/srv/volumes", "dir")), None);
    let service = service()
        .with_config_engine(engine)
        .with_clock(Arc::new(FixedClock::new(config_timestamp())));

    let overlapping = DesiredConfigDto::new(
        vec![
            DataRootDto::new(
                "volumes",
                "/srv/volumes",
                vec![DataRootPurposeDto::Volumes],
                None,
            )
            .expect("a root"),
        ],
        vec![PoolSpecDto::new("default", "volumes", "dir").expect("a pool")],
        vec![
            NetworkSpecDto::new("private", "10.10.0.0/24", None).expect("a network"),
            NetworkSpecDto::new("other", "10.10.0.0/25", None).expect("a network"),
        ],
        FirewallConfigDto::new("eth0", true, FirewallTogglesDto::new(true, true))
            .expect("a firewall"),
        FeaturesConfigDto::new(UpnpConfigDto::new(false, 60)),
    );
    let result = apply_config_message(
        &service,
        &ApplyConfigPayload::new(2, "digest-2", overlapping),
    )
    .await;

    assert_eq!(result.outcome(), ApplyConfigOutcomeDto::Rejected);
    assert!(
        result
            .field_errors()
            .iter()
            .any(|error| error.field() == "networks[1].cidr"
                && error.reason().contains("overlaps")),
        "{:?}",
        result.field_errors()
    );
    assert_eq!(handle.revision(), 1);
    assert_eq!(calls.load(Ordering::SeqCst), 0);

    let unknown_root = DesiredConfigDto::new(
        vec![
            DataRootDto::new(
                "volumes",
                "/srv/volumes",
                vec![DataRootPurposeDto::Volumes],
                None,
            )
            .expect("a root"),
        ],
        vec![PoolSpecDto::new("default", "missing", "dir").expect("a pool")],
        Vec::new(),
        FirewallConfigDto::new("eth0", true, FirewallTogglesDto::new(true, true))
            .expect("a firewall"),
        FeaturesConfigDto::new(UpnpConfigDto::new(false, 60)),
    );
    let result = apply_config_message(
        &service,
        &ApplyConfigPayload::new(2, "digest-2", unknown_root),
    )
    .await;

    assert_eq!(result.outcome(), ApplyConfigOutcomeDto::Rejected);
    assert!(
        result
            .field_errors()
            .iter()
            .any(|error| error.field() == "pools[0].data_root"),
        "{:?}",
        result.field_errors()
    );
    assert_eq!(handle.revision(), 1);
}

#[tokio::test]
async fn envelope_apply_config_rejects_a_pool_driver_change_as_restart_required() {
    let dir = TempDir::new().expect("a temp dir");
    let (handle, engine, calls) =
        seeded_config_engine(&dir, Some(node_desired(1, "/srv/volumes", "dir")), None);
    let service = service()
        .with_config_engine(engine)
        .with_clock(Arc::new(FixedClock::new(config_timestamp())));
    let digest = node_desired(2, "/srv/volumes", "zfs").digest();
    let payload = ApplyConfigPayload::new(2, digest, config_dto("/srv/volumes", "zfs"));

    let result = apply_config_message(&service, &payload).await;

    assert_eq!(result.outcome(), ApplyConfigOutcomeDto::Rejected);
    assert_eq!(
        result.restart_required_fields(),
        &["pools[0].driver".to_owned()]
    );
    assert!(
        result.field_errors().iter().any(|error| {
            error.field() == "pools[0].driver" && error.kind() == FieldErrorKindDto::RestartRequired
        }),
        "{:?}",
        result.field_errors()
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(handle.revision(), 1);
}

#[tokio::test]
async fn envelope_apply_config_reports_a_subsystem_failure_and_refuses_new_exposure() {
    let dir = TempDir::new().expect("a temp dir");
    let (handle, engine, calls) = seeded_config_engine(
        &dir,
        Some(node_desired(1, "/srv/volumes", "dir")),
        Some((Subsystem::Firewall, "nftables unavailable")),
    );
    let service = service()
        .with_config_engine(engine)
        .with_clock(Arc::new(FixedClock::new(config_timestamp())));
    let digest = node_desired(2, "/srv/volumes", "dir").digest();
    let payload = ApplyConfigPayload::new(2, digest, config_dto("/srv/volumes", "dir"));

    let result = apply_config_message(&service, &payload).await;

    assert_eq!(result.outcome(), ApplyConfigOutcomeDto::Failed);
    assert!(result.new_exposure_refused());
    assert!(
        result.subsystems().iter().any(|entry| {
            entry.subsystem() == SubsystemDto::Firewall
                && entry.status() == SubsystemResultStatusDto::Failed
                && entry.reason() == Some("nftables unavailable")
        }),
        "{:?}",
        result.subsystems()
    );
    assert_eq!(handle.revision(), 1);
    assert_eq!(
        handle.current().desired().map(DesiredConfig::revision),
        Some(1)
    );
    assert_eq!(
        calls.load(Ordering::SeqCst),
        4,
        "features never ran after the firewall failure"
    );
}

#[tokio::test]
async fn envelope_apply_config_rejects_a_digest_mismatch() {
    let dir = TempDir::new().expect("a temp dir");
    let (handle, engine, calls) =
        seeded_config_engine(&dir, Some(node_desired(1, "/srv/volumes", "dir")), None);
    let service = service()
        .with_config_engine(engine)
        .with_clock(Arc::new(FixedClock::new(config_timestamp())));
    let payload = ApplyConfigPayload::new(2, "not-the-digest", config_dto("/srv/volumes", "dir"));

    let result = apply_config_message(&service, &payload).await;

    assert_eq!(result.outcome(), ApplyConfigOutcomeDto::Rejected);
    assert!(
        result
            .field_errors()
            .iter()
            .any(|error| error.field() == "digest"),
        "{:?}",
        result.field_errors()
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(handle.revision(), 1);
}

#[tokio::test]
async fn envelope_apply_config_without_an_engine_is_refused() {
    let service = service();
    let payload = ApplyConfigPayload::new(2, "digest-2", config_dto("/srv/volumes", "dir"));

    let result = apply_config_message(&service, &payload).await;

    assert_eq!(result.outcome(), ApplyConfigOutcomeDto::Failed);
    assert!(
        result
            .field_errors()
            .iter()
            .any(|error| error.field() == "config" && error.reason().contains("not available")),
        "{:?}",
        result.field_errors()
    );
    assert_eq!(result.applied_revision(), None);
}

#[tokio::test]
async fn envelope_apply_config_reflects_the_applied_revision_in_observed_state() {
    let dir = TempDir::new().expect("a temp dir");
    let (handle, engine, _calls) = seeded_config_engine(&dir, None, None);
    let base = service();
    let tracker = observed_tracker(OBSERVED_BOOT_A, base.runtime().capabilities(), 1_024);
    let service = base
        .with_observed_state(Arc::clone(&tracker))
        .with_config_engine(engine)
        .with_clock(Arc::new(FixedClock::new(config_timestamp())));
    let digest = node_desired(2, "/srv/volumes", "dir").digest();
    let payload = ApplyConfigPayload::new(2, digest.clone(), config_dto("/srv/volumes", "dir"));

    let result = apply_config_message(&service, &payload).await;
    assert_eq!(result.outcome(), ApplyConfigOutcomeDto::Applied);

    let state = tracker
        .snapshot()
        .applied_config()
        .cloned()
        .expect("an applied config");
    assert_eq!(state.revision(), 2);
    assert_eq!(state.digest(), digest);
    assert_eq!(state.status(), &AppliedConfigStatus::Applied);
    assert_eq!(handle.revision(), 2);
}

#[tokio::test]
async fn transfer_tunnel_streams_bounded_chunks_reports_events_with_ids_and_refuses_replay() {
    let service = service().with_transfer_tunnel_attachment();
    let id = created_id(&service, InstanceKind::Container).await;
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let mut peer = open_peer(&service, &exporter, &public_key).await;
    let subscribe =
        ControlMessage::new(ControlKind::EventSubscribe, json!({})).expect("valid control");
    peer.send_control(&subscribe).await;

    let now = jiff::Timestamp::now().as_second();
    let token = GrantClaims::new(
        agent_core::NODE_GRANT_AUDIENCE,
        "node-1",
        agent_core::TRANSFER_EXPORT_ACTION,
        now - 60,
        now + 300,
    )
    .expect("valid claims")
    .with_instance(GrantInstance::new("container", &id).expect("valid instance"))
    .with_resource("transfer-1")
    .expect("valid resource")
    .single_use()
    .sign(&grant_signing_key())
    .expect("signs");
    let open = TunnelOpenPayload::new(7, TunnelKind::Transfer, &token)
        .expect("valid open")
        .with_instance(TunnelInstanceRef::new("container", &id).expect("valid instance"))
        .with_resource("transfer-1")
        .expect("valid resource");
    peer.send_control(
        &ControlMessage::from_payload(ControlKind::TunnelOpen, &open).expect("valid control"),
    )
    .await;
    assert_eq!(
        recv_control(&mut peer).await.kind(),
        ControlKind::TunnelOpened
    );

    let mut ended = false;
    let mut event_id: Option<String> = None;
    let mut bytes = 0usize;
    while !(ended && event_id.is_some()) {
        match peer.recv().await.expect("a message").expect("a message") {
            ProtocolMessage::Binary(frame) => {
                assert_eq!(frame.stream_id(), 7);
                assert!(frame.data().len() <= node_protocol::MAX_FRAME_CHUNK_BYTES);
                bytes += frame.data().len();
                if frame.is_end() {
                    ended = true;
                }
            }
            ProtocolMessage::Control(control) if control.kind() == ControlKind::Event => {
                let envelope: NodeEventEnvelope = control.payload_as().expect("an event envelope");
                assert_eq!(envelope.kind(), "transfer_callback");
                let payload: TransferCallbackPayload = envelope
                    .decode_payload()
                    .expect("a transfer callback payload");
                assert_eq!(payload.transfer_id(), "transfer-1");
                assert_eq!(payload.phase(), TransferCallbackPhase::Progress);
                event_id = Some(envelope.event_id().to_owned());
            }
            ProtocolMessage::Control(control) => {
                panic!("unexpected control {}", control.kind().as_str());
            }
        }
    }
    assert!(bytes > 0, "the export streamed archive chunks");
    let event_id = event_id.expect("a callback event id");
    let ack = ControlMessage::from_payload(
        ControlKind::EventAck,
        &EventAckPayload::new(event_id.clone()).expect("valid ack"),
    )
    .expect("valid control");
    peer.send_control(&ack).await;
    let capabilities =
        ControlMessage::new(ControlKind::GetCapabilities, json!({})).expect("valid control");
    peer.send_control(&capabilities).await;
    loop {
        if recv_control(&mut peer).await.kind() == ControlKind::Capabilities {
            break;
        }
    }
    assert!(service.event_hub().is_acknowledged(&event_id));

    let mut second = open_peer(&service, &exporter, &public_key).await;
    let replay = TunnelOpenPayload::new(8, TunnelKind::Transfer, &token)
        .expect("valid open")
        .with_instance(TunnelInstanceRef::new("container", &id).expect("valid instance"))
        .with_resource("transfer-1")
        .expect("valid resource");
    second
        .send_control(
            &ControlMessage::from_payload(ControlKind::TunnelOpen, &replay).expect("valid control"),
        )
        .await;
    let rejected = recv_control(&mut second).await;
    assert_eq!(rejected.kind(), ControlKind::TunnelRejected);
    assert_eq!(rejected.payload()["code"], "unauthorized");
}

#[tokio::test]
async fn durable_event_outbox_delivers_shim_reports_and_ack_clears_it() {
    let directory = tempfile::tempdir().expect("tempdir");
    let path = directory.path().join("node-events.jsonl");
    let hub = Arc::new(agent_core::NodeEventHub::open(&path, 8).expect("opens"));
    let event = agent_core::ShimEvent::new(
        agent_core::ShimEventKind::InstallLog,
        json!({ "server": "srv-1", "successful": true, "reinstall": false }),
    );
    let event_id = event.event_id().as_str().to_owned();
    agent_core::ShimEventSink::publish(hub.as_ref(), event)
        .await
        .expect("queued");
    let service = service().with_event_hub(Arc::clone(&hub));
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let mut peer = open_peer(&service, &exporter, &public_key).await;
    let subscribe =
        ControlMessage::new(ControlKind::EventSubscribe, json!({})).expect("valid control");
    peer.send_control(&subscribe).await;

    let message = peer.recv().await.expect("a message").expect("a message");
    let ProtocolMessage::Control(control) = message else {
        panic!("the event travels as a control message");
    };
    assert_eq!(control.kind(), ControlKind::Event);
    let envelope: NodeEventEnvelope = control.payload_as().expect("an event envelope");
    assert_eq!(envelope.event_id(), event_id);
    assert_eq!(envelope.kind(), "install_log");
    assert_eq!(envelope.payload()["server"], "srv-1");

    let ack = ControlMessage::from_payload(
        ControlKind::EventAck,
        &EventAckPayload::new(event_id).expect("valid ack"),
    )
    .expect("valid control");
    peer.send_control(&ack).await;
    let capabilities =
        ControlMessage::new(ControlKind::GetCapabilities, json!({})).expect("valid control");
    peer.send_control(&capabilities).await;
    loop {
        if recv_control(&mut peer).await.kind() == ControlKind::Capabilities {
            break;
        }
    }
    assert_eq!(hub.pending(), Vec::<agent_core::ShimEvent>::new());
    let reopened = agent_core::NodeEventHub::open(&path, 8).expect("reopens");
    assert_eq!(reopened.pending(), Vec::<agent_core::ShimEvent>::new());
}

#[tokio::test]
async fn an_unacknowledged_event_resends_with_the_same_id_on_a_new_subscription() {
    let hub = Arc::new(agent_core::NodeEventHub::new().with_retry_interval(Duration::ZERO));
    let event = agent_core::ShimEvent::new(
        agent_core::ShimEventKind::ContainerStatus,
        json!({ "server": "srv-1", "state": "running" }),
    );
    let event_id = event.event_id().as_str().to_owned();
    agent_core::ShimEventSink::publish(hub.as_ref(), event)
        .await
        .expect("queued");
    let service = service().with_event_hub(Arc::clone(&hub));
    let exporter = test_exporter();
    let public_key = service.pq_public_key();
    let subscribe =
        ControlMessage::new(ControlKind::EventSubscribe, json!({})).expect("valid control");

    let mut first = open_peer(&service, &exporter, &public_key).await;
    first.send_control(&subscribe).await;
    let message = first.recv().await.expect("a message").expect("a message");
    let ProtocolMessage::Control(control) = message else {
        panic!("the event travels as a control message");
    };
    let envelope: NodeEventEnvelope = control.payload_as().expect("an event envelope");
    assert_eq!(envelope.event_id(), event_id);

    let mut second = open_peer(&service, &exporter, &public_key).await;
    second.send_control(&subscribe).await;
    let message = second.recv().await.expect("a message").expect("a message");
    let ProtocolMessage::Control(control) = message else {
        panic!("the event travels as a control message");
    };
    let envelope: NodeEventEnvelope = control.payload_as().expect("an event envelope");
    assert_eq!(
        envelope.event_id(),
        event_id,
        "the retry reuses the same event id"
    );

    let ack = ControlMessage::from_payload(
        ControlKind::EventAck,
        &EventAckPayload::new(event_id).expect("valid ack"),
    )
    .expect("valid control");
    second.send_control(&ack).await;
    let capabilities =
        ControlMessage::new(ControlKind::GetCapabilities, json!({})).expect("valid control");
    second.send_control(&capabilities).await;
    loop {
        if recv_control(&mut second).await.kind() == ControlKind::Capabilities {
            break;
        }
    }
    assert_eq!(hub.pending(), Vec::<agent_core::ShimEvent>::new());
}
