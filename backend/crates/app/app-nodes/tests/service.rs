//! The node use cases: administration and liveness, over fakes.

use std::sync::Arc;

use app_nodes::{LIVENESS_WINDOW_SECONDS, NewNode, NodeChanges, NodeDeploymentPorts, NodeService};
use domain_audit::{AuditContext, AuditSink};
use domain_nodes::fakes::{
    FakeNodeCertificateAuthority, FakeNodeGateway, FakePanelIdentity,
    InMemoryNodeIdentityRepository, InMemoryNodeRepository,
};
use domain_nodes::snapshot::{
    LocationSnapshot, PoolSnapshot, ReportedInstance, SnapshotReadings, StatusSnapshot,
    StorageLocationKind, StorageLocationPurpose,
};
use domain_nodes::{
    InstanceState, Node, NodeCertificateAuthority, NodeRepository, NodeScheme, NodeStatus,
};
use domain_servers::fakes::InMemoryServerRepository;
use domain_servers::{Server, ServerKind, ServerRepository, ServerSpec};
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

fn identities() -> Arc<InMemoryNodeIdentityRepository> {
    Arc::new(InMemoryNodeIdentityRepository::default())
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
    )
    .with_identities(identities());

    (service, nodes, servers)
}

fn deployment_ports() -> NodeDeploymentPorts {
    NodeDeploymentPorts {
        authority: Arc::new(FakeNodeCertificateAuthority::new()),
        cipher: Arc::new(ReverseCipher),
        panel_identity: Arc::new(FakePanelIdentity::new()),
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
        data_endpoint: None,
        allowed_storage_parents: None,
        storage_locations: None,
        incus: None,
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
        .expect("registers")
        .node;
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
        .expect("registers")
        .node;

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
        .expect("registers")
        .node;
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
        .expect("registers")
        .node;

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
async fn an_unreachable_agent_marks_the_node_offline() {
    let (service, gateway, node) = service_with_node("node-a").await;
    gateway.set_unreachable("connection refused");

    let reported = service.heartbeat(node.id()).await.expect("the node exists");

    assert_eq!(reported.status(), NodeStatus::Offline);
    assert_eq!(reported.last_seen(), None);
}

#[tokio::test]
async fn a_silent_node_reads_offline() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _, node) = service_with_node_at("node-a", clock.clone()).await;
    service.heartbeat(node.id()).await.expect("the node exists");

    clock.advance(LIVENESS_WINDOW_SECONDS + 1);
    let stale = service.get(node.id()).await.expect("the node exists");

    assert_eq!(stale.status(), NodeStatus::Offline);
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
    )
    .with_identities(identities());
    let node = service_for_registration
        .register(context(), new_node("node-a"))
        .await
        .expect("registers")
        .node;

    let gateway = Arc::new(FakeNodeGateway::answering_for(node.id()));
    let service = NodeService::new(
        nodes,
        servers,
        gateway,
        clock,
        deployment_ports(),
        audit_sink(),
    )
    .with_identities(identities());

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
        .expect("registers")
        .node;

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
        .expect("registers")
        .node;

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

    let registered = service
        .register(context(), new)
        .await
        .expect("registers")
        .node;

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
        .expect("registers")
        .node;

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
    )
    .with_identities(identities());

    (service, gateway, node)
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
            panel_identity: Arc::new(FakePanelIdentity::new()),
            panel_url: "https://panel.example.com".to_owned(),
        },
        audit_sink(),
    )
    .with_identities(identities());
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
    assert_eq!(
        document.panel_identity.fingerprint(),
        document.panel_identity.computed_fingerprint().as_str()
    );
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
        .expect("registers")
        .node;

    let full = service
        .configuration(node.id(), true)
        .await
        .expect("the document");
    let redacted = service
        .configuration(node.id(), false)
        .await
        .expect("the redacted document");

    let credential = full.credential.clone().expect("a token");
    assert!(credential.starts_with("leafnode_"));
    assert!(full.enrollment_token.is_none());
    assert_eq!(
        redacted.credential.as_deref(),
        Some(domain_nodes::REDACTED_VALUE)
    );
    assert!(redacted.enrollment_token.is_none());
    assert_ne!(redacted.credential.as_deref(), Some(credential.as_str()));
    assert_eq!(redacted.credential_scope.as_deref(), Some("node"));
}

#[tokio::test]
async fn deployment_renders_config_yml_with_node_token_and_panel_ca() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _) = service_with(
        clock,
        Arc::new(FakeNodeGateway::answering_for(NodeId::new())),
        Arc::new(FakeNodeCertificateAuthority::new()),
    );
    let node = service
        .register(context(), new_node("node-a"))
        .await
        .expect("registers")
        .node;

    let deployment = service.deployment(node.id()).await.expect("deployed");
    let yaml = &deployment.config_yml;
    assert!(yaml.contains(&format!("uuid: {}", node.id())), "{yaml}");
    assert!(yaml.contains(&format!("token_id: {}", node.id())), "{yaml}");
    assert!(
        yaml.contains(&format!("token: {}", deployment.credential)),
        "{yaml}"
    );
    assert!(yaml.contains("remote: https://panel.example.com"), "{yaml}");
    assert!(yaml.contains("ca_certificate: |"), "{yaml}");
    assert!(yaml.contains("fake-ca"), "{yaml}");
    assert!(yaml.contains("panel_identity:"), "{yaml}");
    assert!(yaml.contains("fingerprint:"), "{yaml}");
    assert!(!yaml.contains("signing_ed25519"), "{yaml}");
    assert!(!yaml.contains("kem_x25519"), "{yaml}");
    assert!(yaml.contains("api:\n  bind: 0.0.0.0:7171"), "{yaml}");
    assert!(yaml.contains("system:\n  pki_dir: /etc/leaf/pki"), "{yaml}");
    assert!(deployment.credential.starts_with("leafnode_"));
    assert_eq!(deployment.credential_scope, "node");
}

#[tokio::test]
async fn rotation_invalidates_the_previous_token() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _) = service_with(
        clock,
        Arc::new(FakeNodeGateway::answering_for(NodeId::new())),
        Arc::new(FakeNodeCertificateAuthority::new()),
    );
    let node = service
        .register(context(), new_node("node-a"))
        .await
        .expect("registers")
        .node;
    let previous = service
        .configuration(node.id(), true)
        .await
        .expect("the document")
        .credential
        .expect("a token");
    assert!(service.verify_token(node.id(), &previous).await.is_ok());

    let rotated = service.rotate_credential(node.id()).await.expect("rotated");

    assert_eq!(rotated.scope, "node");
    assert_ne!(rotated.token, previous);
    assert!(rotated.expires_at.is_none());
    assert!(matches!(
        service.verify_token(node.id(), &previous).await,
        Err(DomainError::Forbidden)
    ));
    let grant = service
        .verify_token(node.id(), &rotated.token)
        .await
        .expect("the new token is accepted");
    assert_eq!(grant.node_id(), node.id());
    assert!(grant.allows("node"));
}

#[tokio::test]
async fn a_token_pair_must_name_the_node_it_authenticates() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _) = service_with(
        clock,
        Arc::new(FakeNodeGateway::answering_for(NodeId::new())),
        Arc::new(FakeNodeCertificateAuthority::new()),
    );
    let node = service
        .register(context(), new_node("node-a"))
        .await
        .expect("registers")
        .node;
    let token = service
        .configuration(node.id(), true)
        .await
        .expect("the document")
        .credential
        .expect("a token");

    let pair = format!("{}.{token}", node.id());
    assert!(service.verify_token(node.id(), &pair).await.is_ok());
    let foreign = format!("{}.{token}", NodeId::new());
    assert!(matches!(
        service.verify_token(node.id(), &foreign).await,
        Err(DomainError::Forbidden)
    ));
}

#[tokio::test]
async fn node_token_signs_a_csr_and_can_enroll_again() {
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
        .expect("registers")
        .node;
    let token = service
        .configuration(node.id(), true)
        .await
        .expect("the document")
        .credential
        .expect("a token");

    let identity = pq_envelope::IdentityKeypair::generate()
        .expect("node identity")
        .public();
    let result = service
        .enroll(
            node.id(),
            &format!("{}.{token}", node.id()),
            "-----BEGIN CERTIFICATE REQUEST-----\nfake\n-----END CERTIFICATE REQUEST-----",
            &identity,
        )
        .await
        .expect("the CSR is signed");

    assert!(result.certificate_pem.contains("node-a"));
    assert_eq!(result.ca_pem, authority.ca_pem());
    let panel_identity = service
        .configuration(node.id(), false)
        .await
        .expect("configuration")
        .panel_identity;
    pq_envelope::verify_node_binding(&panel_identity, &result.binding)
        .expect("the panel signed the node binding");
    let bound = service
        .identity(node.id())
        .await
        .expect("lookup")
        .expect("the node identity is bound");
    assert_eq!(bound.identity(), &identity);
    let calls = authority.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "node-a");

    let again = service
        .enroll(node.id(), &token, "another-csr", &identity)
        .await
        .expect("enrollment is repeatable while the token is valid");
    assert!(again.certificate_pem.contains("node-a"));
    let wrong = service
        .enroll(node.id(), "leafnode_wrong", "another-csr", &identity)
        .await;
    assert!(matches!(wrong, Err(DomainError::Forbidden)));
}

#[tokio::test]
async fn token_rotation_and_deletion_revoke_the_node_identity() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _) = service_with(
        clock,
        Arc::new(FakeNodeGateway::answering_for(NodeId::new())),
        Arc::new(FakeNodeCertificateAuthority::new()),
    );
    let node = service
        .register(context(), new_node("node-a"))
        .await
        .expect("registers")
        .node;
    let token = service
        .configuration(node.id(), true)
        .await
        .expect("the document")
        .credential
        .expect("a token");
    let identity = pq_envelope::IdentityKeypair::generate()
        .expect("node identity")
        .public();
    service
        .enroll(node.id(), &token, "csr", &identity)
        .await
        .expect("enrolled");
    assert!(service.identity(node.id()).await.expect("lookup").is_some());

    service.rotate_credential(node.id()).await.expect("rotated");
    assert!(service.identity(node.id()).await.expect("lookup").is_none());

    let rotated = service
        .configuration(node.id(), true)
        .await
        .expect("the document")
        .credential
        .expect("a token");
    service
        .enroll(node.id(), &rotated, "csr", &identity)
        .await
        .expect("re-enrolled with the rotated token");
    assert!(service.identity(node.id()).await.expect("lookup").is_some());
    service.remove(context(), node.id()).await.expect("deleted");
    assert!(service.identity(node.id()).await.expect("lookup").is_none());
}

#[tokio::test]
async fn sealed_bootstrap_enrollment_returns_a_panel_signed_binding() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _) = service_with(
        clock,
        Arc::new(FakeNodeGateway::answering_for(NodeId::new())),
        Arc::new(FakeNodeCertificateAuthority::new()),
    );
    let node = service
        .register(context(), new_node("node-a"))
        .await
        .expect("registers")
        .node;
    let token = service
        .configuration(node.id(), true)
        .await
        .expect("the document")
        .credential
        .expect("a token");
    let panel_identity = service
        .configuration(node.id(), false)
        .await
        .expect("the document")
        .panel_identity;
    let node_identity = pq_envelope::IdentityKeypair::generate().expect("node identity");
    let request = serde_json::json!({
        "token": format!("{}.{token}", node.id()),
        "csr_pem": "-----BEGIN CERTIFICATE REQUEST-----\nfake\n-----END CERTIFICATE REQUEST-----",
        "identity": node_identity.public(),
    });
    let sealed = pq_envelope::seal_bootstrap(
        panel_identity.kem(),
        "enroll-request",
        &serde_json::to_vec(&request).expect("request json"),
    )
    .expect("sealed request");

    let response = service
        .enroll_bootstrap(node.id(), &sealed)
        .await
        .expect("sealed response");
    let plaintext = pq_envelope::open_bootstrap(node_identity.kem(), "enroll-response", &response)
        .expect("opened response");
    let response: serde_json::Value = serde_json::from_slice(&plaintext).expect("response json");
    assert!(
        response["certificate_pem"]
            .as_str()
            .expect("certificate")
            .contains("node-a")
    );
    let binding: pq_envelope::NodeBinding =
        serde_json::from_value(response["binding"].clone()).expect("binding");
    pq_envelope::verify_node_binding(&panel_identity, &binding).expect("binding verifies");
    assert_eq!(binding.node_id, node.id().to_string());
    assert_eq!(binding.identity, node_identity.public());
    assert_eq!(
        service
            .identity(node.id())
            .await
            .expect("lookup")
            .expect("bound")
            .identity(),
        &node_identity.public()
    );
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

#[tokio::test]
async fn a_heartbeat_records_the_status_snapshot_inventory_and_instances() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, gateway, node) = service_with_node_at("node-a", clock).await;
    gateway.set_status_snapshot(StatusSnapshot {
        readings: SnapshotReadings {
            cpu_percent: 25.0,
            memory_used_mb: 600,
            memory_total_mb: 8_192,
            disk_used_gb: 30,
            disk_total_gb: 200,
            rx_bytes: 111,
            tx_bytes: 222,
        },
        instances: vec![ReportedInstance {
            provider_id: "leaf-1".to_owned(),
            kind: "container".to_owned(),
            state: InstanceState::Running,
            uptime_seconds: 3_600,
            rx_bytes: 10,
            tx_bytes: 20,
        }],
        pools: vec![PoolSnapshot {
            name: "fast".to_owned(),
            driver: "zfs".to_owned(),
            source: Some("tank/leaf".to_owned()),
            total_bytes: Some(1_000),
            used_bytes: Some(400),
            free_bytes: Some(600),
            configuration: std::collections::BTreeMap::new(),
        }],
        locations: vec![LocationSnapshot {
            name: "data".to_owned(),
            kind: StorageLocationKind::Directory,
            path: Some("/data".to_owned()),
            source: None,
            purpose: StorageLocationPurpose::GameData,
            pool_driver: None,
            total_bytes: Some(500),
            used_bytes: Some(100),
            free_bytes: Some(400),
        }],
        firewall: domain_nodes::FirewallStatus::default(),
    });

    let reported = service.heartbeat(node.id()).await.expect("the node exists");

    assert_eq!(reported.readings().load_centi, 2_500);
    assert_eq!(reported.readings().memory_used_mb, 600);
    assert_eq!(reported.readings().disk_used_gb, 30);
    assert_eq!(reported.readings().rx_bytes, 111);
    assert_eq!(reported.readings().tx_bytes, 222);
    assert_eq!(reported.readings().storage_pools[0].name, "fast");
    assert_eq!(reported.pool_inventory().len(), 1);
    assert_eq!(reported.pool_inventory()[0].driver, "zfs");
    assert_eq!(reported.pool_inventory()[0].free_bytes, Some(600));
    assert_eq!(reported.location_inventory().len(), 1);
    assert_eq!(reported.location_inventory()[0].name, "data");
    assert_eq!(reported.location_inventory()[0].used_bytes, Some(100));
    assert_eq!(reported.reported_instances().len(), 1);
    assert_eq!(reported.reported_instances()[0].uptime_seconds, 3_600);
    assert_eq!(reported.reported_instances()[0].rx_bytes, 10);
    assert_eq!(reported.reported_instances()[0].tx_bytes, 20);
}

#[tokio::test]
async fn a_starting_instance_is_recorded_with_its_reported_state() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, gateway, node) = service_with_node_at("node-a", clock).await;
    gateway.set_status_snapshot(StatusSnapshot {
        instances: vec![ReportedInstance {
            provider_id: "leaf-1".to_owned(),
            kind: "vm".to_owned(),
            state: InstanceState::Starting,
            uptime_seconds: 0,
            rx_bytes: 0,
            tx_bytes: 0,
        }],
        ..StatusSnapshot::default()
    });

    let reported = service.heartbeat(node.id()).await.expect("the node exists");

    assert_eq!(reported.reported_instances().len(), 1);
    assert_eq!(
        reported.reported_instances()[0].state,
        InstanceState::Starting
    );
}

#[tokio::test]
async fn an_instance_the_panel_does_not_own_is_recorded_as_unmanaged() {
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
    let mut owned = server_on(node.id());
    owned.set_provider_id(Some("leaf-1".to_owned()));
    servers.create(&owned).await.expect("stored");
    let gateway = Arc::new(FakeNodeGateway::answering_for(node.id()));
    gateway.set_status_snapshot(StatusSnapshot {
        instances: vec![
            ReportedInstance {
                provider_id: "leaf-1".to_owned(),
                kind: "container".to_owned(),
                state: InstanceState::Running,
                uptime_seconds: 100,
                rx_bytes: 1,
                tx_bytes: 2,
            },
            ReportedInstance {
                provider_id: "leaf-2".to_owned(),
                kind: "container".to_owned(),
                state: InstanceState::Stopped,
                uptime_seconds: 0,
                rx_bytes: 3,
                tx_bytes: 4,
            },
        ],
        ..StatusSnapshot::default()
    });
    let service = NodeService::new(
        nodes,
        servers,
        gateway,
        clock,
        deployment_ports(),
        audit_sink(),
    )
    .with_identities(identities());

    let reported = service.heartbeat(node.id()).await.expect("the node exists");

    let instances = reported.reported_instances();
    assert_eq!(instances.len(), 2);
    let unmanaged = instances
        .iter()
        .find(|instance| instance.provider_id == "leaf-2")
        .expect("the unmanaged instance is reported");
    assert_eq!(unmanaged.state, InstanceState::Stopped);
    assert_eq!(unmanaged.rx_bytes, 3);
    assert_eq!(unmanaged.tx_bytes, 4);
}

#[tokio::test]
async fn a_silent_node_goes_offline_when_the_status_read_fails() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, gateway, node) = service_with_node_at("node-a", clock).await;
    service.heartbeat(node.id()).await.expect("the node exists");
    gateway.set_unreachable("connection refused");

    let reported = service.heartbeat(node.id()).await.expect("the node exists");

    assert_eq!(reported.status(), NodeStatus::Offline);
}

#[tokio::test]
async fn node_creation_stores_configuration_without_pushing_before_enrollment() {
    use domain_nodes::{
        DataEndpoint, DataTlsMode, IncusConfig, IncusNetworkConfig, IncusProfileConfig,
        RelayPolicy, StorageLocation,
    };

    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let nodes = Arc::new(InMemoryNodeRepository::default());
    let servers = Arc::new(InMemoryServerRepository::default());
    let gateway = Arc::new(FakeNodeGateway::answering_for(NodeId::new()));
    gateway.answer_for_every_node();
    let service = NodeService::new(
        nodes,
        servers,
        gateway.clone(),
        clock,
        deployment_ports(),
        audit_sink(),
    )
    .with_identities(identities());
    let mut new = new_node("node-a");
    new.base_directory = Some("/srv/leaf".to_owned());
    new.allowed_storage_parents = Some(vec!["/data".to_owned()]);
    new.storage_locations = Some(vec![StorageLocation {
        name: "data".to_owned(),
        kind: StorageLocationKind::Directory,
        path: Some("/data/servers".to_owned()),
        source: None,
        purpose: StorageLocationPurpose::GameData,
        pool_driver: None,
    }]);
    new.data_endpoint = Some(DataEndpoint {
        public_base_url: "https://node-a.example.com".to_owned(),
        console_url: Some("https://console-node-a.example.com".to_owned()),
        files_url: None,
        listen_address: "0.0.0.0:7172".to_owned(),
        tls: DataTlsMode::Certificate {
            certificate_path: "/etc/leaf/data.pem".to_owned(),
            key_path: "/etc/leaf/data-key.pem".to_owned(),
        },
        relay_policy: RelayPolicy::Always,
    });
    new.incus = Some(IncusConfig {
        pools: Vec::new(),
        networks: vec![IncusNetworkConfig {
            name: "leaf-net".to_owned(),
            configuration: std::collections::BTreeMap::from([(
                "ipv4.nat".to_owned(),
                "false".to_owned(),
            )]),
        }],
        profiles: vec![IncusProfileConfig {
            name: "leaf".to_owned(),
            config: std::collections::BTreeMap::new(),
            devices: std::collections::BTreeMap::new(),
        }],
    });

    let outcome = service.register(context(), new).await.expect("registers");

    assert!(outcome.push_error.is_none());
    assert!(
        gateway.pushed_configs().is_empty(),
        "registration must not push configuration"
    );
    assert_eq!(outcome.node.data_roots().volumes, "/srv/leaf/volumes");
    assert_eq!(outcome.node.data_roots().backups, "/srv/leaf/backups");
    assert_eq!(
        outcome.node.data_endpoint().public_base_url,
        "https://node-a.example.com"
    );
    assert_eq!(
        outcome.node.data_endpoint().console_url.as_deref(),
        Some("https://console-node-a.example.com")
    );
    assert_eq!(outcome.node.allowed_storage_parents(), ["/data"]);
    assert_eq!(outcome.node.storage_locations()[0].name, "data");
    assert_eq!(outcome.node.incus().networks[0].name, "leaf-net");
    assert_eq!(outcome.node.incus().profiles[0].name, "leaf");
}

#[tokio::test]
async fn node_creation_does_not_report_a_push_failure_before_enrollment() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, nodes) = service_with(
        clock,
        Arc::new(FakeNodeGateway::refusing(
            NodeId::new(),
            "agent unreachable",
        )),
        Arc::new(FakeNodeCertificateAuthority::new()),
    );
    let mut new = new_node("node-a");
    new.base_directory = Some("/srv/leaf".to_owned());

    let outcome = service
        .register(context(), new)
        .await
        .expect("the node is saved");

    assert!(outcome.push_error.is_none());
    let saved = nodes
        .find_by_id(outcome.node.id())
        .await
        .expect("lookup")
        .expect("the node is present");
    assert_eq!(saved.base_directory(), "/srv/leaf");
}

#[tokio::test]
async fn node_update_pushes_the_desired_configuration() {
    use domain_nodes::{
        DataEndpoint, DataTlsMode, IncusConfig, IncusNetworkConfig, RelayPolicy, StorageLocation,
    };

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
                allowed_storage_parents: Some(vec!["/data".to_owned()]),
                storage_locations: Some(vec![StorageLocation {
                    name: "data".to_owned(),
                    kind: StorageLocationKind::Directory,
                    path: Some("/data/servers".to_owned()),
                    source: None,
                    purpose: StorageLocationPurpose::GameData,
                    pool_driver: None,
                }]),
                data_endpoint: Some(DataEndpoint {
                    public_base_url: "https://node-a.example.com".to_owned(),
                    console_url: None,
                    files_url: None,
                    listen_address: "127.0.0.1:7172".to_owned(),
                    tls: DataTlsMode::External,
                    relay_policy: RelayPolicy::Fallback,
                }),
                incus: Some(IncusConfig {
                    pools: Vec::new(),
                    networks: vec![IncusNetworkConfig {
                        name: "leaf-net".to_owned(),
                        configuration: std::collections::BTreeMap::new(),
                    }],
                    profiles: Vec::new(),
                }),
                ..NodeChanges::default()
            },
        )
        .await
        .expect("updates");

    assert!(outcome.push_error.is_none());
    let pushed = gateway.pushed_configs();
    assert_eq!(pushed.len(), 1);
    assert_eq!(pushed[0].allowed_storage_parents, ["/data"]);
    assert_eq!(pushed[0].storage_locations[0].name, "data");
    assert_eq!(
        pushed[0].data_endpoint.public_base_url,
        "https://node-a.example.com"
    );
    assert_eq!(pushed[0].incus.networks[0].name, "leaf-net");
}

fn node_with_parent(id: NodeId) -> Node {
    let mut node = node_with_base_directory(id);
    node.set_allowed_storage_parents(vec!["/data".to_owned()])
        .expect("valid parents");
    node
}

fn data_location() -> domain_nodes::StorageLocation {
    domain_nodes::StorageLocation {
        name: "data".to_owned(),
        kind: StorageLocationKind::Directory,
        path: Some("/data/servers".to_owned()),
        source: None,
        purpose: StorageLocationPurpose::GameData,
        pool_driver: None,
    }
}

#[tokio::test]
async fn locations_are_added_updated_removed_and_pushed() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let node_id = NodeId::new();
    let gateway = Arc::new(FakeNodeGateway::answering_for(node_id));
    let (service, nodes) = service_with(
        clock,
        gateway.clone(),
        Arc::new(FakeNodeCertificateAuthority::new()),
    );
    nodes
        .create(&node_with_parent(node_id))
        .await
        .expect("stored");

    let added = service
        .add_location(context(), node_id, data_location())
        .await
        .expect("the location is added");
    assert!(added.push_error.is_none());
    assert_eq!(service.locations(node_id).await.expect("lists").len(), 1);
    assert_eq!(
        gateway
            .pushed_configs()
            .last()
            .expect("pushed")
            .storage_locations[0]
            .name,
        "data"
    );

    let mut replacement = data_location();
    replacement.purpose = StorageLocationPurpose::Archives;
    let updated = service
        .update_location(context(), node_id, "data", replacement)
        .await
        .expect("the location is updated");
    assert!(updated.push_error.is_none());
    assert_eq!(
        service.locations(node_id).await.expect("lists")[0].purpose,
        StorageLocationPurpose::Archives
    );

    let removed = service
        .remove_location(context(), node_id, "data")
        .await
        .expect("the location is removed");
    assert!(removed.push_error.is_none());
    assert_eq!(service.locations(node_id).await.expect("lists").len(), 0);
    assert_eq!(
        gateway
            .pushed_configs()
            .last()
            .expect("pushed")
            .storage_locations
            .len(),
        0
    );
}

#[tokio::test]
async fn a_location_outside_every_parent_is_rejected() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let node_id = NodeId::new();
    let (service, nodes) = service_with(
        clock,
        Arc::new(FakeNodeGateway::answering_for(node_id)),
        Arc::new(FakeNodeCertificateAuthority::new()),
    );
    nodes
        .create(&node_with_parent(node_id))
        .await
        .expect("stored");
    let mut outside = data_location();
    outside.path = Some("/etc/leaf".to_owned());

    let error = service
        .add_location(context(), node_id, outside)
        .await
        .expect_err("outside every allowed parent");

    assert!(
        matches!(error, DomainError::Validation { field, .. } if field == "path"),
        "{error}"
    );
    assert_eq!(service.locations(node_id).await.expect("lists").len(), 0);
}

#[tokio::test]
async fn a_taken_location_name_is_a_conflict() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let node_id = NodeId::new();
    let (service, nodes) = service_with(
        clock,
        Arc::new(FakeNodeGateway::answering_for(node_id)),
        Arc::new(FakeNodeCertificateAuthority::new()),
    );
    nodes
        .create(&node_with_parent(node_id))
        .await
        .expect("stored");
    service
        .add_location(context(), node_id, data_location())
        .await
        .expect("the first location is added");

    let error = service
        .add_location(context(), node_id, data_location())
        .await
        .expect_err("the name is taken");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

#[tokio::test]
async fn node_relay_policy_choices_are_stored_and_pushed() {
    use domain_nodes::{DataEndpoint, DataTlsMode, RelayPolicy};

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

    for policy in [
        RelayPolicy::Fallback,
        RelayPolicy::Always,
        RelayPolicy::Never,
    ] {
        let endpoint = DataEndpoint {
            public_base_url: "https://node-a.example.com".to_owned(),
            console_url: None,
            files_url: None,
            listen_address: "127.0.0.1:7172".to_owned(),
            tls: DataTlsMode::External,
            relay_policy: policy,
        };
        let outcome = service
            .update(
                context(),
                node_id,
                NodeChanges {
                    data_endpoint: Some(endpoint),
                    ..NodeChanges::default()
                },
            )
            .await
            .expect("updates");

        assert_eq!(outcome.node.data_endpoint().relay_policy, policy);
        let stored = nodes
            .find_by_id(node_id)
            .await
            .expect("lookup")
            .expect("present");
        assert_eq!(stored.data_endpoint().relay_policy, policy);
        let pushed = gateway.pushed_configs();
        assert_eq!(
            pushed.last().expect("pushed").data_endpoint.relay_policy,
            policy
        );
    }
}
