//! In-memory doubles for the ports this crate owns, behind the `fakes` feature.

use std::sync::Mutex;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;

use crate::gateway::{NodeGateway, NodeInfo, NodeStats};
use crate::node::Node;
use crate::repository::NodeRepository;

/// A [`NodeRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryNodeRepository {
    nodes: Mutex<Vec<Node>>,
}

impl InMemoryNodeRepository {
    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Node>> {
        self.nodes
            .lock()
            .expect("the node store lock is not poisoned")
    }
}

#[async_trait]
impl NodeRepository for InMemoryNodeRepository {
    async fn create(&self, node: &Node) -> Result<(), DomainError> {
        let mut nodes = self.lock();

        if nodes.iter().any(|stored| stored.name() == node.name()) {
            return Err(DomainError::conflict("node name already taken"));
        }

        nodes.push(node.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: NodeId) -> Result<Option<Node>, DomainError> {
        Ok(self.lock().iter().find(|node| node.id() == id).cloned())
    }

    async fn find_by_name(&self, name: &str) -> Result<Option<Node>, DomainError> {
        Ok(self.lock().iter().find(|node| node.name() == name).cloned())
    }

    async fn update(&self, node: &Node) -> Result<(), DomainError> {
        let mut nodes = self.lock();

        let stored = nodes
            .iter_mut()
            .find(|stored| stored.id() == node.id())
            .ok_or_else(|| DomainError::not_found("node"))?;

        *stored = node.clone();
        Ok(())
    }

    async fn delete(&self, id: NodeId) -> Result<(), DomainError> {
        self.lock().retain(|node| node.id() != id);
        Ok(())
    }

    async fn list(&self) -> Result<Vec<Node>, DomainError> {
        Ok(self.lock().clone())
    }
}

/// A [`NodeGateway`] that answers for exactly one node.
#[derive(Debug, Clone)]
pub struct FakeNodeGateway {
    known: NodeId,
    info: NodeInfo,
    stats: NodeStats,
}

impl FakeNodeGateway {
    /// A gateway that answers for `known` and reports `absent` for any other id.
    #[must_use]
    pub fn answering_for(known: NodeId) -> Self {
        Self {
            known,
            info: NodeInfo {
                version: "fake-agent/0.1.0".to_owned(),
                supported_kinds: vec!["container".to_owned(), "vm".to_owned()],
            },
            stats: NodeStats {
                load_centi: 12,
                memory_used_mb: 512,
                memory_total_mb: 4096,
            },
        }
    }

    fn ensure_known(&self, node: NodeId) -> Result<(), DomainError> {
        if node == self.known {
            Ok(())
        } else {
            Err(DomainError::not_found("node"))
        }
    }
}

#[async_trait]
impl NodeGateway for FakeNodeGateway {
    async fn info(&self, node: NodeId) -> Result<NodeInfo, DomainError> {
        self.ensure_known(node)?;
        Ok(self.info.clone())
    }

    async fn stats(&self, node: NodeId) -> Result<NodeStats, DomainError> {
        self.ensure_known(node)?;
        Ok(self.stats)
    }
}
