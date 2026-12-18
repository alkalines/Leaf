//! The node use cases: administration and liveness, over fakes.

use std::sync::Arc;

use app_nodes::{LIVENESS_WINDOW_SECONDS, NewNode, NodeChanges, NodeService};
use domain_nodes::fakes::{FakeNodeGateway, InMemoryNodeRepository};
use domain_nodes::{Node, NodeRepository, NodeScheme, NodeStatus};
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

    let registered = service.register(new).await.expect("registers");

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
        .register(bad)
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
        .register(new_node("node-a"))
        .await
        .expect("registers");

    let updated = service
        .update(
            node.id(),
            NodeChanges {
                behind_proxy: Some(true),
                daemon_connect_port: Some(9443),
                ..NodeChanges::default()
            },
        )
        .await
        .expect("updates");

    assert_eq!(updated.daemon_connect_port(), 9443);
    assert_eq!(updated.daemon_listen_port(), 9443);

    let error = service
        .update(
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
    service.register(public_tagged).await.expect("registers");
    let mut public_other = new_node("node-b");
    public_other.tags = vec!["eu".to_owned()];
    service.register(public_other).await.expect("registers");
    let mut private_tagged = new_node("node-c");
    private_tagged.public = Some(false);
    private_tagged.tags = vec!["eu".to_owned(), "web".to_owned()];
    service.register(private_tagged).await.expect("registers");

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

#[allow(dead_code)]
fn fixed(clock: &Arc<ManualClock>) -> FixedClock {
    FixedClock::new(clock.now())
}
