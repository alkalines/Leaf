//! Storage use cases: volume operations record tasks and keep domain rules.

use std::sync::Arc;

use app_storage::{NewPool, NewVolume, StorageService};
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
        .register_pool(NewPool {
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
        .register_pool(NewPool {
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
