//! A job enqueued through the API is executed by the worker against the mock
//! agent.
//!
//! This is the phase's end-to-end claim in one test: the HTTP handler enqueues
//! without touching the node, and the worker's handler drives the server to
//! `running` through the gateway the panel and the worker share.

use std::sync::Arc;

use app_servers::{Actor, NewServer, ProvisioningService, ServerService};
use domain_nodes::fakes::{FakeNodeGateway, InMemoryNodeRepository};
use domain_nodes::{Node, NodeRepository, NodeStatus};
use domain_servers::fakes::{FakeJobQueue, InMemoryServerRepository};
use domain_servers::{ServerKind, ServerRepository, ServerSpec, ServerStatus};
use leaf_kernel::id::{NodeId, UserId};

/// The instance a test asks for.
fn spec() -> ServerSpec {
    ServerSpec::builder()
        .cores(2)
        .memory_mb(1024)
        .disk_gb(10)
        .image("images:alpine/3.22")
        .build()
        .expect("a valid spec")
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the e2e flow exercises provisioning through the service and worker"
)]
async fn a_server_created_through_the_service_is_provisioned_by_the_worker() {
    let node_id = NodeId::new();
    let nodes = Arc::new(InMemoryNodeRepository::default());
    let servers = Arc::new(InMemoryServerRepository::default());
    let jobs = Arc::new(FakeJobQueue::default());
    let gateway = Arc::new(FakeNodeGateway::answering_for(node_id));

    nodes
        .create(
            &Node::new(
                node_id,
                "node-a".to_owned(),
                "10.0.0.5".to_owned(),
                7171,
                "rack-a".to_owned(),
                NodeStatus::Online,
            )
            .expect("a valid node"),
        )
        .await
        .expect("stored");

    let allocation = domain_servers::Allocation::new(
        leaf_kernel::id::AllocationId::new(),
        node_id,
        "10.0.0.5".parse().expect("a valid address"),
        25565,
    );
    servers
        .create_allocation(&allocation)
        .await
        .expect("allocation stored");

    let logs = Arc::new(domain_operations::fakes::InMemoryAuditLogRepository::default());
    let backups = Arc::new(domain_backups::fakes::InMemoryBackupRepository::default());
    let restores = Arc::new(domain_backups::fakes::InMemoryRestoreRepository::default());
    let hosts = Arc::new(domain_backups::fakes::InMemoryBackupHostRepository::default());
    let destinations = Arc::new(domain_backups::fakes::InMemoryBackupServerRepository::default());
    let activity_service = Arc::new(app_operations::ActivityService::new(
        Arc::new(domain_operations::fakes::InMemoryActivityRepository::default()),
        Arc::new(leaf_kernel::clock::SystemClock),
    ));
    let databases = Arc::new(app_databases::DatabaseService::new(
        Arc::new(domain_databases::fakes::InMemoryDatabaseHostRepository::default()),
        Arc::new(domain_databases::fakes::InMemoryServerDatabaseRepository::default()),
        Arc::new(domain_databases::fakes::FakeDatabaseHost::default()),
        servers.clone(),
        Arc::new(leaf_kernel::fakes::ReverseCipher),
        activity_service.clone(),
    ));
    let service = ServerService::new(
        servers.clone(),
        nodes.clone(),
        jobs.clone(),
        gateway.clone(),
        Arc::new(domain_servers::fakes::InMemoryConsoleSessionRepository::default()),
        Arc::new(leaf_kernel::fakes::ReverseCipher),
        Arc::new(domain_servers::addresses::FakeAddressAllocator::new()),
        Arc::new(domain_platform::ports::InMemoryVpsPlanRepository::default()),
        Arc::new(domain_storage::fakes::InMemoryVolumeRepository::default()),
        Arc::new(domain_networking::fakes::InMemoryVpcRepository::default()),
        logs.clone(),
        Arc::new(domain_platform::ports::InMemoryPassthroughDeviceRepository::default()),
        activity_service.clone(),
        backups.clone(),
        restores.clone(),
        databases.clone(),
        Arc::new(domain_operations::fakes::InMemoryTaskRepository::default()),
    );
    let provisioning = ProvisioningService::new(
        servers.clone(),
        nodes.clone(),
        gateway.clone(),
        backups,
        logs,
        Arc::new(domain_operations::fakes::InMemoryTaskRepository::default()),
        Arc::new(domain_platform::tools_ports::InMemoryApplicationStore::default()),
        Arc::new(leaf_kernel::clock::SystemClock),
        restores,
        hosts,
        destinations,
        Arc::new(leaf_kernel::fakes::ReverseCipher),
        activity_service,
        databases.clone(),
    );

    let owner = Actor {
        user_id: UserId::new(),
        is_admin: false,
        organizations: Vec::new(),
        allowed_nodes: None,
        server_access: None,
        access_token: None,
    };

    let created = service
        .create(
            owner,
            NewServer {
                node_id,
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
            },
        )
        .await
        .expect("the node is online");

    // The API returns while the instance does not exist yet.
    assert_eq!(created.status(), ServerStatus::Provisioning);
    assert!(created.provider_id().is_none());

    let enqueued = jobs.enqueued();
    assert_eq!(enqueued.len(), 1, "{enqueued:?}");

    // The worker's handler is what runs the job.
    for job in enqueued {
        provisioning.run(job).await.expect("the job runs");
    }

    let stored = servers
        .find_by_id(created.id())
        .await
        .expect("reads")
        .expect("the server is still there");

    assert_eq!(stored.status(), ServerStatus::Running);
    assert_eq!(stored.provider_id(), Some("fake-container"));

    // The node saw exactly one create, which is what proves the worker — not the
    // HTTP handler — talked to the agent.
    assert_eq!(gateway.calls(), ["create:container"]);
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the e2e flow exercises deletion through the service and worker"
)]
async fn a_deletion_requested_through_the_service_removes_the_instance_and_the_record() {
    let node_id = NodeId::new();
    let nodes = Arc::new(InMemoryNodeRepository::default());
    let servers = Arc::new(InMemoryServerRepository::default());
    let jobs = Arc::new(FakeJobQueue::default());
    let gateway = Arc::new(FakeNodeGateway::answering_for(node_id));

    nodes
        .create(
            &Node::new(
                node_id,
                "node-a".to_owned(),
                "10.0.0.5".to_owned(),
                7171,
                "rack-a".to_owned(),
                NodeStatus::Online,
            )
            .expect("a valid node"),
        )
        .await
        .expect("stored");

    let allocation = domain_servers::Allocation::new(
        leaf_kernel::id::AllocationId::new(),
        node_id,
        "10.0.0.5".parse().expect("a valid address"),
        25565,
    );
    servers
        .create_allocation(&allocation)
        .await
        .expect("allocation stored");

    let logs = Arc::new(domain_operations::fakes::InMemoryAuditLogRepository::default());
    let backups = Arc::new(domain_backups::fakes::InMemoryBackupRepository::default());
    let restores = Arc::new(domain_backups::fakes::InMemoryRestoreRepository::default());
    let hosts = Arc::new(domain_backups::fakes::InMemoryBackupHostRepository::default());
    let destinations = Arc::new(domain_backups::fakes::InMemoryBackupServerRepository::default());
    let activity_service = Arc::new(app_operations::ActivityService::new(
        Arc::new(domain_operations::fakes::InMemoryActivityRepository::default()),
        Arc::new(leaf_kernel::clock::SystemClock),
    ));
    let databases = Arc::new(app_databases::DatabaseService::new(
        Arc::new(domain_databases::fakes::InMemoryDatabaseHostRepository::default()),
        Arc::new(domain_databases::fakes::InMemoryServerDatabaseRepository::default()),
        Arc::new(domain_databases::fakes::FakeDatabaseHost::default()),
        servers.clone(),
        Arc::new(leaf_kernel::fakes::ReverseCipher),
        activity_service.clone(),
    ));
    let service = ServerService::new(
        servers.clone(),
        nodes.clone(),
        jobs.clone(),
        gateway.clone(),
        Arc::new(domain_servers::fakes::InMemoryConsoleSessionRepository::default()),
        Arc::new(leaf_kernel::fakes::ReverseCipher),
        Arc::new(domain_servers::addresses::FakeAddressAllocator::new()),
        Arc::new(domain_platform::ports::InMemoryVpsPlanRepository::default()),
        Arc::new(domain_storage::fakes::InMemoryVolumeRepository::default()),
        Arc::new(domain_networking::fakes::InMemoryVpcRepository::default()),
        logs.clone(),
        Arc::new(domain_platform::ports::InMemoryPassthroughDeviceRepository::default()),
        activity_service.clone(),
        backups.clone(),
        restores.clone(),
        databases.clone(),
        Arc::new(domain_operations::fakes::InMemoryTaskRepository::default()),
    );
    let provisioning = ProvisioningService::new(
        servers.clone(),
        nodes.clone(),
        gateway.clone(),
        backups,
        logs,
        Arc::new(domain_operations::fakes::InMemoryTaskRepository::default()),
        Arc::new(domain_platform::tools_ports::InMemoryApplicationStore::default()),
        Arc::new(leaf_kernel::clock::SystemClock),
        restores,
        hosts,
        destinations,
        Arc::new(leaf_kernel::fakes::ReverseCipher),
        activity_service,
        databases.clone(),
    );

    let owner = Actor {
        user_id: UserId::new(),
        is_admin: false,
        organizations: Vec::new(),
        allowed_nodes: None,
        server_access: None,
        access_token: None,
    };

    let created = service
        .create(
            owner.clone(),
            NewServer {
                node_id,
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
            },
        )
        .await
        .expect("the node is online");

    for job in jobs.enqueued() {
        provisioning.run(job).await.expect("the job runs");
    }

    service
        .delete(owner, created.id())
        .await
        .expect("the owner may delete it");

    for job in jobs.enqueued().into_iter().skip(1) {
        provisioning.run(job).await.expect("the job runs");
    }

    assert!(
        servers
            .find_by_id(created.id())
            .await
            .expect("reads")
            .is_none(),
        "the record is gone"
    );
    assert!(
        gateway
            .calls()
            .contains(&"delete:fake-container".to_owned())
    );
}
