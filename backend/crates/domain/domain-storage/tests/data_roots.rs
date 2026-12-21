//! Data root placement rules, health, and migration transitions.

use std::str::FromStr;

use domain_storage::{
    DataRoot, DataRootHealth, DataRootMigrationStatus, DataRootPurpose, NodeDataRoot,
    RootMigration, RootMigrationState, RootPlacement,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;

fn health(
    available: bool,
    writable: bool,
    capacity: u64,
    free: u64,
    reason: Option<&str>,
) -> DataRootHealth {
    DataRootHealth::new(
        available,
        writable,
        capacity,
        free,
        reason.map(str::to_owned),
    )
    .expect("valid health")
}

fn healthy() -> DataRootHealth {
    health(true, true, 1_000_000, 800_000, None)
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

fn volumes_root(node_id: NodeId) -> NodeDataRoot {
    root(
        node_id,
        "volumes",
        vec![DataRootPurpose::Volumes],
        0,
        Some(healthy()),
    )
}

#[test]
fn purpose_round_trips_and_rejects_unknown_names() {
    for purpose in DataRootPurpose::all() {
        assert_eq!(
            DataRootPurpose::from_str(purpose.as_str()).expect("known purpose"),
            purpose
        );
    }
    assert_eq!(DataRootPurpose::Volumes.as_str(), "volumes");
    assert!(DataRootPurpose::from_str("scratch").is_err());
}

#[test]
fn node_data_root_validates_its_fields() {
    let node_id = NodeId::new();
    assert!(
        NodeDataRoot::new(
            node_id,
            " ",
            "/srv/leaf/volumes",
            vec![DataRootPurpose::Volumes],
            0,
            None,
        )
        .is_err()
    );
    assert!(
        NodeDataRoot::new(
            node_id,
            "volumes",
            " ",
            vec![DataRootPurpose::Volumes],
            0,
            None,
        )
        .is_err()
    );
    assert!(NodeDataRoot::new(node_id, "volumes", "/srv/leaf/volumes", vec![], 0, None).is_err());
    assert!(
        NodeDataRoot::new(
            node_id,
            "volumes",
            "/srv/leaf/volumes",
            vec![DataRootPurpose::Volumes, DataRootPurpose::Volumes],
            0,
            None,
        )
        .is_err()
    );
}

#[test]
fn health_rejects_inconsistent_reports() {
    assert!(DataRootHealth::new(true, true, 100, 200, None).is_err());
    assert!(DataRootHealth::new(true, false, 100, 50, None).is_err());
    assert!(DataRootHealth::new(false, false, 100, 50, None).is_err());
    assert!(DataRootHealth::new(false, false, 100, 50, Some("  ".to_owned())).is_err());
}

#[test]
fn usable_health_respects_reserve_and_required_bytes() {
    let health = health(true, true, 1_000, 600, None);
    assert!(health.is_usable_for(500, 100));
    assert!(!health.is_usable_for(1, 600));
}

#[test]
fn placement_accepts_a_healthy_root_on_the_same_node() {
    let node_id = NodeId::new();
    let root = volumes_root(node_id);

    DataRoot::validate_placement(
        "volumes",
        Some(&root),
        node_id,
        DataRootPurpose::Volumes,
        1_000,
    )
    .expect("healthy root accepts the placement");
}

#[test]
fn placement_rejects_an_unknown_root_and_names_it() {
    let node_id = NodeId::new();

    let error =
        DataRoot::validate_placement("scratch", None, node_id, DataRootPurpose::Volumes, 1_000)
            .expect_err("unknown root");

    assert!(matches!(error, DomainError::Validation { .. }));
    assert!(error.to_string().contains("scratch"), "was `{error}`");
}

#[test]
fn placement_rejects_a_root_on_another_node_and_names_it() {
    let node_id = NodeId::new();
    let other_node = NodeId::new();
    let root = volumes_root(other_node);

    let error = DataRoot::validate_placement(
        "volumes",
        Some(&root),
        node_id,
        DataRootPurpose::Volumes,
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
    let root = root(
        node_id,
        "backups",
        vec![DataRootPurpose::Backups],
        0,
        Some(healthy()),
    );

    let error = DataRoot::validate_placement(
        "backups",
        Some(&root),
        node_id,
        DataRootPurpose::Volumes,
        1_000,
    )
    .expect_err("root does not serve volumes");

    assert!(matches!(error, DomainError::Validation { .. }));
    assert!(error.to_string().contains("backups"), "was `{error}`");
    assert!(error.to_string().contains("volumes"), "was `{error}`");
}

#[test]
fn placement_rejects_absent_read_only_and_full_roots() {
    let node_id = NodeId::new();
    let cases = [
        root(
            node_id,
            "absent",
            vec![DataRootPurpose::Volumes],
            0,
            Some(health(false, false, 1_000, 500, Some("path is missing"))),
        ),
        root(
            node_id,
            "read-only",
            vec![DataRootPurpose::Volumes],
            0,
            Some(health(
                false,
                false,
                1_000,
                500,
                Some("path is not writable"),
            )),
        ),
        root(
            node_id,
            "full",
            vec![DataRootPurpose::Volumes],
            0,
            Some(health(
                false,
                true,
                1_000,
                0,
                Some("free space is at or below the reserve"),
            )),
        ),
    ];

    for root in cases {
        let error = DataRoot::validate_placement(
            root.name(),
            Some(&root),
            node_id,
            DataRootPurpose::Volumes,
            100,
        )
        .expect_err("unhealthy root is rejected");

        assert!(matches!(error, DomainError::NotAcceptable(_)));
        assert!(error.to_string().contains(root.name()), "was `{error}`");
    }
}

#[test]
fn placement_rejects_a_root_whose_health_is_unknown() {
    let node_id = NodeId::new();
    let root = root(node_id, "volumes", vec![DataRootPurpose::Volumes], 0, None);

    let error = DataRoot::validate_placement(
        "volumes",
        Some(&root),
        node_id,
        DataRootPurpose::Volumes,
        100,
    )
    .expect_err("unknown health");

    assert!(matches!(error, DomainError::NotAcceptable(_)));
    assert!(error.to_string().contains("volumes"), "was `{error}`");
}

#[test]
fn placement_rejects_a_root_without_enough_unreserved_space() {
    let node_id = NodeId::new();
    let root = root(
        node_id,
        "volumes",
        vec![DataRootPurpose::Volumes],
        100,
        Some(health(true, true, 1_000, 600, None)),
    );

    let error = DataRoot::validate_placement(
        "volumes",
        Some(&root),
        node_id,
        DataRootPurpose::Volumes,
        501,
    )
    .expect_err("required bytes exceed unreserved free space");

    assert!(matches!(error, DomainError::NotAcceptable(_)));
    assert!(error.to_string().contains("volumes"), "was `{error}`");

    DataRoot::validate_placement(
        "volumes",
        Some(&root),
        node_id,
        DataRootPurpose::Volumes,
        500,
    )
    .expect("exactly the unreserved free space fits");
}

#[test]
fn migration_progresses_then_verifies_then_commits() {
    let node_id = NodeId::new();
    let mut migration =
        RootMigration::new("workload-1", node_id, "volumes", "fast").expect("valid migration");
    assert_eq!(
        migration.state(),
        &RootMigrationState::InProgress {
            progress_percent: 0
        }
    );

    migration.report_progress(25).expect("progress advances");
    migration.report_progress(75).expect("progress advances");
    assert!(
        migration.report_progress(50).is_err(),
        "progress must not regress"
    );
    assert!(migration.report_progress(101).is_err());
    assert_eq!(migration.placement_root(), "volumes");

    migration.verify().expect("verification succeeds");
    assert_eq!(migration.placement_root(), "volumes");

    migration.commit().expect("commit after verification");
    assert_eq!(migration.state(), &RootMigrationState::Committed);
    assert_eq!(migration.placement_root(), "fast");
    assert!(migration.commit().is_err(), "a migration commits once");
}

#[test]
fn commit_before_verification_is_refused() {
    let node_id = NodeId::new();
    let mut migration =
        RootMigration::new("workload-1", node_id, "volumes", "fast").expect("valid migration");
    migration.report_progress(100).expect("progress advances");

    let error = migration
        .commit()
        .expect_err("commit requires verification");

    assert!(matches!(error, DomainError::Conflict(_)));
    assert_eq!(
        migration.state(),
        &RootMigrationState::InProgress {
            progress_percent: 100
        }
    );
    assert_eq!(migration.placement_root(), "volumes");
}

#[test]
fn failed_migration_keeps_the_original_placement() {
    let node_id = NodeId::new();
    let mut migration =
        RootMigration::new("workload-1", node_id, "volumes", "fast").expect("valid migration");
    migration.report_progress(40).expect("progress advances");

    migration.fail("copy failed").expect("failure is recorded");

    assert_eq!(
        migration.state(),
        &RootMigrationState::Failed {
            reason: "copy failed".to_owned()
        }
    );
    assert_eq!(migration.placement_root(), "volumes");
    assert!(migration.commit().is_err());
    assert!(migration.verify().is_err());
    assert!(migration.report_progress(80).is_err());
    assert!(migration.fail("again").is_err());
}

#[test]
fn failed_verification_keeps_the_original_placement() {
    let node_id = NodeId::new();
    let mut migration =
        RootMigration::new("workload-1", node_id, "volumes", "fast").expect("valid migration");
    migration.verify().expect("verification succeeds");
    migration
        .fail("checksum mismatch")
        .expect("failure recorded");

    assert_eq!(migration.placement_root(), "volumes");
    assert!(migration.commit().is_err());
}

#[test]
fn migration_rejects_invalid_inputs() {
    let node_id = NodeId::new();
    assert!(RootMigration::new(" ", node_id, "volumes", "fast").is_err());
    assert!(RootMigration::new("workload-1", node_id, " ", "fast").is_err());
    assert!(RootMigration::new("workload-1", node_id, "volumes", "volumes").is_err());

    let mut migration =
        RootMigration::new("workload-1", node_id, "volumes", "fast").expect("valid migration");
    assert!(migration.fail("  ").is_err());
    assert_eq!(
        migration.state(),
        &RootMigrationState::InProgress {
            progress_percent: 0
        }
    );
}

#[test]
fn placement_validates_workload_and_root_names() {
    let node_id = NodeId::new();
    assert!(RootPlacement::new(" ", node_id, "volumes").is_err());
    assert!(RootPlacement::new("workload-1", node_id, " ").is_err());

    let placement = RootPlacement::new("workload-1", node_id, "volumes").expect("valid placement");
    assert_eq!(placement.workload(), "workload-1");
    assert_eq!(placement.node_id(), node_id);
    assert_eq!(placement.root_name(), "volumes");
}

#[test]
fn migration_status_validates_progress_and_reason() {
    assert!(DataRootMigrationStatus::in_progress(101).is_err());
    assert!(DataRootMigrationStatus::failed("  ").is_err());
    assert!(
        !DataRootMigrationStatus::in_progress(50)
            .expect("valid")
            .is_terminal()
    );
    assert!(DataRootMigrationStatus::verified().is_terminal());
    assert!(
        DataRootMigrationStatus::failed("copy failed")
            .expect("valid")
            .is_terminal()
    );
}
