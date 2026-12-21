//! The node repository port and its contract suite.

use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;

use crate::node::Node;

/// Storage for [`Node`] records.
#[async_trait]
pub trait NodeRepository: Send + Sync {
    /// Store a new node, rejecting a name another node already holds.
    async fn create(&self, node: &Node) -> Result<(), DomainError>;

    /// Find a node by identifier.
    async fn find_by_id(&self, id: NodeId) -> Result<Option<Node>, DomainError>;

    /// Find a node by its operator-facing name.
    async fn find_by_name(&self, name: &str) -> Result<Option<Node>, DomainError>;

    /// Replace the stored record for an existing node.
    async fn update(&self, node: &Node) -> Result<(), DomainError>;

    /// Remove a node, if present.
    async fn delete(&self, id: NodeId) -> Result<(), DomainError>;

    /// Every node, in a stable order.
    async fn list(&self) -> Result<Vec<Node>, DomainError>;
}

/// Run the [`NodeRepository`] contract against one implementation.
///
/// `build` hands out a repository with no rows, and it is awaited because an
/// adapter backed by a database clears its rows asynchronously; the fake simply
/// returns a new instance. The suite calls it once per case, so the cases stay
/// independent.
pub async fn run_contract<F, Fut>(build: F)
where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = Arc<dyn NodeRepository>>,
{
    creates_and_finds_by_id(build().await.as_ref()).await;
    creates_and_finds_by_name(build().await.as_ref()).await;
    rejects_a_taken_name(build().await.as_ref()).await;
    updates_an_existing_node(build().await.as_ref()).await;
    deletes_a_node(build().await.as_ref()).await;
    lists_every_node(build().await.as_ref()).await;
    reports_a_missing_node_as_absent(build().await.as_ref()).await;
    round_trips_kinds_and_capacity(build().await.as_ref()).await;
    round_trips_readings(build().await.as_ref()).await;
    round_trips_credentials(build().await.as_ref()).await;
    round_trips_connection_and_service_fields(build().await.as_ref()).await;
    round_trips_observed_state(build().await.as_ref()).await;
    round_trips_capability_snapshot(build().await.as_ref()).await;
}

fn node(name: &str) -> Node {
    use crate::status::NodeStatus;

    Node::new(
        NodeId::new(),
        name.to_owned(),
        "10.0.0.5".to_owned(),
        9090,
        "rack-a".to_owned(),
        NodeStatus::Offline,
    )
    .expect("the suite only builds valid nodes")
}

async fn creates_and_finds_by_id(repository: &dyn NodeRepository) {
    let stored = node("by-id");
    repository.create(&stored).await.expect("create succeeds");

    assert_eq!(
        repository
            .find_by_id(stored.id())
            .await
            .expect("lookup succeeds"),
        Some(stored)
    );
}

async fn creates_and_finds_by_name(repository: &dyn NodeRepository) {
    let stored = node("by-name");
    repository.create(&stored).await.expect("create succeeds");

    assert_eq!(
        repository
            .find_by_name("by-name")
            .await
            .expect("lookup succeeds"),
        Some(stored)
    );
}

async fn rejects_a_taken_name(repository: &dyn NodeRepository) {
    repository
        .create(&node("taken"))
        .await
        .expect("create succeeds");

    let error = repository
        .create(&node("taken"))
        .await
        .expect_err("two nodes cannot share a name");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

async fn updates_an_existing_node(repository: &dyn NodeRepository) {
    let mut stored = node("update");
    repository.create(&stored).await.expect("create succeeds");

    stored.set_certificate_fingerprint(Some("AB:CD".to_owned()));
    repository.update(&stored).await.expect("update succeeds");

    let found = repository
        .find_by_id(stored.id())
        .await
        .expect("lookup succeeds")
        .expect("the node is present");

    assert_eq!(found.certificate_fingerprint(), Some("AB:CD"));
}

async fn round_trips_kinds_and_capacity(repository: &dyn NodeRepository) {
    let mut stored = node("capacity");
    stored.set_kinds(vec!["vm".to_owned()]);
    stored.set_capacity(4096, 200);
    repository.create(&stored).await.expect("create succeeds");

    let found = repository
        .find_by_id(stored.id())
        .await
        .expect("lookup succeeds")
        .expect("the node is present");
    assert_eq!(found.kinds(), ["vm".to_owned()]);
    assert_eq!(found.memory_total_mb(), 4096);
    assert_eq!(found.disk_total_gb(), 200);
    assert!(!found.serves_kind("container"));

    stored.set_capacity(8192, 400);
    repository.update(&stored).await.expect("update succeeds");
    let updated = repository
        .find_by_id(stored.id())
        .await
        .expect("lookup succeeds")
        .expect("the node is present");
    assert_eq!(updated.memory_total_mb(), 8192);
    assert_eq!(updated.disk_total_gb(), 400);
}

async fn round_trips_readings(repository: &dyn NodeRepository) {
    let mut stored = node("readings");
    stored.record_readings(crate::node::NodeReadings {
        load_centi: 1_250,
        memory_used_mb: 2_048,
        disk_used_gb: 40,
        storage_pools: vec![crate::gateway::StoragePoolReading {
            name: "default".to_owned(),
            total_bytes: 100 * 1024 * 1024 * 1024,
            used_bytes: 40 * 1024 * 1024 * 1024,
        }],
        rx_bytes: 4_096,
        tx_bytes: 8_192,
    });
    repository.create(&stored).await.expect("create succeeds");

    let found = repository
        .find_by_id(stored.id())
        .await
        .expect("lookup succeeds")
        .expect("the node is present");
    assert_eq!(found.readings(), stored.readings());

    let mut updated = stored.clone();
    updated.record_readings(crate::node::NodeReadings {
        load_centi: 500,
        memory_used_mb: 1_024,
        disk_used_gb: 20,
        storage_pools: Vec::new(),
        rx_bytes: 1,
        tx_bytes: 2,
    });
    repository.update(&updated).await.expect("update succeeds");
    let reread = repository
        .find_by_id(stored.id())
        .await
        .expect("lookup succeeds")
        .expect("the node is present");
    assert_eq!(reread.readings(), updated.readings());
}

async fn round_trips_connection_and_service_fields(repository: &dyn NodeRepository) {
    let mut stored = node("connection");
    stored.set_scheme(crate::scheme::NodeScheme::Http);
    stored.set_behind_proxy(true);
    stored.set_daemon_connect_port(9443).expect("valid port");
    stored.set_daemon_sftp_port(2222).expect("valid port");
    stored.set_sftp_alias(Some("play.example.com".to_owned()));
    stored
        .set_base_directory("/srv/leaf")
        .expect("absolute path");
    stored.set_upload_size_bytes(1_048_576);
    stored.set_public(false);
    stored.set_description(Some("EU node".to_owned()));
    stored
        .set_tags(["eu".to_owned(), "web".to_owned()])
        .expect("valid tags");
    repository.create(&stored).await.expect("create succeeds");

    let found = repository
        .find_by_id(stored.id())
        .await
        .expect("lookup succeeds")
        .expect("the node is present");
    assert_eq!(found, stored);

    stored.set_daemon_connect_port(9555).expect("valid port");
    stored.set_public(true);
    stored.set_tags(["eu".to_owned()]).expect("valid tags");
    repository.update(&stored).await.expect("update succeeds");
    let updated = repository
        .find_by_id(stored.id())
        .await
        .expect("lookup succeeds")
        .expect("the node is present");
    assert_eq!(updated, stored);
    assert_eq!(updated.daemon_listen_port(), 9555);
}

async fn round_trips_credentials(repository: &dyn NodeRepository) {
    let mut stored = node("credentials");
    let expires = "2026-12-16T10:00:00Z"
        .parse::<jiff::Timestamp>()
        .expect("a valid instant");
    stored
        .set_credential("cipher-credential".to_owned(), expires)
        .expect("valid credential");
    stored
        .set_enrollment_token("cipher-enrollment".to_owned(), expires)
        .expect("valid enrollment token");
    repository.create(&stored).await.expect("create succeeds");

    let found = repository
        .find_by_id(stored.id())
        .await
        .expect("lookup succeeds")
        .expect("the node is present");
    assert_eq!(found, stored);

    stored.clear_enrollment_token();
    repository.update(&stored).await.expect("update succeeds");
    let updated = repository
        .find_by_id(stored.id())
        .await
        .expect("lookup succeeds")
        .expect("the node is present");
    assert_eq!(updated, stored);
    assert!(!updated.has_enrollment_token());
}

async fn deletes_a_node(repository: &dyn NodeRepository) {
    let stored = node("delete");
    repository.create(&stored).await.expect("create succeeds");

    repository
        .delete(stored.id())
        .await
        .expect("delete succeeds");

    assert_eq!(
        repository
            .find_by_id(stored.id())
            .await
            .expect("lookup succeeds"),
        None
    );
}

async fn lists_every_node(repository: &dyn NodeRepository) {
    let first = node("list-one");
    let second = node("list-two");
    repository.create(&first).await.expect("create succeeds");
    repository.create(&second).await.expect("create succeeds");

    let listed = repository.list().await.expect("list succeeds");

    assert_eq!(listed.len(), 2);
    assert!(listed.contains(&first));
    assert!(listed.contains(&second));
}

async fn reports_a_missing_node_as_absent(repository: &dyn NodeRepository) {
    assert_eq!(
        repository
            .find_by_id(NodeId::new())
            .await
            .expect("lookup succeeds"),
        None
    );
}

async fn round_trips_observed_state(repository: &dyn NodeRepository) {
    use std::collections::BTreeMap;

    use crate::gateway::{
        CapabilityOperation, CapabilityScope, CapabilityState, InstanceKind, NodeCapabilities,
    };
    use crate::observed::{
        AppliedConfigStatus, FirewallEnforcement, NodeHealth, NodeObservedState,
        ObservedAppliedConfig, ObservedDataRoot, ObservedInstance, ObservedLifecycle,
    };

    let observed_at = "2026-12-15T10:00:00Z"
        .parse::<jiff::Timestamp>()
        .expect("a valid instant");
    let capabilities = NodeCapabilities::from_entries(BTreeMap::from([
        (
            (CapabilityScope::Node, CapabilityOperation::SystemInfo),
            CapabilityState::Ready,
        ),
        (
            (CapabilityScope::Node, CapabilityOperation::Firewall),
            CapabilityState::unavailable("nft is absent").expect("a reason"),
        ),
        (
            (
                CapabilityScope::Instance(InstanceKind::Vm),
                CapabilityOperation::InstanceCreate,
            ),
            CapabilityState::Unsupported,
        ),
    ]))
    .expect("a valid snapshot");
    let state = NodeObservedState::new(
        "boot-1",
        7,
        observed_at,
        NodeHealth::degraded("one provider is down").expect("a reason"),
        BTreeMap::from([("agent".to_owned(), "0.1.0".to_owned())]),
        capabilities,
        vec![ObservedDataRoot::new("volumes", true, true, 1_000, 400, None).expect("a valid root")],
        FirewallEnforcement::unavailable("nft is absent").expect("a reason"),
        Some(
            ObservedAppliedConfig::new(
                6,
                "digest-6",
                AppliedConfigStatus::RestartRequired {
                    reason: "bootstrap changed".to_owned(),
                },
            )
            .expect("a valid applied config"),
        ),
        vec![
            ObservedInstance::new(
                "vm-1",
                InstanceKind::Vm,
                ObservedLifecycle::Installing,
                observed_at,
            )
            .expect("a valid instance")
            .with_operation("op-1", Some(40), Some("copying"))
            .expect("a valid operation"),
        ],
    )
    .expect("a valid snapshot");

    let mut stored = node("observed");
    stored.record_observed_state(state.clone(), observed_at);
    repository.create(&stored).await.expect("create succeeds");

    let found = repository
        .find_by_id(stored.id())
        .await
        .expect("lookup succeeds")
        .expect("the node is present");

    assert_eq!(found, stored);
    assert_eq!(found.observed_state(), Some(&state));
    assert_eq!(found.capabilities(), state.capabilities());
    assert_eq!(found.last_seen(), Some(observed_at));

    let mut cleared = stored.clone();
    cleared.set_last_seen(None);
    repository.update(&cleared).await.expect("update succeeds");
    let updated = repository
        .find_by_id(stored.id())
        .await
        .expect("lookup succeeds")
        .expect("the node is present");
    assert_eq!(updated, cleared);
}

async fn round_trips_capability_snapshot(repository: &dyn NodeRepository) {
    use std::collections::BTreeMap;

    use crate::gateway::{CapabilityOperation, CapabilityScope, CapabilityState, NodeCapabilities};

    let capabilities = NodeCapabilities::from_entries(BTreeMap::from([(
        (CapabilityScope::Node, CapabilityOperation::Diagnostics),
        CapabilityState::unavailable("log buffer is full").expect("a reason"),
    )]))
    .expect("a valid snapshot");
    let mut stored = node("capabilities");
    stored.record_capabilities(capabilities.clone());
    repository.create(&stored).await.expect("create succeeds");

    let found = repository
        .find_by_id(stored.id())
        .await
        .expect("lookup succeeds")
        .expect("the node is present");

    assert_eq!(found, stored);
    assert_eq!(found.observed_state(), None);
    assert_eq!(found.capabilities(), &capabilities);
}

#[cfg(feature = "fakes")]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::InMemoryNodeRepository;

    #[tokio::test]
    async fn in_memory_repository_honours_the_contract() {
        run_contract(|| async {
            let repository: Arc<dyn NodeRepository> = Arc::new(InMemoryNodeRepository::default());
            repository
        })
        .await;
    }
}
