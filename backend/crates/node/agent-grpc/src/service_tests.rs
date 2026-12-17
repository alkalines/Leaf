//! Every RPC, exercised in memory against the mock provider.
//!
//! The tests call the generated trait's methods directly rather than through a
//! socket: the service is the unit under test, and a loopback server would only
//! add timing.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use crate::{NodeAgentService, NodeIdentity, StreamTiming};
use agent_core::{InstanceKind, InstanceSpec, MockProvider, ProviderRegistry};
use futures::StreamExt;
use leaf_proto::agent::v1;
use leaf_proto::agent::v1::node_agent_server::NodeAgent;

use crate::mapping::{kind_to_proto, state_to_proto};

fn service_with(provider: MockProvider) -> NodeAgentService {
    let mut registry = ProviderRegistry::new();
    registry
        .register_with_capabilities(Arc::new(provider))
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
        }),
    )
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
        }),
    }
}

async fn created_id(service: &NodeAgentService, kind: InstanceKind) -> String {
    let mut stream = service
        .create_instance(tonic::Request::new(create_request(kind)))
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
    assert_eq!(second.memory_used_mb, 2_000);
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
    assert_eq!(second.disk_used_gb, 2);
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
        }),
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
