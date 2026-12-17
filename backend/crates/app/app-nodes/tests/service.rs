//! The node use cases: administration and liveness, over fakes.

use std::sync::Arc;

use app_nodes::{LIVENESS_WINDOW_SECONDS, NewNode, NodeChanges, NodeService};
use domain_nodes::fakes::{FakeNodeGateway, InMemoryNodeRepository};
use domain_nodes::{NodeRepository, NodeStatus};
use domain_servers::fakes::InMemoryServerRepository;
use domain_servers::{Server, ServerKind, ServerRepository, ServerSpec};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::fakes::FixedClock;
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

    let service = NodeService::new(nodes.clone(), servers.clone(), gateway, clock);

    (service, nodes, servers)
}

fn new_node(name: &str) -> NewNode {
    NewNode {
        name: name.to_owned(),
        hostname: "10.0.0.5".to_owned(),
        port: 7171,
        location: "rack-a".to_owned(),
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
        .register(new_node("node-a"))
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
        .register(new_node("node-a"))
        .await
        .expect("registers");

    let error = service
        .register(new_node("node-a"))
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

    let error = service.register(bad).await.expect_err("blank hostname");

    assert!(matches!(error, DomainError::Validation { .. }), "{error}");
}

#[tokio::test]
async fn updating_a_node_changes_only_what_was_given() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _, _) = node_service(clock);
    let node = service
        .register(new_node("node-a"))
        .await
        .expect("registers");

    let updated = service
        .update(
            node.id(),
            NodeChanges {
                name: Some("node-renamed".to_owned()),
                location: Some("rack-b".to_owned()),
                ..NodeChanges::default()
            },
        )
        .await
        .expect("updates");

    assert_eq!(updated.name(), "node-renamed");
    assert_eq!(updated.location(), "rack-b");
    assert_eq!(updated.hostname(), "10.0.0.5");
    assert_eq!(updated.port(), 7171);
}

#[tokio::test]
async fn removing_a_node_that_hosts_a_server_is_a_conflict() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _, servers) = node_service(clock);
    let node = service
        .register(new_node("node-a"))
        .await
        .expect("registers");
    servers
        .create(&server_on(node.id()))
        .await
        .expect("the server is stored");

    let error = service
        .remove(node.id())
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
        .register(new_node("node-a"))
        .await
        .expect("registers");

    service.remove(node.id()).await.expect("the node is empty");

    assert!(
        service.list().await.expect("lists").is_empty(),
        "the node is gone"
    );
}

#[tokio::test]
async fn a_heartbeat_refreshes_the_stamp_and_brings_the_node_online() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _, _) = node_service(clock.clone());
    let node = service
        .register(new_node("node-a"))
        .await
        .expect("registers");

    let reported = service.heartbeat(node.id()).await.expect("the node exists");

    assert_eq!(reported.status(), NodeStatus::Online);
    assert_eq!(reported.last_seen(), Some(clock.now()));

    clock.advance(30);
    let again = service.heartbeat(node.id()).await.expect("the node exists");
    assert_eq!(again.last_seen(), Some(clock.now()));
}

#[tokio::test]
async fn a_silent_node_reads_offline() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _, _) = node_service(clock.clone());
    let node = service
        .register(new_node("node-a"))
        .await
        .expect("registers");
    service.heartbeat(node.id()).await.expect("the node exists");

    clock.advance(LIVENESS_WINDOW_SECONDS + 1);
    let stale = service.get(node.id()).await.expect("the node exists");

    assert_eq!(stale.status(), NodeStatus::Offline);
}

#[tokio::test]
async fn a_heartbeat_inside_the_window_keeps_the_node_online() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _, _) = node_service(clock.clone());
    let node = service
        .register(new_node("node-a"))
        .await
        .expect("registers");
    service.heartbeat(node.id()).await.expect("the node exists");

    clock.advance(LIVENESS_WINDOW_SECONDS);
    let fresh = service.get(node.id()).await.expect("the node exists");

    assert_eq!(fresh.status(), NodeStatus::Online);
}

#[tokio::test]
async fn maintenance_survives_a_heartbeat() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _, _) = node_service(clock);
    let node = service
        .register(new_node("node-a"))
        .await
        .expect("registers");
    service
        .update(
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
    assert!(
        !service
            .is_available(node.id())
            .await
            .expect("the node exists")
    );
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
    );
    let node = service_for_registration
        .register(new_node("node-a"))
        .await
        .expect("registers");

    let gateway = Arc::new(FakeNodeGateway::answering_for(node.id()));
    let service = NodeService::new(nodes, servers, gateway, clock);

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
        service.remove(unknown).await.expect_err("unknown"),
        DomainError::NotFound { .. }
    ));
    assert!(matches!(
        service.heartbeat(unknown).await.expect_err("unknown"),
        DomainError::NotFound { .. }
    ));
}

#[tokio::test]
async fn a_fresh_node_never_reported_stays_offline() {
    let clock = ManualClock::at("2026-12-15T10:00:00Z");
    let (service, _, _) = node_service(clock);
    let node = service
        .register(new_node("node-a"))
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
        .register(new_node("node-a"))
        .await
        .expect("registers");

    let stored = nodes
        .find_by_id(registered.id())
        .await
        .expect("the lookup works")
        .expect("the node exists");

    assert_eq!(stored, registered);
}

#[allow(dead_code)]
fn fixed(clock: &Arc<ManualClock>) -> FixedClock {
    FixedClock::new(clock.now())
}
