//! Storage pools bound to node data roots through the pool executor.

use std::sync::Arc;

use app_storage::{NewVolume, StorageService};
use domain_nodes::fakes::FakeNodeGateway;
use domain_servers::fakes::InMemoryServerRepository;
use domain_storage::fakes::{
    FakePoolExecutor, InMemoryDiskRepository, InMemoryPoolRepository,
    InMemoryStorageServerRepository, InMemoryVolumeRepository,
};
use domain_storage::{DataRootHealth, DataRootPurpose, NodeDataRoot, PoolKind};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;

fn service(executor: Arc<FakePoolExecutor>) -> StorageService {
    StorageService::new(
        Arc::new(InMemoryPoolRepository::default()),
        Arc::new(InMemoryStorageServerRepository::default()),
        Arc::new(InMemoryVolumeRepository::default()),
        Arc::new(InMemoryDiskRepository::default()),
        Arc::new(FakeNodeGateway::answering_for(NodeId::new())),
        Arc::new(InMemoryServerRepository::default()),
        Arc::new(domain_operations::fakes::InMemoryTaskRepository::default()),
    )
    .with_pool_executor(executor)
}

fn root(
    node_id: NodeId,
    name: &str,
    purposes: Vec<DataRootPurpose>,
    health: Option<DataRootHealth>,
) -> NodeDataRoot {
    NodeDataRoot::new(
        node_id,
        name,
        format!("/srv/leaf/{name}"),
        purposes,
        0,
        health,
    )
    .expect("valid root")
}

fn healthy_health() -> DataRootHealth {
    DataRootHealth::new(true, true, 1_000_000, 800_000, None).expect("valid health")
}

fn record_volumes_root(storage: &StorageService, node_id: NodeId) {
    storage
        .record_data_roots(
            node_id,
            vec![root(
                node_id,
                "volumes",
                vec![DataRootPurpose::Volumes],
                Some(healthy_health()),
            )],
        )
        .expect("roots recorded");
}

#[tokio::test]
async fn pool_bound_to_a_volumes_root_is_created_through_the_executor() {
    let node = NodeId::new();
    let executor = Arc::new(FakePoolExecutor::default());
    let storage = service(executor.clone());
    record_volumes_root(&storage, node);

    let pool = storage
        .create_pool(node, "local", PoolKind::File, "volumes")
        .await
        .expect("pool created");

    assert_eq!(pool.name(), "local");
    assert_eq!(pool.kind(), PoolKind::File);
    assert_eq!(pool.path(), "/srv/leaf/volumes");
    let binding = pool.root_binding().expect("pool is bound");
    assert_eq!(binding.node_id(), node);
    assert_eq!(binding.root_name(), "volumes");
    assert_eq!(storage.pools_on(node).await.expect("pools"), vec![pool]);
    assert_eq!(storage.list_pools().await.expect("pools").len(), 1);

    let created = executor.created();
    assert_eq!(created.len(), 1);
    assert_eq!(created[0].node_id, node);
    assert_eq!(created[0].request.name(), "local");
    assert_eq!(created[0].request.driver(), PoolKind::File);
    assert_eq!(created[0].request.root_name(), "volumes");
    assert_eq!(created[0].request.source(), "/srv/leaf/volumes");
}

#[tokio::test]
async fn pool_creation_rejects_invalid_roots_without_touching_the_executor() {
    let node = NodeId::new();
    let other_node = NodeId::new();
    let executor = Arc::new(FakePoolExecutor::default());
    let storage = service(executor.clone());
    storage
        .record_data_roots(
            node,
            vec![
                root(
                    node,
                    "volumes",
                    vec![DataRootPurpose::Volumes],
                    Some(healthy_health()),
                ),
                root(
                    node,
                    "backups",
                    vec![DataRootPurpose::Backups],
                    Some(healthy_health()),
                ),
                root(node, "unknown-health", vec![DataRootPurpose::Volumes], None),
                root(
                    node,
                    "read-only",
                    vec![DataRootPurpose::Volumes],
                    Some(
                        DataRootHealth::new(false, false, 1_000, 500, Some("read-only".to_owned()))
                            .expect("valid health"),
                    ),
                ),
                root(
                    node,
                    "full",
                    vec![DataRootPurpose::Volumes],
                    Some(
                        DataRootHealth::new(
                            false,
                            true,
                            1_000,
                            0,
                            Some("below reserve".to_owned()),
                        )
                        .expect("valid health"),
                    ),
                ),
            ],
        )
        .expect("roots recorded");
    storage
        .record_data_roots(
            other_node,
            vec![root(
                other_node,
                "elsewhere",
                vec![DataRootPurpose::Volumes],
                Some(healthy_health()),
            )],
        )
        .expect("roots recorded");

    for (root_name, names_it) in [
        ("scratch", "scratch"),
        ("elsewhere", "elsewhere"),
        ("backups", "backups"),
    ] {
        let error = storage
            .create_pool(node, "local", PoolKind::File, root_name)
            .await
            .expect_err("invalid root is rejected");
        assert!(matches!(error, DomainError::Validation { .. }), "{error}");
        assert!(error.to_string().contains(names_it), "was `{error}`");
    }

    for root_name in ["unknown-health", "read-only", "full"] {
        let error = storage
            .create_pool(node, "local", PoolKind::File, root_name)
            .await
            .expect_err("unhealthy root is rejected");
        assert!(matches!(error, DomainError::NotAcceptable(_)), "{error}");
        assert!(error.to_string().contains(root_name), "was `{error}`");
    }

    assert_eq!(executor.created(), Vec::new());
    assert_eq!(storage.list_pools().await.expect("pools"), Vec::new());
}

#[tokio::test]
async fn driver_change_on_an_existing_pool_is_rejected_as_restart_required() {
    let node = NodeId::new();
    let executor = Arc::new(FakePoolExecutor::default());
    let storage = service(executor.clone());
    record_volumes_root(&storage, node);
    let pool = storage
        .create_pool(node, "local", PoolKind::File, "volumes")
        .await
        .expect("pool created");

    let error = storage
        .create_pool(node, "local", PoolKind::Zfs, "volumes")
        .await
        .expect_err("driver change is refused");

    assert!(matches!(error, DomainError::NotAcceptable(_)), "{error}");
    assert!(
        error.to_string().contains("requires a restart"),
        "was `{error}`"
    );
    assert!(error.to_string().contains("local"), "was `{error}`");
    assert_eq!(executor.created().len(), 1, "the executor is untouched");
    let stored = storage.pools_on(node).await.expect("pools");
    assert_eq!(stored, vec![pool]);
    assert_eq!(stored[0].kind(), PoolKind::File);

    let duplicate = storage
        .create_pool(node, "local", PoolKind::File, "volumes")
        .await
        .expect_err("duplicate name is refused");
    assert!(matches!(duplicate, DomainError::Conflict(_)), "{duplicate}");
}

#[tokio::test]
async fn executor_unsupported_and_unavailable_are_reported() {
    let node = NodeId::new();
    let unsupported = Arc::new(FakePoolExecutor::with_create_error(
        DomainError::unsupported("pool driver change"),
    ));
    let storage = service(unsupported);
    record_volumes_root(&storage, node);
    let error = storage
        .create_pool(node, "local", PoolKind::File, "volumes")
        .await
        .expect_err("unsupported executor");
    assert!(matches!(error, DomainError::NotAcceptable(_)), "{error}");
    assert!(
        error.to_string().contains("requires a restart"),
        "was `{error}`"
    );
    assert_eq!(storage.list_pools().await.expect("pools"), Vec::new());

    let unavailable = Arc::new(FakePoolExecutor::with_create_error(
        DomainError::unavailable("incus"),
    ));
    let storage = service(unavailable);
    record_volumes_root(&storage, node);
    let error = storage
        .create_pool(node, "local", PoolKind::File, "volumes")
        .await
        .expect_err("unavailable executor");
    assert!(matches!(error, DomainError::Unavailable(_)), "{error}");
    assert!(error.to_string().contains("incus"), "was `{error}`");
    assert_eq!(storage.list_pools().await.expect("pools"), Vec::new());
}

#[tokio::test]
async fn remove_pool_delegates_to_the_executor_and_removes_the_record() {
    let node = NodeId::new();
    let executor = Arc::new(FakePoolExecutor::default());
    let storage = service(executor.clone());
    record_volumes_root(&storage, node);
    storage
        .create_pool(node, "local", PoolKind::File, "volumes")
        .await
        .expect("pool created");

    storage
        .remove_pool(node, "local")
        .await
        .expect("pool removed");

    let removed = executor.removed();
    assert_eq!(removed.len(), 1);
    assert_eq!(removed[0].node_id, node);
    assert_eq!(removed[0].name, "local");
    assert_eq!(storage.pools_on(node).await.expect("pools"), Vec::new());
}

#[tokio::test]
async fn remove_pool_refuses_an_in_use_pool_without_touching_the_executor() {
    let node = NodeId::new();
    let executor = Arc::new(FakePoolExecutor::default());
    let storage = service(executor.clone());
    record_volumes_root(&storage, node);
    let pool = storage
        .create_pool(node, "local", PoolKind::File, "volumes")
        .await
        .expect("pool created");
    storage
        .create_volume(NewVolume {
            name: "data".to_owned(),
            size_gb: 1,
            pool_id: pool.id(),
            format: "raw".to_owned(),
        })
        .await
        .expect("volume created");

    let error = storage
        .remove_pool(node, "local")
        .await
        .expect_err("a pool holding volumes is refused");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
    assert_eq!(executor.removed(), Vec::new());
    assert_eq!(storage.pools_on(node).await.expect("pools"), vec![pool]);
}

#[tokio::test]
async fn remove_pool_maps_executor_failures_and_keeps_the_record() {
    let node = NodeId::new();
    let executor = Arc::new(FakePoolExecutor::with_delete_error(
        DomainError::unavailable("incus"),
    ));
    let storage = service(executor);
    record_volumes_root(&storage, node);
    storage
        .create_pool(node, "local", PoolKind::File, "volumes")
        .await
        .expect("pool created");

    let error = storage
        .remove_pool(node, "local")
        .await
        .expect_err("unavailable executor");

    assert!(matches!(error, DomainError::Unavailable(_)), "{error}");
    assert_eq!(storage.pools_on(node).await.expect("pools").len(), 1);
}
