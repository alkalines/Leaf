//! Storage use cases: volume operations record tasks and keep domain rules.

use std::sync::Arc;

use app_storage::{NewNodePool, NewPool, NewVolume, StorageService, UpdateNodePool};
use domain_nodes::fakes::FakeNodeGateway;
use domain_operations::{TaskFilter, TaskRepository as _, TaskStatus, TaskType};
use domain_servers::fakes::InMemoryServerRepository;
use domain_servers::{Server, ServerKind, ServerOwner, ServerRepository, ServerSpec};
use domain_storage::PoolKind;
use domain_storage::fakes::{
    InMemoryDiskRepository, InMemoryPoolRepository, InMemoryStorageServerRepository,
    InMemoryVolumeRepository,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use leaf_kernel::id::ServerId;
use leaf_kernel::id::UserId;

fn service() -> (
    StorageService,
    Arc<domain_operations::fakes::InMemoryTaskRepository>,
) {
    let tasks = Arc::new(domain_operations::fakes::InMemoryTaskRepository::default());
    let service = StorageService::new(
        Arc::new(InMemoryPoolRepository::default()),
        Arc::new(InMemoryStorageServerRepository::default()),
        Arc::new(InMemoryVolumeRepository::default()),
        Arc::new(InMemoryDiskRepository::default()),
        Arc::new(FakeNodeGateway::answering_for(NodeId::new())),
        Arc::new(InMemoryServerRepository::default()),
        tasks.clone(),
    );
    (service, tasks)
}

#[tokio::test]
async fn volume_operations_record_tasks() {
    let (service, tasks) = service();
    let pool = service
        .create_pool(NewPool {
            name: "local".to_owned(),
            kind: PoolKind::File,
            path: "/var/lib/leaf".to_owned(),
        })
        .await
        .expect("pool created");

    let volume = service
        .create_volume(NewVolume {
            name: "data".to_owned(),
            size_gb: 5,
            pool_id: pool.id(),
            format: "raw".to_owned(),
        })
        .await
        .expect("volume created");
    let resized = service
        .resize_volume(volume.id(), 10)
        .await
        .expect("volume resized");
    assert_eq!(resized.size_gb(), 10);
    service
        .delete_volume(volume.id())
        .await
        .expect("volume deleted");

    let recorded = tasks
        .list(&TaskFilter {
            task_type: Some(TaskType::Volume),
            ..TaskFilter::default()
        })
        .await
        .expect("tasks");
    assert_eq!(recorded.len(), 3);
    assert!(
        recorded
            .iter()
            .all(|task| task.status() == TaskStatus::Succeeded)
    );
}

#[tokio::test]
async fn a_rejected_volume_operation_creates_no_task() {
    let (service, tasks) = service();
    let pool = service
        .create_pool(NewPool {
            name: "local".to_owned(),
            kind: PoolKind::File,
            path: "/var/lib/leaf".to_owned(),
        })
        .await
        .expect("pool created");

    let error = service
        .create_volume(NewVolume {
            name: "data".to_owned(),
            size_gb: 0,
            pool_id: pool.id(),
            format: "raw".to_owned(),
        })
        .await
        .expect_err("zero size is rejected");
    assert!(matches!(error, DomainError::Validation { .. }), "{error}");

    let recorded = tasks.list(&TaskFilter::default()).await.expect("tasks");
    assert_eq!(recorded, Vec::new());
}

#[tokio::test]
async fn a_server_without_recorded_disks_gets_its_root_disk() {
    let servers = Arc::new(InMemoryServerRepository::default());
    let node = NodeId::new();
    let mut server = Server::new(
        ServerId::new(),
        ServerOwner::User(UserId::new()),
        node,
        "vm".to_owned(),
        ServerKind::Vm,
        ServerSpec::builder()
            .cores(2)
            .memory_mb(1024)
            .disk_gb(20)
            .image("images:alpine/3.22")
            .build()
            .expect("a valid spec"),
    )
    .expect("a valid server");
    server.set_provider_id(Some("provider-1".to_owned()));
    servers.create(&server).await.expect("server stored");

    let tasks = Arc::new(domain_operations::fakes::InMemoryTaskRepository::default());
    let service = StorageService::new(
        Arc::new(InMemoryPoolRepository::default()),
        Arc::new(InMemoryStorageServerRepository::default()),
        Arc::new(InMemoryVolumeRepository::default()),
        Arc::new(InMemoryDiskRepository::default()),
        Arc::new(FakeNodeGateway::answering_for(node)),
        servers,
        tasks,
    );

    let disks = service
        .server_disks(server.id())
        .await
        .expect("server disks");

    assert_eq!(disks.len(), 1);
    assert_eq!(disks[0].name(), "root");
    assert_eq!(disks[0].size_gb(), 20);
    assert_eq!(disks[0].format(), "raw");
}

fn node_service(
    node: NodeId,
    gateway: Arc<FakeNodeGateway>,
) -> (
    StorageService,
    Arc<InMemoryPoolRepository>,
    Arc<InMemoryVolumeRepository>,
) {
    let pools = Arc::new(InMemoryPoolRepository::default());
    let volumes = Arc::new(InMemoryVolumeRepository::default());
    let service = StorageService::new(
        pools.clone(),
        Arc::new(InMemoryStorageServerRepository::default()),
        volumes.clone(),
        Arc::new(InMemoryDiskRepository::default()),
        gateway,
        Arc::new(InMemoryServerRepository::default()),
        Arc::new(domain_operations::fakes::InMemoryTaskRepository::default()),
    );
    let _ = node;
    (service, pools, volumes)
}

#[tokio::test]
async fn node_pool_create_calls_the_node_and_records_the_pool() {
    let node = NodeId::new();
    let gateway = Arc::new(FakeNodeGateway::answering_for(node));
    let (service, _, _) = node_service(node, gateway.clone());

    let pool = service
        .create_node_pool(
            node,
            NewNodePool {
                name: "fast".to_owned(),
                driver: "zfs".to_owned(),
                source: domain_nodes::PoolSource::ZfsDataset {
                    dataset: "tank/leaf".to_owned(),
                },
                configuration: std::collections::BTreeMap::new(),
            },
        )
        .await
        .expect("pool created");

    assert_eq!(pool.name(), "fast");
    assert_eq!(pool.kind(), PoolKind::Zfs);
    assert_eq!(pool.path(), "tank/leaf");
    assert!(pool.nodes().contains(&node));
    assert!(
        gateway
            .calls()
            .iter()
            .any(|call| call == "pool_create:fast:zfs"),
        "{:?}",
        gateway.calls()
    );
}

#[tokio::test]
async fn node_pool_create_on_an_unreachable_node_creates_nothing() {
    let node = NodeId::new();
    let gateway = Arc::new(FakeNodeGateway::answering_for(node));
    gateway.refuse("node unreachable");
    let (service, _, _) = node_service(node, gateway);

    let error = service
        .create_node_pool(
            node,
            NewNodePool {
                name: "fast".to_owned(),
                driver: "dir".to_owned(),
                source: domain_nodes::PoolSource::Directory {
                    path: "/data/fast".to_owned(),
                },
                configuration: std::collections::BTreeMap::new(),
            },
        )
        .await
        .expect_err("the node is unreachable");

    assert!(matches!(error, DomainError::Unavailable(_)), "{error}");
    assert_eq!(service.list_pools().await.expect("lists"), Vec::new());
}

#[tokio::test]
async fn node_pool_delete_refuses_a_pool_holding_volumes() {
    let node = NodeId::new();
    let gateway = Arc::new(FakeNodeGateway::answering_for(node));
    let (service, _, _) = node_service(node, gateway.clone());
    let pool = service
        .create_node_pool(
            node,
            NewNodePool {
                name: "fast".to_owned(),
                driver: "dir".to_owned(),
                source: domain_nodes::PoolSource::Directory {
                    path: "/data/fast".to_owned(),
                },
                configuration: std::collections::BTreeMap::new(),
            },
        )
        .await
        .expect("pool created");
    service
        .create_volume(NewVolume {
            name: "data".to_owned(),
            size_gb: 1,
            pool_id: pool.id(),
            format: "raw".to_owned(),
        })
        .await
        .expect("volume created");

    let error = service
        .delete_node_pool(node, "fast")
        .await
        .expect_err("the pool holds a volume");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
    assert!(
        !gateway
            .calls()
            .iter()
            .any(|call| call.starts_with("pool_delete:")),
        "{:?}",
        gateway.calls()
    );
}

#[tokio::test]
async fn node_pool_update_calls_the_node_and_updates_the_record() {
    let node = NodeId::new();
    let gateway = Arc::new(FakeNodeGateway::answering_for(node));
    let (service, _, _) = node_service(node, gateway.clone());
    service
        .create_node_pool(
            node,
            NewNodePool {
                name: "fast".to_owned(),
                driver: "dir".to_owned(),
                source: domain_nodes::PoolSource::Directory {
                    path: "/data/fast".to_owned(),
                },
                configuration: std::collections::BTreeMap::new(),
            },
        )
        .await
        .expect("pool created");

    let updated = service
        .update_node_pool(
            node,
            "fast",
            UpdateNodePool {
                source: Some(domain_nodes::PoolSource::Directory {
                    path: "/data/moved".to_owned(),
                }),
                configuration: std::collections::BTreeMap::from([(
                    "size".to_owned(),
                    "20GiB".to_owned(),
                )]),
            },
        )
        .await
        .expect("pool updated");

    assert_eq!(updated.path(), "/data/moved");
    assert!(
        gateway
            .calls()
            .iter()
            .any(|call| call == "pool_update:fast"),
        "{:?}",
        gateway.calls()
    );
}
