//! The node configuration revision repository port and its contract suite.

use std::sync::Arc;

use async_trait::async_trait;
use jiff::Timestamp;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;

use crate::config_revision::{
    DataRoot, DataRootPurpose, DesiredConfigDraft, DesiredNodeConfig, FeaturesConfig,
    FirewallConfig, FirewallToggles, NetworkSpec, NodeConfigRevision, PoolSpec,
    RevisionApplyStatus, UpnpConfig,
};

/// Identifiers a revision repository contract case runs against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RevisionSeed {
    /// The node the cases store revisions for.
    pub node: NodeId,
    /// A second node, so per-node isolation is observable.
    pub other_node: NodeId,
}

/// Storage for numbered desired configuration revisions.
///
/// Saving is a compare-and-swap on the revision number: a new revision must be
/// strictly greater than the latest stored revision for its node, and a
/// concurrent save of the same number fails with [`DomainError::Conflict`].
#[async_trait]
pub trait NodeConfigRevisionRepository: Send + Sync {
    /// The newest revision stored for `node_id`, when one exists.
    async fn latest_revision(
        &self,
        node_id: NodeId,
    ) -> Result<Option<NodeConfigRevision>, DomainError>;

    /// Every revision stored for `node_id`, oldest first.
    async fn list_revisions(&self, node_id: NodeId)
    -> Result<Vec<NodeConfigRevision>, DomainError>;

    /// Store a new revision when its number is newer than the latest.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the revision number is not
    /// strictly greater than the latest stored revision for the node.
    async fn save_revision(&self, revision: &NodeConfigRevision) -> Result<(), DomainError>;

    /// Record the apply status and the node's applied revision view.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the revision does not exist and
    /// [`DomainError::Conflict`] when the status contradicts the revision's
    /// current state.
    async fn record_apply_status(
        &self,
        node_id: NodeId,
        revision: u64,
        status: RevisionApplyStatus,
        applied_revision: Option<u64>,
        last_error: Option<String>,
        at: Timestamp,
    ) -> Result<NodeConfigRevision, DomainError>;

    /// The highest applied revision the panel has observed for `node_id`.
    async fn applied_revision(&self, node_id: NodeId) -> Result<Option<u64>, DomainError>;
}

/// Run the [`NodeConfigRevisionRepository`] contract against one implementation.
///
/// `build` hands out an empty repository and the node identifiers each case
/// may use. The suite calls it once per case, so the cases stay independent.
pub async fn run_contract<F, Fut>(build: F)
where
    F: Fn() -> Fut,
    Fut: Future<Output = (Arc<dyn NodeConfigRevisionRepository>, RevisionSeed)>,
{
    let (repository, seed) = build().await;
    latest_is_absent_before_any_save(repository.as_ref(), seed).await;

    let (repository, seed) = build().await;
    saves_a_pending_revision_with_its_document_and_digest(repository.as_ref(), seed).await;

    let (repository, seed) = build().await;
    rejects_a_revision_that_is_not_newer_than_the_latest(repository.as_ref(), seed).await;

    let (repository, seed) = build().await;
    keeps_revisions_isolated_per_node(repository.as_ref(), seed).await;

    let (repository, seed) = build().await;
    records_apply_status_and_reports_the_applied_revision(repository.as_ref(), seed).await;

    let (repository, seed) = build().await;
    record_apply_status_rejects_an_unknown_revision(repository.as_ref(), seed).await;

    let (repository, seed) = build().await;
    lists_revisions_in_ascending_order(repository.as_ref(), seed).await;
}

fn at(instant: &str) -> Timestamp {
    instant.parse().expect("the suite only uses valid instants")
}

fn document(revision: u64) -> DesiredNodeConfig {
    let draft = DesiredConfigDraft::new(
        vec![
            DataRoot::new(
                "volumes",
                "/srv/volumes",
                vec![DataRootPurpose::Volumes],
                None,
            )
            .expect("a valid root"),
        ],
        vec![PoolSpec::new("default", "volumes", "dir").expect("a valid pool")],
        vec![
            NetworkSpec::new(
                "private",
                "10.10.0.0/24".parse().expect("a CIDR"),
                Some("10.10.0.1".parse().expect("an address")),
            )
            .expect("a valid network"),
        ],
        FirewallConfig::new("eth0", true, FirewallToggles::new(true, true))
            .expect("a valid firewall"),
        FeaturesConfig::new(UpnpConfig::new(false, 60).expect("valid upnp settings")),
    )
    .expect("a valid draft");
    draft.document(revision)
}

fn pending(seed: &RevisionSeed, revision: u64, created_at: Timestamp) -> NodeConfigRevision {
    NodeConfigRevision::pending(seed.node, document(revision), created_at)
}

async fn latest_is_absent_before_any_save(
    repository: &dyn NodeConfigRevisionRepository,
    seed: RevisionSeed,
) {
    assert_eq!(
        repository
            .latest_revision(seed.node)
            .await
            .expect("lookup succeeds"),
        None
    );
    assert_eq!(
        repository
            .applied_revision(seed.node)
            .await
            .expect("lookup succeeds"),
        None
    );
}

async fn saves_a_pending_revision_with_its_document_and_digest(
    repository: &dyn NodeConfigRevisionRepository,
    seed: RevisionSeed,
) {
    let stored = pending(&seed, 1, at("2026-12-21T10:00:00Z"));
    repository
        .save_revision(&stored)
        .await
        .expect("save succeeds");

    assert_eq!(
        repository
            .latest_revision(seed.node)
            .await
            .expect("lookup succeeds"),
        Some(stored)
    );
}

async fn rejects_a_revision_that_is_not_newer_than_the_latest(
    repository: &dyn NodeConfigRevisionRepository,
    seed: RevisionSeed,
) {
    let first = pending(&seed, 1, at("2026-12-21T10:00:00Z"));
    repository
        .save_revision(&first)
        .await
        .expect("save succeeds");

    let duplicate = pending(&seed, 1, at("2026-12-21T10:01:00Z"));
    let error = repository
        .save_revision(&duplicate)
        .await
        .expect_err("the same revision is a conflict");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");

    let second = pending(&seed, 2, at("2026-12-21T10:02:00Z"));
    repository
        .save_revision(&second)
        .await
        .expect("save succeeds");
    let lower = pending(&seed, 1, at("2026-12-21T10:03:00Z"));
    let error = repository
        .save_revision(&lower)
        .await
        .expect_err("a lower revision is a conflict");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

async fn keeps_revisions_isolated_per_node(
    repository: &dyn NodeConfigRevisionRepository,
    seed: RevisionSeed,
) {
    let first = pending(&seed, 1, at("2026-12-21T10:00:00Z"));
    repository
        .save_revision(&first)
        .await
        .expect("save succeeds");

    let other =
        NodeConfigRevision::pending(seed.other_node, document(1), at("2026-12-21T10:01:00Z"));
    repository
        .save_revision(&other)
        .await
        .expect("the other node starts its own numbering");

    let other_second =
        NodeConfigRevision::pending(seed.other_node, document(2), at("2026-12-21T10:02:00Z"));
    repository
        .save_revision(&other_second)
        .await
        .expect("the other node advances independently");

    assert_eq!(
        repository
            .latest_revision(seed.node)
            .await
            .expect("lookup succeeds"),
        Some(first)
    );
    assert_eq!(
        repository
            .latest_revision(seed.other_node)
            .await
            .expect("lookup succeeds"),
        Some(other_second)
    );
}

async fn records_apply_status_and_reports_the_applied_revision(
    repository: &dyn NodeConfigRevisionRepository,
    seed: RevisionSeed,
) {
    let created_at = at("2026-12-21T10:00:00Z");
    let first = pending(&seed, 1, created_at);
    repository
        .save_revision(&first)
        .await
        .expect("save succeeds");

    let applied = repository
        .record_apply_status(
            seed.node,
            1,
            RevisionApplyStatus::Applied,
            Some(1),
            None,
            at("2026-12-21T10:05:00Z"),
        )
        .await
        .expect("status recorded");
    assert_eq!(applied.status(), &RevisionApplyStatus::Applied);
    assert_eq!(applied.applied_revision(), Some(1));
    assert_eq!(applied.last_error(), None);
    assert_eq!(applied.created_at(), created_at);
    assert_eq!(applied.updated_at(), at("2026-12-21T10:05:00Z"));
    assert_eq!(
        repository
            .latest_revision(seed.node)
            .await
            .expect("lookup succeeds"),
        Some(applied)
    );
    assert_eq!(
        repository
            .applied_revision(seed.node)
            .await
            .expect("lookup succeeds"),
        Some(1)
    );

    let second = pending(&seed, 2, at("2026-12-21T10:06:00Z"));
    repository
        .save_revision(&second)
        .await
        .expect("save succeeds");
    assert_eq!(
        repository
            .applied_revision(seed.node)
            .await
            .expect("lookup succeeds"),
        Some(1),
        "a pending revision does not change the applied revision"
    );

    let reason = "stale revision 2 rejected; node is at revision 5".to_owned();
    let failed = repository
        .record_apply_status(
            seed.node,
            2,
            RevisionApplyStatus::Failed {
                reason: reason.clone(),
            },
            Some(5),
            Some(reason.clone()),
            at("2026-12-21T10:07:00Z"),
        )
        .await
        .expect("status recorded");
    assert_eq!(
        failed.status(),
        &RevisionApplyStatus::Failed {
            reason: reason.clone()
        }
    );
    assert_eq!(failed.applied_revision(), Some(5));
    assert_eq!(failed.last_error(), Some(reason.as_str()));
    assert_eq!(
        repository
            .applied_revision(seed.node)
            .await
            .expect("lookup succeeds"),
        Some(5),
        "the node's reported applied revision refreshes the panel view"
    );

    let third = pending(&seed, 3, at("2026-12-21T10:08:00Z"));
    repository
        .save_revision(&third)
        .await
        .expect("save succeeds");
    let still_pending = repository
        .record_apply_status(
            seed.node,
            3,
            RevisionApplyStatus::Pending,
            None,
            Some("agent unreachable".to_owned()),
            at("2026-12-21T10:09:00Z"),
        )
        .await
        .expect("pending status recorded");
    assert_eq!(still_pending.status(), &RevisionApplyStatus::Pending);
    assert_eq!(still_pending.last_error(), Some("agent unreachable"));
    assert_eq!(still_pending.applied_revision(), None);
}

async fn record_apply_status_rejects_an_unknown_revision(
    repository: &dyn NodeConfigRevisionRepository,
    seed: RevisionSeed,
) {
    let error = repository
        .record_apply_status(
            seed.node,
            7,
            RevisionApplyStatus::Applied,
            Some(7),
            None,
            at("2026-12-21T10:00:00Z"),
        )
        .await
        .expect_err("an unknown revision is absent");
    assert!(matches!(error, DomainError::NotFound { .. }), "{error}");
}

async fn lists_revisions_in_ascending_order(
    repository: &dyn NodeConfigRevisionRepository,
    seed: RevisionSeed,
) {
    for revision in 1..=3 {
        let stored = pending(&seed, revision, at("2026-12-21T10:00:00Z"));
        repository
            .save_revision(&stored)
            .await
            .expect("save succeeds");
    }

    let revisions = repository
        .list_revisions(seed.node)
        .await
        .expect("listing succeeds");
    assert_eq!(
        revisions
            .iter()
            .map(NodeConfigRevision::revision)
            .collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
}

#[cfg(feature = "fakes")]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::InMemoryNodeConfigRevisionRepository;

    #[tokio::test]
    async fn in_memory_revision_repository_honours_the_contract() {
        run_contract(|| async {
            let repository: Arc<dyn NodeConfigRevisionRepository> =
                Arc::new(InMemoryNodeConfigRevisionRepository::default());
            (
                repository,
                RevisionSeed {
                    node: NodeId::new(),
                    other_node: NodeId::new(),
                },
            )
        })
        .await;
    }
}
