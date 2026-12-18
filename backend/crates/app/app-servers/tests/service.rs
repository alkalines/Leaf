//! Server use cases: authorization, the live-node rule, and the worker handlers.

use std::sync::Arc;

use app_servers::{Actor, NewServer, ProvisioningService, ServerService};
use domain_audit::{AuditContext, AuditEvent, AuditOutcome, AuditQuery, AuditScope, SubjectType};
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

struct Fixture {
    service: ServerService,
    provisioning: ProvisioningService,
    servers: Arc<InMemoryServerRepository>,
    nodes: Arc<InMemoryNodeRepository>,
    jobs: Arc<FakeJobQueue>,
    gateway: Arc<FakeNodeGateway>,
    plans: Arc<domain_platform::ports::InMemoryVpsPlanRepository>,
    volumes: Arc<domain_storage::fakes::InMemoryVolumeRepository>,
    vpcs: Arc<domain_networking::fakes::InMemoryVpcRepository>,
    backups: Arc<domain_backups::fakes::InMemoryBackupRepository>,
    passthrough: Arc<domain_platform::ports::InMemoryPassthroughDeviceRepository>,
    audit: domain_audit::AuditContract,
}

async fn fixture(node_status: NodeStatus) -> Fixture {
    let nodes = Arc::new(InMemoryNodeRepository::default());
    let servers = Arc::new(InMemoryServerRepository::default());
    let jobs = Arc::new(FakeJobQueue::default());
    let plans = Arc::new(domain_platform::ports::InMemoryVpsPlanRepository::default());
    let volumes = Arc::new(domain_storage::fakes::InMemoryVolumeRepository::default());
    let vpcs = Arc::new(domain_networking::fakes::InMemoryVpcRepository::default());
    let passthrough =
        Arc::new(domain_platform::ports::InMemoryPassthroughDeviceRepository::default());
    let audit = domain_audit::fakes::in_memory_contract();
    let node = online_node(node_status);
    nodes.create(&node).await.expect("the node is stored");

    let gateway = Arc::new(FakeNodeGateway::answering_for(node.id()));

    let service = ServerService::new(
        servers.clone(),
        nodes.clone(),
        jobs.clone(),
        gateway.clone(),
        Arc::new(domain_servers::fakes::InMemoryConsoleSessionRepository::default()),
        Arc::new(leaf_kernel::fakes::ReverseCipher),
        Arc::new(domain_servers::addresses::FakeAddressAllocator::new()),
        plans.clone(),
        volumes.clone(),
        vpcs.clone(),
        passthrough.clone(),
        audit.sink.clone(),
    );
    let backups = Arc::new(domain_backups::fakes::InMemoryBackupRepository::default());
    let provisioning = ProvisioningService::new(
        servers.clone(),
        nodes.clone(),
        gateway.clone(),
        backups.clone(),
        Arc::new(domain_operations::fakes::InMemoryTaskRepository::default()),
        Arc::new(domain_platform::tools_ports::InMemoryApplicationStore::default()),
        Arc::new(leaf_kernel::clock::SystemClock),
        audit.sink.clone(),
    );

    Fixture {
        service,
        provisioning,
        servers,
        nodes,
        jobs,
        gateway,
        plans,
        volumes,
        vpcs,
        backups,
        passthrough,
        audit,
    }
}

async fn entries_for(fixture: &Fixture, event: AuditEvent) -> Vec<domain_audit::AuditEntry> {
    fixture
        .audit
        .repository
        .query(
            &AuditQuery {
                event: Some(event),
                ..AuditQuery::default()
            },
            &AuditScope::Global {
                allowed_nodes: None,
            },
        )
        .await
        .expect("the audit query succeeds")
        .into_entries()
}

fn owner() -> Actor {
    let user_id = UserId::new();
    Actor {
        user_id,
        is_admin: false,
        organizations: Vec::new(),
        allowed_nodes: None,
        audit: AuditContext::user(user_id),
    }
}

fn member_of(user_id: UserId, organization: OrganizationId, role: MemberRole) -> Actor {
    Actor {
        user_id,
        is_admin: false,
        organizations: vec![(organization, role)],
        allowed_nodes: None,
        audit: AuditContext::user(user_id),
    }
}

fn new_server(node: NodeId) -> NewServer {
    NewServer {
        node_id: node,
        name: "mine".to_owned(),
        kind: ServerKind::Container,
        spec: spec(),
        template_id: None,
        iso_id: None,
        plan_id: None,
        reinstall_limit: 0,
        bandwidth_gb: 0,
        ipv6: false,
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

    let admin = admin();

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

    let admin = admin();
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
    let provisioning = ProvisioningService::new(
        fixture.servers.clone(),
        fixture.nodes.clone(),
        gateway,
        fixture.backups.clone(),
        Arc::new(domain_operations::fakes::InMemoryTaskRepository::default()),
        Arc::new(domain_platform::tools_ports::InMemoryApplicationStore::default()),
        Arc::new(leaf_kernel::clock::SystemClock),
        fixture.audit.sink.clone(),
    );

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
    let provisioning = ProvisioningService::new(
        fixture.servers.clone(),
        fixture.nodes.clone(),
        gateway,
        fixture.backups.clone(),
        Arc::new(domain_operations::fakes::InMemoryTaskRepository::default()),
        Arc::new(domain_platform::tools_ports::InMemoryApplicationStore::default()),
        Arc::new(leaf_kernel::clock::SystemClock),
        fixture.audit.sink.clone(),
    );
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
async fn killing_a_server_sends_the_forced_stop_to_the_node() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let actor = owner();
    let server = provisioned(actor.user_id, node);
    fixture.servers.create(&server).await.expect("stored");
    fixture
        .service
        .power(actor, server.id(), PowerAction::Kill)
        .await
        .expect("a running server can be killed");
    fixture
        .provisioning
        .run(Job::Power {
            server_id: server.id(),
            action: PowerAction::Kill,
        })
        .await
        .expect("the handler runs");

    assert!(
        fixture
            .gateway
            .calls()
            .iter()
            .any(|call| call == "power:fake-container:Kill"),
        "{:?}",
        fixture.gateway.calls()
    );
    let stored = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("the lookup works")
        .expect("the server exists");
    assert_eq!(stored.status(), ServerStatus::Stopped);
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
    let provisioning = ProvisioningService::new(
        fixture.servers.clone(),
        fixture.nodes.clone(),
        gateway,
        fixture.backups.clone(),
        Arc::new(domain_operations::fakes::InMemoryTaskRepository::default()),
        Arc::new(domain_platform::tools_ports::InMemoryApplicationStore::default()),
        Arc::new(leaf_kernel::clock::SystemClock),
        fixture.audit.sink.clone(),
    );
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

fn admin() -> Actor {
    let user_id = UserId::new();
    Actor {
        user_id,
        is_admin: true,
        organizations: Vec::new(),
        allowed_nodes: None,
        audit: AuditContext::user(user_id),
    }
}

#[tokio::test]
async fn migrating_marks_the_server_and_enqueues_the_worker_job() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let source = fixture.nodes.list().await.expect("lists")[0].id();
    let server = provisioned(actor.user_id, source);
    fixture.servers.create(&server).await.expect("stored");

    let destination_node = Node::new(
        NodeId::new(),
        "node-b".to_owned(),
        "10.0.0.6".to_owned(),
        7171,
        "rack-b".to_owned(),
        NodeStatus::Online,
    )
    .expect("a valid node");
    fixture
        .nodes
        .create(&destination_node)
        .await
        .expect("stored");
    let destination = destination_node.id();
    let migrating = fixture
        .service
        .migrate(admin(), server.id(), destination, true)
        .await
        .expect("migration accepted");
    assert_eq!(migrating.status(), ServerStatus::Migrating);
    assert_eq!(migrating.pending_node(), Some(destination));

    let jobs = fixture.jobs.enqueued();
    assert_eq!(
        jobs,
        vec![Job::Migrate {
            server_id: server.id(),
            live: true,
        }]
    );
    assert!(
        fixture
            .gateway
            .calls()
            .iter()
            .all(|call| !call.starts_with("migrate")),
        "the request queues the migration instead of calling the node"
    );

    fixture
        .provisioning
        .run(jobs[0].clone())
        .await
        .expect("the job runs");
    let moved = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup succeeds")
        .expect("the server is present");
    assert_eq!(moved.node_id(), destination);
    assert_eq!(moved.status(), ServerStatus::Running);
    assert!(
        fixture
            .gateway
            .calls()
            .iter()
            .any(|call| call == "migrate fake-container node-b live=true"),
        "the node receives the destination member name: {:?}",
        fixture.gateway.calls()
    );
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one scenario walks every migration precondition"
)]
async fn migration_preconditions_refuse_kind_passthrough_capacity_and_live_game() {
    use domain_platform::ports::PassthroughDeviceRepository as _;
    use domain_platform::{DeviceKind, PassthroughDevice, PassthroughDeviceId};

    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let source = fixture.nodes.list().await.expect("lists")[0].id();
    let server = provisioned(actor.user_id, source);
    fixture.servers.create(&server).await.expect("stored");

    // A destination that serves only VMs refuses a container server (422).
    let mut vm_only = Node::new(
        NodeId::new(),
        "node-vm".to_owned(),
        "10.0.0.7".to_owned(),
        7171,
        "rack-b".to_owned(),
        NodeStatus::Online,
    )
    .expect("a valid node");
    vm_only.set_kinds(vec!["vm".to_owned()]);
    fixture.nodes.create(&vm_only).await.expect("stored");
    let wrong_kind = fixture
        .service
        .migrate(admin(), server.id(), vm_only.id(), false)
        .await
        .expect_err("the destination does not serve containers");
    assert!(
        matches!(wrong_kind, DomainError::Validation { .. }),
        "{wrong_kind}"
    );

    // A destination too small for the server refuses it (409).
    let mut small = Node::new(
        NodeId::new(),
        "node-small".to_owned(),
        "10.0.0.8".to_owned(),
        7171,
        "rack-b".to_owned(),
        NodeStatus::Online,
    )
    .expect("a valid node");
    small.set_capacity(128, 1);
    fixture.nodes.create(&small).await.expect("stored");
    let no_memory = fixture
        .service
        .migrate(admin(), server.id(), small.id(), false)
        .await
        .expect_err("the destination lacks memory");
    assert!(matches!(no_memory, DomainError::Conflict(_)), "{no_memory}");

    // A server with a passthrough device attached refuses migration (409).
    let mut roomy = Node::new(
        NodeId::new(),
        "node-roomy".to_owned(),
        "10.0.0.9".to_owned(),
        7171,
        "rack-b".to_owned(),
        NodeStatus::Online,
    )
    .expect("a valid node");
    roomy.set_capacity(8192, 100);
    fixture.nodes.create(&roomy).await.expect("stored");
    let mut device = PassthroughDevice::new(
        PassthroughDeviceId::new(),
        source,
        "10de".to_owned(),
        "1db6".to_owned(),
        DeviceKind::Gpu,
    )
    .expect("a valid device");
    device.attach(server.id(), false, false).expect("attached");
    fixture.passthrough.create(&device).await.expect("stored");
    let passthrough = fixture
        .service
        .migrate(admin(), server.id(), roomy.id(), false)
        .await
        .expect_err("passthrough devices block migration");
    assert!(
        matches!(passthrough, DomainError::Conflict(_)),
        "{passthrough}"
    );
    device.detach();
    fixture.passthrough.update(&device).await.expect("updated");

    // A destination with enough memory but too little disk refuses it (409).
    let mut small_disk = Node::new(
        NodeId::new(),
        "node-disk".to_owned(),
        "10.0.0.10".to_owned(),
        7171,
        "rack-b".to_owned(),
        NodeStatus::Online,
    )
    .expect("a valid node");
    small_disk.set_capacity(16384, 5);
    fixture.nodes.create(&small_disk).await.expect("stored");
    let no_disk = fixture
        .service
        .migrate(admin(), server.id(), small_disk.id(), false)
        .await
        .expect_err("the destination lacks storage");
    assert!(matches!(no_disk, DomainError::Conflict(_)), "{no_disk}");

    // A queued inbound migration reserves destination capacity (409).
    let mut tight = Node::new(
        NodeId::new(),
        "node-tight".to_owned(),
        "10.0.0.11".to_owned(),
        7171,
        "rack-b".to_owned(),
        NodeStatus::Online,
    )
    .expect("a valid node");
    tight.set_capacity(1500, 100);
    fixture.nodes.create(&tight).await.expect("stored");
    let second = provisioned(actor.user_id, source);
    fixture.servers.create(&second).await.expect("stored");
    fixture
        .service
        .migrate(admin(), second.id(), tight.id(), false)
        .await
        .expect("the first migration fits");
    let reserved = fixture
        .service
        .migrate(admin(), server.id(), tight.id(), false)
        .await
        .expect_err("the queued migration already reserves the destination memory");
    assert!(matches!(reserved, DomainError::Conflict(_)), "{reserved}");

    // Live migration is refused for game servers (422).
    let mut game = Server::new(
        ServerId::new(),
        ServerOwner::User(actor.user_id),
        source,
        "game".to_owned(),
        ServerKind::Game,
        spec(),
    )
    .expect("a valid game server");
    game.mark_running().expect("running");
    fixture.servers.create(&game).await.expect("stored");
    let live_game = fixture
        .service
        .migrate(admin(), game.id(), roomy.id(), true)
        .await
        .expect_err("game servers do not live-migrate");
    assert!(
        matches!(live_game, DomainError::Validation { .. }),
        "{live_game}"
    );

    // With the preconditions met the migration is accepted.
    let accepted = fixture
        .service
        .migrate(admin(), server.id(), roomy.id(), false)
        .await
        .expect("the migration is accepted");
    assert_eq!(accepted.pending_node(), Some(roomy.id()));
}

#[tokio::test]
async fn overlapping_migrations_reserve_the_destination_only_once() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let source = fixture.nodes.list().await.expect("lists")[0].id();
    let first = provisioned(actor.user_id, source);
    let second = provisioned(actor.user_id, source);
    fixture.servers.create(&first).await.expect("stored");
    fixture.servers.create(&second).await.expect("stored");
    let mut tight = Node::new(
        NodeId::new(),
        "node-overlap".to_owned(),
        "10.0.0.12".to_owned(),
        7171,
        "rack-b".to_owned(),
        NodeStatus::Online,
    )
    .expect("a valid node");
    tight.set_capacity(1500, 100);
    fixture.nodes.create(&tight).await.expect("stored");

    let administrator = admin();
    let (left, right) = tokio::join!(
        fixture
            .service
            .migrate(administrator, first.id(), tight.id(), false),
        fixture
            .service
            .migrate(admin(), second.id(), tight.id(), false),
    );
    let accepted = usize::from(left.is_ok()) + usize::from(right.is_ok());
    let refused = usize::from(matches!(left, Err(DomainError::Conflict(_))))
        + usize::from(matches!(right, Err(DomainError::Conflict(_))));
    assert_eq!(
        (accepted, refused),
        (1, 1),
        "exactly one overlapping migration fits: {left:?} / {right:?}"
    );
}

#[tokio::test]
async fn cloning_is_an_administrator_operation() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let server = provisioned(actor.user_id, node);
    fixture.servers.create(&server).await.expect("stored");

    let refused = fixture
        .service
        .clone(actor, server.id(), "copy".to_owned(), true, None)
        .await
        .expect_err("a non-administrator cannot clone");
    assert!(matches!(refused, DomainError::Forbidden), "{refused}");
    let stored = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup succeeds")
        .expect("the server is present");
    assert_eq!(stored.status(), ServerStatus::Running);
    assert!(fixture.jobs.enqueued().is_empty());
}

#[tokio::test]
async fn the_owner_can_suspend_and_unsuspend_their_server() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let server = provisioned(actor.user_id, node);
    fixture.servers.create(&server).await.expect("stored");

    let suspended = fixture
        .service
        .suspend(actor.clone(), server.id())
        .await
        .expect("the owner suspends their server");
    assert!(suspended.is_suspended());

    let unsuspended = fixture
        .service
        .unsuspend(actor, server.id())
        .await
        .expect("the owner unsuspends their server");
    assert!(!unsuspended.is_suspended());
}

#[tokio::test]
async fn cloning_with_an_unknown_target_node_leaves_the_source_untouched() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let server = provisioned(actor.user_id, node);
    fixture.servers.create(&server).await.expect("stored");

    let error = fixture
        .service
        .clone(
            admin(),
            server.id(),
            "copy".to_owned(),
            true,
            Some(NodeId::new()),
        )
        .await
        .expect_err("the target node is unknown");
    assert!(matches!(error, DomainError::NotFound { .. }), "{error}");
    let stored = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup succeeds")
        .expect("the server is present");
    assert_eq!(stored.status(), ServerStatus::Running);
}

#[tokio::test]
async fn cloning_with_an_existing_name_is_a_conflict() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let server = provisioned(actor.user_id, node);
    fixture.servers.create(&server).await.expect("stored");

    let error = fixture
        .service
        .clone(admin(), server.id(), "mine".to_owned(), true, None)
        .await
        .expect_err("the name is taken on the node");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
    let stored = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup succeeds")
        .expect("the server is present");
    assert_eq!(stored.status(), ServerStatus::Running);
}

#[tokio::test]
async fn a_stopped_clone_starts_without_a_second_create() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let mut server = provisioned(actor.user_id, node);
    server.mark_stopped().expect("stopped");
    fixture.servers.create(&server).await.expect("stored");

    let clone = fixture
        .service
        .clone(admin(), server.id(), "copy".to_owned(), true, None)
        .await
        .expect("cloned");
    assert_eq!(clone.status(), ServerStatus::Provisioning);
    assert_eq!(clone.provider_id(), Some("fake-container-clone"));
    let jobs = fixture.jobs.enqueued();
    assert_eq!(
        jobs,
        vec![Job::Power {
            server_id: clone.id(),
            action: PowerAction::Start,
        }],
        "the copy exists on the node; only starting it remains"
    );
    assert!(
        !jobs.iter().any(|job| matches!(job, Job::Provision { .. })),
        "a second create would duplicate the instance"
    );
}

#[tokio::test]
async fn a_weak_rebuild_password_is_refused() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let server = provisioned(actor.user_id, node);
    fixture.servers.create(&server).await.expect("stored");

    let error = fixture
        .service
        .rebuild(
            actor,
            server.id(),
            "alpine".to_owned(),
            "aaaaaaaa".to_owned(),
            None,
        )
        .await
        .expect_err("one character class is too weak");
    assert!(
        matches!(error, DomainError::Validation { field, .. } if field == "root_password"),
        "{error}"
    );
    assert_eq!(fixture.jobs.enqueued(), Vec::<Job>::new());
}

#[tokio::test]
async fn rebuilding_a_stopped_server_returns_it_stopped() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let mut server = provisioned(actor.user_id, node);
    server.mark_stopped().expect("stopped");
    fixture.servers.create(&server).await.expect("stored");

    let rebuilding = fixture
        .service
        .rebuild(
            actor,
            server.id(),
            "alpine".to_owned(),
            "Long-enough1".to_owned(),
            None,
        )
        .await
        .expect("accepted");
    assert_eq!(rebuilding.status(), ServerStatus::Rebuilding);

    let job = fixture.jobs.enqueued().remove(0);
    fixture.provisioning.run(job).await.expect("the job runs");
    let done = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup succeeds")
        .expect("the server is present");
    assert_eq!(done.status(), ServerStatus::Stopped);
}

#[tokio::test]
async fn restoring_a_backup_returns_the_server_to_running() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let mut server = provisioned(actor.user_id, node);
    server.begin_restore().expect("a restore starts");
    fixture.servers.create(&server).await.expect("stored");

    fixture
        .provisioning
        .run(Job::Restore {
            server_id: server.id(),
            backup_id: None,
            archive: "/backups/a.tar".to_owned(),
        })
        .await
        .expect("the job runs");

    let done = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup succeeds")
        .expect("the server is present");
    assert_eq!(done.status(), ServerStatus::Running);
    assert!(
        fixture
            .gateway
            .calls()
            .iter()
            .any(|call| call == "restore_backup fake-container /backups/a.tar"),
        "{:?}",
        fixture.gateway.calls()
    );
}

#[tokio::test]
async fn a_plan_without_the_rebuild_feature_refuses_rebuild_and_rescue() {
    use domain_platform::{
        PlanFeatures, PlanResources, VpsPlan, VpsPlanId, VpsPlanRepository as _,
    };

    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let plan = VpsPlan::new(
        VpsPlanId::new(),
        "basic".to_owned(),
        PlanResources::new(2, 1024, 10, 100).expect("resources"),
        PlanFeatures {
            rebuild: false,
            rescue: false,
            ..PlanFeatures::default()
        },
        0,
    )
    .expect("plan");
    fixture.plans.create(&plan).await.expect("stored");
    let mut server = provisioned(actor.user_id, node);
    server.set_plan_id(Some(plan.id().as_uuid()));
    fixture.servers.create(&server).await.expect("stored");

    let rebuild = fixture
        .service
        .rebuild(
            actor.clone(),
            server.id(),
            "alpine".to_owned(),
            "Long-enough1".to_owned(),
            None,
        )
        .await
        .expect_err("the plan does not grant rebuild");
    assert!(matches!(rebuild, DomainError::Forbidden), "{rebuild}");

    let rescue = fixture
        .service
        .enable_rescue(actor, server.id(), "secret12".to_owned())
        .await
        .expect_err("the plan does not grant rescue");
    assert!(matches!(rescue, DomainError::Forbidden), "{rescue}");
}

#[tokio::test]
async fn deleting_a_server_releases_its_volumes_and_vpc_attachment() {
    use domain_networking::{
        Ipv4Cidr, ServerGroupId, Vpc, VpcId, VpcRepository as _, VpcSubnet, VpcSubnetId,
    };
    use domain_storage::{PoolId, Volume, VolumeId, VolumeRepository as _};

    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let server = provisioned(actor.user_id, node);
    fixture.servers.create(&server).await.expect("stored");

    let mut volume = Volume::new(
        VolumeId::new(),
        "data".to_owned(),
        10,
        PoolId::new(),
        "raw".to_owned(),
    )
    .expect("volume");
    volume.attach(server.id(), 0).expect("attached");
    fixture.volumes.create(&volume).await.expect("stored");

    let mut vpc = Vpc::new(
        VpcId::new(),
        "prod".to_owned(),
        actor.user_id,
        ServerGroupId::new(),
    )
    .expect("vpc");
    let mut subnet = VpcSubnet::new(
        VpcSubnetId::new(),
        Ipv4Cidr::parse("10.50.0.0/24").expect("cidr"),
        "10.50.0.1".parse().expect("gateway"),
    )
    .expect("subnet");
    subnet.attach(server.id()).expect("attached to subnet");
    vpc.add_subnet(subnet).expect("added");
    fixture.vpcs.create(&vpc).await.expect("stored");

    fixture
        .service
        .delete(actor, server.id())
        .await
        .expect("deletion accepted");

    let released = fixture
        .volumes
        .find_by_id(volume.id())
        .await
        .expect("lookup succeeds")
        .expect("present");
    assert!(!released.is_attached(), "the volume is detached");
    let stored_vpc = fixture
        .vpcs
        .find_by_id(vpc.id())
        .await
        .expect("lookup succeeds")
        .expect("present");
    assert_eq!(
        stored_vpc.attached_server_count(),
        0,
        "the server left the VPC subnets"
    );
}

#[tokio::test]
async fn the_worker_marks_the_backup_restored_after_the_restore_succeeds() {
    use domain_backups::{
        Backup, BackupId, BackupRepository as _, BackupServerId, BackupStatus, BackupType,
    };

    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let mut server = provisioned(actor.user_id, node);
    server.begin_restore().expect("restoring");
    fixture.servers.create(&server).await.expect("stored");
    let mut backup = Backup::new(
        BackupId::new(),
        server.id(),
        None,
        BackupServerId::new(),
        BackupType::Full,
        None,
        jiff::Timestamp::now(),
    );
    backup.mark_successful("/backups/a.tar".to_owned(), 100);
    fixture.backups.create(&backup).await.expect("stored");

    fixture
        .provisioning
        .run(Job::Restore {
            server_id: server.id(),
            backup_id: Some(backup.id().as_uuid()),
            archive: "/backups/a.tar".to_owned(),
        })
        .await
        .expect("the job runs");

    let stored = fixture
        .backups
        .find_by_id(backup.id())
        .await
        .expect("lookup succeeds")
        .expect("present");
    assert_eq!(stored.status(), &BackupStatus::Restored);
}

#[tokio::test]
async fn the_worker_closes_the_restore_task_with_the_outcome() {
    use domain_backups::{Backup, BackupId, BackupRepository as _, BackupServerId, BackupType};
    use domain_operations::{
        Task, TaskFilter, TaskId, TaskRepository as _, TaskStatus, TaskSubject, TaskType,
    };

    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let mut server = provisioned(actor.user_id, node);
    server.begin_restore().expect("restoring");
    fixture.servers.create(&server).await.expect("stored");
    let mut backup = Backup::new(
        BackupId::new(),
        server.id(),
        None,
        BackupServerId::new(),
        BackupType::Full,
        None,
        jiff::Timestamp::now(),
    );
    backup.mark_successful("/backups/a.tar".to_owned(), 100);
    fixture.backups.create(&backup).await.expect("stored");
    let tasks = Arc::new(domain_operations::fakes::InMemoryTaskRepository::default());
    tasks
        .create(&Task::queued(
            TaskId::new(),
            TaskType::Restore,
            TaskSubject::Server(server.id()),
            None,
            jiff::Timestamp::now(),
        ))
        .await
        .expect("task");
    let provisioning = ProvisioningService::new(
        fixture.servers.clone(),
        fixture.nodes.clone(),
        fixture.gateway.clone(),
        fixture.backups.clone(),
        tasks.clone(),
        Arc::new(domain_platform::tools_ports::InMemoryApplicationStore::default()),
        Arc::new(leaf_kernel::clock::SystemClock),
        fixture.audit.sink.clone(),
    );

    provisioning
        .run(Job::Restore {
            server_id: server.id(),
            backup_id: Some(backup.id().as_uuid()),
            archive: "/backups/a.tar".to_owned(),
        })
        .await
        .expect("the job runs");

    let recorded = tasks.list(&TaskFilter::default()).await.expect("tasks");
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].status(), TaskStatus::Succeeded);
}

#[tokio::test]
async fn the_worker_records_the_application_only_when_the_installer_succeeds() {
    use domain_operations::{
        Task, TaskFilter, TaskId, TaskRepository as _, TaskStatus, TaskSubject, TaskType,
    };
    use domain_platform::tools_ports::{ApplicationStore as _, InMemoryApplicationStore};

    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let mut server = provisioned(actor.user_id, node);
    server.set_provider_id(Some("inst-1".to_owned()));
    fixture.servers.create(&server).await.expect("stored");
    let tasks = Arc::new(domain_operations::fakes::InMemoryTaskRepository::default());
    tasks
        .create(&Task::queued(
            TaskId::new(),
            TaskType::Install,
            TaskSubject::Server(server.id()),
            None,
            jiff::Timestamp::now(),
        ))
        .await
        .expect("task");
    let applications = Arc::new(InMemoryApplicationStore::default());
    let provisioning = ProvisioningService::new(
        fixture.servers.clone(),
        fixture.nodes.clone(),
        fixture.gateway.clone(),
        fixture.backups.clone(),
        tasks.clone(),
        applications.clone(),
        Arc::new(leaf_kernel::clock::SystemClock),
        fixture.audit.sink.clone(),
    );

    provisioning
        .run(Job::InstallApplication {
            server_id: server.id(),
            installer: "cpanel".to_owned(),
            command: "sh install.sh".to_owned(),
        })
        .await
        .expect("the job runs");

    let recorded = applications
        .list_for_server(server.id())
        .await
        .expect("applications");
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].installer, "cpanel");
    assert_eq!(
        recorded[0].details.get("name").map(String::as_str),
        Some("cPanel")
    );
    let tasks_recorded = tasks.list(&TaskFilter::default()).await.expect("tasks");
    assert_eq!(tasks_recorded.len(), 1);
    assert_eq!(tasks_recorded[0].status(), TaskStatus::Succeeded);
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
    let admin = admin();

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
        audit: AuditContext::user(user),
    };

    let mine = provisioned_owner(ServerOwner::User(user), node);
    fixture.servers.create(&mine).await.expect("stored");
    let other = provisioned_owner(ServerOwner::User(user), NodeId::new());
    fixture.servers.create(&other).await.expect("stored");

    let visible = fixture.service.list(actor).await.expect("lists");
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].id(), mine.id());
}

#[tokio::test]
async fn creating_a_server_records_actor_subject_and_spec() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let created = fixture
        .service
        .create(actor.clone(), new_server(node))
        .await
        .expect("created");

    let entries = entries_for(&fixture, AuditEvent::ServerCreated).await;
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.actor().user_id(), Some(actor.user_id));
    assert_eq!(entry.outcome(), AuditOutcome::Success);
    assert_eq!(entry.server_id(), Some(created.id()));
    assert_eq!(entry.node_id(), Some(node));
    assert!(
        entry
            .subjects()
            .iter()
            .any(|subject| subject.kind() == SubjectType::Server
                && subject.id() == created.id().to_string())
    );
    assert_eq!(entry.properties()["spec"]["cores"], 2);
    assert_eq!(entry.properties()["spec"]["memory_mb"], 1024);
    assert_eq!(entry.properties()["spec"]["image"], "images:alpine/3.22");
}

#[tokio::test]
async fn manual_lifecycle_actions_record_requested_and_status_transitions() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let server = provisioned(actor.user_id, node);
    fixture.servers.create(&server).await.expect("stored");

    fixture
        .service
        .rebuild(
            actor.clone(),
            server.id(),
            "alpine".to_owned(),
            "Long-enough1".to_owned(),
            None,
        )
        .await
        .expect("rebuild accepted");

    let requested = entries_for(&fixture, AuditEvent::ServerRebuildRequested).await;
    assert_eq!(requested.len(), 1);
    assert_eq!(requested[0].actor().user_id(), Some(actor.user_id));
    assert_eq!(requested[0].outcome(), AuditOutcome::Success);
    assert_eq!(requested[0].properties()["template"], "alpine");

    let transitions = entries_for(&fixture, AuditEvent::ServerStatusChanged).await;
    assert!(
        transitions.iter().any(|entry| {
            entry.properties()["previous_status"] == "running"
                && entry.properties()["status"] == "rebuilding"
                && entry.properties()["cause"] == "rebuild_requested"
                && entry.actor().user_id() == Some(actor.user_id)
        }),
        "{transitions:?}"
    );
}

#[tokio::test]
async fn unchanged_edits_create_no_entry_and_org_context_is_recorded() {
    let fixture = fixture(NodeStatus::Online).await;
    let organization = OrganizationId::new();
    let actor = member_of(UserId::new(), organization, MemberRole::Owner);
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let server = provisioned_owner(ServerOwner::Organization(organization), node);
    fixture.servers.create(&server).await.expect("stored");

    fixture
        .service
        .set_notes_and_tags(
            actor.clone(),
            server.id(),
            Some("hello".to_owned()),
            Some(vec!["prod".to_owned()]),
        )
        .await
        .expect("updated");

    let updated = entries_for(&fixture, AuditEvent::ServerUpdated).await;
    assert_eq!(updated.len(), 1);
    let entry = &updated[0];
    assert_eq!(entry.actor().user_id(), Some(actor.user_id));
    assert_eq!(entry.organization_id(), Some(organization));
    assert!(
        entry
            .subjects()
            .iter()
            .any(|subject| subject.kind() == SubjectType::Organization)
    );
    let notes = entry
        .changes()
        .iter()
        .find(|change| change.field() == "notes")
        .expect("notes changed");
    assert_eq!(notes.previous(), Some(&serde_json::json!("")));
    assert_eq!(notes.current(), Some(&serde_json::json!("hello")));

    fixture
        .service
        .set_notes_and_tags(
            actor,
            server.id(),
            Some("hello".to_owned()),
            Some(vec!["prod".to_owned()]),
        )
        .await
        .expect("unchanged save succeeds");
    assert_eq!(
        entries_for(&fixture, AuditEvent::ServerUpdated).await.len(),
        1,
        "an unchanged save creates no entry"
    );

    let administrator = admin();
    fixture
        .service
        .set_lock(administrator.clone(), server.id(), true)
        .await
        .expect("locked");
    fixture
        .service
        .set_lock(administrator, server.id(), true)
        .await
        .expect("locking twice succeeds");
    assert_eq!(
        entries_for(&fixture, AuditEvent::ServerUpdated).await.len(),
        2,
        "an unchanged lock creates no entry"
    );
}

#[tokio::test]
async fn root_password_change_records_a_redacted_field() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let mut server = provisioned(actor.user_id, node);
    server.set_provider_id(None);
    fixture.servers.create(&server).await.expect("stored");

    fixture
        .service
        .set_root_password(actor.clone(), server.id(), "Long-enough1".to_owned())
        .await
        .expect("password changed");

    let updated = entries_for(&fixture, AuditEvent::ServerUpdated).await;
    assert_eq!(updated.len(), 1);
    let change = updated[0]
        .changes()
        .iter()
        .find(|change| change.field() == "root_password")
        .expect("root_password change recorded");
    assert!(change.is_redacted());
    assert!(change.previous().is_none());
    assert!(change.current().is_none());
}

#[tokio::test]
async fn deleting_a_server_with_notes_archives_them_before_removal() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let mut server = provisioned(actor.user_id, node);
    server.set_notes("keep this".to_owned());
    fixture.servers.create(&server).await.expect("stored");

    fixture
        .service
        .delete(actor.clone(), server.id())
        .await
        .expect("deletion accepted");

    let archived = entries_for(&fixture, AuditEvent::ServerNotesArchived).await;
    assert_eq!(archived.len(), 1);
    assert_eq!(archived[0].properties()["notes"], "keep this");
    let requested = entries_for(&fixture, AuditEvent::ServerDeletionRequested).await;
    assert_eq!(requested.len(), 1);
    assert_eq!(requested[0].actor().user_id(), Some(actor.user_id));
    assert!(archived[0].sequence() < requested[0].sequence());
    let transitions = entries_for(&fixture, AuditEvent::ServerStatusChanged).await;
    assert!(transitions.iter().any(|entry| {
        entry.properties()["previous_status"] == "running"
            && entry.properties()["status"] == "deleting"
    }));
}

#[tokio::test]
async fn provisioning_records_intent_before_outcome_and_system_status_transition() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let created = fixture
        .service
        .create(actor.clone(), new_server(node))
        .await
        .expect("created");

    fixture
        .provisioning
        .run(Job::Provision {
            server: created.clone(),
        })
        .await
        .expect("the handler runs");

    let requested = entries_for(&fixture, AuditEvent::ServerProvisioningRequested).await;
    let succeeded = entries_for(&fixture, AuditEvent::ServerProvisioningSucceeded).await;
    assert_eq!(requested.len(), 1);
    assert_eq!(succeeded.len(), 1);
    assert_eq!(requested[0].outcome(), AuditOutcome::Pending);
    assert_eq!(succeeded[0].outcome(), AuditOutcome::Success);
    assert_eq!(requested[0].intent_id(), succeeded[0].intent_id());
    assert!(requested[0].intent_id().is_some());
    assert!(requested[0].sequence() < succeeded[0].sequence());
    assert_eq!(requested[0].actor().kind(), "system");
    assert_eq!(requested[0].actor().label(), "worker");
    assert_eq!(succeeded[0].actor().kind(), "system");
    assert_eq!(succeeded[0].server_id(), Some(created.id()));

    let transitions = entries_for(&fixture, AuditEvent::ServerStatusChanged).await;
    assert!(
        transitions.iter().any(|entry| {
            entry.properties()["previous_status"] == "provisioning"
                && entry.properties()["status"] == "running"
                && entry.properties()["cause"] == "provisioned"
                && entry.actor().kind() == "system"
        }),
        "{transitions:?}"
    );
}

#[tokio::test]
async fn failed_provisioning_records_the_system_actor_and_reason() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let created = fixture
        .service
        .create(owner(), new_server(node))
        .await
        .expect("created");

    let gateway = Arc::new(FakeNodeGateway::refusing(node, "the image is gone"));
    let provisioning = ProvisioningService::new(
        fixture.servers.clone(),
        fixture.nodes.clone(),
        gateway,
        fixture.backups.clone(),
        Arc::new(domain_operations::fakes::InMemoryTaskRepository::default()),
        Arc::new(domain_platform::tools_ports::InMemoryApplicationStore::default()),
        Arc::new(leaf_kernel::clock::SystemClock),
        fixture.audit.sink.clone(),
    );
    provisioning
        .run(Job::Provision {
            server: created.clone(),
        })
        .await
        .expect("the handler records the failure");

    let requested = entries_for(&fixture, AuditEvent::ServerProvisioningRequested).await;
    let failed = entries_for(&fixture, AuditEvent::ServerProvisioningFailed).await;
    assert_eq!(requested.len(), 1);
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].outcome(), AuditOutcome::Failure);
    assert_eq!(failed[0].actor().kind(), "system");
    assert_eq!(failed[0].actor().label(), "worker");
    assert_eq!(requested[0].intent_id(), failed[0].intent_id());
    assert!(requested[0].sequence() < failed[0].sequence());
    assert!(
        failed[0].properties()["reason"]
            .as_str()
            .is_some_and(|reason| reason.contains("image")),
        "{}",
        failed[0].properties()
    );
    let transitions = entries_for(&fixture, AuditEvent::ServerStatusChanged).await;
    assert!(transitions.iter().any(|entry| {
        entry.properties()["previous_status"] == "provisioning"
            && entry.properties()["status"] == "error"
            && entry.actor().kind() == "system"
    }));
}

#[tokio::test]
async fn clone_records_intent_outcome_and_status_around_the_node_call() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let server = provisioned(actor.user_id, node);
    fixture.servers.create(&server).await.expect("stored");

    let clone = fixture
        .service
        .clone(actor.clone(), server.id(), "copy".to_owned(), true, None)
        .await
        .expect("cloned");

    let requested = entries_for(&fixture, AuditEvent::ServerCloneRequested).await;
    let succeeded = entries_for(&fixture, AuditEvent::ServerCloneSucceeded).await;
    assert_eq!(requested.len(), 1);
    assert_eq!(succeeded.len(), 1);
    assert_eq!(requested[0].outcome(), AuditOutcome::Pending);
    assert_eq!(succeeded[0].outcome(), AuditOutcome::Success);
    assert_eq!(requested[0].actor().user_id(), Some(actor.user_id));
    assert_eq!(requested[0].intent_id(), succeeded[0].intent_id());
    assert!(requested[0].sequence() < succeeded[0].sequence());
    assert_eq!(
        succeeded[0].properties()["clone_id"],
        clone.id().to_string()
    );
    let transitions = entries_for(&fixture, AuditEvent::ServerStatusChanged).await;
    assert!(transitions.iter().any(|entry| {
        entry.properties()["status"] == "cloning"
            && entry.properties()["cause"] == "clone_requested"
    }));
    assert!(transitions.iter().any(|entry| {
        entry.properties()["status"] == "running"
            && entry.properties()["cause"] == "clone_succeeded"
    }));
}
