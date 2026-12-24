//! Registered node identity public keys and their storage port.

use async_trait::async_trait;
use jiff::Timestamp;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use pq_envelope::IdentityPublic;

/// A node's registered hybrid public identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeIdentity {
    node_id: NodeId,
    identity: IdentityPublic,
    enrolled_at: Timestamp,
    revoked_at: Option<Timestamp>,
}

impl NodeIdentity {
    /// Bind `identity` to `node_id` as an active identity.
    #[must_use]
    pub fn new(node_id: NodeId, identity: IdentityPublic, enrolled_at: Timestamp) -> Self {
        Self {
            node_id,
            identity,
            enrolled_at,
            revoked_at: None,
        }
    }

    /// Restore a stored row, including its revocation instant.
    #[must_use]
    pub fn restore(
        node_id: NodeId,
        identity: IdentityPublic,
        enrolled_at: Timestamp,
        revoked_at: Option<Timestamp>,
    ) -> Self {
        Self {
            node_id,
            identity,
            enrolled_at,
            revoked_at,
        }
    }

    /// The node this identity belongs to.
    #[must_use]
    pub fn node_id(&self) -> NodeId {
        self.node_id
    }

    /// The node's public identity.
    #[must_use]
    pub fn identity(&self) -> &IdentityPublic {
        &self.identity
    }

    /// The public key fingerprint.
    #[must_use]
    pub fn fingerprint(&self) -> &str {
        self.identity.fingerprint()
    }

    /// When the node enrolled this identity.
    #[must_use]
    pub fn enrolled_at(&self) -> Timestamp {
        self.enrolled_at
    }

    /// When the identity was revoked, when it was.
    #[must_use]
    pub fn revoked_at(&self) -> Option<Timestamp> {
        self.revoked_at
    }

    /// Whether the identity is still accepted.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.revoked_at.is_none()
    }

    /// Revoke the identity at `at`; revoking twice keeps the first instant.
    pub fn revoke(&mut self, at: Timestamp) {
        if self.revoked_at.is_none() {
            self.revoked_at = Some(at);
        }
    }
}

/// Storage for node identity public keys.
#[async_trait]
pub trait NodeIdentityRepository: Send + Sync {
    /// Bind a new active identity to its node, revoking any previous active
    /// identity for that node in the same operation.
    async fn bind(&self, identity: &NodeIdentity) -> Result<(), DomainError>;

    /// Find the node's active identity, ignoring revoked rows.
    async fn find_active(&self, node_id: NodeId) -> Result<Option<NodeIdentity>, DomainError>;

    /// Find the active identity carrying `fingerprint`.
    async fn find_active_by_fingerprint(
        &self,
        fingerprint: &str,
    ) -> Result<Option<NodeIdentity>, DomainError>;

    /// Revoke every active identity for `node_id` at `at`.
    async fn revoke(&self, node_id: NodeId, at: Timestamp) -> Result<(), DomainError>;

    /// Remove every identity row for `node_id`.
    async fn delete_for_node(&self, node_id: NodeId) -> Result<(), DomainError>;

    /// Every identity row for `node_id`, active and revoked, newest first.
    async fn list_for_node(&self, node_id: NodeId) -> Result<Vec<NodeIdentity>, DomainError>;
}

/// Run the [`NodeIdentityRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the repository violates the contract or a fixture cannot be
/// built.
pub async fn run_contract<F, Fut>(build: F)
where
    F: Fn() -> Fut,
    Fut: Future<Output = std::sync::Arc<dyn NodeIdentityRepository>>,
{
    let repository = build().await;
    let node = NodeId::new();
    let now: Timestamp = "2026-12-22T10:00:00Z".parse().expect("a valid instant");
    let first = pq_envelope::IdentityKeypair::generate()
        .expect("identity")
        .public();
    let stored = NodeIdentity::new(node, first.clone(), now);
    repository.bind(&stored).await.expect("bind");
    let active = repository
        .find_active(node)
        .await
        .expect("lookup")
        .expect("active identity");
    assert_eq!(active.identity(), &first);
    assert!(active.is_active());
    assert_eq!(
        repository
            .find_active_by_fingerprint(first.fingerprint())
            .await
            .expect("lookup")
            .expect("fingerprint")
            .node_id(),
        node
    );

    let second = pq_envelope::IdentityKeypair::generate()
        .expect("identity")
        .public();
    let replaced = NodeIdentity::new(
        node,
        second.clone(),
        now + jiff::SignedDuration::from_secs(1),
    );
    repository.bind(&replaced).await.expect("rebind");
    let active = repository
        .find_active(node)
        .await
        .expect("lookup")
        .expect("active identity");
    assert_eq!(active.identity(), &second);
    assert!(
        repository
            .find_active_by_fingerprint(first.fingerprint())
            .await
            .expect("lookup")
            .is_none()
    );

    repository
        .revoke(node, now + jiff::SignedDuration::from_secs(2))
        .await
        .expect("revoke");
    assert!(
        repository
            .find_active(node)
            .await
            .expect("lookup")
            .is_none()
    );
    let rows = repository.list_for_node(node).await.expect("list");
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|row| !row.is_active()));

    repository.delete_for_node(node).await.expect("delete");
    let remaining = repository.list_for_node(node).await.expect("list");
    assert!(remaining.is_empty(), "{remaining:?}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::InMemoryNodeIdentityRepository;

    #[tokio::test]
    async fn in_memory_identity_repository_honours_the_contract() {
        run_contract(|| async {
            let repository: std::sync::Arc<dyn NodeIdentityRepository> =
                std::sync::Arc::new(InMemoryNodeIdentityRepository::default());
            repository
        })
        .await;
    }
}
