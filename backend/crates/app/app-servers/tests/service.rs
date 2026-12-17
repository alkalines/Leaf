//! Server use cases: authorization, the live-node rule, and the worker handlers.

use std::sync::Arc;

use app_servers::{Actor, NewServer, ProvisioningService, ServerService};
use domain_nodes::fakes::{FakeNodeGateway, InMemoryNodeRepository};
use domain_nodes::{Node, NodeRepository, NodeStatus};
use domain_organizations::MemberRole;
use domain_servers::fakes::{FakeJobQueue, InMemoryServerRepository};
use domain_servers::job::Job;
use domain_servers::{
    PowerAction, PowerActionStatus, Server, ServerKind, ServerOwner, ServerRepository, ServerSpec,
    ServerStatus,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, OrganizationId, ServerId, UserId};

fn spec() -> ServerSpec {
    ServerSpec::builder()
        .cores(2)
        .memory_mb(1024)
        .disk_gb(10)
        .image("images:alpine/3.22")
        .build()
        .expect("a valid spec")
}

fn online_node(status: NodeStatus) -> Node {
    let mut node = Node::new(
        NodeId::new(),
        "node-a".to_owned(),
        "10.0.0.5".to_owned(),
        7171,
        "rack-a".to_owned(),
        NodeStatus::Offline,
    )
    .expect("a valid node");
    node.set_status(status);

    node
}

/// A running server with a provider id, as provisioning leaves it.
fn provisioned(owner: UserId, node: NodeId) -> Server {
    let mut server = Server::new(
        ServerId::new(),
        ServerOwner::User(owner),
        node,
        "mine".to_owned(),
        ServerKind::Container,
        spec(),
    )
    .expect("a valid server");
    server.set_provider_id(Some("fake-container".to_owned()));
    server.mark_running().expect("a provisioning server runs");

    server
}

struct Fixture {
    service: ServerService,
    provisioning: ProvisioningService,
    servers: Arc<InMemoryServerRepository>,
    nodes: Arc<InMemoryNodeRepository>,
    jobs: Arc<FakeJobQueue>,
    gateway: Arc<FakeNodeGateway>,
}

async fn fixture(node_status: NodeStatus) -> Fixture {
    let nodes = Arc::new(InMemoryNodeRepository::default());
    let servers = Arc::new(InMemoryServerRepository::default());
    let jobs = Arc::new(FakeJobQueue::default());
    let node = online_node(node_status);
    nodes.create(&node).await.expect("the node is stored");

    let gateway = Arc::new(FakeNodeGateway::answering_for(node.id()));

    let service = ServerService::new(
        servers.clone(),
        nodes.clone(),
        jobs.clone(),
        gateway.clone(),
    );
    let provisioning = ProvisioningService::new(servers.clone(), gateway.clone());

    Fixture {
        service,
        provisioning,
        servers,
        nodes,
        jobs,
        gateway,
    }
}

fn owner() -> Actor {
    Actor {
        user_id: UserId::new(),
        is_admin: false,
        organizations: Vec::new(),
        allowed_nodes: None,
    }
}

fn new_server(node: NodeId) -> NewServer {
    NewServer {
        node_id: node,
        name: "mine".to_owned(),
        kind: ServerKind::Container,
        spec: spec(),
    }
}

fn provisioned_owner(owner: ServerOwner, node: NodeId) -> Server {
    let mut server = Server::new(
        ServerId::new(),
        owner,
        node,
        "shared".to_owned(),
        ServerKind::Container,
        spec(),
    )
    .expect("a valid server");
    server.set_provider_id(Some("fake-container".to_owned()));
    server.mark_running().expect("a provisioning server runs");

    server
}

fn member_of(user_id: UserId, organization: OrganizationId, role: MemberRole) -> Actor {
    Actor {
        user_id,
        is_admin: false,
        organizations: vec![(organization, role)],
        allowed_nodes: None,
    }
}

#[tokio::test]
async fn the_owner_reads_their_server() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let server = provisioned(actor.user_id, node);
    fixture.servers.create(&server).await.expect("stored");

    let read = fixture
        .service
        .get(actor, server.id())
        .await
        .expect("the owner sees it");

    assert_eq!(read.id(), server.id());
}

#[tokio::test]
async fn a_stranger_gets_not_found_rather_than_forbidden() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let server = provisioned(UserId::new(), node);
    fixture.servers.create(&server).await.expect("stored");

    let error = fixture
        .service
        .get(owner(), server.id())
        .await
        .expect_err("a stranger may not see it");

    assert!(matches!(error, DomainError::NotFound { .. }), "{error}");
}

#[tokio::test]
async fn an_administrator_sees_anybodys_server() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let server = provisioned(UserId::new(), node);
    fixture.servers.create(&server).await.expect("stored");

    let admin = Actor {
        user_id: UserId::new(),
        is_admin: true,
        organizations: Vec::new(),
        allowed_nodes: None,
    };

    fixture
        .service
        .get(admin, server.id())
        .await
        .expect("an administrator sees it");
}

#[tokio::test]
async fn listing_shows_only_what_the_actor_may_see() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let actor = owner();

    let mine = provisioned(actor.user_id, node);
    let theirs = provisioned(UserId::new(), node);
    fixture.servers.create(&mine).await.expect("stored");
    fixture.servers.create(&theirs).await.expect("stored");

    let listed = fixture.service.list(actor).await.expect("lists");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id(), mine.id());

    let admin = Actor {
        user_id: UserId::new(),
        is_admin: true,
        organizations: Vec::new(),
        allowed_nodes: None,
    };
    assert_eq!(fixture.service.list(admin).await.expect("lists").len(), 2);
}

#[tokio::test]
async fn creating_on_an_online_node_enqueues_provisioning() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let actor = owner();

    let created = fixture
        .service
        .create(actor.clone(), new_server(node))
        .await
        .expect("the node is online");

    assert_eq!(created.status(), ServerStatus::Provisioning);
    assert_eq!(created.owner(), ServerOwner::User(actor.user_id));

    let jobs = fixture.jobs.enqueued();
    assert_eq!(jobs.len(), 1);
    assert!(matches!(jobs[0], Job::Provision { .. }), "{:?}", jobs[0]);
}

#[tokio::test]
async fn creating_on_an_offline_node_is_a_conflict() {
    let fixture = fixture(NodeStatus::Offline).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();

    let error = fixture
        .service
        .create(owner(), new_server(node))
        .await
        .expect_err("the node is offline");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
    assert!(fixture.jobs.enqueued().is_empty(), "nothing was enqueued");
}

#[tokio::test]
async fn creating_on_an_unknown_node_is_not_found() {
    let fixture = fixture(NodeStatus::Online).await;

    let error = fixture
        .service
        .create(owner(), new_server(NodeId::new()))
        .await
        .expect_err("no such node");

    assert!(matches!(error, DomainError::NotFound { .. }), "{error}");
}

#[tokio::test]
async fn a_blank_server_name_is_rejected() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let mut request = new_server(node);
    request.name = "  ".to_owned();

    let error = fixture
        .service
        .create(owner(), request)
        .await
        .expect_err("a blank name");

    assert!(matches!(error, DomainError::Validation { .. }), "{error}");
}

#[tokio::test]
async fn provisioning_drives_a_server_to_running() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let created = fixture
        .service
        .create(owner(), new_server(node))
        .await
        .expect("created");

    fixture
        .provisioning
        .run(Job::Provision {
            server: created.clone(),
        })
        .await
        .expect("the handler runs");

    let stored = fixture
        .servers
        .find_by_id(created.id())
        .await
        .expect("the lookup works")
        .expect("the server exists");

    assert_eq!(stored.status(), ServerStatus::Running);
    assert_eq!(stored.provider_id(), Some("fake-container"));
    assert!(
        fixture
            .gateway
            .calls()
            .iter()
            .any(|call| call == "create:container")
    );
}

#[tokio::test]
async fn a_failed_provisioning_records_the_reason() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let created = fixture
        .service
        .create(owner(), new_server(node))
        .await
        .expect("created");

    let gateway = Arc::new(FakeNodeGateway::refusing(node, "the image is gone"));
    let provisioning = ProvisioningService::new(fixture.servers.clone(), gateway);

    provisioning
        .run(Job::Provision {
            server: created.clone(),
        })
        .await
        .expect("the handler records the failure");

    let stored = fixture
        .servers
        .find_by_id(created.id())
        .await
        .expect("the lookup works")
        .expect("the server exists");

    assert_eq!(stored.status(), ServerStatus::Error);
    assert!(
        stored
            .error_reason()
            .is_some_and(|reason| reason.contains("image")),
        "{:?}",
        stored.error_reason()
    );
}

#[tokio::test]
async fn provisioning_is_idempotent() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let created = fixture
        .service
        .create(owner(), new_server(node))
        .await
        .expect("created");

    let job = Job::Provision {
        server: created.clone(),
    };
    fixture
        .provisioning
        .run(job.clone())
        .await
        .expect("first run");
    fixture.provisioning.run(job).await.expect("second run");

    let created_calls = fixture
        .gateway
        .calls()
        .iter()
        .filter(|call| call.starts_with("create:"))
        .count();

    assert_eq!(
        created_calls, 1,
        "the retry did not create a second instance"
    );
}

#[tokio::test]
async fn deleting_calls_the_node_and_removes_the_record() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let actor = owner();
    let server = provisioned(actor.user_id, node);
    fixture.servers.create(&server).await.expect("stored");

    fixture
        .service
        .delete(actor, server.id())
        .await
        .expect("deletion is accepted");
    fixture
        .provisioning
        .run(Job::Delete {
            server_id: server.id(),
        })
        .await
        .expect("the handler runs");

    assert!(
        fixture
            .servers
            .find_by_id(server.id())
            .await
            .expect("the lookup works")
            .is_none()
    );
    assert!(
        fixture
            .gateway
            .calls()
            .iter()
            .any(|call| call == "delete:fake-container")
    );
}

#[tokio::test]
async fn a_failed_deletion_leaves_the_server_in_error() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let actor = owner();
    let server = provisioned(actor.user_id, node);
    fixture.servers.create(&server).await.expect("stored");
    fixture
        .service
        .delete(actor, server.id())
        .await
        .expect("deletion is accepted");

    let gateway = Arc::new(FakeNodeGateway::refusing(node, "the node is gone"));
    let provisioning = ProvisioningService::new(fixture.servers.clone(), gateway);
    provisioning
        .run(Job::Delete {
            server_id: server.id(),
        })
        .await
        .expect("the handler records the failure");

    let stored = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("the lookup works")
        .expect("the server is still there");

    assert_eq!(stored.status(), ServerStatus::Error);
    assert!(stored.error_reason().is_some());
}

#[tokio::test]
async fn stopping_and_starting_a_server_follows_the_node() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let actor = owner();
    let server = provisioned(actor.user_id, node);
    fixture.servers.create(&server).await.expect("stored");

    fixture
        .service
        .power(actor.clone(), server.id(), PowerAction::Stop)
        .await
        .expect("a running server stops");
    fixture
        .provisioning
        .run(Job::Power {
            server_id: server.id(),
            action: PowerAction::Stop,
        })
        .await
        .expect("the handler runs");

    let stopped = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("the lookup works")
        .expect("the server exists");
    assert_eq!(stopped.status(), ServerStatus::Stopped);

    fixture
        .service
        .power(actor.clone(), server.id(), PowerAction::Start)
        .await
        .expect("a stopped server starts");
    fixture
        .provisioning
        .run(Job::Power {
            server_id: server.id(),
            action: PowerAction::Start,
        })
        .await
        .expect("the handler runs");

    let running = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("the lookup works")
        .expect("the server exists");
    assert_eq!(running.status(), ServerStatus::Running);

    let history = fixture
        .service
        .power_history(actor, server.id())
        .await
        .expect("the owner reads the history");
    assert_eq!(history.len(), 2);
    assert!(
        history
            .iter()
            .all(|record| record.status() == PowerActionStatus::Completed),
        "{history:?}"
    );
}

#[tokio::test]
async fn stopping_a_stopped_server_is_a_conflict() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let actor = owner();
    let server = provisioned(actor.user_id, node);
    fixture.servers.create(&server).await.expect("stored");
    fixture
        .service
        .power(actor.clone(), server.id(), PowerAction::Stop)
        .await
        .expect("stops");
    fixture
        .provisioning
        .run(Job::Power {
            server_id: server.id(),
            action: PowerAction::Stop,
        })
        .await
        .expect("the handler runs");

    let error = fixture
        .service
        .power(actor, server.id(), PowerAction::Stop)
        .await
        .expect_err("already stopped");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

#[tokio::test]
async fn a_failed_power_action_leaves_the_server_in_error() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let actor = owner();
    let server = provisioned(actor.user_id, node);
    fixture.servers.create(&server).await.expect("stored");
    fixture
        .service
        .power(actor, server.id(), PowerAction::Stop)
        .await
        .expect("accepted");

    let gateway = Arc::new(FakeNodeGateway::refusing(node, "no route to host"));
    let provisioning = ProvisioningService::new(fixture.servers.clone(), gateway);
    provisioning
        .run(Job::Power {
            server_id: server.id(),
            action: PowerAction::Stop,
        })
        .await
        .expect("the handler records the failure");

    let stored = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("the lookup works")
        .expect("the server exists");

    assert_eq!(stored.status(), ServerStatus::Error);
}

#[tokio::test]
async fn a_stranger_cannot_delete_or_power_a_server() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let server = provisioned(UserId::new(), node);
    fixture.servers.create(&server).await.expect("stored");
    let stranger = owner();

    assert!(matches!(
        fixture
            .service
            .delete(stranger.clone(), server.id())
            .await
            .expect_err("refused"),
        DomainError::NotFound { .. }
    ));
    assert!(matches!(
        fixture
            .service
            .power(stranger, server.id(), PowerAction::Stop)
            .await
            .expect_err("refused"),
        DomainError::NotFound { .. }
    ));
}

#[tokio::test]
async fn deleting_twice_is_a_conflict() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let actor = owner();
    let server = provisioned(actor.user_id, node);
    fixture.servers.create(&server).await.expect("stored");

    fixture
        .service
        .delete(actor.clone(), server.id())
        .await
        .expect("the first deletion is accepted");

    let error = fixture
        .service
        .delete(actor, server.id())
        .await
        .expect_err("already deleting");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

#[tokio::test]
async fn organization_members_see_org_servers_alongside_personal_ones() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let organization = OrganizationId::new();
    let user = UserId::new();
    let actor = member_of(user, organization, MemberRole::Member);

    let personal = provisioned(user, node);
    let shared = provisioned_owner(ServerOwner::Organization(organization), node);
    fixture.servers.create(&personal).await.expect("stored");
    fixture.servers.create(&shared).await.expect("stored");

    let listed = fixture.service.list(actor).await.expect("lists");

    assert_eq!(listed.len(), 2);
    assert!(listed.contains(&personal));
    assert!(listed.contains(&shared));
}

#[tokio::test]
async fn an_organization_outsider_gets_not_found() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let organization = OrganizationId::new();
    let shared = provisioned_owner(ServerOwner::Organization(organization), node);
    fixture.servers.create(&shared).await.expect("stored");

    let outsider = owner();
    let error = fixture
        .service
        .get(outsider, shared.id())
        .await
        .expect_err("a non-member may not see an organization server");

    assert!(matches!(error, DomainError::NotFound { .. }), "{error}");
}

#[tokio::test]
async fn the_owner_transfers_a_server_to_an_organization() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let organization = OrganizationId::new();
    let user = UserId::new();
    let actor = member_of(user, organization, MemberRole::Owner);
    let server = provisioned(user, node);
    fixture.servers.create(&server).await.expect("stored");

    let transferred = fixture
        .service
        .transfer(actor, server.id(), ServerOwner::Organization(organization))
        .await
        .expect("the owner hands the server to the organization");

    assert_eq!(transferred.owner(), ServerOwner::Organization(organization));
    let stored = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup works")
        .expect("the server is present");
    assert_eq!(stored.owner(), ServerOwner::Organization(organization));
}

#[tokio::test]
async fn a_plain_member_cannot_transfer_a_server_into_the_organization() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let organization = OrganizationId::new();
    let user = UserId::new();
    let actor = member_of(user, organization, MemberRole::Member);
    let server = provisioned(user, node);
    fixture.servers.create(&server).await.expect("stored");

    let error = fixture
        .service
        .transfer(actor, server.id(), ServerOwner::Organization(organization))
        .await
        .expect_err("a member may not transfer ownership");

    assert!(matches!(error, DomainError::Forbidden), "{error}");
}

#[tokio::test]
async fn an_administrator_lists_and_filters_every_server() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let organization = OrganizationId::new();
    let owner_id = UserId::new();
    let personal = provisioned(owner_id, node);
    let shared = provisioned_owner(ServerOwner::Organization(organization), node);
    fixture.servers.create(&personal).await.expect("stored");
    fixture.servers.create(&shared).await.expect("stored");
    let admin = Actor {
        user_id: UserId::new(),
        is_admin: true,
        organizations: Vec::new(),
        allowed_nodes: None,
    };

    let all = fixture
        .service
        .list_admin(admin.clone(), None, None)
        .await
        .expect("lists");
    assert_eq!(all.len(), 2);

    let by_owner = fixture
        .service
        .list_admin(admin.clone(), Some(owner_id), None)
        .await
        .expect("lists");
    assert_eq!(by_owner, vec![personal]);

    let by_org = fixture
        .service
        .list_admin(admin, None, Some(organization))
        .await
        .expect("lists");
    assert_eq!(by_org, vec![shared]);
}

#[tokio::test]
async fn a_node_restricted_user_sees_only_servers_on_their_nodes() {
    let fixture = fixture(NodeStatus::Online).await;
    let user = UserId::new();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let actor = Actor {
        user_id: user,
        is_admin: false,
        organizations: Vec::new(),
        allowed_nodes: Some(std::collections::BTreeSet::from([node])),
    };

    let mine = provisioned_owner(ServerOwner::User(user), node);
    fixture.servers.create(&mine).await.expect("stored");
    let other = provisioned_owner(ServerOwner::User(user), NodeId::new());
    fixture.servers.create(&other).await.expect("stored");

    let visible = fixture.service.list(actor).await.expect("lists");
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].id(), mine.id());
}
