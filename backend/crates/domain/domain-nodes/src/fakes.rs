//! In-memory doubles for the ports this crate owns, behind the `fakes` feature.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;

use crate::gateway::{
    ConsoleFrame, InstanceRequest, InstanceStats, NodeGateway, NodeInfo, NodeStats, PowerAction,
};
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
///
/// It remembers the instances it created and the power actions it applied, so a
/// test can assert what the panel asked the node to do.
#[derive(Debug, Clone)]
pub struct FakeNodeGateway {
    known: NodeId,
    info: NodeInfo,
    stats: NodeStats,
    calls: Arc<Mutex<Vec<String>>>,
    refusal: Arc<Mutex<Option<String>>>,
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
            calls: Arc::new(Mutex::new(Vec::new())),
            refusal: Arc::new(Mutex::new(None)),
        }
    }

    /// A gateway that refuses every instance call, for the failure path.
    ///
    /// Identity and stats still answer: a node whose agent is reachable but whose
    /// provider fails is exactly the case the handlers have to record.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    #[must_use]
    pub fn refusing(known: NodeId, reason: &str) -> Self {
        let gateway = Self::answering_for(known);
        gateway
            .refusal
            .lock()
            .expect("no test panics while holding it")
            .replace(reason.to_owned());
        gateway
    }

    /// The reason every instance call fails with, when this gateway refuses.
    fn refusal(&self) -> Option<String> {
        self.refusal
            .lock()
            .expect("no test panics while holding it")
            .clone()
    }

    /// What the panel asked this node to do, oldest first.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    #[must_use]
    pub fn calls(&self) -> Vec<String> {
        self.calls
            .lock()
            .expect("no test panics while holding it")
            .clone()
    }

    fn record(&self, call: String) {
        self.calls
            .lock()
            .expect("no test panics while holding it")
            .push(call);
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

    async fn create_instance(
        &self,
        node: NodeId,
        request: &InstanceRequest,
    ) -> Result<String, DomainError> {
        self.ensure_known(node)?;

        if let Some(reason) = self.refusal() {
            return Err(DomainError::unavailable(reason));
        }

        self.record(format!("create:{}", request.kind));

        Ok(format!("fake-{}", request.kind))
    }

    async fn delete_instance(&self, node: NodeId, provider_id: &str) -> Result<(), DomainError> {
        self.ensure_known(node)?;

        if let Some(reason) = self.refusal() {
            return Err(DomainError::unavailable(reason));
        }

        self.record(format!("delete:{provider_id}"));

        Ok(())
    }

    async fn power_instance(
        &self,
        node: NodeId,
        provider_id: &str,
        action: PowerAction,
    ) -> Result<(), DomainError> {
        self.ensure_known(node)?;

        if let Some(reason) = self.refusal() {
            return Err(DomainError::unavailable(reason));
        }

        self.record(format!("power:{provider_id}:{action:?}"));

        Ok(())
    }

    async fn instance_stats(
        &self,
        node: NodeId,
        provider_id: &str,
    ) -> Result<InstanceStats, DomainError> {
        self.ensure_known(node)?;

        if let Some(reason) = self.refusal() {
            return Err(DomainError::unavailable(reason));
        }

        self.record(format!("stats:{provider_id}"));

        Ok(InstanceStats {
            cpu_centi: 25,
            memory_used_mb: 256,
            memory_limit_mb: 1024,
            disk_used_gb: 2,
        })
    }

    /// Echoes every input frame back as output, which is what a console does
    /// once the instance is attached to a terminal.
    async fn open_console(
        &self,
        node: NodeId,
        provider_id: &str,
        mut input: tokio::sync::mpsc::UnboundedReceiver<ConsoleFrame>,
        output: tokio::sync::mpsc::UnboundedSender<ConsoleFrame>,
    ) -> Result<(), DomainError> {
        self.ensure_known(node)?;

        if let Some(reason) = self.refusal() {
            return Err(DomainError::unavailable(reason));
        }

        self.record(format!("console:{provider_id}"));

        while let Some(frame) = input.recv().await {
            let reply = match frame {
                ConsoleFrame::Input(bytes) => ConsoleFrame::Output(bytes),
                other => other,
            };

            if output.send(reply).is_err() {
                break;
            }
        }

        Ok(())
    }
}
