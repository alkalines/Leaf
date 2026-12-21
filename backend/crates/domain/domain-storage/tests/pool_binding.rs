//! Storage pools bound to node data roots: binding validation and driver
//! changes.

use domain_storage::{
    DataRootHealth, DataRootPurpose, NodeDataRoot, PoolId, PoolKind, PoolRootBinding, StoragePool,
    validate_pool_binding,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;

fn health(available: bool, writable: bool, reason: Option<&str>) -> DataRootHealth {
    DataRootHealth::new(
        available,
        writable,
        1_000_000,
        800_000,
        reason.map(str::to_owned),
    )
    .expect("valid health")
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

fn healthy_volumes_root(node_id: NodeId) -> NodeDataRoot {
    root(
        node_id,
        "volumes",
        vec![DataRootPurpose::Volumes],
        Some(health(true, true, None)),
    )
}

fn bound_pool(node_id: NodeId, root_name: &str) -> StoragePool {
    let binding = PoolRootBinding::new(node_id, root_name).expect("valid binding");
    StoragePool::new_bound(
        PoolId::new(),
        "local".to_owned(),
        PoolKind::File,
        format!("/srv/leaf/{root_name}"),
        binding,
    )
    .expect("valid pool")
}

#[test]
fn a_pool_binds_to_a_healthy_volumes_root_on_the_same_node() {
    let node = NodeId::new();
    let pool = bound_pool(node, "volumes");
    let roots = vec![healthy_volumes_root(node)];

    let binding = pool.root_binding().expect("pool is bound");
    assert_eq!(binding.node_id(), node);
    assert_eq!(binding.root_name(), "volumes");
    validate_pool_binding(&pool, node, &roots).expect("binding is valid");
}

#[test]
fn binding_rejects_a_blank_root_name() {
    let node = NodeId::new();
    let error = PoolRootBinding::new(node, "   ").expect_err("blank root name");

    assert!(matches!(error, DomainError::Validation { .. }), "{error}");
}

#[test]
fn binding_rejects_an_unknown_root_and_names_it() {
    let node = NodeId::new();
    let pool = bound_pool(node, "scratch");
    let roots = vec![healthy_volumes_root(node)];

    let error = validate_pool_binding(&pool, node, &roots).expect_err("unknown root");

    assert!(matches!(error, DomainError::Validation { .. }), "{error}");
    assert!(error.to_string().contains("scratch"), "was `{error}`");
}

#[test]
fn binding_rejects_a_root_on_another_node_and_names_it() {
    let node = NodeId::new();
    let other_node = NodeId::new();
    let pool = bound_pool(node, "volumes");
    let roots = vec![healthy_volumes_root(other_node)];

    let error = validate_pool_binding(&pool, node, &roots).expect_err("root on another node");

    assert!(matches!(error, DomainError::Validation { .. }), "{error}");
    assert!(error.to_string().contains("volumes"), "was `{error}`");
    assert!(error.to_string().contains("another node"), "was `{error}`");
}

#[test]
fn binding_rejects_a_pool_bound_to_another_node_and_names_the_root() {
    let node = NodeId::new();
    let other_node = NodeId::new();
    let pool = bound_pool(other_node, "volumes");
    let roots = vec![healthy_volumes_root(node)];

    let error = validate_pool_binding(&pool, node, &roots).expect_err("pool bound elsewhere");

    assert!(matches!(error, DomainError::Validation { .. }), "{error}");
    assert!(error.to_string().contains("volumes"), "was `{error}`");
}

#[test]
fn binding_rejects_a_root_without_the_volumes_purpose() {
    let node = NodeId::new();
    let pool = bound_pool(node, "backups");
    let roots = vec![root(
        node,
        "backups",
        vec![DataRootPurpose::Backups],
        Some(health(true, true, None)),
    )];

    let error = validate_pool_binding(&pool, node, &roots).expect_err("root serves backups");

    assert!(matches!(error, DomainError::Validation { .. }), "{error}");
    assert!(error.to_string().contains("backups"), "was `{error}`");
}

#[test]
fn binding_rejects_absent_read_only_and_full_roots() {
    let node = NodeId::new();
    let roots = vec![
        root(node, "unknown-health", vec![DataRootPurpose::Volumes], None),
        root(
            node,
            "read-only",
            vec![DataRootPurpose::Volumes],
            Some(health(false, false, Some("read-only"))),
        ),
        root(
            node,
            "full",
            vec![DataRootPurpose::Volumes],
            Some(health(false, true, Some("below reserve"))),
        ),
    ];

    for name in ["unknown-health", "read-only", "full"] {
        let pool = bound_pool(node, name);
        let error = validate_pool_binding(&pool, node, &roots).expect_err("unhealthy root");

        assert!(matches!(error, DomainError::NotAcceptable(_)), "{error}");
        assert!(error.to_string().contains(name), "was `{error}`");
    }
}

#[test]
fn binding_rejects_an_unbound_pool() {
    let node = NodeId::new();
    let pool = StoragePool::new(
        PoolId::new(),
        "local".to_owned(),
        PoolKind::File,
        "/srv/leaf/volumes".to_owned(),
    )
    .expect("valid pool");
    let roots = vec![healthy_volumes_root(node)];

    let error = validate_pool_binding(&pool, node, &roots).expect_err("unbound pool");

    assert!(matches!(error, DomainError::Validation { .. }), "{error}");
}

#[test]
fn changing_a_pools_driver_is_refused_as_restart_required() {
    let node = NodeId::new();
    let pool = bound_pool(node, "volumes");

    pool.ensure_driver_unchanged(PoolKind::File)
        .expect("the same driver is accepted");
    let error = pool
        .ensure_driver_unchanged(PoolKind::Zfs)
        .expect_err("a driver change requires a restart");

    assert!(matches!(error, DomainError::NotAcceptable(_)), "{error}");
    assert!(
        error.to_string().contains("requires a restart"),
        "was `{error}`"
    );
    assert!(error.to_string().contains("local"), "was `{error}`");
}
