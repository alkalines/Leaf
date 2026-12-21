//! Every RPC, exercised in memory against the mock provider.
//!
//! The tests call the generated trait's methods directly rather than through a
//! socket: the service is the unit under test, and a loopback server would only
//! add timing.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use crate::{NodeAgentService, NodeIdentity, NodeSystemSource, StreamTiming};
use agent_core::{
    ExternalId, InstanceKind, InstanceSpec, MockProvider, NodeDiagnostics, NodeSystemInfo,
    ProviderRegistry, TransferVerifier,
};
use futures::StreamExt;
use leaf_kernel::id::ServerId;
use leaf_kernel::transfer::{InstanceTransferGrant, TransferAction, TransferGrant};
use leaf_proto::agent::v1;
use leaf_proto::agent::v1::node_agent_server::NodeAgent;

use crate::mapping::{kind_to_proto, state_to_proto};

const TRANSFER_KEY: &[u8] = b"test-transfer-secret";
const UPLOAD_LIMIT_BYTES: u64 = 1024;

fn transfer_verifier() -> Arc<TransferVerifier> {
    Arc::new(TransferVerifier::system(
        TRANSFER_KEY.to_vec(),
        UPLOAD_LIMIT_BYTES,
    ))
}

fn transfer_token(instance: &str, path: &str, action: TransferAction, expires_at: i64) -> String {
    TransferGrant::new(
        ServerId::new(),
        instance.to_owned(),
        path.to_owned(),
        action,
        expires_at,
    )
    .expect("a valid grant")
    .mint(TRANSFER_KEY)
    .expect("minted")
}

fn instance_transfer_token(
    instance: &str,
    source_node: &str,
    target_node: &str,
    allocations: &[&str],
    expires_at: i64,
) -> String {
    InstanceTransferGrant::new(
        ServerId::new(),
        instance.to_owned(),
        source_node.to_owned(),
        target_node.to_owned(),
        allocations
            .iter()
            .map(|allocation| (*allocation).to_owned())
            .collect(),
        expires_at,
    )
    .expect("a valid transfer grant")
    .mint(TRANSFER_KEY)
    .expect("minted")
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
            storage_pools: vec![agent_core::StoragePoolUsage {
                name: "default".to_owned(),
                total_bytes: 100_000,
                used_bytes: 40_000,
            }],
        }),
        Arc::new(TestSystem::default()),
    )
    .with_transfer_verifier(transfer_verifier())
    .with_upload_limit_bytes(UPLOAD_LIMIT_BYTES)
    .with_timing(StreamTiming {
        interval: Duration::from_millis(5),
    })
}

fn service() -> NodeAgentService {
    service_with(MockProvider::every_kind())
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
            extras: std::collections::HashMap::new(),
            template_id: String::new(),
            iso_id: String::new(),
        }),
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

    assert_eq!(status.code(), tonic::Code::InvalidArgument);
    assert!(status.message().contains("game"), "{status}");
}

#[tokio::test]
async fn instance_stats_stream_repeats_readings_for_a_created_instance() {
    let service = service();
    let provider_id = created_id(&service, InstanceKind::Container).await;

    let mut stream = service
        .stream_instance_stats(tonic::Request::new(v1::InstanceStatsRequest {
            provider_id: provider_id.clone(),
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
        }))
        .await
        .expect("a running instance stops");

    let stopped = service
        .get_instance_state(tonic::Request::new(v1::GetInstanceStateRequest {
            provider_id: provider_id.clone(),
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
        }))
        .await
        .expect("the instance exists");

    let status = service
        .get_instance_state(tonic::Request::new(v1::GetInstanceStateRequest {
            provider_id,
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
        }))
        .await
        .expect("the instance exists");

    let status = service
        .get_instance_state(tonic::Request::new(v1::GetInstanceStateRequest {
            provider_id,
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
        }))
        .await
        .expect("rules apply");
    service
        .get_instance_firewall(tonic::Request::new(v1::GetInstanceFirewallRequest {
            provider_id: provider_id.clone(),
        }))
        .await
        .expect("the firewall state exists");

    service
        .delete_instance(tonic::Request::new(v1::DeleteInstanceRequest {
            provider_id: provider_id.clone(),
            kind: "vm".to_owned(),
        }))
        .await
        .expect("the instance exists");

    let status = service
        .get_instance_firewall(tonic::Request::new(v1::GetInstanceFirewallRequest {
            provider_id,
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
        }))
        .await
        .expect("forced stop succeeds");

    let state = service
        .get_instance_state(tonic::Request::new(v1::GetInstanceStateRequest {
            provider_id: id,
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
        }))
        .await
        .expect("the mock cancels an active transfer");

    let status = service
        .cancel_transfer(tonic::Request::new(v1::CancelTransferRequest {
            provider_id: "mock-missing".to_owned(),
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
        }))
        .await
        .expect("the mock creates a directory");

    let written = service
        .write_file(tonic::Request::new(v1::WriteFileRequest {
            provider_id: id.clone(),
            path: "/dir/motd.txt".to_owned(),
            content: b"hello".to_vec(),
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
        }))
        .await
        .expect("the mock reads the file")
        .into_inner();
    assert_eq!(read.content, b"hello");

    let listed = service
        .list_files(tonic::Request::new(v1::ListFilesRequest {
            provider_id: id.clone(),
            path: "/dir".to_owned(),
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
        }))
        .await
        .expect("the mock renames the file");
    service
        .copy_file(tonic::Request::new(v1::CopyFileRequest {
            provider_id: id.clone(),
            source: "/dir/renamed.txt".to_owned(),
            destination: "/dir/copied.txt".to_owned(),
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
            ..v1::UpdateNodeConfigRequest::default()
        }))
        .await
        .expect("the agent accepts the configuration");

    let status = service
        .write_file(tonic::Request::new(v1::WriteFileRequest {
            provider_id: id.clone(),
            path: "/small.txt".to_owned(),
            content: b"12345".to_vec(),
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
        }))
        .await
        .expect("the mock creates a directory");
    service
        .write_file(tonic::Request::new(v1::WriteFileRequest {
            provider_id: id.clone(),
            path: "/dir/copied.txt".to_owned(),
            content: b"hello".to_vec(),
        }))
        .await
        .expect("the mock writes the file");

    let chmodded = service
        .chmod_file(tonic::Request::new(v1::ChmodFileRequest {
            provider_id: id.clone(),
            path: "/dir/copied.txt".to_owned(),
            permissions: "600".to_owned(),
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
        }))
        .await
        .expect("the mock compresses the file");
    service
        .create_directory(tonic::Request::new(v1::CreateDirectoryRequest {
            provider_id: id.clone(),
            path: "/out".to_owned(),
        }))
        .await
        .expect("the mock creates the destination");
    let extracted = service
        .decompress_file(tonic::Request::new(v1::DecompressFileRequest {
            provider_id: id.clone(),
            source: "/bundle.tar.gz".to_owned(),
            destination: "/out".to_owned(),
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
        }))
        .await
        .expect("the mock creates a directory");
    for name in ["a.log", "b.log", "keep.txt"] {
        service
            .write_file(tonic::Request::new(v1::WriteFileRequest {
                provider_id: id.clone(),
                path: format!("/dir/{name}"),
                content: name.as_bytes().to_vec(),
            }))
            .await
            .expect("the mock writes a file");
    }

    let deleted = service
        .delete_files(tonic::Request::new(v1::DeleteFilesRequest {
            provider_id: id.clone(),
            paths: vec!["/dir/*.log".to_owned()],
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
        }))
        .await
        .expect("the mock pulls the URL")
        .into_inner();
    assert_eq!(pulled.entry.expect("an entry").path, "/pulled.bin");

    let upload_token = transfer_token(&id, "/upload.txt", TransferAction::Upload, live_expiry());
    service
        .upload_file(tonic::Request::new(v1::UploadFileRequest {
            provider_id: id.clone(),
            path: "/upload.txt".to_owned(),
            token: upload_token,
            content: b"signed".to_vec(),
            max_bytes: 1024,
        }))
        .await
        .expect("the mock accepts the upload");
    let download_token =
        transfer_token(&id, "/upload.txt", TransferAction::Download, live_expiry());
    let downloaded = service
        .download_file(tonic::Request::new(v1::DownloadFileRequest {
            provider_id: id.clone(),
            path: "/upload.txt".to_owned(),
            token: download_token,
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
        }))
        .await
        .expect("the mock writes the file");

    let download = transfer_token(&id, "/world.txt", TransferAction::Download, live_expiry());
    let downloaded = service
        .download_file(tonic::Request::new(v1::DownloadFileRequest {
            provider_id: id.clone(),
            path: "/world.txt".to_owned(),
            token: download.clone(),
        }))
        .await
        .expect("a live download token downloads the file")
        .into_inner();
    assert_eq!(downloaded.content, b"world");

    let expired = transfer_token(&id, "/world.txt", TransferAction::Download, 0);
    let status = service
        .download_file(tonic::Request::new(v1::DownloadFileRequest {
            provider_id: id.clone(),
            path: "/world.txt".to_owned(),
            token: expired,
        }))
        .await
        .expect_err("an expired token is refused");
    assert_eq!(status.code(), tonic::Code::PermissionDenied);

    let upload = transfer_token(&id, "/upload.txt", TransferAction::Upload, live_expiry());
    let status = service
        .download_file(tonic::Request::new(v1::DownloadFileRequest {
            provider_id: id.clone(),
            path: "/world.txt".to_owned(),
            token: upload.clone(),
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
        }))
        .await
        .expect_err("a download token cannot upload");
    assert_eq!(status.code(), tonic::Code::PermissionDenied);
}

#[tokio::test]
async fn signed_transfer_tokens_are_scoped_and_capped_by_the_node_limit() {
    let service = service();
    let id = created_id(&service, InstanceKind::Container).await;
    service
        .write_file(tonic::Request::new(v1::WriteFileRequest {
            provider_id: id.clone(),
            path: "/world.txt".to_owned(),
            content: b"world".to_vec(),
        }))
        .await
        .expect("the mock writes the file");
    let download = transfer_token(&id, "/world.txt", TransferAction::Download, live_expiry());

    let other_instance = transfer_token(
        "another-instance",
        "/world.txt",
        TransferAction::Download,
        live_expiry(),
    );
    let status = service
        .download_file(tonic::Request::new(v1::DownloadFileRequest {
            provider_id: id.clone(),
            path: "/world.txt".to_owned(),
            token: other_instance,
        }))
        .await
        .expect_err("a token for another instance is refused");
    assert_eq!(status.code(), tonic::Code::PermissionDenied);

    let other_path = transfer_token(&id, "/other.txt", TransferAction::Download, live_expiry());
    let status = service
        .download_file(tonic::Request::new(v1::DownloadFileRequest {
            provider_id: id.clone(),
            path: "/world.txt".to_owned(),
            token: other_path,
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
        }))
        .await
        .expect_err("an altered token is refused");
    assert_eq!(status.code(), tonic::Code::PermissionDenied);

    let big = transfer_token(&id, "/big.bin", TransferAction::Upload, live_expiry());
    let status = service
        .upload_file(tonic::Request::new(v1::UploadFileRequest {
            provider_id: id.clone(),
            path: "/big.bin".to_owned(),
            token: big,
            content: vec![b'x'; usize::try_from(UPLOAD_LIMIT_BYTES + 1).expect("fits")],
            max_bytes: 0,
        }))
        .await
        .expect_err("an upload above the node limit is refused");
    assert_eq!(status.code(), tonic::Code::ResourceExhausted);

    let status = service
        .read_file(tonic::Request::new(v1::ReadFileRequest {
            provider_id: id.clone(),
            path: "/big.bin".to_owned(),
            max_bytes: 1024,
        }))
        .await
        .expect_err("the refused upload stored nothing");
    assert_eq!(status.code(), tonic::Code::NotFound);

    let upload = transfer_token(&id, "/upload.txt", TransferAction::Upload, live_expiry());
    service
        .upload_file(tonic::Request::new(v1::UploadFileRequest {
            provider_id: id.clone(),
            path: "/upload.txt".to_owned(),
            token: upload,
            content: b"ok".to_vec(),
            max_bytes: 0,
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
        }))
        .await
        .expect("the mock writes the file");

    let status = service
        .read_file(tonic::Request::new(v1::ReadFileRequest {
            provider_id: id.clone(),
            path: "/../escape".to_owned(),
            max_bytes: 1024,
        }))
        .await
        .expect_err("traversal is refused");
    assert_eq!(status.code(), tonic::Code::InvalidArgument);

    let status = service
        .read_file(tonic::Request::new(v1::ReadFileRequest {
            provider_id: id.clone(),
            path: "/missing.txt".to_owned(),
            max_bytes: 1024,
        }))
        .await
        .expect_err("a missing file is refused");
    assert_eq!(status.code(), tonic::Code::NotFound);

    let status = service
        .read_file(tonic::Request::new(v1::ReadFileRequest {
            provider_id: id.clone(),
            path: "/large.txt".to_owned(),
            max_bytes: 4,
        }))
        .await
        .expect_err("a file above the edit limit is refused");
    assert_eq!(status.code(), tonic::Code::ResourceExhausted);

    let status = service
        .create_directory(tonic::Request::new(v1::CreateDirectoryRequest {
            provider_id: id.clone(),
            path: "/large.txt".to_owned(),
        }))
        .await
        .expect_err("an existing entry is refused");
    assert_eq!(status.code(), tonic::Code::AlreadyExists);

    let status = service
        .chmod_file(tonic::Request::new(v1::ChmodFileRequest {
            provider_id: id.clone(),
            path: "/large.txt".to_owned(),
            permissions: "999".to_owned(),
        }))
        .await
        .expect_err("a malformed mode is refused");
    assert_eq!(status.code(), tonic::Code::InvalidArgument);

    let status = service
        .download_file(tonic::Request::new(v1::DownloadFileRequest {
            provider_id: id.clone(),
            path: "/large.txt".to_owned(),
            token: String::new(),
        }))
        .await
        .expect_err("a download needs a token");
    assert_eq!(status.code(), tonic::Code::PermissionDenied);

    let upload = transfer_token(&id, "/upload.txt", TransferAction::Upload, live_expiry());
    let status = service
        .upload_file(tonic::Request::new(v1::UploadFileRequest {
            provider_id: id.clone(),
            path: "/upload.txt".to_owned(),
            token: upload,
            content: b"0123456789".to_vec(),
            max_bytes: 4,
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
        configuration: std::collections::HashMap::new(),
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
        }))
        .await
        .expect("an archive-only restore uses the lifecycle provider");

    service
        .delete_backup(tonic::Request::new(v1::DeleteBackupRequest {
            provider_id: id.clone(),
            backup_id: "backup-1".to_owned(),
            store: Some(stored.clone()),
        }))
        .await
        .expect("the mock deletes the backup");
    let status = service
        .delete_backup(tonic::Request::new(v1::DeleteBackupRequest {
            provider_id: id.clone(),
            backup_id: "backup-1".to_owned(),
            store: Some(stored),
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
        configuration: std::collections::HashMap::new(),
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
                configuration: std::collections::HashMap::new(),
                location: String::new(),
            }),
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
                configuration: std::collections::HashMap::new(),
                location: String::new(),
            }),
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
        }))
        .await
        .expect("the mock writes the file");
    let credential = instance_transfer_token(&id, "node-a", "node-b", &["alloc-1"], live_expiry());

    let mut export = source
        .export_instance(tonic::Request::new(v1::ExportInstanceRequest {
            provider_id: id.clone(),
            source_node: "node-a".to_owned(),
            target_node: "node-b".to_owned(),
            allocations: vec!["alloc-1".to_owned()],
            credential: credential.clone(),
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
            credential,
            archive,
        }))
        .await
        .expect("the mock imports")
        .into_inner();
    assert_eq!(transfer_archive(&mut import).await, Vec::<u8>::new());

    let state = target
        .get_instance_state(tonic::Request::new(v1::GetInstanceStateRequest {
            provider_id: id.clone(),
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
    let credential = instance_transfer_token(&id, "node-a", "node-b", &[], live_expiry());

    let mut export = service
        .export_instance(tonic::Request::new(v1::ExportInstanceRequest {
            provider_id: id,
            source_node: "node-a".to_owned(),
            target_node: "node-b".to_owned(),
            allocations: vec![],
            credential,
        }))
        .await
        .expect("the export starts")
        .into_inner();

    let failure = transfer_failure(&mut export).await;
    assert!(failure.contains("disk full"), "{failure}");
}

#[tokio::test]
async fn transfer_credentials_must_be_live_and_scoped() {
    let service = service();
    let id = created_id(&service, InstanceKind::Container).await;
    let export_request = |credential: String| {
        tonic::Request::new(v1::ExportInstanceRequest {
            provider_id: id.clone(),
            source_node: "node-a".to_owned(),
            target_node: "node-b".to_owned(),
            allocations: vec!["alloc-1".to_owned()],
            credential,
        })
    };

    let expired = instance_transfer_token(&id, "node-a", "node-b", &["alloc-1"], 0);
    let Err(status) = service.export_instance(export_request(expired)).await else {
        panic!("an expired credential is refused");
    };
    assert_eq!(status.code(), tonic::Code::PermissionDenied);

    let other_instance = instance_transfer_token(
        "mock-other",
        "node-a",
        "node-b",
        &["alloc-1"],
        live_expiry(),
    );
    let Err(status) = service
        .export_instance(export_request(other_instance))
        .await
    else {
        panic!("a credential for another instance is refused");
    };
    assert_eq!(status.code(), tonic::Code::PermissionDenied);

    let other_target =
        instance_transfer_token(&id, "node-a", "node-c", &["alloc-1"], live_expiry());
    let Err(status) = service.export_instance(export_request(other_target)).await else {
        panic!("a credential for another target node is refused");
    };
    assert_eq!(status.code(), tonic::Code::PermissionDenied);

    let other_allocations =
        instance_transfer_token(&id, "node-a", "node-b", &["alloc-2"], live_expiry());
    let Err(status) = service
        .export_instance(export_request(other_allocations))
        .await
    else {
        panic!("a credential for other allocations is refused");
    };
    assert_eq!(status.code(), tonic::Code::PermissionDenied);

    let expired_import = instance_transfer_token(&id, "node-a", "node-b", &["alloc-1"], 0);
    let Err(status) = service
        .import_instance(tonic::Request::new(v1::ImportInstanceRequest {
            provider_id: id,
            source_node: "node-a".to_owned(),
            target_node: "node-b".to_owned(),
            allocations: vec!["alloc-1".to_owned()],
            credential: expired_import,
            archive: Vec::new(),
        }))
        .await
    else {
        panic!("an expired import credential is refused");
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
        }))
        .await
        .expect("the agent suspends the instance");
    assert!(mock.is_suspended(&external));

    service
        .set_instance_suspended(tonic::Request::new(v1::SetInstanceSuspendedRequest {
            provider_id: id,
            suspended: false,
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
        configuration: std::collections::HashMap::new(),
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
        configuration: std::collections::HashMap::new(),
        location: location.expect("a completed backup"),
    };

    let response = service
        .download_backup(tonic::Request::new(v1::DownloadBackupRequest {
            provider_id: id,
            backup_id: "backup-1".to_owned(),
            store: Some(stored),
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
        }))
        .await
        .expect("rules apply");
    let state = service
        .get_instance_firewall(tonic::Request::new(v1::GetInstanceFirewallRequest {
            provider_id: "vm-1".to_owned(),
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
        }))
        .await
        .expect("removed");
    service
        .remove_firewall(tonic::Request::new(v1::RemoveFirewallRequest {
            provider_id: "vm-1".to_owned(),
        }))
        .await
        .expect("bypass");
    let state = service
        .get_instance_firewall(tonic::Request::new(v1::GetInstanceFirewallRequest {
            provider_id: "vm-1".to_owned(),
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
        }))
        .await
        .expect_err("nft unavailable");
    assert_eq!(error.code(), tonic::Code::Unavailable);
    assert!(error.message().contains("nft missing"), "{error}");
}
