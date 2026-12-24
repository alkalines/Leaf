//! Server use cases: authorization, the live-node rule, and the worker handlers.

use std::collections::BTreeMap;
use std::sync::Arc;

use app_notifications::NotificationService;
use app_servers::{
    Actor, NewServer, NewServerFromBackup, NewServerFromConfiguration, ProvisioningService,
    ServerService,
};
use domain_backups::{
    Backup, BackupHost, BackupHostRepository as _, BackupHostSchema, BackupId,
    BackupRepository as _, BackupServerRepository as _, RestoreId, RestoreRecord,
    RestoreRepository as _, RestoreStatus,
};
use domain_databases::ports::{
    DatabaseHost as _, DatabaseHostRepository as _, ServerDatabaseRepository as _,
};
use domain_databases::{DatabaseHost, DatabaseHostId, ServerDatabase, ServerDatabaseId};
use domain_eggs::EggRepository as _;
use domain_nodes::fakes::{FakeNodeGateway, InMemoryNodeRepository};
use domain_nodes::{Node, NodeRepository, NodeStatus};
use domain_organizations::MemberRole;
use domain_platform::ports::InMemoryEmailTemplateRepository;
use domain_platform::{
    EmailTemplate, EmailTemplateId, EmailTemplateKind, EmailTemplateRepository as _,
};
use domain_servers::fakes::{FakeJobQueue, InMemoryServerRepository};
use domain_servers::job::Job;
use domain_servers::{
    Allocation, FeatureLimits, PowerAction, PowerActionStatus, Server, ServerConfiguration,
    ServerKind, ServerOwner, ServerRepository, ServerSpec, ServerStatus,
};
use domain_users::fakes::InMemoryUserRepository;
use domain_users::{PasswordHash, User, UserRepository as _};
use leaf_kernel::cipher::SecretCipher as _;
use leaf_kernel::error::DomainError;
use leaf_kernel::fakes::RecordingMailer;
use leaf_kernel::id::{AllocationId, EggId, NodeId, OrganizationId, ServerId, UserId};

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
    restores: Arc<domain_backups::fakes::InMemoryRestoreRepository>,
    hosts: Arc<domain_backups::fakes::InMemoryBackupHostRepository>,
    destinations: Arc<domain_backups::fakes::InMemoryBackupServerRepository>,
    audit: domain_audit::AuditContract,
    passthrough: Arc<domain_platform::ports::InMemoryPassthroughDeviceRepository>,
    notifier: Arc<domain_notifications::fakes::RecordingNotifier>,
    users: Arc<InMemoryUserRepository>,
    mailer: Arc<RecordingMailer>,
    templates: Arc<InMemoryEmailTemplateRepository>,
    database_hosts: Arc<domain_databases::fakes::InMemoryDatabaseHostRepository>,
    server_databases: Arc<domain_databases::fakes::InMemoryServerDatabaseRepository>,
    database_port: Arc<domain_databases::fakes::FakeDatabaseHost>,
    databases: Arc<app_databases::DatabaseService>,
    tasks: Arc<domain_operations::fakes::InMemoryTaskRepository>,
    eggs: Arc<domain_eggs::fakes::InMemoryEggRepository>,
}

#[expect(
    clippy::too_many_lines,
    reason = "the fixture assembles the node, allocation, database fakes, and services in one place"
)]
async fn fixture(node_status: NodeStatus) -> Fixture {
    let nodes = Arc::new(InMemoryNodeRepository::default());
    let servers = Arc::new(InMemoryServerRepository::default());
    let jobs = Arc::new(FakeJobQueue::default());
    let plans = Arc::new(domain_platform::ports::InMemoryVpsPlanRepository::default());
    let volumes = Arc::new(domain_storage::fakes::InMemoryVolumeRepository::default());
    let vpcs = Arc::new(domain_networking::fakes::InMemoryVpcRepository::default());
    let audit = domain_audit::fakes::in_memory_contract();
    let passthrough =
        Arc::new(domain_platform::ports::InMemoryPassthroughDeviceRepository::default());
    let node = online_node(node_status);
    nodes.create(&node).await.expect("the node is stored");

    let gateway = Arc::new(FakeNodeGateway::answering_for(node.id()));
    let backups = Arc::new(domain_backups::fakes::InMemoryBackupRepository::default());
    let restores = Arc::new(domain_backups::fakes::InMemoryRestoreRepository::default());
    let hosts = Arc::new(domain_backups::fakes::InMemoryBackupHostRepository::default());
    let destinations = Arc::new(domain_backups::fakes::InMemoryBackupServerRepository::default());

    let notifier = Arc::new(domain_notifications::fakes::RecordingNotifier::default());
    let users = Arc::new(InMemoryUserRepository::default());
    let mailer = Arc::new(RecordingMailer::default());
    let templates = Arc::new(InMemoryEmailTemplateRepository::default());
    let notifications = Arc::new(NotificationService::new(
        users.clone(),
        Arc::new(domain_notifications::fakes::InMemoryNotificationPreferenceRepository::default()),
        Arc::new(domain_notifications::fakes::InMemoryNotificationSettings::default()),
        mailer.clone(),
        templates.clone(),
    ));
    let database_hosts =
        Arc::new(domain_databases::fakes::InMemoryDatabaseHostRepository::default());
    let server_databases =
        Arc::new(domain_databases::fakes::InMemoryServerDatabaseRepository::default());
    let database_port = Arc::new(domain_databases::fakes::FakeDatabaseHost::default());
    let databases = Arc::new(app_databases::DatabaseService::new(
        database_hosts.clone(),
        server_databases.clone(),
        database_port.clone(),
        servers.clone(),
        Arc::new(leaf_kernel::fakes::ReverseCipher),
        audit.sink.clone(),
    ));
    let allocation = domain_servers::Allocation::new(
        leaf_kernel::id::AllocationId::new(),
        node.id(),
        "10.0.0.5".parse().expect("a valid address"),
        65500,
    );
    servers
        .create_allocation(&allocation)
        .await
        .expect("allocation stored");
    let tasks = Arc::new(domain_operations::fakes::InMemoryTaskRepository::default());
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
        backups.clone(),
        restores.clone(),
        databases.clone(),
        tasks.clone(),
    )
    .with_template_mailer(notifications);
    let eggs = Arc::new(domain_eggs::fakes::InMemoryEggRepository::default());
    let configurator = Arc::new(app_servers::configuration::ServerConfigurator::new(
        servers.clone(),
        eggs.clone(),
        Arc::new(domain_eggs::fakes::InMemoryEggVariableRepository::default()),
        Arc::new(app_mounts::MountService::new(Arc::new(
            domain_mounts::fakes::InMemoryMountRepository::default(),
        ))),
        gateway.clone(),
    ));
    let provisioning = ProvisioningService::new(
        servers.clone(),
        nodes.clone(),
        gateway.clone(),
        backups.clone(),
        tasks.clone(),
        Arc::new(domain_platform::tools_ports::InMemoryApplicationStore::default()),
        Arc::new(leaf_kernel::clock::SystemClock),
        restores.clone(),
        hosts.clone(),
        destinations.clone(),
        Arc::new(leaf_kernel::fakes::ReverseCipher),
        audit.sink.clone(),
        databases.clone(),
    )
    .with_notifier(notifier.clone())
    .with_configurator(configurator);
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
        restores,
        hosts,
        destinations,
        audit,
        passthrough,
        notifier,
        users,
        mailer,
        templates,
        database_hosts,
        server_databases,
        database_port,
        databases,
        tasks,
        eggs,
    }
}

fn owner() -> Actor {
    let user_id = UserId::new();
    Actor {
        user_id,
        is_admin: false,
        organizations: Vec::new(),
        allowed_nodes: None,
        server_access: None,
        access_token: None,
        audit: domain_audit::AuditContext::user(user_id),
    }
}

fn member_of(user_id: UserId, organization: OrganizationId, role: MemberRole) -> Actor {
    Actor {
        user_id,
        is_admin: false,
        organizations: vec![(organization, role)],
        allowed_nodes: None,
        server_access: None,
        access_token: None,
        audit: domain_audit::AuditContext::user(user_id),
    }
}

fn new_server(node: NodeId) -> NewServer {
    NewServer {
        node_id: node,
        allocation_id: None,
        name: "mine".to_owned(),
        kind: ServerKind::Container,
        spec: spec(),
        hostname: None,
        organization_id: None,
        template_id: None,
        iso_id: None,
        plan_id: None,
        reinstall_limit: 0,
        resource_limits: domain_servers::ResourceLimits::default(),
        feature_limits: domain_servers::FeatureLimits::default(),
        bandwidth_gb: 0,
        ipv6: false,
        egg_id: None,
        startup: None,
        egg_variables: std::collections::BTreeMap::new(),
        pool: None,
        location: None,
    }
}

/// Seed a database host linked to `node` and one database for `server`, with
/// the matching remote objects on the fake host.
async fn seed_database(
    fixture: &Fixture,
    node: NodeId,
    server: ServerId,
) -> (DatabaseHostId, String) {
    let host = DatabaseHost::new(
        DatabaseHostId::new(),
        "db-a".to_owned(),
        "10.0.0.9".to_owned(),
        3306,
        "root".to_owned(),
        "ciphertext".to_owned(),
        10,
        [node],
    )
    .expect("a valid host");
    fixture
        .database_hosts
        .create(&host)
        .await
        .expect("host stored");
    let database = ServerDatabase::new(
        ServerDatabaseId::new(),
        server,
        host.id(),
        "abcd1234_app".to_owned(),
        "abcd1234_app".to_owned(),
        "ciphertext".to_owned(),
        "%".to_owned(),
        None,
    )
    .expect("a valid database");
    fixture
        .server_databases
        .create(&database)
        .await
        .expect("database stored");
    fixture
        .database_port
        .create_database(&host, "admin-pw", database.name())
        .await
        .expect("remote database");
    fixture
        .database_port
        .create_user(
            &host,
            "admin-pw",
            database.username(),
            database.remote(),
            "secret",
        )
        .await
        .expect("remote user");
    (host.id(), database.name().to_owned())
}

#[tokio::test]
async fn concurrent_creates_do_not_oversubscribe_the_last_capacity() {
    let fixture = fixture(NodeStatus::Online).await;
    let mut node = fixture.nodes.list().await.expect("lists")[0].clone();
    node.set_capacity(1024, 10);
    fixture.nodes.update(&node).await.expect("updated");
    let actor = owner();

    let (first, second) = tokio::join!(
        fixture.service.create(actor.clone(), new_server(node.id())),
        fixture.service.create(actor, new_server(node.id())),
    );
    let accepted = [first, second].into_iter().flatten().count();

    assert_eq!(accepted, 1, "one create wins the last capacity");
    assert_eq!(
        fixture
            .servers
            .list_by_node(node.id())
            .await
            .expect("lists")
            .len(),
        1
    );
}

#[tokio::test]
async fn creating_a_server_stores_the_hostname_with_lock_and_rescue_off() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let mut request = new_server(node);
    request.hostname = Some("web-1.example.com".to_owned());

    let created = fixture
        .service
        .create(owner(), request)
        .await
        .expect("the server is created");

    assert_eq!(created.hostname(), Some("web-1.example.com"));
    assert!(!created.is_locked());
    assert!(!created.rescue_enabled());
}

#[tokio::test]
async fn creating_a_server_with_an_invalid_hostname_is_rejected() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let mut request = new_server(node);
    request.hostname = Some("-bad.example.com".to_owned());

    let error = fixture
        .service
        .create(owner(), request)
        .await
        .expect_err("the hostname is invalid");

    assert!(
        matches!(error, DomainError::Validation { field, .. } if field == "hostname"),
        "{error}"
    );
    assert_eq!(fixture.servers.list().await.expect("lists"), Vec::new());
}

#[tokio::test]
async fn the_organization_owner_creates_a_server_owned_by_the_organization() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let organization = OrganizationId::new();
    let user = UserId::new();
    let actor = member_of(user, organization, MemberRole::Owner);
    let mut request = new_server(node);
    request.organization_id = Some(organization);

    let created = fixture
        .service
        .create(actor, request)
        .await
        .expect("the organization owner creates a server");

    assert_eq!(created.owner(), ServerOwner::Organization(organization));
    let stored = fixture
        .servers
        .find_by_id(created.id())
        .await
        .expect("lookup works")
        .expect("the server is present");
    assert_eq!(stored.owner(), ServerOwner::Organization(organization));
}

#[tokio::test]
async fn a_plain_member_cannot_create_a_server_for_the_organization() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let organization = OrganizationId::new();
    let user = UserId::new();
    let actor = member_of(user, organization, MemberRole::Member);
    let mut request = new_server(node);
    request.organization_id = Some(organization);

    let error = fixture
        .service
        .create(actor, request)
        .await
        .expect_err("a member may not create an organization server");

    assert!(matches!(error, DomainError::Forbidden), "{error}");
    assert_eq!(fixture.servers.list().await.expect("lists"), Vec::new());
}

#[tokio::test]
async fn an_administrator_creates_a_server_for_any_organization() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let organization = OrganizationId::new();
    let admin = Actor {
        user_id: UserId::new(),
        is_admin: true,
        organizations: Vec::new(),
        allowed_nodes: None,
        server_access: None,
        access_token: None,
        audit: domain_audit::AuditContext::user(UserId::new()),
    };
    let mut request = new_server(node);
    request.organization_id = Some(organization);

    let created = fixture
        .service
        .create(admin, request)
        .await
        .expect("an administrator creates a server for any organization");

    assert_eq!(created.owner(), ServerOwner::Organization(organization));
}

#[tokio::test]
async fn node_reset_recovery_only_touches_servers_on_that_node() {
    let fixture = fixture(NodeStatus::Online).await;
    let first = fixture.nodes.list().await.expect("lists")[0].id();
    let second_node = Node::new(
        NodeId::new(),
        "node-b".to_owned(),
        "10.0.0.6".to_owned(),
        7171,
        "rack-b".to_owned(),
        NodeStatus::Online,
    )
    .expect("a valid node");
    fixture.nodes.create(&second_node).await.expect("stored");
    let mut on_first = provisioned(owner().user_id, first);
    on_first.start_install().expect("installing");
    fixture.servers.create(&on_first).await.expect("stored");
    let mut on_second = provisioned(owner().user_id, second_node.id());
    on_second.start_install().expect("installing");
    fixture.servers.create(&on_second).await.expect("stored");

    fixture
        .provisioning
        .recover_node_reset(first)
        .await
        .expect("recovered");

    let first_after = fixture
        .servers
        .find_by_id(on_first.id())
        .await
        .expect("lookup")
        .expect("exists");
    let second_after = fixture
        .servers
        .find_by_id(on_second.id())
        .await
        .expect("lookup")
        .expect("exists");
    assert_eq!(first_after.status(), ServerStatus::ReinstallFailed);
    assert_eq!(second_after.status(), ServerStatus::Installing);
}

#[tokio::test]
async fn reporting_a_node_reset_enqueues_recovery() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();

    fixture
        .service
        .report_node_reset(node)
        .await
        .expect("queued");

    assert!(
        fixture
            .jobs
            .enqueued()
            .iter()
            .any(|job| matches!(job, Job::NodeReset { node_id } if *node_id == node)),
        "the recovery job is queued"
    );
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
        server_access: None,
        access_token: None,
        audit: domain_audit::AuditContext::user(UserId::new()),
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
        server_access: None,
        access_token: None,
        audit: domain_audit::AuditContext::user(UserId::new()),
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
    let message = error.to_string();
    assert!(message.contains("node-a"), "{message}");
    assert!(message.contains("offline"), "{message}");
    assert!(fixture.jobs.enqueued().is_empty(), "nothing was enqueued");
}

#[tokio::test]
async fn creating_without_a_free_allocation_is_a_conflict() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = Node::new(
        NodeId::new(),
        "node-b".to_owned(),
        "10.0.0.6".to_owned(),
        7172,
        "rack-b".to_owned(),
        NodeStatus::Online,
    )
    .expect("a valid node");
    fixture
        .nodes
        .create(&node)
        .await
        .expect("the node is stored");

    let error = fixture
        .service
        .create(owner(), new_server(node.id()))
        .await
        .expect_err("no free allocation exists on the node");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
    let message = error.to_string();
    assert!(message.contains("node-b"), "{message}");
    assert!(message.contains("allocation"), "{message}");
    assert!(
        fixture.servers.list().await.expect("lists").is_empty(),
        "no server record is created"
    );
    assert!(fixture.jobs.enqueued().is_empty(), "nothing is enqueued");
}

#[tokio::test]
async fn capacity_conflict_names_the_node_and_the_blocking_resource() {
    let fixture = fixture(NodeStatus::Online).await;
    let mut node = fixture.nodes.list().await.expect("lists")[0].clone();
    node.set_capacity(512, 10);
    fixture.nodes.update(&node).await.expect("updated");

    let error = fixture
        .service
        .create(owner(), new_server(node.id()))
        .await
        .expect_err("the node cannot fit the memory request");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
    let message = error.to_string();
    assert!(message.contains("node-a"), "{message}");
    assert!(message.contains("memory"), "{message}");
    assert!(message.contains("1024 MB"), "{message}");
    assert!(message.contains("512 MB"), "{message}");
    assert!(
        fixture.servers.list().await.expect("lists").is_empty(),
        "no server record is created"
    );
}

#[tokio::test]
async fn selecting_a_node_without_a_free_allocation_names_the_missing_allocation() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let holder = provisioned(UserId::new(), node);
    fixture.servers.create(&holder).await.expect("stored");
    let free = fixture
        .servers
        .list_allocations(node)
        .await
        .expect("lists")
        .into_iter()
        .find(Allocation::is_free)
        .expect("the fixture seeds a free allocation");
    fixture
        .servers
        .bind_allocation(free.id(), holder.id())
        .await
        .expect("bound");

    let error = fixture
        .service
        .select_node(1, 128, 1)
        .await
        .expect_err("no viable node has a free allocation");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
    assert!(error.to_string().contains("allocation"), "{error}");
}

#[tokio::test]
async fn power_and_lifecycle_actions_are_refused_while_the_node_is_in_maintenance() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let actor = owner();
    let server = provisioned(actor.user_id, node);
    fixture.servers.create(&server).await.expect("stored");
    let mut stored_node = fixture
        .nodes
        .find_by_id(node)
        .await
        .expect("reads")
        .expect("the node exists");
    stored_node.set_status(NodeStatus::Maintenance);
    fixture.nodes.update(&stored_node).await.expect("updated");

    let power = fixture
        .service
        .power(actor.clone(), server.id(), PowerAction::Stop)
        .await
        .expect_err("a maintenance node refuses power actions");
    assert!(matches!(power, DomainError::Conflict(_)), "{power}");

    let hostname = fixture
        .service
        .set_hostname(actor, server.id(), "host.example.com".to_owned())
        .await
        .expect_err("a maintenance node refuses lifecycle actions");
    assert!(matches!(hostname, DomainError::Conflict(_)), "{hostname}");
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
        fixture.restores.clone(),
        fixture.hosts.clone(),
        fixture.destinations.clone(),
        Arc::new(leaf_kernel::fakes::ReverseCipher),
        fixture.audit.sink.clone(),
        fixture.databases.clone(),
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
        fixture.restores.clone(),
        fixture.hosts.clone(),
        fixture.destinations.clone(),
        Arc::new(leaf_kernel::fakes::ReverseCipher),
        fixture.audit.sink.clone(),
        fixture.databases.clone(),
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
async fn deletion_drops_databases_and_resets_bound_allocations() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let actor = owner();
    let server = provisioned(actor.user_id, node);
    fixture.servers.create(&server).await.expect("stored");
    let allocation = Allocation::new(
        AllocationId::new(),
        node,
        "10.0.0.5".parse().expect("an address"),
        25565,
    );
    fixture
        .servers
        .create_allocation(&allocation)
        .await
        .expect("stored");
    fixture
        .servers
        .bind_allocation(allocation.id(), server.id())
        .await
        .expect("bound");
    let mut bound = fixture
        .servers
        .find_allocation(allocation.id())
        .await
        .expect("reads")
        .expect("present");
    bound.set_notes("keep".to_owned());
    bound.set_locked(true);
    bound.set_show_port(false);
    bound.set_alias(Some("play".to_owned()));
    bound.set_primary(true);
    fixture
        .servers
        .update_allocation(&bound)
        .await
        .expect("updated");
    let (host_id, database_name) = seed_database(&fixture, node, server.id()).await;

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
            .expect("reads")
            .is_none()
    );
    assert!(
        !fixture
            .database_port
            .database_exists(host_id, &database_name),
        "the database is dropped from its host"
    );
    assert!(
        !fixture.database_port.user_exists(host_id, &database_name),
        "the database user is dropped from its host"
    );
    let remaining = fixture
        .server_databases
        .list_by_server(server.id())
        .await
        .expect("lists");
    assert_eq!(remaining, Vec::<domain_databases::ServerDatabase>::new());
    let freed = fixture
        .servers
        .find_allocation(allocation.id())
        .await
        .expect("reads")
        .expect("present");
    assert!(freed.is_free());
    assert_eq!(freed.notes(), "");
    assert_eq!(freed.alias(), None);
    assert!(!freed.is_locked());
    assert!(!freed.is_primary());
    assert!(freed.show_port());
}

#[tokio::test]
async fn failed_deletion_keeps_databases_and_allocations() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let actor = owner();
    let server = provisioned(actor.user_id, node);
    fixture.servers.create(&server).await.expect("stored");
    let allocation = Allocation::new(
        AllocationId::new(),
        node,
        "10.0.0.5".parse().expect("an address"),
        25565,
    );
    fixture
        .servers
        .create_allocation(&allocation)
        .await
        .expect("stored");
    fixture
        .servers
        .bind_allocation(allocation.id(), server.id())
        .await
        .expect("bound");
    let (host_id, database_name) = seed_database(&fixture, node, server.id()).await;
    fixture.gateway.refuse("the node is gone");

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
        .expect("the handler records the failure");

    let stored = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("reads")
        .expect("the server remains");
    assert_eq!(stored.status(), ServerStatus::Error);
    assert!(
        fixture
            .database_port
            .database_exists(host_id, &database_name),
        "a failed deletion leaves the database on its host"
    );
    assert_eq!(
        fixture
            .server_databases
            .list_by_server(server.id())
            .await
            .expect("lists")
            .len(),
        1
    );
    let still_bound = fixture
        .servers
        .find_allocation(allocation.id())
        .await
        .expect("reads")
        .expect("present");
    assert_eq!(still_bound.server_id(), Some(server.id()));
}

#[tokio::test]
async fn force_delete_drops_databases_and_resets_allocations() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let actor = owner();
    let server = provisioned(actor.user_id, node);
    fixture.servers.create(&server).await.expect("stored");
    let allocation = Allocation::new(
        AllocationId::new(),
        node,
        "10.0.0.5".parse().expect("an address"),
        25565,
    );
    fixture
        .servers
        .create_allocation(&allocation)
        .await
        .expect("stored");
    fixture
        .servers
        .bind_allocation(allocation.id(), server.id())
        .await
        .expect("bound");
    let (host_id, database_name) = seed_database(&fixture, node, server.id()).await;

    let (removed, node_error) = fixture
        .service
        .force_delete(admin(), server.id())
        .await
        .expect("force deletion succeeds");

    assert_eq!(removed.id(), server.id());
    assert!(node_error.is_none());
    assert!(
        fixture
            .servers
            .find_by_id(server.id())
            .await
            .expect("reads")
            .is_none()
    );
    assert!(
        !fixture
            .database_port
            .database_exists(host_id, &database_name)
    );
    assert!(!fixture.database_port.user_exists(host_id, &database_name));
    let remaining = fixture
        .server_databases
        .list_by_server(server.id())
        .await
        .expect("lists");
    assert_eq!(remaining, Vec::<domain_databases::ServerDatabase>::new());
    let freed = fixture
        .servers
        .find_allocation(allocation.id())
        .await
        .expect("reads")
        .expect("present");
    assert!(freed.is_free());
    assert_eq!(freed.notes(), "");
    assert_eq!(freed.alias(), None);
    assert!(!freed.is_locked());
    assert!(!freed.is_primary());
    assert!(freed.show_port());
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
async fn starting_an_instance_missing_from_the_node_reports_not_found() {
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
    fixture
        .gateway
        .refuse_with(DomainError::not_found("instance"));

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
        .expect("the handler records the failure");

    let stored = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("the lookup works")
        .expect("the server exists");
    assert_eq!(stored.status(), ServerStatus::Error);
    assert_eq!(stored.error_reason(), Some("instance not found"));

    let history = fixture
        .service
        .power_history(actor, server.id())
        .await
        .expect("the owner reads the history");
    let failed = history.last().expect("the start record");
    assert_eq!(failed.status(), PowerActionStatus::Failed);
    assert_eq!(failed.error(), Some("instance not found"));
}

#[tokio::test]
async fn restarting_a_running_server_keeps_it_running() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let actor = owner();
    let server = provisioned(actor.user_id, node);
    fixture.servers.create(&server).await.expect("stored");

    fixture
        .service
        .power(actor.clone(), server.id(), PowerAction::Restart)
        .await
        .expect("a running server restarts");
    fixture
        .provisioning
        .run(Job::Power {
            server_id: server.id(),
            action: PowerAction::Restart,
        })
        .await
        .expect("the handler runs");

    let stored = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("the lookup works")
        .expect("the server exists");
    assert_eq!(stored.status(), ServerStatus::Running);
    assert_eq!(stored.error_reason(), None);

    let history = fixture
        .service
        .power_history(actor, server.id())
        .await
        .expect("the owner reads the history");
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].status(), PowerActionStatus::Completed);
    assert!(
        fixture
            .gateway
            .calls()
            .iter()
            .any(|call| call == "power:fake-container:Restart"),
        "{:?}",
        fixture.gateway.calls()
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
async fn game_power_action_pushes_configuration_before_powering() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let egg = EggId::new();
    fixture
        .eggs
        .create(
            &domain_eggs::Egg::new(
                egg,
                domain_eggs::EggSpec {
                    name: "Paper".to_owned(),
                    docker_images: vec!["ghcr.io/pelican-eggs/yolks:java_25".to_owned()],
                    startup_commands: vec!["java -jar server.jar".to_owned()],
                    install_script: Some(domain_eggs::InstallScript {
                        container: "ghcr.io/pelican-eggs/installers:alpine".to_owned(),
                        entrypoint: "ash".to_owned(),
                        privileged: false,
                        script: "echo install\n".to_owned(),
                    }),
                    ..Default::default()
                },
            )
            .expect("a valid egg"),
        )
        .await
        .expect("the egg is stored");
    let mut request = new_server(node);
    request.kind = ServerKind::Game;
    request.egg_id = Some(egg);
    request.startup = Some("java -jar server.jar".to_owned());
    let created = fixture
        .service
        .create(actor.clone(), request)
        .await
        .expect("created");
    fixture
        .provisioning
        .run(Job::Provision {
            server: created.clone(),
        })
        .await
        .expect("the provision job runs");

    fixture
        .service
        .power(actor, created.id(), PowerAction::Restart)
        .await
        .expect("a running game server restarts");
    fixture
        .provisioning
        .run(Job::Power {
            server_id: created.id(),
            action: PowerAction::Restart,
        })
        .await
        .expect("the handler runs");

    let calls = fixture.gateway.calls();
    let config_index = calls
        .iter()
        .position(|call| call == "update_instance_config fake-game 1024")
        .unwrap_or_else(|| panic!("the configuration is pushed: {calls:?}"));
    let power_index = calls
        .iter()
        .position(|call| call == "power:fake-game:Restart")
        .unwrap_or_else(|| panic!("the power action is sent: {calls:?}"));
    assert!(
        config_index < power_index,
        "the configuration is pushed before powering: {calls:?}"
    );
    let configs = fixture.gateway.instance_configs();
    let (provider, config) = configs.last().expect("the configuration is sent");
    assert_eq!(provider, "fake-game");
    assert_eq!(
        config.extras.get("name").map(String::as_str),
        Some("mine"),
        "the update carries the server's provider extras"
    );
    assert!(
        config
            .extras
            .get("install_script")
            .is_some_and(|script| script.contains("echo install")),
        "the update carries the egg's install script"
    );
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
        fixture.restores.clone(),
        fixture.hosts.clone(),
        fixture.destinations.clone(),
        Arc::new(leaf_kernel::fakes::ReverseCipher),
        fixture.audit.sink.clone(),
        fixture.databases.clone(),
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
        server_access: None,
        access_token: None,
        audit: domain_audit::AuditContext::user(UserId::new()),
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
    assert_eq!(fixture.jobs.enqueued().len(), 0);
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
    assert_eq!(rebuilding.status(), ServerStatus::Installing);

    let job = fixture.jobs.enqueued().remove(0);
    fixture.provisioning.run(job).await.expect("the job runs");
    let done = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup succeeds")
        .expect("the server is present");
    assert_eq!(done.status(), ServerStatus::Stopped);
    assert_eq!(done.spec().image(), "alpine");
    assert_eq!(done.template_id(), None);
}

#[tokio::test]
async fn install_outcomes_and_restart_recovery_move_install_states() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();

    let mut running = provisioned(actor.user_id, node);
    running.begin_reinstall(true).expect("installing");
    fixture.servers.create(&running).await.expect("stored");

    let done = fixture
        .provisioning
        .report_install_outcome(running.id(), None)
        .await
        .expect("reported")
        .expect("present");
    assert_eq!(done.status(), ServerStatus::Running);

    let mut failing = provisioned(actor.user_id, node);
    failing.begin_reinstall(true).expect("installing");
    fixture.servers.create(&failing).await.expect("stored");
    let failed = fixture
        .provisioning
        .report_install_outcome(failing.id(), Some("script failed".to_owned()))
        .await
        .expect("reported")
        .expect("present");
    assert_eq!(failed.status(), ServerStatus::ReinstallFailed);
    assert_eq!(failed.error_reason(), Some("script failed"));

    let mut interrupted = provisioned(actor.user_id, node);
    interrupted.begin_reinstall(true).expect("installing");
    fixture.servers.create(&interrupted).await.expect("stored");
    let recovered = fixture
        .provisioning
        .recover_interrupted_installs()
        .await
        .expect("recovered");
    assert_eq!(recovered, 1);
    let stored = fixture
        .servers
        .find_by_id(interrupted.id())
        .await
        .expect("reads")
        .expect("present");
    assert_eq!(stored.status(), ServerStatus::ReinstallFailed);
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
    let restore = RestoreRecord::pending(
        RestoreId::new(),
        server.id(),
        Some(backup.id()),
        None,
        Some("/backups/a.tar".to_owned()),
        false,
        jiff::Timestamp::now(),
    );
    fixture
        .restores
        .create(&restore)
        .await
        .expect("restore record stored");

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
    let restore = fixture
        .restores
        .list_by_server(server.id())
        .await
        .expect("restore records list");
    assert_eq!(restore.len(), 1);
    assert_eq!(restore[0].status(), RestoreStatus::Completed);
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
        fixture.restores.clone(),
        fixture.hosts.clone(),
        fixture.destinations.clone(),
        Arc::new(leaf_kernel::fakes::ReverseCipher),
        fixture.audit.sink.clone(),
        fixture.databases.clone(),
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
        fixture.restores.clone(),
        fixture.hosts.clone(),
        fixture.destinations.clone(),
        Arc::new(leaf_kernel::fakes::ReverseCipher),
        fixture.audit.sink.clone(),
        fixture.databases.clone(),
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
async fn a_completed_migration_records_an_activity_entry() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let source = fixture.nodes.list().await.expect("lists")[0].id();
    let destination = Node::new(
        NodeId::new(),
        "node-b".to_owned(),
        "10.0.0.6".to_owned(),
        7171,
        "rack-b".to_owned(),
        NodeStatus::Online,
    )
    .expect("a valid node");
    fixture.nodes.create(&destination).await.expect("stored");
    let mut server = provisioned(actor.user_id, source);
    server
        .begin_migrate(destination.id())
        .expect("migration starts");
    fixture.servers.create(&server).await.expect("stored");

    fixture
        .provisioning
        .run(Job::Migrate {
            server_id: server.id(),
            live: true,
        })
        .await
        .expect("the job runs");

    let entries = domain_audit::AuditRepository::query(
        fixture.audit.repository.as_ref(),
        &domain_audit::AuditQuery {
            event: Some(domain_audit::AuditEvent::ServerMigrationSucceeded),
            ..domain_audit::AuditQuery::default()
        },
        &domain_audit::AuditScope::Global {
            allowed_nodes: None,
        },
    )
    .await
    .expect("audit");
    assert_ne!(entries.entries(), []);
    let activity = domain_audit::AuditRepository::query_activity(
        fixture.audit.repository.as_ref(),
        &domain_audit::ActivityQuery {
            event: Some(domain_audit::AuditEvent::ServerMigrationComplete),
            ..domain_audit::ActivityQuery::default()
        },
        &domain_audit::ActivityScope::Global,
    )
    .await
    .expect("activity");
    let record = activity
        .entries()
        .first()
        .expect("migration completion recorded");
    assert_eq!(
        record.subjects(),
        &[domain_audit::AuditSubject::server(
            server.id(),
            Some("mine".to_owned())
        )]
    );
}

#[tokio::test]
async fn a_rebuild_records_a_reinstall_entry() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let server = provisioned(actor.user_id, node);
    fixture.servers.create(&server).await.expect("stored");

    fixture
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

    let page = domain_audit::AuditRepository::query_activity(
        fixture.audit.repository.as_ref(),
        &domain_audit::ActivityQuery {
            event: Some(domain_audit::AuditEvent::ServerRebuild),
            ..domain_audit::ActivityQuery::default()
        },
        &domain_audit::ActivityScope::Global,
    )
    .await
    .expect("activity");
    assert!(
        !page.entries().is_empty(),
        "the rebuild activity entry is recorded"
    );
}

#[tokio::test]
async fn game_server_reinstall_reruns_the_install_script() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let server = game_server(actor.user_id, node);
    fixture.servers.create(&server).await.expect("stored");

    let accepted = fixture
        .service
        .reinstall(actor.clone(), server.id())
        .await
        .expect("accepted");
    assert_eq!(accepted.status(), ServerStatus::Installing);
    assert_eq!(accepted.reinstall_count(), 1);

    let jobs = fixture.jobs.take();
    let job = jobs
        .into_iter()
        .find(|job| matches!(job, Job::Rebuild { server_id, .. } if *server_id == server.id()))
        .expect("a rebuild job is enqueued");
    assert!(
        matches!(
            &job,
            Job::Rebuild {
                template,
                root_password,
                ..
            } if template.is_empty() && root_password.is_empty()
        ),
        "{job:?}"
    );
    fixture.provisioning.run(job).await.expect("the job runs");

    let stored = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("reads")
        .expect("exists");
    assert_eq!(stored.status(), ServerStatus::Running);
    assert!(
        fixture
            .gateway
            .calls()
            .iter()
            .any(|call| call == "run_install_script fake-game"),
        "{:?}",
        fixture.gateway.calls()
    );
}

#[tokio::test]
async fn reinstall_refuses_a_non_game_server() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let server = provisioned(actor.user_id, node);
    fixture.servers.create(&server).await.expect("stored");

    let error = fixture
        .service
        .reinstall(actor, server.id())
        .await
        .expect_err("refused");
    assert!(matches!(error, DomainError::Validation { .. }), "{error}");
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
        server_access: None,
        access_token: None,
        audit: domain_audit::AuditContext::user(UserId::new()),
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
        server_access: None,
        access_token: None,
        audit: domain_audit::AuditContext::user(user),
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
async fn first_install_completion_notifies_the_owner() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let server = Server::new(
        ServerId::new(),
        ServerOwner::User(actor.user_id),
        node,
        "mine".to_owned(),
        ServerKind::Container,
        spec(),
    )
    .expect("a valid server");
    fixture.servers.create(&server).await.expect("stored");

    fixture
        .provisioning
        .run(Job::Provision {
            server: server.clone(),
        })
        .await
        .expect("the provision job runs");

    let events = fixture.notifier.delivered_to(actor.user_id);
    assert!(
        events.iter().any(|event| matches!(
            event,
            domain_notifications::NotificationEvent::InstallCompleted {
                server_id,
                server_name,
            } if *server_id == server.id() && server_name == "mine"
        )),
        "the owner receives the install completion notification: {events:?}"
    );
}

#[tokio::test]
async fn reported_install_outcomes_distinguish_install_from_reinstall() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();

    let mut first = Server::new(
        ServerId::new(),
        ServerOwner::User(actor.user_id),
        node,
        "first".to_owned(),
        ServerKind::Container,
        spec(),
    )
    .expect("a valid server");
    first.start_install().expect("install starts");
    fixture.servers.create(&first).await.expect("stored");
    fixture
        .provisioning
        .report_install_outcome(first.id(), None)
        .await
        .expect("reported");

    let mut reinstalled = provisioned(actor.user_id, node);
    reinstalled.begin_reinstall(true).expect("reinstall starts");
    fixture.servers.create(&reinstalled).await.expect("stored");
    fixture
        .provisioning
        .report_install_outcome(reinstalled.id(), None)
        .await
        .expect("reported");

    let events = fixture.notifier.delivered_to(actor.user_id);
    assert!(
        events.iter().any(|event| matches!(
            event,
            domain_notifications::NotificationEvent::InstallCompleted { server_id, .. }
                if *server_id == first.id()
        )),
        "the first install reports install completion: {events:?}"
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            domain_notifications::NotificationEvent::ReinstallCompleted { server_id, .. }
                if *server_id == reinstalled.id()
        )),
        "the reinstall reports reinstall completion: {events:?}"
    );
}

#[tokio::test]
async fn reinstall_job_completion_notifies_the_owner() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let mut server = provisioned(actor.user_id, node);
    server.begin_reinstall(true).expect("reinstall starts");
    fixture.servers.create(&server).await.expect("stored");

    fixture
        .provisioning
        .run(Job::Rebuild {
            server_id: server.id(),
            template: "alpine".to_owned(),
            root_password: "Long-enough1".to_owned(),
            hostname: None,
        })
        .await
        .expect("the rebuild job runs");

    let events = fixture.notifier.delivered_to(actor.user_id);
    assert!(
        events.iter().any(|event| matches!(
            event,
            domain_notifications::NotificationEvent::ReinstallCompleted { server_id, .. }
                if *server_id == server.id()
        )),
        "the owner receives the reinstall completion notification: {events:?}"
    );
}

#[tokio::test]
async fn restore_completion_notifies_the_owner() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let mut server = provisioned(actor.user_id, node);
    server.begin_restore().expect("restore starts");
    fixture.servers.create(&server).await.expect("stored");

    fixture
        .provisioning
        .run(Job::Restore {
            server_id: server.id(),
            backup_id: None,
            archive: "/backups/a.tar".to_owned(),
        })
        .await
        .expect("the restore job runs");

    let events = fixture.notifier.delivered_to(actor.user_id);
    assert!(
        events.iter().any(|event| matches!(
            event,
            domain_notifications::NotificationEvent::RestoreCompleted { server_id, .. }
                if *server_id == server.id()
        )),
        "the owner receives the restore completion notification: {events:?}"
    );
}

#[tokio::test]
async fn restore_failure_notifies_the_owner_with_the_reason() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let unknown_node = NodeId::new();
    let mut server = provisioned(actor.user_id, unknown_node);
    server.begin_restore().expect("restore starts");
    fixture.servers.create(&server).await.expect("stored");

    fixture
        .provisioning
        .run(Job::Restore {
            server_id: server.id(),
            backup_id: None,
            archive: "/backups/a.tar".to_owned(),
        })
        .await
        .expect("the restore job records the failure");

    let events = fixture.notifier.delivered_to(actor.user_id);
    assert!(
        events.iter().any(|event| matches!(
            event,
            domain_notifications::NotificationEvent::RestoreFailed {
                server_id,
                server_name,
                reason,
            } if *server_id == server.id()
                && server_name == "mine"
                && !reason.is_empty()
        )),
        "the owner receives the restore failure notification: {events:?}"
    );
}

#[tokio::test]
async fn creating_from_configuration_matches_kind_resources_and_startup() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let egg = EggId::new();
    let configuration = ServerConfiguration::new(
        "game-template".to_owned(),
        ServerKind::Game,
        spec(),
        Some("java -jar server.jar".to_owned()),
        Some(egg),
        BTreeMap::from([("MEMORY".to_owned(), "1G".to_owned())]),
        FeatureLimits::new(1, 2, 3),
    )
    .expect("a valid configuration");
    let admin = Actor {
        user_id: UserId::new(),
        is_admin: true,
        organizations: Vec::new(),
        allowed_nodes: None,
        server_access: None,
        access_token: None,
        audit: domain_audit::AuditContext::user(UserId::new()),
    };

    let created = fixture
        .service
        .create_from_configuration(
            admin.clone(),
            NewServerFromConfiguration {
                node_id: node,
                name: Some("restored-game".to_owned()),
                configuration: configuration.clone(),
            },
        )
        .await
        .expect("the administrator creates the server");
    assert_eq!(created.name(), "restored-game");
    assert_eq!(created.kind(), ServerKind::Game);
    assert_eq!(created.spec().cores(), 2);
    assert_eq!(created.spec().memory_mb(), 1024);
    assert_eq!(created.spec().disk_gb(), 10);
    assert_eq!(created.startup(), Some("java -jar server.jar"));
    assert_eq!(created.egg_id(), Some(egg));
    assert_eq!(created.variable_value("MEMORY"), Some("1G"));
    assert_eq!(created.feature_limits().backups(), 3);
    assert_eq!(created.status(), ServerStatus::Provisioning);

    let refused = fixture
        .service
        .create_from_configuration(
            owner(),
            NewServerFromConfiguration {
                node_id: node,
                name: None,
                configuration,
            },
        )
        .await
        .expect_err("a non-administrator cannot import a configuration");
    assert!(matches!(refused, DomainError::Forbidden), "{refused}");
}

#[expect(
    clippy::too_many_lines,
    reason = "the test seeds an orphaned backup, creates the server, provisions it, and checks the restore record"
)]
#[tokio::test]
async fn creating_from_an_orphaned_backup_restores_after_provisioning() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let admin = Actor {
        user_id: UserId::new(),
        is_admin: true,
        organizations: Vec::new(),
        allowed_nodes: None,
        server_access: None,
        access_token: None,
        audit: domain_audit::AuditContext::user(UserId::new()),
    };
    let ciphertext = leaf_kernel::fakes::ReverseCipher
        .encrypt(
            &serde_json::to_string(&BTreeMap::from([(
                "root".to_owned(),
                "/backups".to_owned(),
            )]))
            .expect("json"),
        )
        .expect("encrypted");
    let host = BackupHost::new(
        domain_backups::BackupHostId::new(),
        "local".to_owned(),
        BackupHostSchema::NodeLocal,
        ciphertext,
        [node],
    )
    .expect("a valid host");
    fixture.hosts.create(&host).await.expect("host stored");

    let egg = EggId::new();
    fixture
        .eggs
        .create(
            &domain_eggs::Egg::new(
                egg,
                domain_eggs::EggSpec {
                    name: "Game Template".to_owned(),
                    docker_images: vec!["ghcr.io/example/java:21".to_owned()],
                    startup_commands: vec!["java -jar server.jar".to_owned()],
                    ..Default::default()
                },
            )
            .expect("a valid egg"),
        )
        .await
        .expect("the egg is stored");
    let configuration = ServerConfiguration::new(
        "game-template".to_owned(),
        ServerKind::Game,
        spec(),
        Some("java -jar server.jar".to_owned()),
        Some(egg),
        BTreeMap::new(),
        FeatureLimits::new(0, 0, 5),
    )
    .expect("a valid configuration");
    let mut backup = Backup::new_hosted(
        BackupId::new(),
        ServerId::new(),
        host.id(),
        "nightly".to_owned(),
        Some(admin.user_id),
        jiff::Timestamp::now(),
    )
    .expect("a valid backup");
    backup.set_configuration(Some(configuration.to_json().expect("json")));
    backup.complete_success(
        "/backups/nightly.tar".to_owned(),
        2048,
        "checksum".to_owned(),
        jiff::Timestamp::now(),
    );
    backup.mark_orphaned();
    fixture
        .backups
        .create(&backup)
        .await
        .expect("backup stored");

    let created = fixture
        .service
        .create_from_backup(
            admin,
            NewServerFromBackup {
                node_id: node,
                name: Some("restored".to_owned()),
                backup_id: backup.id(),
            },
        )
        .await
        .expect("the administrator creates the server from the backup");
    assert_eq!(created.name(), "restored");
    assert_eq!(created.kind(), ServerKind::Game);
    assert_eq!(created.startup(), Some("java -jar server.jar"));

    let pending = fixture
        .restores
        .list_by_server(created.id())
        .await
        .expect("restores list");
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].status(), RestoreStatus::Pending);
    assert_eq!(pending[0].backup_id(), Some(backup.id()));
    assert!(pending[0].truncate());

    let job = fixture.jobs.enqueued().remove(0);
    fixture
        .provisioning
        .run(job)
        .await
        .expect("the provisioning job runs");

    let restored = fixture
        .servers
        .find_by_id(created.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(restored.status(), ServerStatus::Running);
    assert!(
        fixture.gateway.calls().iter().any(
            |call| call.contains("restore_backup_from_store") && call.contains("truncate=true")
        ),
        "{:?}",
        fixture.gateway.calls()
    );
    let completed = fixture
        .restores
        .list_by_server(created.id())
        .await
        .expect("restores list");
    assert_eq!(completed[0].status(), RestoreStatus::Completed);
    let stored_backup = fixture
        .backups
        .find_by_id(backup.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(
        stored_backup.status(),
        &domain_backups::BackupStatus::Restored
    );
}

#[tokio::test]
async fn recover_interrupted_restores_marks_records_and_servers_failed() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let mut server = provisioned(actor.user_id, node);
    server.begin_restore().expect("restore starts");
    fixture.servers.create(&server).await.expect("stored");
    let mut restore = RestoreRecord::pending(
        RestoreId::new(),
        server.id(),
        None,
        None,
        Some("/backups/a.tar".to_owned()),
        false,
        jiff::Timestamp::now(),
    );
    restore.start(jiff::Timestamp::now()).expect("running");
    fixture
        .restores
        .create(&restore)
        .await
        .expect("restore record stored");

    let recovered = fixture
        .provisioning
        .recover_interrupted_restores()
        .await
        .expect("recovered");
    assert_eq!(recovered, 1);

    let stored = fixture
        .restores
        .find_by_id(restore.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(stored.status(), RestoreStatus::Failed);
    assert!(
        stored
            .error()
            .is_some_and(|reason| reason.contains("node restarted")),
        "{:?}",
        stored.error()
    );
    let server = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(server.status(), ServerStatus::Running);
    assert!(
        server
            .error_reason()
            .is_some_and(|reason| reason.contains("node restarted")),
        "{:?}",
        server.error_reason()
    );
}

#[tokio::test]
async fn server_lifecycle_changes_record_activity_with_actor_and_subject() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let server = provisioned(actor.user_id, node);
    fixture.servers.create(&server).await.expect("stored");

    fixture
        .service
        .set_notes_and_tags(actor.clone(), server.id(), Some("note".to_owned()), None)
        .await
        .expect("notes updated");

    let page = domain_audit::AuditRepository::query(
        fixture.audit.repository.as_ref(),
        &domain_audit::AuditQuery {
            event: Some(domain_audit::AuditEvent::ServerUpdated),
            ..domain_audit::AuditQuery::default()
        },
        &domain_audit::AuditScope::Global {
            allowed_nodes: None,
        },
    )
    .await
    .expect("listed");
    let record = page.entries().first().expect("notes recorded");
    assert_eq!(record.actor().user_id(), Some(actor.user_id));
    assert!(record.subjects().iter().any(|subject| subject.kind()
        == domain_audit::SubjectType::Server
        && subject.id() == server.id().to_string()));
    let notes = record
        .changes()
        .iter()
        .find(|change| change.field() == "notes")
        .expect("notes change");
    assert_eq!(notes.current(), Some(&serde_json::json!("note")));
}

#[tokio::test]
async fn batch_transfers_record_activity_with_actor_and_subjects() {
    let fixture = fixture(NodeStatus::Online).await;
    let source = fixture.nodes.list().await.expect("lists")[0].id();
    let target = Node::new(
        NodeId::new(),
        "node-b".to_owned(),
        "10.0.0.6".to_owned(),
        7171,
        "rack-b".to_owned(),
        NodeStatus::Online,
    )
    .expect("a valid node");
    fixture.nodes.create(&target).await.expect("stored");
    let allocation = Allocation::new(
        AllocationId::new(),
        target.id(),
        "10.0.0.6".parse().expect("a valid address"),
        25565,
    );
    fixture
        .servers
        .create_allocation(&allocation)
        .await
        .expect("stored");
    let actor = owner();
    let server = provisioned(actor.user_id, source);
    fixture.servers.create(&server).await.expect("stored");
    let transfer_repo = Arc::new(domain_servers::fakes::InMemoryTransferRepository::default());
    let batch_repo = Arc::new(domain_servers::fakes::InMemoryTransferBatchRepository::default());
    let transfers = app_servers::transfer::TransferService::new(
        fixture.servers.clone(),
        fixture.nodes.clone(),
        transfer_repo,
        batch_repo,
        fixture.gateway.clone(),
        fixture.audit.sink.clone(),
        fixture.backups.clone(),
        Arc::new(leaf_kernel::clock::SystemClock),
        fixture.jobs.clone(),
        Arc::new(leaf_kernel::transfer::TransferSigner::new(
            test_signing(),
            Arc::new(leaf_kernel::clock::SystemClock),
            900,
        )),
    );
    let admin_actor = admin();
    let batch = transfers
        .start_batch(
            &admin_actor,
            source,
            app_servers::transfer::BatchRequest {
                target_node: target.id(),
                servers: vec![server.id()],
                backups: BTreeMap::new(),
            },
        )
        .await
        .expect("started");
    transfers
        .cancel_batch(&admin_actor, batch.id())
        .await
        .expect("cancelled");

    let page = domain_audit::AuditRepository::query_activity(
        fixture.audit.repository.as_ref(),
        &domain_audit::ActivityQuery::default(),
        &domain_audit::ActivityScope::Global,
    )
    .await
    .expect("listed");
    let start = page
        .entries()
        .iter()
        .find(|record| record.event() == domain_audit::AuditEvent::ServerTransferBatch)
        .expect("batch start recorded");
    assert_eq!(
        start.actor().and_then(domain_audit::Actor::user_id),
        Some(admin_actor.user_id)
    );
    assert_eq!(
        start.subjects(),
        &[domain_audit::AuditSubject::server(server.id(), None)]
    );
    let cancel = page
        .entries()
        .iter()
        .find(|record| record.event() == domain_audit::AuditEvent::ServerTransferBatchCancel)
        .expect("batch cancel recorded");
    assert_eq!(
        cancel.actor().and_then(domain_audit::Actor::user_id),
        Some(admin_actor.user_id)
    );
}

fn test_signing() -> Arc<pq_envelope::HybridSigningKey> {
    static KEY: std::sync::LazyLock<Arc<pq_envelope::HybridSigningKey>> =
        std::sync::LazyLock::new(|| {
            Arc::new(
                pq_envelope::IdentityKeypair::generate()
                    .expect("test panel identity")
                    .signing()
                    .clone(),
            )
        });
    Arc::clone(&KEY)
}

#[tokio::test]
async fn starting_a_transfer_mints_a_scoped_expiring_credential() {
    let fixture = fixture(NodeStatus::Online).await;
    let source = fixture.nodes.list().await.expect("lists")[0].id();
    let target = Node::new(
        NodeId::new(),
        "node-b".to_owned(),
        "10.0.0.6".to_owned(),
        7171,
        "rack-b".to_owned(),
        NodeStatus::Online,
    )
    .expect("a valid node");
    fixture.nodes.create(&target).await.expect("stored");
    let actor = owner();
    let server = provisioned(actor.user_id, source);
    fixture.servers.create(&server).await.expect("stored");
    let signer = Arc::new(leaf_kernel::transfer::TransferSigner::new(
        test_signing(),
        Arc::new(leaf_kernel::clock::SystemClock),
        900,
    ));
    let batches = Arc::new(domain_servers::fakes::InMemoryTransferBatchRepository::default());
    let transfers = app_servers::transfer::TransferService::new(
        fixture.servers.clone(),
        fixture.nodes.clone(),
        Arc::new(domain_servers::fakes::InMemoryTransferRepository::default()),
        batches,
        fixture.gateway.clone(),
        fixture.audit.sink.clone(),
        fixture.backups.clone(),
        Arc::new(leaf_kernel::clock::SystemClock),
        fixture.jobs.clone(),
        signer.clone(),
    );
    let admin_actor = admin();

    transfers
        .start(
            &admin_actor,
            server.id(),
            app_servers::transfer::TransferRequest {
                target_node: target.id(),
                allocations: vec![],
                backups: vec![],
            },
        )
        .await
        .expect("started");
    for job in fixture.jobs.take() {
        if let domain_servers::job::Job::Transfer { transfer_id } = job {
            transfers.run_transfer(transfer_id).await.expect("runs");
        }
    }

    let calls = fixture.gateway.calls();
    let call = calls
        .iter()
        .find(|call| call.starts_with("transfer_instance "))
        .expect("the source node is told");
    let credential = call.rsplit(' ').next().expect("the credential is recorded");
    let grant = signer
        .verify_instance_transfer(credential)
        .expect("the credential is signed");
    assert_eq!(grant.instance(), "fake-container");
    assert_eq!(grant.source_node(), source.to_string());
    assert_eq!(grant.target_node(), target.id().to_string());
    assert_eq!(grant.server_id(), server.id());
    assert!(grant.expires_at() > 0);
}
fn game_server(owner: UserId, node: NodeId) -> Server {
    let mut server = Server::new(
        ServerId::new(),
        ServerOwner::User(owner),
        node,
        "game".to_owned(),
        ServerKind::Game,
        spec(),
    )
    .expect("a valid server");
    server.set_provider_id(Some("fake-game".to_owned()));
    server.mark_running().expect("a running server");
    server
}

#[tokio::test]
async fn game_provisioning_installs_and_records_the_install_time() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let mut request = new_server(node);
    request.kind = ServerKind::Game;
    let created = fixture
        .service
        .create(actor, request)
        .await
        .expect("created");

    fixture
        .provisioning
        .run(Job::Provision {
            server: created.clone(),
        })
        .await
        .expect("the provision job runs");

    let stored = fixture
        .servers
        .find_by_id(created.id())
        .await
        .expect("lookup works")
        .expect("the server exists");
    assert_eq!(stored.status(), ServerStatus::Running);
    assert!(stored.is_installed());
    assert!(stored.install_time().is_some());
    let request = fixture
        .gateway
        .instance_requests()
        .into_iter()
        .find(|request| request.kind == "game")
        .expect("the node is asked to create the game server");
    assert_eq!(request.extras.get("name").map(String::as_str), Some("mine"));
    assert!(request.extras.contains_key("invocation"));
    assert!(request.extras.contains_key("environment"));
    assert!(request.extras.contains_key("process_configuration"));
}

#[tokio::test]
async fn game_provisioning_names_the_server_id_as_the_provider_uuid() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let mut request = new_server(node);
    request.kind = ServerKind::Game;
    let created = fixture
        .service
        .create(actor, request)
        .await
        .expect("created");

    fixture
        .provisioning
        .run(Job::Provision {
            server: created.clone(),
        })
        .await
        .expect("the provision job runs");

    let expected = created.id().to_string();
    let request = fixture
        .gateway
        .instance_requests()
        .into_iter()
        .find(|request| request.kind == "game")
        .expect("the node is asked to create the game server");
    assert_eq!(
        request.extras.get("uuid").map(String::as_str),
        Some(expected.as_str()),
        "the node places the game data and Wings under the panel's server id"
    );
}

#[tokio::test]
async fn game_provisioning_writes_the_eula_acceptance_into_the_install_script() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let egg = EggId::new();
    fixture
        .eggs
        .create(
            &domain_eggs::Egg::new(
                egg,
                domain_eggs::EggSpec {
                    name: "Paper".to_owned(),
                    docker_images: vec!["ghcr.io/pelican-eggs/yolks:java_25".to_owned()],
                    startup_commands: vec!["java -jar server.jar".to_owned()],
                    install_script: Some(domain_eggs::InstallScript {
                        container: "ghcr.io/pelican-eggs/installers:alpine".to_owned(),
                        entrypoint: "ash".to_owned(),
                        privileged: false,
                        script: "echo install\n".to_owned(),
                    }),
                    features: vec!["eula".to_owned()],
                    ..Default::default()
                },
            )
            .expect("a valid egg"),
        )
        .await
        .expect("the egg is stored");
    let mut request = new_server(node);
    request.kind = ServerKind::Game;
    request.egg_id = Some(egg);
    request.startup = Some("java -jar server.jar".to_owned());
    let created = fixture
        .service
        .create(actor, request)
        .await
        .expect("created");

    fixture
        .provisioning
        .run(Job::Provision {
            server: created.clone(),
        })
        .await
        .expect("the provision job runs");

    let request = fixture
        .gateway
        .instance_requests()
        .into_iter()
        .find(|request| request.kind == "game")
        .expect("the node is asked to create the game server");
    let script = request
        .extras
        .get("install_script")
        .expect("the install script is sent");
    assert!(script.contains("echo install"), "{script}");
    assert!(script.contains("eula.txt"), "{script}");
    assert!(script.contains("eula=true"), "{script}");
}

#[tokio::test]
async fn game_provisioning_records_an_install_failure() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    fixture.gateway.refuse("script exited 1");
    let mut request = new_server(node);
    request.kind = ServerKind::Game;
    let created = fixture
        .service
        .create(actor, request)
        .await
        .expect("created");

    fixture
        .provisioning
        .run(Job::Provision {
            server: created.clone(),
        })
        .await
        .expect("the provision job runs");

    let stored = fixture
        .servers
        .find_by_id(created.id())
        .await
        .expect("lookup works")
        .expect("the server exists");
    assert_eq!(stored.status(), ServerStatus::InstallFailed);
    assert!(
        stored
            .error_reason()
            .is_some_and(|reason| reason.contains("script exited 1")),
        "{:?}",
        stored.error_reason()
    );
    assert!(!stored.is_installed());
}

#[tokio::test]
async fn game_reinstall_succeeds_and_fails_through_the_node() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();

    let mut server = game_server(actor.user_id, node);
    server.begin_reinstall(true).expect("reinstall starts");
    fixture.servers.create(&server).await.expect("stored");
    fixture
        .provisioning
        .run(Job::Rebuild {
            server_id: server.id(),
            template: String::new(),
            root_password: String::new(),
            hostname: None,
        })
        .await
        .expect("the rebuild job runs");
    let stored = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup works")
        .expect("the server exists");
    assert_eq!(stored.status(), ServerStatus::Running);
    assert!(
        fixture
            .gateway
            .calls()
            .iter()
            .any(|call| call == "run_install_script fake-game")
    );

    let mut failing = game_server(actor.user_id, node);
    failing.begin_reinstall(true).expect("reinstall starts");
    fixture.servers.create(&failing).await.expect("stored");
    fixture
        .gateway
        .set_install_failure(Some("reinstall failed"));
    fixture
        .provisioning
        .run(Job::Rebuild {
            server_id: failing.id(),
            template: String::new(),
            root_password: String::new(),
            hostname: None,
        })
        .await
        .expect("the rebuild job runs");
    let stored = fixture
        .servers
        .find_by_id(failing.id())
        .await
        .expect("lookup works")
        .expect("the server exists");
    assert_eq!(stored.status(), ServerStatus::ReinstallFailed);
    assert!(
        stored
            .error_reason()
            .is_some_and(|reason| reason.contains("reinstall failed")),
        "{:?}",
        stored.error_reason()
    );
}

#[tokio::test]
async fn skip_install_scripts_leaves_the_reinstall_script_unrun() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let mut server = game_server(actor.user_id, node);
    server.set_skip_install_scripts(true);
    server.begin_reinstall(true).expect("reinstall starts");
    fixture.servers.create(&server).await.expect("stored");

    fixture
        .provisioning
        .run(Job::Rebuild {
            server_id: server.id(),
            template: String::new(),
            root_password: String::new(),
            hostname: None,
        })
        .await
        .expect("the rebuild job runs");

    let stored = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup works")
        .expect("the server exists");
    assert_eq!(stored.status(), ServerStatus::Running);
    assert!(
        !fixture
            .gateway
            .calls()
            .iter()
            .any(|call| call.starts_with("run_install_script")),
        "{:?}",
        fixture.gateway.calls()
    );
}

#[tokio::test]
async fn suspension_persists_before_contacting_an_unreachable_node() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let admin = admin();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let server = provisioned(actor.user_id, node);
    fixture.servers.create(&server).await.expect("stored");
    fixture.gateway.refuse("the node is unreachable");

    let error = fixture
        .service
        .suspend(admin, server.id())
        .await
        .expect_err("the node failure is reported");
    assert!(matches!(error, DomainError::Unavailable(_)), "{error}");

    let stored = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup works")
        .expect("the server exists");
    assert!(stored.is_suspended());
    assert_eq!(stored.status(), ServerStatus::Suspended);
}

#[tokio::test]
async fn suspension_reaches_a_reachable_node() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let admin = admin();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let server = provisioned(actor.user_id, node);
    fixture.servers.create(&server).await.expect("stored");

    let suspended = fixture
        .service
        .suspend(admin, server.id())
        .await
        .expect("the server suspends");
    assert!(suspended.is_suspended());
    assert_eq!(suspended.status(), ServerStatus::Suspended);
    let calls = fixture.gateway.calls();
    assert!(
        calls
            .iter()
            .any(|call| call == "set_suspended fake-container true"),
        "{calls:?}"
    );
    assert!(
        calls
            .iter()
            .any(|call| call.starts_with("power:fake-container:Stop")),
        "{calls:?}"
    );
}

#[tokio::test]
async fn unsuspending_returns_a_suspended_server_to_stopped() {
    let fixture = fixture(NodeStatus::Online).await;
    let admin = admin();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let server = provisioned(UserId::new(), node);
    fixture.servers.create(&server).await.expect("stored");

    let suspended = fixture
        .service
        .suspend(admin.clone(), server.id())
        .await
        .expect("the server suspends");
    assert_eq!(suspended.status(), ServerStatus::Suspended);

    let unsuspended = fixture
        .service
        .unsuspend(admin, server.id())
        .await
        .expect("the server unsuspends");
    assert!(!unsuspended.is_suspended());
    assert_eq!(unsuspended.status(), ServerStatus::Stopped);
}

#[tokio::test]
async fn game_provisioning_skips_the_install_script_when_marked() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let mut request = new_server(node);
    request.kind = ServerKind::Game;
    let created = fixture
        .service
        .create(actor, request)
        .await
        .expect("created");
    let mut stored = fixture
        .servers
        .find_by_id(created.id())
        .await
        .expect("lookup works")
        .expect("the server exists");
    stored.set_skip_install_scripts(true);
    fixture.servers.update(&stored).await.expect("updated");

    fixture
        .provisioning
        .run(Job::Provision {
            server: created.clone(),
        })
        .await
        .expect("the provision job runs");

    let stored = fixture
        .servers
        .find_by_id(created.id())
        .await
        .expect("lookup works")
        .expect("the server exists");
    assert_eq!(stored.status(), ServerStatus::Running);
    assert!(
        !fixture
            .gateway
            .calls()
            .iter()
            .any(|call| call.starts_with("run_install_script")),
        "{:?}",
        fixture.gateway.calls()
    );
}

#[tokio::test]
async fn private_nodes_are_excluded_from_automatic_placement() {
    let fixture = fixture(NodeStatus::Online).await;
    let mut node = fixture.nodes.list().await.expect("lists")[0].clone();
    node.set_public(false);
    fixture.nodes.update(&node).await.expect("updated");

    let error = fixture
        .service
        .select_node(1, 512, 5)
        .await
        .expect_err("a private node is not placed on automatically");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");

    node.set_public(true);
    fixture.nodes.update(&node).await.expect("updated");
    let selected = fixture
        .service
        .select_node(1, 512, 5)
        .await
        .expect("the public node is selected");
    assert_eq!(selected, node.id());
}

#[tokio::test]
async fn template_and_iso_selection_reaches_the_node_request() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let template = uuid::Uuid::new_v4();
    let iso = uuid::Uuid::new_v4();
    let mut request = new_server(node);
    request.template_id = Some(template);
    request.iso_id = Some(iso);
    let created = fixture
        .service
        .create(owner(), request)
        .await
        .expect("created");

    fixture
        .provisioning
        .run(Job::Provision {
            server: created.clone(),
        })
        .await
        .expect("the provision job runs");

    let requests = fixture.gateway.instance_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(
        requests[0].template_id.as_deref(),
        Some(template.to_string().as_str())
    );
    assert_eq!(
        requests[0].iso_id.as_deref(),
        Some(iso.to_string().as_str())
    );
}

#[tokio::test]
async fn provisioning_creates_a_task_and_closes_it_with_the_outcome() {
    use domain_operations::{TaskFilter, TaskRepository as _, TaskStatus, TaskSubject, TaskType};

    let successful = fixture(NodeStatus::Online).await;
    let node = successful.nodes.list().await.expect("lists")[0].id();
    let created = successful
        .service
        .create(owner(), new_server(node))
        .await
        .expect("created");
    let filter = TaskFilter {
        task_type: Some(TaskType::Provision),
        subject: Some(TaskSubject::Server(created.id())),
        status: None,
        actor: None,
    };
    let queued = successful.tasks.list(&filter).await.expect("tasks");
    assert_eq!(queued.len(), 1);
    assert_eq!(queued[0].status(), TaskStatus::Queued);

    successful
        .provisioning
        .run(Job::Provision {
            server: created.clone(),
        })
        .await
        .expect("the provision job runs");
    let finished = successful.tasks.list(&filter).await.expect("tasks");
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0].status(), TaskStatus::Succeeded);
    assert_eq!(finished[0].progress(), 100);

    let failing = fixture(NodeStatus::Online).await;
    let node = failing.nodes.list().await.expect("lists")[0].id();
    let created = failing
        .service
        .create(owner(), new_server(node))
        .await
        .expect("created");
    failing.gateway.refuse("the image is gone");
    failing
        .provisioning
        .run(Job::Provision {
            server: created.clone(),
        })
        .await
        .expect("the handler records the failure");
    let filter = TaskFilter {
        task_type: Some(TaskType::Provision),
        subject: Some(TaskSubject::Server(created.id())),
        status: None,
        actor: None,
    };
    let failed = failing.tasks.list(&filter).await.expect("tasks");
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].status(), TaskStatus::Failed);
    assert!(
        failed[0]
            .error()
            .is_some_and(|error| error.contains("image")),
        "{:?}",
        failed[0].error()
    );
}

async fn tasks_of(
    tasks: &Arc<domain_operations::fakes::InMemoryTaskRepository>,
    task_type: domain_operations::TaskType,
) -> Vec<domain_operations::Task> {
    use domain_operations::{TaskFilter, TaskRepository as _};
    tasks
        .list(&TaskFilter {
            task_type: Some(task_type),
            ..TaskFilter::default()
        })
        .await
        .expect("tasks")
}

#[tokio::test]
async fn rebuild_clone_resize_and_migrate_record_tasks() {
    use domain_operations::{TaskStatus, TaskType};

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
            "long-enough-password".to_owned(),
            None,
        )
        .await
        .expect("rebuild accepted");
    fixture
        .provisioning
        .run(Job::Rebuild {
            server_id: server.id(),
            template: "alpine".to_owned(),
            root_password: "long-enough-password".to_owned(),
            hostname: None,
        })
        .await
        .expect("rebuild runs");
    let rebuild = tasks_of(&fixture.tasks, TaskType::Rebuild).await;
    assert_eq!(rebuild.len(), 1);
    assert_eq!(rebuild[0].status(), TaskStatus::Succeeded);

    let clone_source = provisioned(actor.user_id, node);
    fixture.servers.create(&clone_source).await.expect("stored");
    fixture
        .service
        .clone(admin(), clone_source.id(), "clone-1".to_owned(), true, None)
        .await
        .expect("clone accepted");
    let clone = tasks_of(&fixture.tasks, TaskType::Clone).await;
    assert_eq!(clone.len(), 1);
    assert_eq!(clone[0].status(), TaskStatus::Succeeded);

    let resized = provisioned(actor.user_id, node);
    fixture.servers.create(&resized).await.expect("stored");
    let larger = ServerSpec::builder()
        .cores(4)
        .memory_mb(2048)
        .disk_gb(20)
        .image("images:alpine/3.22")
        .build()
        .expect("a valid spec");
    fixture
        .service
        .resize(actor.clone(), resized.id(), larger.clone())
        .await
        .expect("resize accepted");
    fixture
        .provisioning
        .run(Job::Resize {
            server_id: resized.id(),
            spec: larger,
        })
        .await
        .expect("resize runs");
    let resize = tasks_of(&fixture.tasks, TaskType::Resize).await;
    assert_eq!(resize.len(), 1);
    assert_eq!(resize[0].status(), TaskStatus::Succeeded);

    let destination = domain_nodes::Node::new(
        NodeId::new(),
        "node-b".to_owned(),
        "10.0.0.6".to_owned(),
        7171,
        "rack-b".to_owned(),
        NodeStatus::Online,
    )
    .expect("a valid node");
    fixture.nodes.create(&destination).await.expect("stored");
    let migrating = provisioned(actor.user_id, node);
    fixture.servers.create(&migrating).await.expect("stored");
    fixture
        .service
        .migrate(admin(), migrating.id(), destination.id(), false)
        .await
        .expect("migrate accepted");
    fixture
        .provisioning
        .run(Job::Migrate {
            server_id: migrating.id(),
            live: false,
        })
        .await
        .expect("migrate runs");
    let migrate = tasks_of(&fixture.tasks, TaskType::Migrate).await;
    assert_eq!(migrate.len(), 1);
    assert_eq!(migrate[0].status(), TaskStatus::Succeeded);
}

#[tokio::test]
async fn rescue_iso_template_and_disk_operations_record_tasks() {
    use domain_operations::{TaskStatus, TaskType};

    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();

    let rescue = provisioned(actor.user_id, node);
    fixture.servers.create(&rescue).await.expect("stored");
    let error = fixture
        .service
        .enable_rescue(actor.clone(), rescue.id(), "rescue-pw".to_owned())
        .await
        .expect_err("the fake node does not serve rescue");
    assert!(matches!(error, DomainError::Unsupported(_)), "{error}");
    let rescue_tasks = tasks_of(&fixture.tasks, TaskType::Rescue).await;
    assert_eq!(rescue_tasks.len(), 1);
    assert_eq!(rescue_tasks[0].status(), TaskStatus::Failed);

    let iso = provisioned(actor.user_id, node);
    fixture.servers.create(&iso).await.expect("stored");
    fixture
        .service
        .attach_iso(
            actor.clone(),
            iso.id(),
            uuid::Uuid::new_v4(),
            domain_servers::CdRomSlot::Primary,
            false,
        )
        .await
        .expect("iso attached");
    let iso_tasks = tasks_of(&fixture.tasks, TaskType::IsoAttach).await;
    assert_eq!(iso_tasks.len(), 1);
    assert_eq!(iso_tasks[0].status(), TaskStatus::Succeeded);

    let disk = provisioned(actor.user_id, node);
    fixture.servers.create(&disk).await.expect("stored");
    let error = fixture
        .service
        .migrate_disk(
            admin(),
            disk.id(),
            "leaf".to_owned(),
            "leaf2".to_owned(),
            None,
        )
        .await
        .expect_err("the fake node does not serve disk migration");
    assert!(matches!(error, DomainError::Unsupported(_)), "{error}");
    let disk_tasks = tasks_of(&fixture.tasks, TaskType::Migrate).await;
    assert_eq!(disk_tasks.len(), 1);
    assert_eq!(disk_tasks[0].status(), TaskStatus::Failed);

    let mut template_source = provisioned(actor.user_id, node);
    template_source.mark_stopped().expect("stopped");
    fixture
        .servers
        .create(&template_source)
        .await
        .expect("stored");
    fixture
        .service
        .create_template_from_server(
            admin(),
            template_source.id(),
            "golden".to_owned(),
            "golden image".to_owned(),
        )
        .await
        .expect("template created");
    let template_tasks = tasks_of(&fixture.tasks, TaskType::TemplateCreate).await;
    assert_eq!(template_tasks.len(), 1);
    assert_eq!(template_tasks[0].status(), TaskStatus::Succeeded);
    assert!(
        fixture
            .gateway
            .calls()
            .iter()
            .any(|call| call == "create_template fake-container golden golden image"),
        "{:?}",
        fixture.gateway.calls()
    );
}

#[tokio::test]
async fn server_lifecycle_messages_render_edited_templates_with_variables() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let mut user = User::new(
        actor.user_id,
        "owner@example.test".parse().expect("a valid email"),
        PasswordHash::from_encoded("$argon2id$v=19$m=19456,t=2,p=1$c2FsdA$ZGlnZXN0")
            .expect("a valid hash"),
        false,
    );
    user.verify_email();
    fixture.users.create(&user).await.expect("user stored");
    for (kind, subject, body) in [
        (
            EmailTemplateKind::ServerCreated,
            "Created {{name}}",
            "{{name}} at {{ip}} on {{hostname}}",
        ),
        (
            EmailTemplateKind::ServerSuspended,
            "Suspended {{name}}",
            "{{name}} at {{ip}} suspended",
        ),
        (
            EmailTemplateKind::ServerUnsuspended,
            "Unsuspended {{name}}",
            "{{name}} at {{ip}} unsuspended",
        ),
    ] {
        let template = EmailTemplate::new(
            EmailTemplateId::new(),
            kind,
            subject.to_owned(),
            body.to_owned(),
        )
        .expect("valid template");
        fixture
            .templates
            .create(&template)
            .await
            .expect("template stored");
    }
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let created = fixture
        .service
        .create(actor, new_server(node))
        .await
        .expect("created");
    fixture
        .service
        .suspend(admin(), created.id())
        .await
        .expect("suspended");
    fixture
        .service
        .unsuspend(admin(), created.id())
        .await
        .expect("unsuspended");

    let messages = fixture.mailer.messages();
    assert_eq!(messages.len(), 3);
    assert_eq!(messages[0].to, "owner@example.test");
    assert_eq!(messages[0].subject, "Created mine");
    assert_eq!(messages[0].body, "mine at 10.0.0.5 on mine");
    assert_eq!(messages[1].subject, "Suspended mine");
    assert_eq!(messages[1].body, "mine at 10.0.0.5 suspended");
    assert_eq!(messages[2].subject, "Unsuspended mine");
    assert_eq!(messages[2].body, "mine at 10.0.0.5 unsuspended");
}

#[tokio::test]
async fn the_worker_restores_a_legacy_destination_backup_from_its_store() {
    let fixture = fixture(NodeStatus::Online).await;
    let actor = owner();
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    let mut server = provisioned(actor.user_id, node);
    server.begin_restore().expect("restoring");
    fixture.servers.create(&server).await.expect("stored");
    let destination = domain_backups::BackupServer::new(
        domain_backups::BackupServerId::new(),
        "local".to_owned(),
        domain_backups::BackupServerKind::Local,
        String::new(),
        "/var/backups".to_owned(),
    )
    .expect("a valid destination");
    fixture
        .destinations
        .create(&destination)
        .await
        .expect("destination stored");
    let mut backup = Backup::new(
        BackupId::new(),
        server.id(),
        None,
        destination.id(),
        domain_backups::BackupType::Full,
        None,
        jiff::Timestamp::now(),
    );
    backup.mark_successful("archive.tar.gz".to_owned(), 100);
    fixture.backups.create(&backup).await.expect("stored");
    let mut restore = RestoreRecord::pending(
        RestoreId::new(),
        server.id(),
        Some(backup.id()),
        None,
        Some("archive.tar.gz".to_owned()),
        true,
        jiff::Timestamp::now(),
    );
    restore.set_destination_id(Some(destination.id()));
    fixture
        .restores
        .create(&restore)
        .await
        .expect("restore record stored");

    fixture
        .provisioning
        .run(Job::Restore {
            server_id: server.id(),
            backup_id: Some(backup.id().as_uuid()),
            archive: "archive.tar.gz".to_owned(),
        })
        .await
        .expect("the restore job runs");

    assert!(
        fixture.gateway.calls().iter().any(|call| {
            call.contains("restore_backup_from_store fake-container")
                && call.contains("node_local archive.tar.gz")
                && call.contains("truncate=true")
        }),
        "{:?}",
        fixture.gateway.calls()
    );
    let stored_backup = fixture
        .backups
        .find_by_id(backup.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(
        stored_backup.status(),
        &domain_backups::BackupStatus::Restored
    );
    let stored_restore = fixture
        .restores
        .find_by_id(restore.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(stored_restore.status(), RestoreStatus::Completed);
    let restored = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(restored.status(), ServerStatus::Running);
}

fn location(
    name: &str,
    purpose: domain_nodes::StorageLocationPurpose,
    free_gb: u64,
) -> domain_nodes::LocationSnapshot {
    let total = 100 * 1_073_741_824;
    let free = free_gb * 1_073_741_824;
    domain_nodes::LocationSnapshot {
        name: name.to_owned(),
        kind: domain_nodes::StorageLocationKind::Directory,
        path: Some(format!("/data/{name}")),
        source: None,
        purpose,
        pool_driver: Some("dir".to_owned()),
        total_bytes: Some(total),
        used_bytes: Some(total.saturating_sub(free)),
        free_bytes: Some(free),
    }
}

async fn record_locations(fixture: &Fixture, locations: Vec<domain_nodes::LocationSnapshot>) {
    let mut node = fixture.nodes.list().await.expect("lists")[0].clone();
    node.record_snapshot(domain_nodes::StatusSnapshot {
        locations,
        ..domain_nodes::StatusSnapshot::default()
    });
    fixture.nodes.update(&node).await.expect("updated");
}

#[tokio::test]
async fn placement_picks_the_location_with_the_most_free_space_that_fits() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    record_locations(
        &fixture,
        vec![
            location(
                "full",
                domain_nodes::StorageLocationPurpose::InstanceDisks,
                1,
            ),
            location(
                "small",
                domain_nodes::StorageLocationPurpose::InstanceDisks,
                15,
            ),
            location(
                "big",
                domain_nodes::StorageLocationPurpose::InstanceDisks,
                60,
            ),
        ],
    )
    .await;

    let created = fixture
        .service
        .create(owner(), new_server(node))
        .await
        .expect("the server is created");

    assert_eq!(created.placement().pool(), Some("big"));
    assert_eq!(created.placement().location(), None);
}

#[tokio::test]
async fn placement_uses_an_administrators_choice() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    record_locations(
        &fixture,
        vec![
            location(
                "small",
                domain_nodes::StorageLocationPurpose::InstanceDisks,
                15,
            ),
            location(
                "big",
                domain_nodes::StorageLocationPurpose::InstanceDisks,
                60,
            ),
        ],
    )
    .await;
    let mut request = new_server(node);
    request.pool = Some("small".to_owned());

    let created = fixture
        .service
        .create(admin(), request)
        .await
        .expect("the server is created");

    assert_eq!(created.placement().pool(), Some("small"));
}

#[tokio::test]
async fn placement_records_the_game_data_location() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    record_locations(
        &fixture,
        vec![location(
            "games",
            domain_nodes::StorageLocationPurpose::GameData,
            80,
        )],
    )
    .await;
    let mut request = new_server(node);
    request.kind = ServerKind::Game;

    let created = fixture
        .service
        .create(owner(), request)
        .await
        .expect("the server is created");

    assert_eq!(created.placement().location(), Some("games"));
    assert_eq!(created.placement().pool(), None);
}

#[tokio::test]
async fn placement_refuses_when_every_location_is_full() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();
    record_locations(
        &fixture,
        vec![location(
            "full",
            domain_nodes::StorageLocationPurpose::InstanceDisks,
            1,
        )],
    )
    .await;

    let error = fixture
        .service
        .create(owner(), new_server(node))
        .await
        .expect_err("no location fits");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
    assert_eq!(fixture.servers.list().await.expect("lists"), Vec::new());
}

#[tokio::test]
async fn a_created_server_holds_its_public_port_allocation() {
    let fixture = fixture(NodeStatus::Online).await;
    let node = fixture.nodes.list().await.expect("lists")[0].id();

    let created = fixture
        .service
        .create(owner(), new_server(node))
        .await
        .expect("the server is created");

    let allocations = fixture
        .servers
        .list_allocations(node)
        .await
        .expect("allocations");
    assert!(
        allocations
            .iter()
            .any(|allocation| allocation.server_id() == Some(created.id())),
        "the created server holds a public port allocation"
    );
}
