//! In-memory doubles for the ports this crate owns, behind the `fakes` feature.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;

use crate::gateway::{
    CloneSpec, ConsoleFrame, InstanceRequest, InstanceStats, MediaEntry, MigrateSpec, NodeGateway,
    NodeGatewayParity, NodeInfo, NodeStats, PowerAction,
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
    media: Arc<Mutex<Vec<MediaEntry>>>,
    exec_stdout: Arc<Mutex<String>>,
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
            media: Arc::new(Mutex::new(Vec::new())),
            exec_stdout: Arc::new(Mutex::new(String::new())),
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

    /// Set what `exec` writes to standard output.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    pub fn set_exec_stdout(&self, stdout: &str) {
        stdout.clone_into(
            &mut self
                .exec_stdout
                .lock()
                .expect("no test panics while holding it"),
        );
    }
    fn ensure_known(&self, node: NodeId) -> Result<(), DomainError> {
        if node == self.known {
            Ok(())
        } else {
            Err(DomainError::not_found("node"))
        }
    }

    /// Seed the media entries the gateway reports.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    #[must_use]
    pub fn with_media(self, entries: Vec<MediaEntry>) -> Self {
        *self.media.lock().expect("no test panics while holding it") = entries;
        self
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

#[async_trait]
impl NodeGatewayParity for FakeNodeGateway {
    async fn list_media(&self, node: NodeId, kind: &str) -> Result<Vec<MediaEntry>, DomainError> {
        self.ensure_known(node)?;
        Ok(self
            .media
            .lock()
            .expect("no test panics while holding it")
            .iter()
            .filter(|entry| entry.kind == kind)
            .cloned()
            .collect())
    }

    async fn attach_iso(
        &self,
        node: NodeId,
        provider_id: &str,
        iso_id: &str,
        slot: &str,
        boot: bool,
    ) -> Result<(), DomainError> {
        self.ensure_known(node)?;
        self.record(format!("attach_iso {provider_id} {iso_id} {slot} {boot}"));
        Ok(())
    }

    async fn detach_iso(
        &self,
        node: NodeId,
        provider_id: &str,
        slot: &str,
    ) -> Result<(), DomainError> {
        self.ensure_known(node)?;
        self.record(format!("detach_iso {provider_id} {slot}"));
        Ok(())
    }
    async fn vnc_keymaps(&self, node: NodeId) -> Result<Vec<String>, DomainError> {
        self.ensure_known(node)?;
        Ok(vec![
            "en-us".to_owned(),
            "de-de".to_owned(),
            "pt-br".to_owned(),
        ])
    }

    async fn open_vnc(
        &self,
        node: NodeId,
        provider_id: &str,
        keymap: &str,
    ) -> Result<crate::gateway::VncSessionInfo, DomainError> {
        self.ensure_known(node)?;
        self.record(format!("open_vnc {provider_id} {keymap}"));
        Ok(crate::gateway::VncSessionInfo {
            host: "127.0.0.1".to_owned(),
            port: 5900,
            password: "fake-vnc".to_owned(),
            keymap: keymap.to_owned(),
            websocket_path: None,
        })
    }

    async fn set_vnc_password(
        &self,
        node: NodeId,
        provider_id: &str,
        password: &str,
    ) -> Result<(), DomainError> {
        self.ensure_known(node)?;
        self.record(format!("set_vnc_password {provider_id} {password}"));
        Ok(())
    }

    async fn clone(
        &self,
        node: NodeId,
        provider_id: &str,
        spec: &CloneSpec,
    ) -> Result<String, DomainError> {
        self.ensure_known(node)?;
        self.record(format!(
            "clone {provider_id} {} snapshot={}",
            spec.name, spec.snapshot
        ));
        Ok(format!("{provider_id}-clone"))
    }

    async fn rebuild(
        &self,
        node: NodeId,
        provider_id: &str,
        template: &str,
        _root_password: &str,
        hostname: Option<&str>,
    ) -> Result<(), DomainError> {
        self.ensure_known(node)?;
        self.record(format!(
            "rebuild {provider_id} {template} {}",
            hostname.unwrap_or("-")
        ));
        Ok(())
    }

    async fn migrate(
        &self,
        node: NodeId,
        provider_id: &str,
        spec: &MigrateSpec,
    ) -> Result<(), DomainError> {
        self.ensure_known(node)?;
        self.record(format!(
            "migrate {provider_id} {} live={}",
            spec.target_node, spec.live
        ));
        Ok(())
    }

    async fn restore_backup(
        &self,
        node: NodeId,
        provider_id: &str,
        archive: &str,
    ) -> Result<(), DomainError> {
        self.ensure_known(node)?;
        self.record(format!("restore_backup {provider_id} {archive}"));
        Ok(())
    }

    async fn set_suspended(
        &self,
        node: NodeId,
        provider_id: &str,
        suspended: bool,
    ) -> Result<(), DomainError> {
        self.ensure_known(node)?;
        self.record(format!("set_suspended {provider_id} {suspended}"));
        Ok(())
    }

    async fn install_logs(&self, node: NodeId, provider_id: &str) -> Result<String, DomainError> {
        self.ensure_known(node)?;
        self.record(format!("install_logs {provider_id}"));
        Ok(format!("install output for {provider_id}"))
    }

    async fn transfer_instance(
        &self,
        node: NodeId,
        provider_id: &str,
        target_node: NodeId,
        allocations: &[String],
        _credential: &str,
    ) -> Result<(), DomainError> {
        let _ = node;
        self.record(format!(
            "transfer_instance {provider_id} {target_node} {}",
            allocations.join(",")
        ));
        Ok(())
    }

    async fn cancel_transfer(&self, node: NodeId, provider_id: &str) -> Result<(), DomainError> {
        let _ = node;
        self.record(format!("cancel_transfer {provider_id}"));
        Ok(())
    }

    async fn apply_speed_caps(
        &self,
        node: NodeId,
        provider_id: &str,
        upload_kbps: u64,
        download_kbps: u64,
    ) -> Result<(), DomainError> {
        self.ensure_known(node)?;
        self.record(format!(
            "apply_speed_caps {provider_id} {upload_kbps} {download_kbps}"
        ));
        Ok(())
    }

    async fn download_media(
        &self,
        node: NodeId,
        kind: &str,
        id: &str,
        name: &str,
        source: &str,
    ) -> Result<(), DomainError> {
        self.ensure_known(node)?;
        self.record(format!("download_media {kind} {id} {name} {source}"));
        Ok(())
    }

    async fn create_template(
        &self,
        node: NodeId,
        provider_id: &str,
        name: &str,
        description: &str,
    ) -> Result<(), DomainError> {
        self.ensure_known(node)?;
        self.record(format!(
            "create_template {provider_id} {name} {description}"
        ));
        Ok(())
    }

    async fn exec(
        &self,
        node: NodeId,
        provider_id: &str,
        command: &[String],
    ) -> Result<crate::gateway::ExecOutput, DomainError> {
        self.ensure_known(node)?;
        self.record(format!("exec {provider_id} {}", command.join(" ")));
        Ok(crate::gateway::ExecOutput {
            exit_code: 0,
            stdout: self
                .exec_stdout
                .lock()
                .expect("no test panics while holding it")
                .clone(),
            stderr: String::new(),
        })
    }
}
