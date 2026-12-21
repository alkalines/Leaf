//! Data root placement and migration use cases over fakes.

use std::sync::Arc;

use app_storage::StorageService;
use domain_nodes::fakes::FakeNodeGateway;
use domain_servers::fakes::InMemoryServerRepository;
use domain_storage::fakes::{
    FakeDataRootMigrationPort, InMemoryDiskRepository, InMemoryPoolRepository,
    InMemoryStorageServerRepository, InMemoryVolumeRepository,
};
use domain_storage::{
    DataRootHealth, DataRootMigrationStatus, DataRootPurpose, NodeDataRoot, RootMigrationState,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;

fn build_service(port: Option<Arc<FakeDataRootMigrationPort>>) -> StorageService {
    let service = StorageService::new(
        Arc::new(InMemoryPoolRepository::default()),
        Arc::new(InMemoryStorageServerRepository::default()),
        Arc::new(InMemoryVolumeRepository::default()),
        Arc::new(InMemoryDiskRepository::default()),
        Arc::new(FakeNodeGateway::answering_for(NodeId::new())),
        Arc::new(InMemoryServerRepository::default()),
        Arc::new(domain_operations::fakes::InMemoryTaskRepository::default()),
    );
    match port {
        Some(port) => service.with_root_migration(port),
        None => service,
    }
}

fn service(port: Arc<FakeDataRootMigrationPort>) -> StorageService {
    build_service(Some(port))
}

fn healthy_health(capacity: u64, free: u64) -> DataRootHealth {
    DataRootHealth::new(true, true, capacity, free, None).expect("valid health")
}

fn root(
    node_id: NodeId,
    name: &str,
    purposes: Vec<DataRootPurpose>,
    reserve_bytes: u64,
    health: Option<DataRootHealth>,
) -> NodeDataRoot {
    NodeDataRoot::new(
        node_id,
        name,
        format!("/srv/leaf/{name}"),
        purposes,
        reserve_bytes,
        health,
    )
    .expect("valid root")
}

fn healthy_root(node_id: NodeId, name: &str, purpose: DataRootPurpose) -> NodeDataRoot {
    root(
        node_id,
        name,
        vec![purpose],
        0,
        Some(healthy_health(1_000_000, 800_000)),
    )
}

#[test]
fn placement_uses_a_healthy_root_on_the_same_node() {
    let node_id = NodeId::new();
    let storage = service(Arc::new(FakeDataRootMigrationPort::default()));
    storage
        .record_data_roots(
            node_id,
            vec![healthy_root(node_id, "volumes", DataRootPurpose::Volumes)],
        )
        .expect("roots recorded");

    let placement = storage
        .place_workload(
            "workload-1",
            node_id,
            DataRootPurpose::Volumes,
            "volumes",
            1_000,
        )
        .expect("placement succeeds");

    assert_eq!(placement.workload(), "workload-1");
    assert_eq!(placement.node_id(), node_id);
    assert_eq!(placement.root_name(), "volumes");
    assert_eq!(
        storage.placement_for("workload-1", node_id),
        Some(placement)
    );
}

#[test]
fn placement_rejects_an_unknown_root_and_names_it() {
    let node_id = NodeId::new();
    let storage = service(Arc::new(FakeDataRootMigrationPort::default()));
    storage
        .record_data_roots(
            node_id,
            vec![healthy_root(node_id, "volumes", DataRootPurpose::Volumes)],
        )
        .expect("roots recorded");

    let error = storage
        .place_workload(
            "workload-1",
            node_id,
            DataRootPurpose::Volumes,
            "scratch",
            1_000,
        )
        .expect_err("unknown root");

    assert!(matches!(error, DomainError::Validation { .. }));
    assert!(error.to_string().contains("scratch"), "was `{error}`");
    assert!(storage.placement_for("workload-1", node_id).is_none());
}

#[test]
fn placement_rejects_a_root_on_another_node_and_names_it() {
    let node_id = NodeId::new();
    let other_node = NodeId::new();
    let storage = service(Arc::new(FakeDataRootMigrationPort::default()));
    storage
        .record_data_roots(
            other_node,
            vec![healthy_root(
                other_node,
                "volumes",
                DataRootPurpose::Volumes,
            )],
        )
        .expect("roots recorded");

    let error = storage
        .place_workload(
            "workload-1",
            node_id,
            DataRootPurpose::Volumes,
            "volumes",
            1_000,
        )
        .expect_err("root belongs to another node");

    assert!(matches!(error, DomainError::Validation { .. }));
    assert!(error.to_string().contains("volumes"), "was `{error}`");
    assert!(error.to_string().contains("another node"), "was `{error}`");
}

#[test]
fn placement_rejects_a_root_without_the_requested_purpose() {
    let node_id = NodeId::new();
    let storage = service(Arc::new(FakeDataRootMigrationPort::default()));
    storage
        .record_data_roots(
            node_id,
            vec![healthy_root(node_id, "backups", DataRootPurpose::Backups)],
        )
        .expect("roots recorded");

    let error = storage
        .place_workload(
            "workload-1",
            node_id,
            DataRootPurpose::Volumes,
            "backups",
            1_000,
        )
        .expect_err("root does not serve volumes");

    assert!(matches!(error, DomainError::Validation { .. }));
    assert!(error.to_string().contains("backups"), "was `{error}`");
}

#[test]
fn placement_rejects_missing_read_only_and_full_roots() {
    let node_id = NodeId::new();
    let storage = service(Arc::new(FakeDataRootMigrationPort::default()));
    storage
        .record_data_roots(
            node_id,
            vec![
                root(
                    node_id,
                    "unknown-health",
                    vec![DataRootPurpose::Volumes],
                    0,
                    None,
                ),
                root(
                    node_id,
                    "read-only",
                    vec![DataRootPurpose::Volumes],
                    0,
                    Some(
                        DataRootHealth::new(false, false, 1_000, 500, Some("read-only".to_owned()))
                            .expect("valid health"),
                    ),
                ),
                root(
                    node_id,
                    "full",
                    vec![DataRootPurpose::Volumes],
                    0,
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

    for name in ["unknown-health", "read-only", "full"] {
        let error = storage
            .place_workload("workload-1", node_id, DataRootPurpose::Volumes, name, 100)
            .expect_err("unhealthy root is rejected");

        assert!(matches!(error, DomainError::NotAcceptable(_)));
        assert!(error.to_string().contains(name), "was `{error}`");
    }
    assert!(storage.placement_for("workload-1", node_id).is_none());
}

#[test]
fn placement_rejects_a_root_without_enough_unreserved_space() {
    let node_id = NodeId::new();
    let storage = service(Arc::new(FakeDataRootMigrationPort::default()));
    storage
        .record_data_roots(
            node_id,
            vec![root(
                node_id,
                "volumes",
                vec![DataRootPurpose::Volumes],
                50,
                Some(healthy_health(1_000_000, 100)),
            )],
        )
        .expect("roots recorded");

    let error = storage
        .place_workload(
            "workload-1",
            node_id,
            DataRootPurpose::Volumes,
            "volumes",
            60,
        )
        .expect_err("required bytes exceed unreserved free space");

    assert!(matches!(error, DomainError::NotAcceptable(_)));
    assert!(error.to_string().contains("volumes"), "was `{error}`");

    storage
        .place_workload(
            "workload-1",
            node_id,
            DataRootPurpose::Volumes,
            "volumes",
            50,
        )
        .expect("exactly the unreserved free space fits");
}

#[test]
fn health_update_stops_new_placement_on_a_degraded_root() {
    let node_id = NodeId::new();
    let storage = service(Arc::new(FakeDataRootMigrationPort::default()));
    storage
        .record_data_roots(
            node_id,
            vec![healthy_root(node_id, "volumes", DataRootPurpose::Volumes)],
        )
        .expect("roots recorded");
    storage
        .place_workload(
            "workload-1",
            node_id,
            DataRootPurpose::Volumes,
            "volumes",
            1_000,
        )
        .expect("placement succeeds");

    storage
        .record_data_roots(
            node_id,
            vec![root(
                node_id,
                "volumes",
                vec![DataRootPurpose::Volumes],
                0,
                Some(
                    DataRootHealth::new(
                        false,
                        false,
                        1_000_000,
                        0,
                        Some("path is missing".to_owned()),
                    )
                    .expect("valid health"),
                ),
            )],
        )
        .expect("health refreshed");

    let error = storage
        .place_workload(
            "workload-2",
            node_id,
            DataRootPurpose::Volumes,
            "volumes",
            1_000,
        )
        .expect_err("degraded root refuses new placement");

    assert!(matches!(error, DomainError::NotAcceptable(_)));
    assert!(error.to_string().contains("volumes"), "was `{error}`");
    assert!(
        error.to_string().contains("path is missing"),
        "was `{error}`"
    );
    let roots = storage.data_roots_on(node_id);
    assert_eq!(roots.len(), 1);
    assert!(!roots[0].health().expect("health reported").available());
    assert!(storage.placement_for("workload-1", node_id).is_some());
}

#[test]
fn record_data_roots_rejects_a_root_for_another_node() {
    let node_id = NodeId::new();
    let other_node = NodeId::new();
    let storage = service(Arc::new(FakeDataRootMigrationPort::default()));

    let error = storage
        .record_data_roots(
            node_id,
            vec![healthy_root(
                other_node,
                "volumes",
                DataRootPurpose::Volumes,
            )],
        )
        .expect_err("root belongs to another node");

    assert!(matches!(error, DomainError::Validation { .. }));
    assert!(error.to_string().contains("volumes"), "was `{error}`");
    assert_eq!(storage.data_roots_on(node_id), Vec::new());
}

#[test]
fn record_data_roots_rejects_duplicate_root_names() {
    let node_id = NodeId::new();
    let storage = service(Arc::new(FakeDataRootMigrationPort::default()));

    let error = storage
        .record_data_roots(
            node_id,
            vec![
                healthy_root(node_id, "volumes", DataRootPurpose::Volumes),
                healthy_root(node_id, "volumes", DataRootPurpose::Backups),
            ],
        )
        .expect_err("duplicate root names");

    assert!(matches!(error, DomainError::Validation { .. }));
    assert!(error.to_string().contains("volumes"), "was `{error}`");
}

#[tokio::test]
async fn migration_reports_progress_and_commits_after_verification() {
    let node_id = NodeId::new();
    let port = Arc::new(FakeDataRootMigrationPort::with_statuses(vec![
        DataRootMigrationStatus::in_progress(25).expect("valid"),
        DataRootMigrationStatus::in_progress(75).expect("valid"),
        DataRootMigrationStatus::verified(),
    ]));
    let storage = service(Arc::clone(&port));
    storage
        .record_data_roots(
            node_id,
            vec![
                healthy_root(node_id, "volumes", DataRootPurpose::Volumes),
                healthy_root(node_id, "fast", DataRootPurpose::Volumes),
            ],
        )
        .expect("roots recorded");
    storage
        .place_workload(
            "workload-1",
            node_id,
            DataRootPurpose::Volumes,
            "volumes",
            1_000,
        )
        .expect("placement succeeds");

    let mut reported = Vec::new();
    let migration = storage
        .migrate_between_roots("workload-1", node_id, "volumes", "fast", |percent| {
            reported.push(percent);
        })
        .await
        .expect("migration succeeds");

    assert_eq!(reported, vec![25, 75]);
    assert_eq!(migration.state(), &RootMigrationState::Committed);
    assert_eq!(migration.placement_root(), "fast");
    let placement = storage
        .placement_for("workload-1", node_id)
        .expect("placement exists");
    assert_eq!(placement.root_name(), "fast");
    let started = port.started();
    assert_eq!(started.len(), 1);
    assert_eq!(started[0].workload, "workload-1");
    assert_eq!(started[0].node_id, node_id);
    assert_eq!(started[0].from_root, "volumes");
    assert_eq!(started[0].to_root, "fast");
}

#[tokio::test]
async fn failed_migration_keeps_the_original_placement() {
    let node_id = NodeId::new();
    let port = Arc::new(FakeDataRootMigrationPort::with_statuses(vec![
        DataRootMigrationStatus::in_progress(50).expect("valid"),
        DataRootMigrationStatus::failed("copy failed").expect("valid"),
    ]));
    let storage = service(Arc::clone(&port));
    storage
        .record_data_roots(
            node_id,
            vec![
                healthy_root(node_id, "volumes", DataRootPurpose::Volumes),
                healthy_root(node_id, "fast", DataRootPurpose::Volumes),
            ],
        )
        .expect("roots recorded");
    storage
        .place_workload(
            "workload-1",
            node_id,
            DataRootPurpose::Volumes,
            "volumes",
            1_000,
        )
        .expect("placement succeeds");

    let mut reported = Vec::new();
    let migration = storage
        .migrate_between_roots("workload-1", node_id, "volumes", "fast", |percent| {
            reported.push(percent);
        })
        .await
        .expect("migration reports its failure");

    assert_eq!(reported, vec![50]);
    assert_eq!(
        migration.state(),
        &RootMigrationState::Failed {
            reason: "copy failed".to_owned()
        }
    );
    assert_eq!(migration.placement_root(), "volumes");
    let placement = storage
        .placement_for("workload-1", node_id)
        .expect("placement exists");
    assert_eq!(placement.root_name(), "volumes");
}

#[tokio::test]
async fn full_progress_without_verification_never_commits() {
    let node_id = NodeId::new();
    let port = Arc::new(FakeDataRootMigrationPort::with_statuses(vec![
        DataRootMigrationStatus::in_progress(100).expect("valid"),
        DataRootMigrationStatus::failed("verification failed").expect("valid"),
    ]));
    let storage = service(Arc::clone(&port));
    storage
        .record_data_roots(
            node_id,
            vec![
                healthy_root(node_id, "volumes", DataRootPurpose::Volumes),
                healthy_root(node_id, "fast", DataRootPurpose::Volumes),
            ],
        )
        .expect("roots recorded");
    storage
        .place_workload(
            "workload-1",
            node_id,
            DataRootPurpose::Volumes,
            "volumes",
            1_000,
        )
        .expect("placement succeeds");

    let migration = storage
        .migrate_between_roots("workload-1", node_id, "volumes", "fast", |_| {})
        .await
        .expect("migration reports its failure");

    assert!(matches!(
        migration.state(),
        RootMigrationState::Failed { .. }
    ));
    assert_eq!(
        storage
            .placement_for("workload-1", node_id)
            .expect("placement exists")
            .root_name(),
        "volumes"
    );
}

#[tokio::test]
async fn migration_port_failure_keeps_the_original_placement() {
    let node_id = NodeId::new();
    let port = Arc::new(FakeDataRootMigrationPort::with_statuses(vec![
        DataRootMigrationStatus::in_progress(50).expect("valid"),
    ]));
    let storage = service(Arc::clone(&port));
    storage
        .record_data_roots(
            node_id,
            vec![
                healthy_root(node_id, "volumes", DataRootPurpose::Volumes),
                healthy_root(node_id, "fast", DataRootPurpose::Volumes),
            ],
        )
        .expect("roots recorded");
    storage
        .place_workload(
            "workload-1",
            node_id,
            DataRootPurpose::Volumes,
            "volumes",
            1_000,
        )
        .expect("placement succeeds");

    let error = storage
        .migrate_between_roots("workload-1", node_id, "volumes", "fast", |_| {})
        .await
        .expect_err("the node stops reporting status");

    assert!(matches!(error, DomainError::Unavailable(_)));
    assert_eq!(
        storage
            .placement_for("workload-1", node_id)
            .expect("placement exists")
            .root_name(),
        "volumes"
    );
}

#[tokio::test]
async fn migration_rejects_unknown_and_unhealthy_targets_before_starting() {
    let node_id = NodeId::new();
    let port = Arc::new(FakeDataRootMigrationPort::default());
    let storage = service(Arc::clone(&port));
    storage
        .record_data_roots(
            node_id,
            vec![
                healthy_root(node_id, "volumes", DataRootPurpose::Volumes),
                root(
                    node_id,
                    "degraded",
                    vec![DataRootPurpose::Volumes],
                    0,
                    Some(
                        DataRootHealth::new(
                            false,
                            false,
                            1_000,
                            0,
                            Some("path is missing".to_owned()),
                        )
                        .expect("valid health"),
                    ),
                ),
            ],
        )
        .expect("roots recorded");
    storage
        .place_workload(
            "workload-1",
            node_id,
            DataRootPurpose::Volumes,
            "volumes",
            1_000,
        )
        .expect("placement succeeds");

    let unknown = storage
        .migrate_between_roots("workload-1", node_id, "volumes", "missing", |_| {})
        .await
        .expect_err("unknown target root");
    assert!(unknown.to_string().contains("missing"), "was `{unknown}`");

    let unhealthy = storage
        .migrate_between_roots("workload-1", node_id, "volumes", "degraded", |_| {})
        .await
        .expect_err("unhealthy target root");
    assert!(
        unhealthy.to_string().contains("degraded"),
        "was `{unhealthy}`"
    );

    assert_eq!(port.started(), Vec::new());
    assert_eq!(
        storage
            .placement_for("workload-1", node_id)
            .expect("placement exists")
            .root_name(),
        "volumes"
    );
}

#[tokio::test]
async fn migration_requires_an_existing_placement_on_the_source_root() {
    let node_id = NodeId::new();
    let port = Arc::new(FakeDataRootMigrationPort::default());
    let storage = service(Arc::clone(&port));
    storage
        .record_data_roots(
            node_id,
            vec![
                healthy_root(node_id, "volumes", DataRootPurpose::Volumes),
                healthy_root(node_id, "fast", DataRootPurpose::Volumes),
            ],
        )
        .expect("roots recorded");

    let error = storage
        .migrate_between_roots("workload-1", node_id, "volumes", "fast", |_| {})
        .await
        .expect_err("no placement exists");

    assert!(matches!(error, DomainError::Conflict(_)));
    assert_eq!(port.started(), Vec::new());
}

#[tokio::test]
async fn migration_without_a_port_is_unsupported() {
    let node_id = NodeId::new();
    let storage = build_service(None);
    storage
        .record_data_roots(
            node_id,
            vec![
                healthy_root(node_id, "volumes", DataRootPurpose::Volumes),
                healthy_root(node_id, "fast", DataRootPurpose::Volumes),
            ],
        )
        .expect("roots recorded");
    storage
        .place_workload(
            "workload-1",
            node_id,
            DataRootPurpose::Volumes,
            "volumes",
            1_000,
        )
        .expect("placement succeeds");

    let error = storage
        .migrate_between_roots("workload-1", node_id, "volumes", "fast", |_| {})
        .await
        .expect_err("no migration port");

    assert!(matches!(error, DomainError::Unsupported(_)));
}
