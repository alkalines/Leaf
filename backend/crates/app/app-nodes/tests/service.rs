//! The node use cases: administration and liveness, over fakes.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use app_nodes::{
    LIVENESS_WINDOW_SECONDS, NODE_CERTIFICATE_ROTATION_WINDOW_SECONDS,
    NODE_CERTIFICATE_TTL_SECONDS, NODE_PQ_KEY_TTL_SECONDS, NewNode, NodeChanges,
    NodeDeploymentPorts, NodeService,
};
use domain_audit::{AuditContext, AuditSink};
use domain_nodes::fakes::{
    FakeNodeCertificateAuthority, FakeNodeChannelControl, FakeNodeGateway, InMemoryNodeRepository,
};
use domain_nodes::{
    CapabilityOperation, CapabilityScope, CapabilityState, FirewallEnforcement, InstanceKind, Node,
    NodeCapabilities, NodeCertificateAuthority, NodeHealth, NodeObservedState, NodeRepository,
    NodeScheme, NodeStatus, ObservedDataRoot, ObservedInstance, ObservedLifecycle,
};
use domain_servers::fakes::InMemoryServerRepository;
use domain_servers::{Server, ServerKind, ServerRepository, ServerSpec, ServerStatus};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::fakes::{FixedClock, ReverseCipher};
use leaf_kernel::id::{NodeId, ServerId, UserId};

/// A clock the test moves by hand.
struct ManualClock {
    now: std::sync::Mutex<jiff::Timestamp>,
}

impl ManualClock {
    fn at(instant: &str) -> Arc<Self> {
        Arc::new(Self {
            now: std::sync::Mutex::new(instant.parse().expect("a valid instant")),
        })
    }

    fn advance(&self, seconds: i64) {
        let mut now = self.now.lock().expect("no test panics while holding it");
        *now += jiff::SignedDuration::from_secs(seconds);
    }
}

impl Clock for ManualClock {
    fn now(&self) -> jiff::Timestamp {
        *self.now.lock().expect("no test panics while holding it")
    }
}

fn node_service(
    clock: Arc<ManualClock>,
) -> (
    NodeService,
    Arc<InMemoryNodeRepository>,
    Arc<InMemoryServerRepository>,
) {
    let nodes = Arc::new(InMemoryNodeRepository::default());
    let servers = Arc::new(InMemoryServerRepository::default());
    let gateway = Arc::new(FakeNodeGateway::answering_for(NodeId::new()));

    let service = NodeService::new(
        nodes.clone(),
        servers.clone(),
        gateway,
        clock,
        deployment_ports(),
        audit_sink(),
    );

    (service, nodes, servers)
}

fn deployment_ports() -> NodeDeploymentPorts {
    NodeDeploymentPorts {
        authority: Arc::new(FakeNodeCertificateAuthority::new()),
        cipher: Arc::new(ReverseCipher),
        panel_url: "https://panel.example.com".to_owned(),
    }
}
fn audit_sink() -> Arc<dyn AuditSink> {
    domain_audit::fakes::in_memory_contract().sink
}

fn context() -> AuditContext {
    AuditContext::user(UserId::new())
}

fn new_node(name: &str) -> NewNode {
    NewNode {
        name: name.to_owned(),
        hostname: "10.0.0.5".to_owned(),
        port: 7171,
        location: "rack-a".to_owned(),
        scheme: None,
        behind_proxy: false,
        daemon_listen_port: None,
        daemon_connect_port: None,
        daemon_sftp_port: None,
        sftp_alias: None,
        base_directory: None,
        upload_size_bytes: None,
        public: None,
        description: None,
        tags: Vec::new(),
    }
}

fn server_on(node: NodeId) -> Server {
    let spec = ServerSpec::builder()
        .cores(1)
        .memory_mb(512)
        .disk_gb(5)
        .image("images:alpine/3.22")
        .build()
        .expect("a valid spec");

    Server::new(
        ServerId::new(),
        domain_servers::ServerOwner::User(UserId::new()),
        node,
        "on-the-node".to_owned(),
        ServerKind::Container,
        spec,
    )
    .expect("a valid server")
}

#[tokio::test]
async fn registering_a_node_lists_it_with_the_registered_fields() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _, _) = node_service(clock);

    let registered = service
        .register(context(), new_node("node-a"))
        .await
        .expect("registers");
    let listed = service.list().await.expect("lists");

    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id(), registered.id());
    assert_eq!(listed[0].name(), "node-a");
    assert_eq!(listed[0].hostname(), "10.0.0.5");
    assert_eq!(listed[0].port(), 7171);
    assert_eq!(listed[0].location(), "rack-a");
    // A fresh node has never reported.
    assert_eq!(listed[0].status(), NodeStatus::Offline);
}

#[tokio::test]
async fn a_taken_node_name_is_a_conflict() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _, _) = node_service(clock);
    service
        .register(context(), new_node("node-a"))
        .await
        .expect("registers");

    let error = service
        .register(context(), new_node("node-a"))
        .await
        .expect_err("the name is taken");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

#[tokio::test]
async fn a_node_with_a_blank_hostname_is_rejected() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _, _) = node_service(clock);
    let mut bad = new_node("node-a");
    bad.hostname = "  ".to_owned();

    let error = service
        .register(context(), bad)
        .await
        .expect_err("blank hostname");

    assert!(matches!(error, DomainError::Validation { .. }), "{error}");
}

#[tokio::test]
async fn updating_a_node_changes_only_what_was_given() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _, _) = node_service(clock);
    let node = service
        .register(context(), new_node("node-a"))
        .await
        .expect("registers");

    let updated = service
        .update(
            context(),
            node.id(),
            NodeChanges {
                name: Some("node-renamed".to_owned()),
                location: Some("rack-b".to_owned()),
                ..NodeChanges::default()
            },
        )
        .await
        .expect("updates");

    assert_eq!(updated.node.name(), "node-renamed");
    assert_eq!(updated.node.location(), "rack-b");
    assert_eq!(updated.node.hostname(), "10.0.0.5");
    assert_eq!(updated.node.port(), 7171);
}

#[tokio::test]
async fn removing_a_node_that_hosts_a_server_is_a_conflict() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _, servers) = node_service(clock);
    let node = service
        .register(context(), new_node("node-a"))
        .await
        .expect("registers");
    servers
        .create(&server_on(node.id()))
        .await
        .expect("the server is stored");

    let error = service
        .remove(context(), node.id())
        .await
        .expect_err("servers still point at it");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
    assert_eq!(service.list().await.expect("lists").len(), 1);
}

#[tokio::test]
async fn removing_an_empty_node_deletes_it() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _, _) = node_service(clock);
    let node = service
        .register(context(), new_node("node-a"))
        .await
        .expect("registers");

    service
        .remove(context(), node.id())
        .await
        .expect("the node is empty");

    assert!(
        service.list().await.expect("lists").is_empty(),
        "the node is gone"
    );
}

#[tokio::test]
async fn a_heartbeat_refreshes_the_stamp_and_brings_the_node_online() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _, node) = service_with_node_at("node-a", clock.clone()).await;

    let reported = service.heartbeat(node.id()).await.expect("the node exists");

    assert_eq!(reported.status(), NodeStatus::Online);
    assert_eq!(reported.last_seen(), Some(clock.now()));

    clock.advance(30);
    let again = service.heartbeat(node.id()).await.expect("the node exists");
    assert_eq!(again.last_seen(), Some(clock.now()));
}

#[tokio::test]
async fn a_heartbeat_refreshes_the_node_readings_from_stats() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _, node) = service_with_node_at("node-a", clock).await;

    let reported = service.heartbeat(node.id()).await.expect("the node exists");

    assert_eq!(reported.readings().load_centi, 12);
    assert_eq!(reported.readings().memory_used_mb, 512);
    assert_eq!(reported.readings().disk_used_gb, 20);
    assert_eq!(reported.readings().storage_pools.len(), 1);
    assert_eq!(reported.readings().storage_pools[0].name, "default");
    assert_eq!(reported.readings().rx_bytes, 1_024);
    assert_eq!(reported.readings().tx_bytes, 2_048);
}

#[tokio::test]
async fn an_unreachable_agent_never_stamps_liveness() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, nodes, gateway, node) = service_with_node_store_at("node-a", clock.clone()).await;
    gateway.set_unreachable("connection refused");

    let reported = service.heartbeat(node.id()).await.expect("the node exists");
    let stored = nodes
        .find_by_id(node.id())
        .await
        .expect("the lookup works")
        .expect("the node exists");

    assert_eq!(reported.status(), NodeStatus::Offline);
    assert_eq!(reported.last_seen(), None);
    assert_eq!(stored.last_seen(), None);
    assert_eq!(stored.status(), NodeStatus::Offline);
}

#[tokio::test]
async fn a_silent_node_reads_offline_without_a_stored_offline_write() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, nodes, _, node) = service_with_node_store_at("node-a", clock.clone()).await;
    service.heartbeat(node.id()).await.expect("the node exists");

    clock.advance(LIVENESS_WINDOW_SECONDS + 1);
    let stale = service.get(node.id()).await.expect("the node exists");
    let listed = service.list().await.expect("lists");
    let stored = nodes
        .find_by_id(node.id())
        .await
        .expect("the lookup works")
        .expect("the node exists");

    assert_eq!(stale.status(), NodeStatus::Offline);
    assert_eq!(listed[0].status(), NodeStatus::Offline);
    assert_eq!(
        stored.status(),
        NodeStatus::Online,
        "staleness derives offline without writing an offline status"
    );
}

#[tokio::test]
async fn an_unreachable_heartbeat_after_a_report_keeps_the_stored_status() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, nodes, gateway, node) = service_with_node_store_at("node-a", clock.clone()).await;
    service.heartbeat(node.id()).await.expect("the node exists");
    clock.advance(LIVENESS_WINDOW_SECONDS + 1);
    gateway.set_unreachable("connection refused");

    let reported = service.heartbeat(node.id()).await.expect("the node exists");
    let stored = nodes
        .find_by_id(node.id())
        .await
        .expect("the lookup works")
        .expect("the node exists");

    assert_eq!(reported.status(), NodeStatus::Offline);
    assert_eq!(stored.status(), NodeStatus::Online);
}

#[tokio::test]
async fn recording_observed_state_stamps_liveness_from_absent_then_refreshes() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, nodes, _, node) = service_with_node_store_at("node-a", clock.clone()).await;

    assert_eq!(node.last_seen(), None);
    let first = service
        .record_observed_state(node.id(), observed_state_at(clock.now()))
        .await
        .expect("records");

    assert_eq!(first.last_seen(), Some(clock.now()));
    assert_eq!(first.status(), NodeStatus::Online);
    assert_eq!(
        first.observed_state().map(NodeObservedState::boot_id),
        Some("boot-1")
    );
    assert_eq!(
        first.observed_state().map(NodeObservedState::revision),
        Some(7)
    );

    clock.advance(30);
    let second = service
        .record_observed_state(node.id(), observed_state_at(clock.now()))
        .await
        .expect("records");
    let stored = nodes
        .find_by_id(node.id())
        .await
        .expect("the lookup works")
        .expect("the node exists");

    assert_eq!(second.last_seen(), Some(clock.now()));
    assert_eq!(stored.last_seen(), Some(clock.now()));
    assert_eq!(stored.status(), NodeStatus::Online);
}

#[tokio::test]
async fn observed_state_reading_carries_its_observation_time_and_age() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _, node) = service_with_node_at("node-a", clock.clone()).await;
    let observed_at = clock.now();

    assert_eq!(
        service.observed_state(node.id()).await.expect("reads"),
        None
    );

    service
        .record_observed_state(node.id(), observed_state_at(observed_at))
        .await
        .expect("records");
    clock.advance(45);
    let reading = service
        .observed_state(node.id())
        .await
        .expect("reads")
        .expect("stored");

    assert_eq!(reading.observed_at(), observed_at);
    assert_eq!(reading.age(), Duration::from_secs(45));
    assert_eq!(reading.state().boot_id(), "boot-1");
    assert_eq!(reading.state().revision(), 7);
    assert_eq!(reading.state().observed_at(), observed_at);
}

#[tokio::test]
async fn capability_snapshot_exposes_each_state_and_reason() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _, node) = service_with_node_at("node-a", clock.clone()).await;
    service
        .record_observed_state(node.id(), observed_state_at(clock.now()))
        .await
        .expect("records");

    let read = service.get(node.id()).await.expect("the node exists");
    let capabilities = read.capabilities();

    assert!(capabilities.is_ready(CapabilityScope::Node, CapabilityOperation::SystemInfo));
    assert_eq!(
        capabilities
            .get(CapabilityScope::Node, CapabilityOperation::Firewall)
            .and_then(CapabilityState::reason),
        Some("nft is absent")
    );
    assert!(
        capabilities
            .get(
                CapabilityScope::Instance(InstanceKind::Vm),
                CapabilityOperation::InstanceCreate
            )
            .is_some_and(CapabilityState::is_unsupported)
    );
    let reading = service
        .observed_state(node.id())
        .await
        .expect("reads")
        .expect("stored");
    assert_eq!(reading.state().capabilities(), capabilities);
}

#[tokio::test]
async fn stale_observation_shows_age_and_reports_offline() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, nodes, _, node) = service_with_node_store_at("node-a", clock.clone()).await;
    service
        .record_observed_state(node.id(), observed_state_at(clock.now()))
        .await
        .expect("records");

    clock.advance(LIVENESS_WINDOW_SECONDS + 1);
    let read = service.get(node.id()).await.expect("the node exists");
    let reading = service
        .observed_state(node.id())
        .await
        .expect("reads")
        .expect("stored");
    let stored = nodes
        .find_by_id(node.id())
        .await
        .expect("the lookup works")
        .expect("the node exists");
    let window = Duration::from_secs(
        u64::try_from(LIVENESS_WINDOW_SECONDS).expect("a positive liveness window"),
    );

    assert_eq!(read.status(), NodeStatus::Offline);
    assert_eq!(
        read.observed_age(clock.now()),
        Some(Duration::from_secs(
            u64::try_from(LIVENESS_WINDOW_SECONDS + 1).expect("a positive age")
        ))
    );
    assert!(read.is_observation_stale(clock.now(), window));
    assert_eq!(
        reading.age(),
        Duration::from_secs(u64::try_from(LIVENESS_WINDOW_SECONDS + 1).expect("a positive age"))
    );
    assert_eq!(stored.status(), NodeStatus::Online);
}

#[tokio::test]
async fn record_observed_state_never_changes_server_status() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let nodes = Arc::new(InMemoryNodeRepository::default());
    let servers = Arc::new(InMemoryServerRepository::default());
    let node = Node::new(
        NodeId::new(),
        "node-a".to_owned(),
        "10.0.0.5".to_owned(),
        7171,
        "rack-a".to_owned(),
        NodeStatus::Offline,
    )
    .expect("a valid node");
    nodes.create(&node).await.expect("stored");
    let mut server = server_on(node.id());
    server.mark_running().expect("a running server");
    servers.create(&server).await.expect("stored");
    let service = NodeService::new(
        nodes,
        servers.clone(),
        Arc::new(FakeNodeGateway::answering_for(node.id())),
        clock.clone(),
        deployment_ports(),
        audit_sink(),
    );

    service
        .record_observed_state(node.id(), observed_state_at(clock.now()))
        .await
        .expect("records");

    let stored = servers
        .find_by_id(server.id())
        .await
        .expect("the lookup works")
        .expect("the server exists");
    assert_eq!(stored.status(), ServerStatus::Running);
}

#[tokio::test]
async fn heartbeat_refreshes_the_capability_snapshot_from_the_gateway() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _, node) = service_with_node_at("node-a", clock.clone()).await;
    service
        .record_observed_state(node.id(), observed_state_at(clock.now()))
        .await
        .expect("records");

    let reported = service.heartbeat(node.id()).await.expect("the node exists");
    let reading = service
        .observed_state(node.id())
        .await
        .expect("reads")
        .expect("stored");

    assert!(
        reported
            .capabilities()
            .is_ready(CapabilityScope::Node, CapabilityOperation::Diagnostics)
    );
    assert!(
        reading
            .state()
            .capabilities()
            .is_ready(CapabilityScope::Node, CapabilityOperation::Diagnostics)
    );
}

#[tokio::test]
async fn observed_state_for_an_unknown_node_is_not_found() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _, _) = node_service(clock);

    assert!(matches!(
        service
            .observed_state(NodeId::new())
            .await
            .expect_err("unknown"),
        DomainError::NotFound { .. }
    ));
    assert!(matches!(
        service
            .record_observed_state(
                NodeId::new(),
                observed_state_at("2026-12-15T10:00:00Z".parse().expect("a valid instant"))
            )
            .await
            .expect_err("unknown"),
        DomainError::NotFound { .. }
    ));
}

#[tokio::test]
async fn a_heartbeat_inside_the_window_keeps_the_node_online() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _, node) = service_with_node_at("node-a", clock.clone()).await;
    service.heartbeat(node.id()).await.expect("the node exists");

    clock.advance(LIVENESS_WINDOW_SECONDS);
    let fresh = service.get(node.id()).await.expect("the node exists");

    assert_eq!(fresh.status(), NodeStatus::Online);
}

#[tokio::test]
async fn maintenance_survives_a_heartbeat() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _, node) = service_with_node_at("node-a", clock.clone()).await;
    service
        .update(
            context(),
            node.id(),
            NodeChanges {
                status: Some(NodeStatus::Maintenance),
                ..NodeChanges::default()
            },
        )
        .await
        .expect("updates");

    let reported = service.heartbeat(node.id()).await.expect("the node exists");

    assert_eq!(reported.status(), NodeStatus::Maintenance);
    assert_eq!(reported.last_seen(), Some(clock.now()));
    assert!(
        !service
            .is_available(node.id())
            .await
            .expect("the node exists")
    );
}

#[tokio::test]
async fn maintenance_survives_an_unreachable_heartbeat() {
    let (service, gateway, node) = service_with_node("node-a").await;
    service
        .update(
            context(),
            node.id(),
            NodeChanges {
                status: Some(NodeStatus::Maintenance),
                ..NodeChanges::default()
            },
        )
        .await
        .expect("updates");
    gateway.set_unreachable("connection refused");

    let reported = service.heartbeat(node.id()).await.expect("the node exists");

    assert_eq!(reported.status(), NodeStatus::Maintenance);
}

#[tokio::test]
async fn probing_a_node_asks_its_agent() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let nodes = Arc::new(InMemoryNodeRepository::default());
    let servers = Arc::new(InMemoryServerRepository::default());
    let service_for_registration = NodeService::new(
        nodes.clone(),
        servers.clone(),
        Arc::new(FakeNodeGateway::answering_for(NodeId::new())),
        clock.clone(),
        deployment_ports(),
        audit_sink(),
    );
    let node = service_for_registration
        .register(context(), new_node("node-a"))
        .await
        .expect("registers");

    let gateway = Arc::new(FakeNodeGateway::answering_for(node.id()));
    let service = NodeService::new(
        nodes,
        servers,
        gateway,
        clock,
        deployment_ports(),
        audit_sink(),
    );

    let info = service.probe(node.id()).await.expect("the agent answers");

    assert_eq!(info.version, "fake-agent/0.1.0");
}

#[tokio::test]
async fn an_unknown_node_is_not_found() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _, _) = node_service(clock);
    let unknown = NodeId::new();

    assert!(matches!(
        service.get(unknown).await.expect_err("unknown"),
        DomainError::NotFound { .. }
    ));
    assert!(matches!(
        service
            .remove(context(), unknown)
            .await
            .expect_err("unknown"),
        DomainError::NotFound { .. }
    ));
    assert!(matches!(
        service.heartbeat(unknown).await.expect_err("unknown"),
        DomainError::NotFound { .. }
    ));
    assert!(matches!(
        service.overview(unknown).await.expect_err("unknown"),
        DomainError::NotFound { .. }
    ));
    assert!(matches!(
        service.diagnostics(unknown).await.expect_err("unknown"),
        DomainError::NotFound { .. }
    ));
}

#[tokio::test]
async fn a_fresh_node_never_reported_stays_offline() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _, _) = node_service(clock);
    let node = service
        .register(context(), new_node("node-a"))
        .await
        .expect("registers");

    let read = service.get(node.id()).await.expect("the node exists");

    assert_eq!(read.last_seen(), None);
    assert_eq!(read.status(), NodeStatus::Offline);
}

#[tokio::test]
async fn the_node_repository_keeps_what_the_service_wrote() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, nodes, _) = node_service(clock);
    let registered = service
        .register(context(), new_node("node-a"))
        .await
        .expect("registers");

    let stored = nodes
        .find_by_id(registered.id())
        .await
        .expect("the lookup works")
        .expect("the node exists");

    assert_eq!(stored, registered);
}

#[tokio::test]
async fn registering_a_node_stores_connection_and_service_fields() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _, _) = node_service(clock);
    let mut new = new_node("node-a");
    new.scheme = Some(NodeScheme::Http);
    new.behind_proxy = true;
    new.daemon_connect_port = Some(9443);
    new.daemon_sftp_port = Some(2222);
    new.sftp_alias = Some("play.example.com".to_owned());
    new.base_directory = Some("/srv/leaf".to_owned());
    new.upload_size_bytes = Some(1_048_576);
    new.public = Some(false);
    new.description = Some("EU node".to_owned());
    new.tags = vec!["eu".to_owned(), "web".to_owned()];

    let registered = service.register(context(), new).await.expect("registers");

    assert_eq!(registered.scheme(), NodeScheme::Http);
    assert!(registered.is_behind_proxy());
    assert_eq!(registered.daemon_connect_port(), 9443);
    assert_eq!(registered.daemon_listen_port(), 9443);
    assert_eq!(registered.daemon_sftp_port(), 2222);
    assert_eq!(registered.sftp_alias(), Some("play.example.com"));
    assert_eq!(registered.base_directory(), "/srv/leaf");
    assert_eq!(registered.upload_size_bytes(), 1_048_576);
    assert!(!registered.is_public());
    assert_eq!(registered.description(), Some("EU node"));
    assert!(registered.has_tag("eu"));
    assert!(registered.has_tag("web"));
}

#[tokio::test]
async fn registering_a_loopback_node_is_rejected() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _, _) = node_service(clock);
    let mut bad = new_node("node-a");
    bad.hostname = "localhost".to_owned();

    let error = service
        .register(context(), bad)
        .await
        .expect_err("a loopback address is not a node address");

    assert!(
        matches!(error, DomainError::Validation { field, .. } if field == "hostname"),
        "{error}"
    );
}

#[tokio::test]
async fn updating_a_node_behind_proxy_aligns_listen_and_connect_ports() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _, _) = node_service(clock);
    let node = service
        .register(context(), new_node("node-a"))
        .await
        .expect("registers");

    let updated = service
        .update(
            context(),
            node.id(),
            NodeChanges {
                behind_proxy: Some(true),
                daemon_connect_port: Some(9443),
                ..NodeChanges::default()
            },
        )
        .await
        .expect("updates");

    assert_eq!(updated.node.daemon_connect_port(), 9443);
    assert_eq!(updated.node.daemon_listen_port(), 9443);

    let error = service
        .update(
            context(),
            node.id(),
            NodeChanges {
                daemon_listen_port: Some(7000),
                ..NodeChanges::default()
            },
        )
        .await
        .expect_err("a behind-proxy node listens on its connect port");
    assert!(
        matches!(error, DomainError::Validation { field, .. } if field == "daemon_listen_port"),
        "{error}"
    );
}

#[tokio::test]
async fn viable_nodes_return_public_nodes_matching_every_requested_tag() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _, _) = node_service(clock);
    let mut public_tagged = new_node("node-a");
    public_tagged.tags = vec!["eu".to_owned(), "web".to_owned()];
    service
        .register(context(), public_tagged)
        .await
        .expect("registers");
    let mut public_other = new_node("node-b");
    public_other.tags = vec!["eu".to_owned()];
    service
        .register(context(), public_other)
        .await
        .expect("registers");
    let mut private_tagged = new_node("node-c");
    private_tagged.public = Some(false);
    private_tagged.tags = vec!["eu".to_owned(), "web".to_owned()];
    service
        .register(context(), private_tagged)
        .await
        .expect("registers");

    let matching = service
        .viable_nodes(0, 0, 0, &["eu".to_owned(), "web".to_owned()])
        .await
        .expect("lists");
    assert_eq!(
        matching.iter().map(Node::name).collect::<Vec<_>>(),
        ["node-a"]
    );

    let eu = service
        .viable_nodes(0, 0, 0, &["eu".to_owned()])
        .await
        .expect("lists");
    assert_eq!(
        eu.iter().map(Node::name).collect::<Vec<_>>(),
        ["node-a", "node-b"]
    );

    let all = service.viable_nodes(0, 0, 0, &[]).await.expect("lists");
    assert_eq!(all.len(), 2, "private nodes are never deployable");
}

async fn service_with_node(name: &str) -> (NodeService, Arc<FakeNodeGateway>, Node) {
    service_with_node_at(name, ManualClock::at("2026-12-15T10:00:00Z")).await
}

async fn service_with_node_at(
    name: &str,
    clock: Arc<ManualClock>,
) -> (NodeService, Arc<FakeNodeGateway>, Node) {
    let nodes = Arc::new(InMemoryNodeRepository::default());
    let servers = Arc::new(InMemoryServerRepository::default());
    let node = Node::new(
        NodeId::new(),
        name.to_owned(),
        "10.0.0.5".to_owned(),
        7171,
        "rack-a".to_owned(),
        NodeStatus::Offline,
    )
    .expect("a valid node");
    nodes.create(&node).await.expect("stored");
    let gateway = Arc::new(FakeNodeGateway::answering_for(node.id()));
    let service = NodeService::new(
        nodes,
        servers,
        gateway.clone(),
        clock,
        deployment_ports(),
        audit_sink(),
    );

    (service, gateway, node)
}

async fn service_with_node_store_at(
    name: &str,
    clock: Arc<ManualClock>,
) -> (
    NodeService,
    Arc<InMemoryNodeRepository>,
    Arc<FakeNodeGateway>,
    Node,
) {
    let nodes = Arc::new(InMemoryNodeRepository::default());
    let servers = Arc::new(InMemoryServerRepository::default());
    let node = Node::new(
        NodeId::new(),
        name.to_owned(),
        "10.0.0.5".to_owned(),
        7171,
        "rack-a".to_owned(),
        NodeStatus::Offline,
    )
    .expect("a valid node");
    nodes.create(&node).await.expect("stored");
    let gateway = Arc::new(FakeNodeGateway::answering_for(node.id()));
    let service = NodeService::new(
        nodes.clone(),
        servers,
        gateway.clone(),
        clock,
        deployment_ports(),
        audit_sink(),
    );

    (service, nodes, gateway, node)
}

fn observed_state_at(observed_at: jiff::Timestamp) -> NodeObservedState {
    let capabilities = NodeCapabilities::from_entries(BTreeMap::from([
        (
            (CapabilityScope::Node, CapabilityOperation::SystemInfo),
            CapabilityState::Ready,
        ),
        (
            (CapabilityScope::Node, CapabilityOperation::Firewall),
            CapabilityState::unavailable("nft is absent").expect("a reason"),
        ),
        (
            (
                CapabilityScope::Instance(InstanceKind::Vm),
                CapabilityOperation::InstanceCreate,
            ),
            CapabilityState::Unsupported,
        ),
    ]))
    .expect("a valid snapshot");

    NodeObservedState::new(
        "boot-1",
        7,
        observed_at,
        NodeHealth::Healthy,
        BTreeMap::from([("agent".to_owned(), "0.1.0".to_owned())]),
        capabilities,
        vec![ObservedDataRoot::new("volumes", true, true, 1_000, 400, None).expect("a valid root")],
        FirewallEnforcement::Enforced,
        None,
        vec![
            ObservedInstance::new(
                "vm-1",
                InstanceKind::Vm,
                ObservedLifecycle::Running,
                observed_at,
            )
            .expect("a valid instance"),
        ],
    )
    .expect("a valid snapshot")
}

#[tokio::test]
async fn overview_reports_version_system_utilization_and_addresses() {
    let (service, _, node) = service_with_node("node-a").await;

    let overview = service.overview(node.id()).await.expect("overview");

    assert_eq!(overview.version, "fake-agent/0.1.0");
    assert!(overview.supported_kinds.contains(&"container".to_owned()));
    assert_eq!(overview.system_info.hostname, "node.example.com");
    assert_eq!(overview.system_info.os, "Linux");
    assert_eq!(overview.utilization.memory_used_mb, 512);
    assert_eq!(overview.utilization.memory_total_mb, 4096);
    assert_eq!(overview.utilization.disk_total_gb, 100);
    assert_eq!(overview.ip_addresses, ["10.0.0.5", "203.0.113.5"]);
}

#[tokio::test]
async fn overview_reports_an_unreachable_node() {
    let (service, gateway, node) = service_with_node("node-a").await;
    gateway.set_unreachable("connection refused");

    let error = service
        .overview(node.id())
        .await
        .expect_err("an unreachable node reports unavailable");

    assert!(
        matches!(error, DomainError::Unavailable(_)),
        "unexpected error: {error}"
    );
}

#[tokio::test]
async fn diagnostics_are_redacted_before_returning() {
    let (service, _, node) = service_with_node("node-a").await;

    let diagnostics = service.diagnostics(node.id()).await.expect("diagnostics");

    let joined = diagnostics.log_lines.join("\n");
    assert!(!joined.contains("hunter2"), "{joined}");
    assert!(!joined.contains("fake-token"), "{joined}");
    assert!(joined.contains("[redacted]"), "{joined}");
    assert_eq!(diagnostics.endpoints["grpc_bind"], "0.0.0.0:7171");
    assert_eq!(diagnostics.endpoints["signed_url_secret"], "[redacted]");
}

#[tokio::test]
async fn diagnostics_report_an_unreachable_node() {
    let (service, gateway, node) = service_with_node("node-a").await;
    gateway.set_unreachable("connection refused");

    let error = service
        .diagnostics(node.id())
        .await
        .expect_err("an unreachable node reports unavailable");

    assert!(
        matches!(error, DomainError::Unavailable(_)),
        "unexpected error: {error}"
    );
}

#[allow(dead_code)]
fn fixed(clock: &Arc<ManualClock>) -> FixedClock {
    FixedClock::new(clock.now())
}

fn service_with(
    clock: Arc<ManualClock>,
    gateway: Arc<FakeNodeGateway>,
    authority: Arc<FakeNodeCertificateAuthority>,
) -> (NodeService, Arc<InMemoryNodeRepository>) {
    let nodes = Arc::new(InMemoryNodeRepository::default());
    let servers = Arc::new(InMemoryServerRepository::default());
    let service = NodeService::new(
        nodes.clone(),
        servers,
        gateway,
        clock,
        NodeDeploymentPorts {
            authority,
            cipher: Arc::new(ReverseCipher),
            panel_url: "https://panel.example.com".to_owned(),
        },
        audit_sink(),
    );
    (service, nodes)
}

fn node_with_base_directory(id: NodeId) -> Node {
    let mut node = Node::new(
        id,
        "node-a".to_owned(),
        "10.0.0.5".to_owned(),
        7171,
        "rack-a".to_owned(),
        NodeStatus::Offline,
    )
    .expect("a valid node");
    node.set_base_directory("/srv/leaf")
        .expect("an absolute path");
    node
}

#[tokio::test]
async fn configuration_document_contains_address_ports_and_base_directory() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let node_id = NodeId::new();
    let (service, nodes) = service_with(
        clock,
        Arc::new(FakeNodeGateway::answering_for(node_id)),
        Arc::new(FakeNodeCertificateAuthority::new()),
    );
    nodes
        .create(&node_with_base_directory(node_id))
        .await
        .expect("stored");

    let document = service
        .configuration(node_id, true)
        .await
        .expect("the document");

    assert_eq!(document.hostname, "10.0.0.5");
    assert_eq!(document.port, 7171);
    assert_eq!(document.daemon_listen_port, 8080);
    assert_eq!(document.daemon_connect_port, 8080);
    assert_eq!(document.daemon_sftp_port, 2022);
    assert_eq!(document.base_directory, "/srv/leaf");
    assert_eq!(document.panel_url, "https://panel.example.com");
    assert_ne!(document.ca_certificate, "");
}

#[tokio::test]
async fn configuration_redacts_credentials_without_update_permission() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _) = service_with(
        clock,
        Arc::new(FakeNodeGateway::answering_for(NodeId::new())),
        Arc::new(FakeNodeCertificateAuthority::new()),
    );
    let node = service
        .register(context(), new_node("node-a"))
        .await
        .expect("registers");
    let enrollment = service
        .issue_enrollment_token(node.id())
        .await
        .expect("issued");

    let full = service
        .configuration(node.id(), true)
        .await
        .expect("the document");
    let redacted = service
        .configuration(node.id(), false)
        .await
        .expect("the redacted document");

    let credential = full.credential.clone().expect("a credential");
    assert!(credential.starts_with("leafnode_read_"));
    assert_eq!(
        full.enrollment_token.as_deref(),
        Some(enrollment.token.as_str())
    );
    assert_eq!(
        redacted.credential.as_deref(),
        Some(domain_nodes::REDACTED_VALUE)
    );
    assert_eq!(
        redacted.enrollment_token.as_deref(),
        Some(domain_nodes::REDACTED_VALUE)
    );
    assert_ne!(redacted.credential.as_deref(), Some(credential.as_str()));
    assert_eq!(redacted.credential_scope.as_deref(), Some("node-read"));
}

#[tokio::test]
async fn deployment_command_carries_panel_url_node_id_and_node_read_credential() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _) = service_with(
        clock.clone(),
        Arc::new(FakeNodeGateway::answering_for(NodeId::new())),
        Arc::new(FakeNodeCertificateAuthority::new()),
    );
    let node = service
        .register(context(), new_node("node-a"))
        .await
        .expect("registers");

    let deployment = service.deployment(node.id()).await.expect("deployed");

    assert!(deployment.command.contains("https://panel.example.com"));
    assert!(deployment.command.contains(&node.id().to_string()));
    assert!(deployment.command.contains(&deployment.credential));
    assert!(deployment.command.contains("node-read"));
    assert!(deployment.credential.starts_with("leafnode_read_"));
    assert!(deployment.enrollment_token.starts_with("leafenroll_"));
    assert_eq!(deployment.credential_scope, "node-read");
    assert!(deployment.credential_expires_at > clock.now());
    assert!(deployment.enrollment_expires_at > clock.now());
}

#[tokio::test]
async fn rotation_invalidates_the_previous_credential() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _) = service_with(
        clock,
        Arc::new(FakeNodeGateway::answering_for(NodeId::new())),
        Arc::new(FakeNodeCertificateAuthority::new()),
    );
    let node = service
        .register(context(), new_node("node-a"))
        .await
        .expect("registers");
    let previous = service
        .configuration(node.id(), true)
        .await
        .expect("the document")
        .credential
        .expect("a credential");
    assert!(
        service
            .verify_credential(node.id(), &previous)
            .await
            .is_ok()
    );

    let rotated = service.rotate_credential(node.id()).await.expect("rotated");

    assert_eq!(rotated.scope, "node-read");
    assert_ne!(rotated.token, previous);
    assert!(matches!(
        service.verify_credential(node.id(), &previous).await,
        Err(DomainError::Forbidden)
    ));
    let grant = service
        .verify_credential(node.id(), &rotated.token)
        .await
        .expect("the new credential is accepted");
    assert_eq!(grant.node_id(), node.id());
    assert!(grant.allows("node-read"));
}

#[tokio::test]
async fn an_expired_credential_is_rejected() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _) = service_with(
        clock.clone(),
        Arc::new(FakeNodeGateway::answering_for(NodeId::new())),
        Arc::new(FakeNodeCertificateAuthority::new()),
    );
    let node = service
        .register(context(), new_node("node-a"))
        .await
        .expect("registers");
    let credential = service
        .configuration(node.id(), true)
        .await
        .expect("the document")
        .credential
        .expect("a credential");

    clock.advance(domain_nodes::NODE_CREDENTIAL_TTL_SECONDS + 1);

    assert!(matches!(
        service.verify_credential(node.id(), &credential).await,
        Err(DomainError::Forbidden)
    ));
    let document = service
        .configuration(node.id(), true)
        .await
        .expect("the document");
    assert!(document.credential.is_none());
}

#[tokio::test]
async fn enrollment_token_is_one_time_and_signs_a_csr() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let authority = Arc::new(FakeNodeCertificateAuthority::new());
    let (service, _) = service_with(
        clock,
        Arc::new(FakeNodeGateway::answering_for(NodeId::new())),
        authority.clone(),
    );
    let node = service
        .register(context(), new_node("node-a"))
        .await
        .expect("registers");
    let token = service
        .issue_enrollment_token(node.id())
        .await
        .expect("issued");

    let result = service
        .enroll(
            node.id(),
            &token.token,
            "-----BEGIN CERTIFICATE REQUEST-----\nfake\n-----END CERTIFICATE REQUEST-----",
        )
        .await
        .expect("the CSR is signed");

    assert!(result.certificate_pem.contains("node-a"));
    assert_eq!(result.ca_pem, authority.ca_pem());
    let calls = authority.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "node-a");

    let reused = service.enroll(node.id(), &token.token, "another-csr").await;
    assert!(matches!(reused, Err(DomainError::Forbidden)));
}

#[tokio::test]
async fn node_update_pushes_configuration_to_the_agent() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let node_id = NodeId::new();
    let gateway = Arc::new(FakeNodeGateway::answering_for(node_id));
    let (service, nodes) = service_with(
        clock,
        gateway.clone(),
        Arc::new(FakeNodeCertificateAuthority::new()),
    );
    nodes
        .create(&node_with_base_directory(node_id))
        .await
        .expect("stored");

    let outcome = service
        .update(
            context(),
            node_id,
            NodeChanges {
                base_directory: Some("/srv/updated".to_owned()),
                daemon_sftp_port: Some(2222),
                ..NodeChanges::default()
            },
        )
        .await
        .expect("updates");

    assert!(outcome.push_error.is_none());
    let pushed = gateway.pushed_configs();
    assert_eq!(pushed.len(), 1);
    assert_eq!(pushed[0].base_directory, "/srv/updated");
    assert_eq!(pushed[0].daemon_sftp_port, 2222);
}

#[tokio::test]
async fn push_failure_still_saves_the_node_update() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let node_id = NodeId::new();
    let (service, nodes) = service_with(
        clock,
        Arc::new(FakeNodeGateway::refusing(node_id, "agent unreachable")),
        Arc::new(FakeNodeCertificateAuthority::new()),
    );
    nodes
        .create(&node_with_base_directory(node_id))
        .await
        .expect("stored");

    let outcome = service
        .update(
            context(),
            node_id,
            NodeChanges {
                base_directory: Some("/srv/updated".to_owned()),
                ..NodeChanges::default()
            },
        )
        .await
        .expect("the update is saved");

    let error = outcome.push_error.expect("the push failure is reported");
    assert!(error.contains("agent unreachable"), "{error}");
    let saved = nodes
        .find_by_id(node_id)
        .await
        .expect("lookup")
        .expect("the node is present");
    assert_eq!(saved.base_directory(), "/srv/updated");
}

fn with_evictor(service: NodeService) -> (NodeService, FakeNodeChannelControl) {
    let evictor = FakeNodeChannelControl::new();
    (
        service.with_channel_control(Arc::new(evictor.clone())),
        evictor,
    )
}

async fn stored_node(nodes: &Arc<InMemoryNodeRepository>, id: NodeId) -> Node {
    nodes
        .find_by_id(id)
        .await
        .expect("lookup")
        .expect("the node is present")
}

#[tokio::test]
async fn enrollment_records_the_certificate_fingerprint_expiry_and_evicts_channels() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let authority = Arc::new(FakeNodeCertificateAuthority::new());
    let (service, nodes) = service_with(
        clock.clone(),
        Arc::new(FakeNodeGateway::answering_for(NodeId::new())),
        authority.clone(),
    );
    let (service, evictor) = with_evictor(service);
    let node = service
        .register(context(), new_node("node-a"))
        .await
        .expect("registers");
    let token = service
        .issue_enrollment_token(node.id())
        .await
        .expect("issued");

    let result = service
        .enroll(node.id(), &token.token, "csr-pem")
        .await
        .expect("enrolled");

    let stored = stored_node(&nodes, node.id()).await;
    assert_eq!(
        stored.certificate_fingerprint(),
        Some(result.fingerprint_sha256.as_str())
    );
    assert_eq!(stored.certificate_not_after(), Some(result.not_after));
    assert_eq!(
        result.not_after,
        clock.now() + jiff::SignedDuration::from_secs(NODE_CERTIFICATE_TTL_SECONDS)
    );
    assert_eq!(authority.ttls(), vec![NODE_CERTIFICATE_TTL_SECONDS]);
    assert_eq!(evictor.evicted(), vec![node.id()]);
    assert!(
        !stored.certificate_needs_rotation(clock.now(), NODE_CERTIFICATE_ROTATION_WINDOW_SECONDS)
    );
}

#[tokio::test]
async fn certificate_rotation_requires_the_credential_and_rejects_the_old_certificate() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let authority = Arc::new(FakeNodeCertificateAuthority::new());
    let (service, _) = service_with(
        clock.clone(),
        Arc::new(FakeNodeGateway::answering_for(NodeId::new())),
        authority.clone(),
    );
    let (service, evictor) = with_evictor(service);
    let node = service
        .register(context(), new_node("node-a"))
        .await
        .expect("registers");
    let credential = service
        .configuration(node.id(), true)
        .await
        .expect("the document")
        .credential
        .expect("a credential");
    let token = service
        .issue_enrollment_token(node.id())
        .await
        .expect("issued");
    let first = service
        .enroll(node.id(), &token.token, "first-csr")
        .await
        .expect("enrolled");
    service
        .verify_node_certificate(node.id(), &first.certificate_pem)
        .await
        .expect("the current certificate is accepted");

    let refused = service
        .rotate_certificate(node.id(), "leafnode_read_wrong", "second-csr")
        .await;
    assert!(matches!(refused, Err(DomainError::Forbidden)));

    let second = service
        .rotate_certificate(node.id(), &credential, "second-csr")
        .await
        .expect("rotated");

    assert_ne!(second.fingerprint_sha256, first.fingerprint_sha256);
    assert!(matches!(
        service
            .verify_node_certificate(node.id(), &first.certificate_pem)
            .await,
        Err(DomainError::Forbidden)
    ));
    service
        .verify_node_certificate(node.id(), &second.certificate_pem)
        .await
        .expect("the new certificate is accepted");
    assert_eq!(evictor.evicted(), vec![node.id(), node.id()]);
}

#[tokio::test]
async fn an_expired_certificate_is_refused_and_reads_as_needing_rotation() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let authority = Arc::new(FakeNodeCertificateAuthority::new());
    let (service, nodes) = service_with(
        clock.clone(),
        Arc::new(FakeNodeGateway::answering_for(NodeId::new())),
        authority,
    );
    let (service, _) = with_evictor(service);
    let node = service
        .register(context(), new_node("node-a"))
        .await
        .expect("registers");
    let token = service
        .issue_enrollment_token(node.id())
        .await
        .expect("issued");
    let result = service
        .enroll(node.id(), &token.token, "csr-pem")
        .await
        .expect("enrolled");

    clock.advance(NODE_CERTIFICATE_TTL_SECONDS - NODE_CERTIFICATE_ROTATION_WINDOW_SECONDS + 1);
    let stored = stored_node(&nodes, node.id()).await;
    assert!(
        stored.certificate_needs_rotation(clock.now(), NODE_CERTIFICATE_ROTATION_WINDOW_SECONDS)
    );

    clock.advance(NODE_CERTIFICATE_ROTATION_WINDOW_SECONDS);
    assert!(matches!(
        service
            .verify_node_certificate(node.id(), &result.certificate_pem)
            .await,
        Err(DomainError::Forbidden)
    ));
}

#[tokio::test]
async fn revoking_a_certificate_records_it_evicts_and_refuses_the_certificate() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let authority = Arc::new(FakeNodeCertificateAuthority::new());
    let (service, _) = service_with(
        clock,
        Arc::new(FakeNodeGateway::answering_for(NodeId::new())),
        authority.clone(),
    );
    let (service, evictor) = with_evictor(service);
    let node = service
        .register(context(), new_node("node-a"))
        .await
        .expect("registers");

    let error = service
        .revoke_node_certificate(node.id())
        .await
        .expect_err("a node without a certificate cannot be revoked");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");

    let token = service
        .issue_enrollment_token(node.id())
        .await
        .expect("issued");
    let result = service
        .enroll(node.id(), &token.token, "csr-pem")
        .await
        .expect("enrolled");
    let evictions_before = evictor.evicted().len();

    service
        .revoke_node_certificate(node.id())
        .await
        .expect("revoked");

    assert_eq!(evictor.evicted().len(), evictions_before + 1);
    assert!(
        authority
            .is_revoked(&result.fingerprint_sha256)
            .await
            .expect("the revocation list")
    );
    assert!(matches!(
        service
            .verify_node_certificate(node.id(), &result.certificate_pem)
            .await,
        Err(DomainError::Forbidden)
    ));
    assert!(matches!(
        service.revoke_node_certificate(NodeId::new()).await,
        Err(DomainError::NotFound { .. })
    ));
}

#[tokio::test]
async fn credential_rotation_evicts_active_channels() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _) = service_with(
        clock,
        Arc::new(FakeNodeGateway::answering_for(NodeId::new())),
        Arc::new(FakeNodeCertificateAuthority::new()),
    );
    let (service, evictor) = with_evictor(service);
    let node = service
        .register(context(), new_node("node-a"))
        .await
        .expect("registers");
    let previous = service
        .configuration(node.id(), true)
        .await
        .expect("the document")
        .credential
        .expect("a credential");
    assert_eq!(evictor.evicted(), Vec::new());

    let rotated = service.rotate_credential(node.id()).await.expect("rotated");

    assert_eq!(evictor.evicted(), vec![node.id()]);
    assert!(matches!(
        service.verify_credential(node.id(), &previous).await,
        Err(DomainError::Forbidden)
    ));
    service
        .verify_credential(node.id(), &rotated.token)
        .await
        .expect("the new credential is accepted");
}

#[tokio::test]
async fn publishing_a_pq_public_key_stores_replaces_and_evicts() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let authority = Arc::new(FakeNodeCertificateAuthority::new());
    let (service, nodes) = service_with(
        clock.clone(),
        Arc::new(FakeNodeGateway::answering_for(NodeId::new())),
        authority.clone(),
    );
    let (service, evictor) = with_evictor(service);
    let node = service
        .register(context(), new_node("node-a"))
        .await
        .expect("registers");
    let first_key = vec![1u8; 1184];
    let second_key = vec![2u8; 1184];
    let node_identity = node.id().to_string();

    let first = service
        .publish_pq_public_key(node.id(), &first_key)
        .await
        .expect("published");

    let stored = stored_node(&nodes, node.id()).await;
    assert_eq!(stored.pq_key_object(), Some(first.as_str()));
    assert_eq!(
        stored.pq_key_expires_at(),
        Some(clock.now() + jiff::SignedDuration::from_secs(NODE_PQ_KEY_TTL_SECONDS))
    );
    assert_eq!(evictor.evicted(), vec![node.id()]);
    assert_eq!(
        authority
            .verify_pq_public_key(&first, &node_identity, clock.now())
            .await
            .expect("the published object verifies"),
        first_key
    );
    assert!(
        authority
            .verify_pq_public_key(&first, "another-node", clock.now())
            .await
            .is_err(),
        "a wrong node id is rejected"
    );
    assert!(
        authority
            .verify_pq_public_key(
                &first,
                &node_identity,
                clock.now() + jiff::SignedDuration::from_secs(NODE_PQ_KEY_TTL_SECONDS + 1),
            )
            .await
            .is_err(),
        "an expired object is rejected"
    );

    let second = service
        .publish_pq_public_key(node.id(), &second_key)
        .await
        .expect("replaced");

    assert_ne!(second, first);
    let stored = stored_node(&nodes, node.id()).await;
    assert_eq!(stored.pq_key_object(), Some(second.as_str()));
    assert_eq!(evictor.evicted(), vec![node.id(), node.id()]);
    assert_eq!(
        authority
            .verify_pq_public_key(&second, &node_identity, clock.now())
            .await
            .expect("the replacement object verifies"),
        second_key
    );
}

#[tokio::test]
async fn a_revoked_pq_object_is_rejected() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let authority = Arc::new(FakeNodeCertificateAuthority::new());
    let (service, _) = service_with(
        clock.clone(),
        Arc::new(FakeNodeGateway::answering_for(NodeId::new())),
        authority.clone(),
    );
    let (service, _) = with_evictor(service);
    let node = service
        .register(context(), new_node("node-a"))
        .await
        .expect("registers");
    let object = service
        .publish_pq_public_key(node.id(), &vec![3u8; 1184])
        .await
        .expect("published");
    let fingerprint = authority
        .certificate_fingerprint(&object)
        .await
        .expect("the fingerprint");
    authority
        .revoke_certificate(&fingerprint)
        .await
        .expect("revoked");

    assert!(
        authority
            .verify_pq_public_key(&object, &node.id().to_string(), clock.now())
            .await
            .is_err(),
        "a revoked object is rejected"
    );
}
