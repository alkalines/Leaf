//! In-memory doubles for the ports this crate owns, behind the `fakes` feature.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;

use crate::config::{NodeCertificateAuthority, NodeConfig, PanelIdentityPort};
use crate::gateway::{
    BackupArchive, BackupStore, CloneSpec, ConsoleFrame, CreateBackupSpec, FileContent, FileEntry,
    FirewallRuleSpec, FirewallTargetSpec, InstanceConfiguration, InstanceRequest, InstanceState,
    InstanceStats, MediaEntry, MigrateSpec, NewPoolSpec, NodeDiagnostics, NodeGateway,
    NodeGatewayParity, NodeInfo, NodeStats, NodeSystemInfo, OsImage, PoolConfig, PoolSource,
    PowerAction, StoragePoolReading,
};
use crate::identity::{NodeIdentity, NodeIdentityRepository};
use crate::node::Node;
use crate::repository::NodeRepository;
use crate::snapshot::{PoolSnapshot, SnapshotReadings, StatusSnapshot};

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
    extra_known: Arc<Mutex<Vec<NodeId>>>,
    info: NodeInfo,
    stats: NodeStats,
    system_info: NodeSystemInfo,
    addresses: Vec<String>,
    diagnostics: NodeDiagnostics,
    calls: Arc<Mutex<Vec<String>>>,
    refusal: Arc<Mutex<Option<DomainError>>>,
    unreachable: Arc<Mutex<Option<String>>>,
    media: Arc<Mutex<Vec<MediaEntry>>>,
    os_images: Arc<Mutex<Vec<OsImage>>>,
    exec_stdout: Arc<Mutex<String>>,
    stats_memory_limit_mb: Arc<Mutex<u64>>,
    backup_archive: Arc<Mutex<Vec<u8>>>,
    backup_status: Arc<Mutex<String>>,
    files: Arc<Mutex<BTreeMap<(String, String), FakeFile>>>,
    pushed_configs: Arc<Mutex<Vec<NodeConfig>>>,
    instance_state: Arc<Mutex<InstanceState>>,
    exec_exit_code: Arc<Mutex<i32>>,
    install_failure: Arc<Mutex<Option<String>>>,
    firewall_calls: Arc<Mutex<Vec<FirewallCall>>>,
    firewall_removals: Arc<Mutex<Vec<String>>>,
    instance_configs: Arc<Mutex<Vec<(String, InstanceConfiguration)>>>,
    instance_requests: Arc<Mutex<Vec<InstanceRequest>>>,
    console_ticket: Arc<Mutex<Option<crate::DataPortTicket>>>,
    file_ticket: Arc<Mutex<Option<crate::DataPortTicket>>>,
    snapshot: Arc<Mutex<StatusSnapshot>>,
    answer_any: Arc<Mutex<bool>>,
}

type FirewallCall = (String, FirewallTargetSpec, Vec<FirewallRuleSpec>);

fn default_snapshot() -> StatusSnapshot {
    StatusSnapshot {
        readings: SnapshotReadings {
            cpu_percent: 0.12,
            memory_used_mb: 512,
            memory_total_mb: 4096,
            disk_used_gb: 20,
            disk_total_gb: 100,
            rx_bytes: 1_024,
            tx_bytes: 2_048,
        },
        instances: Vec::new(),
        pools: vec![PoolSnapshot {
            name: "default".to_owned(),
            driver: "dir".to_owned(),
            source: None,
            total_bytes: Some(100 * 1024 * 1024 * 1024),
            used_bytes: Some(20 * 1024 * 1024 * 1024),
            free_bytes: Some(80 * 1024 * 1024 * 1024),
            configuration: BTreeMap::new(),
        }],
        locations: Vec::new(),
        firewall: crate::snapshot::FirewallStatus::default(),
    }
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
                software_versions: BTreeMap::from([
                    ("agent".to_owned(), "fake-agent/0.1.0".to_owned()),
                    ("incus".to_owned(), "6.0.0".to_owned()),
                ]),
            },
            stats: NodeStats {
                load_centi: 12,
                memory_used_mb: 512,
                memory_total_mb: 4096,
                disk_used_gb: 20,
                disk_total_gb: 100,
                rx_bytes: 1_024,
                tx_bytes: 2_048,
                storage_pools: vec![StoragePoolReading {
                    name: "default".to_owned(),
                    total_bytes: 100 * 1024 * 1024 * 1024,
                    used_bytes: 20 * 1024 * 1024 * 1024,
                }],
            },
            system_info: NodeSystemInfo {
                hostname: "node.example.com".to_owned(),
                os: "Linux".to_owned(),
                kernel: "6.8.0".to_owned(),
                architecture: "x86_64".to_owned(),
                cpu_model: "Fake CPU".to_owned(),
                cpu_cores: 4,
                memory_total_mb: 8192,
                disk_total_gb: 200,
            },
            addresses: vec!["10.0.0.5".to_owned(), "203.0.113.5".to_owned()],
            diagnostics: NodeDiagnostics {
                log_lines: vec![
                    "agent started".to_owned(),
                    "password=hunter2".to_owned(),
                    "Authorization: Bearer fake-token".to_owned(),
                ],
                endpoints: BTreeMap::from([
                    ("grpc_bind".to_owned(), "0.0.0.0:7171".to_owned()),
                    ("signed_url_secret".to_owned(), "super-secret".to_owned()),
                ]),
            },
            calls: Arc::new(Mutex::new(Vec::new())),
            refusal: Arc::new(Mutex::new(None)),
            unreachable: Arc::new(Mutex::new(None)),
            media: Arc::new(Mutex::new(Vec::new())),
            os_images: Arc::new(Mutex::new(Vec::new())),
            exec_stdout: Arc::new(Mutex::new(String::new())),
            stats_memory_limit_mb: Arc::new(Mutex::new(1024)),
            backup_archive: Arc::new(Mutex::new(Vec::new())),
            backup_status: Arc::new(Mutex::new("successful".to_owned())),
            files: Arc::new(Mutex::new(BTreeMap::new())),
            pushed_configs: Arc::new(Mutex::new(Vec::new())),
            firewall_calls: Arc::new(Mutex::new(Vec::new())),
            firewall_removals: Arc::new(Mutex::new(Vec::new())),
            instance_configs: Arc::new(Mutex::new(Vec::new())),
            instance_requests: Arc::new(Mutex::new(Vec::new())),
            console_ticket: Arc::new(Mutex::new(None)),
            file_ticket: Arc::new(Mutex::new(None)),
            instance_state: Arc::new(Mutex::new(InstanceState::Running)),
            snapshot: Arc::new(Mutex::new(default_snapshot())),
            answer_any: Arc::new(Mutex::new(false)),
            exec_exit_code: Arc::new(Mutex::new(0)),
            extra_known: Arc::new(Mutex::new(Vec::new())),
            install_failure: Arc::new(Mutex::new(None)),
        }
    }
    /// Make every instance call fail with `reason`, as an unreachable or
    /// refusing node does.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    pub fn refuse(&self, reason: &str) {
        self.refusal
            .lock()
            .expect("no test panics while holding it")
            .replace(DomainError::unavailable(reason));
    }

    /// Stop refusing instance calls.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding it.
    pub fn clear_refusal(&self) {
        self.refusal
            .lock()
            .expect("no test panics while holding it")
            .take();
    }

    /// Make every instance call fail with `error`, preserving its kind.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    pub fn refuse_with(&self, error: DomainError) {
        self.refusal
            .lock()
            .expect("no test panics while holding it")
            .replace(error);
    }

    /// Make the install script fail with `reason`, or succeed when `None`.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    pub fn set_install_failure(&self, reason: Option<&str>) {
        *self
            .install_failure
            .lock()
            .expect("no test panics while holding it") = reason.map(ToOwned::to_owned);
    }

    /// The full instance configurations the panel sent, oldest first, paired
    /// with the provider id they targeted.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    #[must_use]
    pub fn instance_configs(&self) -> Vec<(String, InstanceConfiguration)> {
        self.instance_configs
            .lock()
            .expect("no test panics while holding it")
            .clone()
    }

    /// The firewall rule pushes the panel sent, oldest first.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    #[must_use]
    pub fn firewall_calls(&self) -> Vec<FirewallCall> {
        self.firewall_calls
            .lock()
            .expect("no test panics while holding it")
            .clone()
    }

    /// The provider ids whose firewalls were removed, oldest first.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    #[must_use]
    pub fn firewall_removals(&self) -> Vec<String> {
        self.firewall_removals
            .lock()
            .expect("no test panics while holding it")
            .clone()
    }

    /// Set the agent version this gateway reports.
    #[must_use]
    pub fn with_version(mut self, version: impl Into<String>) -> Self {
        let version = version.into();
        self.info.version.clone_from(&version);
        self.info
            .software_versions
            .insert("agent".to_owned(), version);
        self
    }

    /// Let the gateway answer for one more node.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    pub fn also_answering_for(&self, node: NodeId) {
        self.extra_known
            .lock()
            .expect("no test panics while holding it")
            .push(node);
    }

    /// Make the agent unreachable for identity, stats, and diagnostics calls.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    pub fn set_unreachable(&self, reason: &str) {
        self.unreachable
            .lock()
            .expect("no test panics while holding it")
            .replace(reason.to_owned());
    }

    /// Make the agent reachable again.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    pub fn clear_unreachable(&self) {
        self.unreachable
            .lock()
            .expect("no test panics while holding it")
            .take();
    }

    /// Replace the status snapshot the gateway reports.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    pub fn set_status_snapshot(&self, snapshot: StatusSnapshot) {
        *self
            .snapshot
            .lock()
            .expect("no test panics while holding it") = snapshot;
    }

    fn ensure_reachable(&self) -> Result<(), DomainError> {
        match self
            .unreachable
            .lock()
            .expect("no test panics while holding it")
            .clone()
        {
            Some(reason) => Err(DomainError::unavailable(reason)),
            None => Ok(()),
        }
    }

    /// Set the memory limit reported by instance stats, in megabytes.
    ///
    /// # Panics
    ///
    /// Panics only if the stats lock was poisoned.
    pub fn set_memory_limit_mb(&self, memory_limit_mb: u64) {
        *self
            .stats_memory_limit_mb
            .lock()
            .expect("the stats lock is not poisoned") = memory_limit_mb;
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
            .replace(DomainError::unavailable(reason));
        gateway
    }

    /// The reason every instance call fails with, when this gateway refuses.
    fn refusal(&self) -> Option<DomainError> {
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

    /// The create requests the panel sent, oldest first.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    #[must_use]
    pub fn instance_requests(&self) -> Vec<InstanceRequest> {
        self.instance_requests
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

    /// Seed the bytes a backup download returns.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    pub fn set_backup_archive(&self, bytes: Vec<u8>) {
        *self
            .backup_archive
            .lock()
            .expect("no test panics while holding it") = bytes;
    }

    /// Set the status the gateway reports from a backup request.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    pub fn set_backup_status(&self, status: &str) {
        status.clone_into(
            &mut self
                .backup_status
                .lock()
                .expect("no test panics while holding it"),
        );
    }

    /// Make console ticket requests answer `ticket`, or refuse them when `None`.
    ///
    /// # Panics
    ///
    /// Panics only if the ticket lock is poisoned.
    pub fn set_console_ticket(&self, ticket: Option<crate::DataPortTicket>) {
        *self.console_ticket.lock().expect("not poisoned") = ticket;
    }

    /// Make file ticket requests answer `ticket`, or refuse them when `None`.
    ///
    /// # Panics
    ///
    /// Panics only if the ticket lock is poisoned.
    pub fn set_file_ticket(&self, ticket: Option<crate::DataPortTicket>) {
        *self.file_ticket.lock().expect("not poisoned") = ticket;
    }

    /// Set the state the gateway reports for instances.
    ///
    /// # Panics
    ///
    /// Panics only if the state lock is poisoned.
    pub fn set_instance_state(&self, state: InstanceState) {
        *self
            .instance_state
            .lock()
            .expect("the state lock is not poisoned") = state;
    }

    /// Set the exit code `exec` reports.
    ///
    /// # Panics
    ///
    /// Panics only if the exec lock is poisoned.
    pub fn set_exec_exit_code(&self, exit_code: i32) {
        *self
            .exec_exit_code
            .lock()
            .expect("the exec lock is not poisoned") = exit_code;
    }

    /// Set the operating system images the gateway reports.
    ///
    /// # Panics
    ///
    /// Panics only if the image lock is poisoned.
    pub fn set_os_images(&self, images: Vec<OsImage>) {
        *self
            .os_images
            .lock()
            .expect("the image lock is not poisoned") = images;
    }

    /// Let the gateway answer for any node id, including one created later.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    pub fn answer_for_every_node(&self) {
        *self
            .answer_any
            .lock()
            .expect("no test panics while holding it") = true;
    }
    fn ensure_known(&self, node: NodeId) -> Result<(), DomainError> {
        if node == self.known
            || *self
                .answer_any
                .lock()
                .expect("no test panics while holding it")
            || self
                .extra_known
                .lock()
                .expect("no test panics while holding it")
                .contains(&node)
        {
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

    /// Seed a file in the fake node's filesystem.
    ///
    /// # Panics
    ///
    /// Panics when `path` is not an absolute path inside the root.
    pub fn seed_file(&self, provider_id: &str, path: &str, content: &[u8], permissions: &str) {
        self.insert_fake_file(
            provider_id,
            path,
            FakeFile {
                kind: "file",
                content: content.to_vec(),
                permissions: permissions.to_owned(),
                editable: true,
                archive: None,
            },
        );
    }

    /// Seed a file the node reports as not editable.
    ///
    /// # Panics
    ///
    /// Panics when `path` is not an absolute path inside the root.
    pub fn seed_locked_file(
        &self,
        provider_id: &str,
        path: &str,
        content: &[u8],
        permissions: &str,
    ) {
        self.insert_fake_file(
            provider_id,
            path,
            FakeFile {
                kind: "file",
                content: content.to_vec(),
                permissions: permissions.to_owned(),
                editable: false,
                archive: None,
            },
        );
    }

    /// Seed a directory in the fake node's filesystem.
    ///
    /// # Panics
    ///
    /// Panics when `path` is not an absolute path inside the root.
    pub fn seed_directory(&self, provider_id: &str, path: &str, permissions: &str) {
        self.insert_fake_file(
            provider_id,
            path,
            FakeFile {
                kind: "directory",
                content: Vec::new(),
                permissions: permissions.to_owned(),
                editable: false,
                archive: None,
            },
        );
    }

    /// The bytes stored at `path` on the fake node, when a file exists there.
    /// The configurations the panel pushed to the agent, oldest first.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    #[must_use]
    pub fn stored_file(&self, provider_id: &str, path: &str) -> Option<Vec<u8>> {
        let path = fake_path(path).ok()?;
        self.file_map()
            .get(&(provider_id.to_owned(), path))
            .filter(|file| file.kind == "file")
            .map(|file| file.content.clone())
    }

    fn insert_fake_file(&self, provider_id: &str, path: &str, file: FakeFile) {
        let path = fake_path(path).expect("a seeded file path is inside the root");
        let mut files = self.file_map();
        ensure_fake_parents(&mut files, provider_id, &path);
        files.insert((provider_id.to_owned(), path), file);
    }

    fn file_map(&self) -> std::sync::MutexGuard<'_, BTreeMap<(String, String), FakeFile>> {
        self.files.lock().expect("no test panics while holding it")
    }

    /// The configurations the panel pushed to the agent, oldest first.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    #[must_use]
    pub fn pushed_configs(&self) -> Vec<NodeConfig> {
        self.pushed_configs
            .lock()
            .expect("no test panics while holding it")
            .clone()
    }
}

#[async_trait]
impl NodeGateway for FakeNodeGateway {
    async fn info(&self, node: NodeId) -> Result<NodeInfo, DomainError> {
        self.ensure_known(node)?;
        self.ensure_reachable()?;
        Ok(self.info.clone())
    }

    async fn stats(&self, node: NodeId) -> Result<NodeStats, DomainError> {
        self.ensure_known(node)?;
        self.ensure_reachable()?;
        Ok(self.stats.clone())
    }

    async fn update_config(&self, node: NodeId, config: &NodeConfig) -> Result<(), DomainError> {
        self.ensure_known(node)?;

        if let Some(error) = self.refusal() {
            return Err(error);
        }

        self.record(format!("config:{}", config.node_id));
        self.pushed_configs
            .lock()
            .expect("no test panics while holding it")
            .push(config.clone());

        Ok(())
    }

    async fn system_info(&self, node: NodeId) -> Result<NodeSystemInfo, DomainError> {
        self.ensure_known(node)?;
        self.ensure_reachable()?;
        Ok(self.system_info.clone())
    }

    async fn addresses(&self, node: NodeId) -> Result<Vec<String>, DomainError> {
        self.ensure_known(node)?;
        self.ensure_reachable()?;
        Ok(self.addresses.clone())
    }

    async fn diagnostics(&self, node: NodeId) -> Result<NodeDiagnostics, DomainError> {
        self.ensure_known(node)?;
        self.ensure_reachable()?;
        Ok(self.diagnostics.clone())
    }

    async fn create_instance(
        &self,
        node: NodeId,
        request: &InstanceRequest,
    ) -> Result<String, DomainError> {
        self.ensure_known(node)?;

        if let Some(error) = self.refusal() {
            return Err(error);
        }

        self.record(format!("create:{}", request.kind));
        self.instance_requests
            .lock()
            .expect("no test panics while holding it")
            .push(request.clone());

        Ok(format!("fake-{}", request.kind))
    }

    async fn delete_instance(
        &self,
        node: NodeId,
        provider_id: &str,
        _kind: &str,
    ) -> Result<(), DomainError> {
        self.ensure_known(node)?;

        if let Some(error) = self.refusal() {
            return Err(error);
        }

        self.record(format!("delete:{provider_id}"));

        Ok(())
    }

    async fn status(&self, node: NodeId) -> Result<StatusSnapshot, DomainError> {
        self.ensure_known(node)?;
        self.ensure_reachable()?;
        Ok(self
            .snapshot
            .lock()
            .expect("no test panics while holding it")
            .clone())
    }

    async fn power_instance(
        &self,
        node: NodeId,
        provider_id: &str,
        action: PowerAction,
    ) -> Result<(), DomainError> {
        self.ensure_known(node)?;

        if let Some(error) = self.refusal() {
            return Err(error);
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

        if let Some(error) = self.refusal() {
            return Err(error);
        }

        self.record(format!("stats:{provider_id}"));

        Ok(InstanceStats {
            cpu_centi: 25,
            memory_used_mb: 256,
            memory_limit_mb: *self
                .stats_memory_limit_mb
                .lock()
                .expect("the stats lock is not poisoned"),
            disk_used_bytes: 2 * 1024 * 1024 * 1024,
            rx_bytes: 4_096,
            tx_bytes: 2_048,
            guest_ip: Some("203.0.113.10".to_owned()),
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

        if let Some(error) = self.refusal() {
            return Err(error);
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
    async fn apply_firewall(
        &self,
        node: NodeId,
        provider_id: &str,
        target: &FirewallTargetSpec,
        rules: &[FirewallRuleSpec],
    ) -> Result<(), DomainError> {
        self.ensure_known(node)?;
        if let Some(error) = self.refusal() {
            return Err(error);
        }
        self.firewall_calls.lock().expect("not poisoned").push((
            provider_id.to_owned(),
            target.clone(),
            rules.to_vec(),
        ));
        Ok(())
    }

    async fn remove_firewall(&self, node: NodeId, provider_id: &str) -> Result<(), DomainError> {
        self.ensure_known(node)?;
        if let Some(error) = self.refusal() {
            return Err(error);
        }
        self.firewall_removals
            .lock()
            .expect("not poisoned")
            .push(provider_id.to_owned());
        Ok(())
    }
    async fn instance_state(
        &self,
        node: NodeId,
        provider_id: &str,
    ) -> Result<InstanceState, DomainError> {
        self.ensure_known(node)?;

        if let Some(error) = self.refusal() {
            return Err(error);
        }

        self.record(format!("state:{provider_id}"));

        Ok(*self
            .instance_state
            .lock()
            .expect("the state lock is not poisoned"))
    }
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

    async fn list_os_images(&self, node: NodeId) -> Result<Vec<OsImage>, DomainError> {
        self.ensure_known(node)?;
        Ok(self
            .os_images
            .lock()
            .expect("no test panics while holding it")
            .clone())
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

    async fn resize(
        &self,
        node: NodeId,
        provider_id: &str,
        cores: u32,
        memory_mb: u64,
        disk_gb: u64,
        live: bool,
    ) -> Result<(), DomainError> {
        self.ensure_known(node)?;
        if let Some(error) = self.refusal() {
            return Err(error);
        }
        self.record(format!(
            "resize {provider_id} {cores} {memory_mb} {disk_gb} live={live}"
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

    async fn update_instance_config(
        &self,
        node: NodeId,
        provider_id: &str,
        config: &InstanceConfiguration,
    ) -> Result<(), DomainError> {
        self.ensure_known(node)?;
        if let Some(error) = self.refusal() {
            return Err(error);
        }
        self.record(format!(
            "update_instance_config {provider_id} {}",
            config.memory_mb
        ));
        self.instance_configs
            .lock()
            .expect("no test panics while holding it")
            .push((provider_id.to_owned(), config.clone()));
        Ok(())
    }

    async fn run_install_script(&self, node: NodeId, provider_id: &str) -> Result<(), DomainError> {
        self.ensure_known(node)?;
        if let Some(error) = self.refusal() {
            return Err(error);
        }
        self.record(format!("run_install_script {provider_id}"));
        if let Some(reason) = self
            .install_failure
            .lock()
            .expect("no test panics while holding it")
            .clone()
        {
            return Err(DomainError::unavailable(reason));
        }
        Ok(())
    }

    async fn rebuild_dhcp(&self, node: NodeId, network: &str) -> Result<(), DomainError> {
        self.ensure_known(node)?;

        if let Some(error) = self.refusal() {
            return Err(error);
        }

        self.record(format!("rebuild_dhcp {network}"));

        Ok(())
    }

    async fn set_suspended(
        &self,
        node: NodeId,
        provider_id: &str,
        suspended: bool,
    ) -> Result<(), DomainError> {
        self.ensure_known(node)?;
        if let Some(error) = self.refusal() {
            return Err(error);
        }
        self.record(format!("set_suspended {provider_id} {suspended}"));
        Ok(())
    }

    async fn install_logs(&self, node: NodeId, provider_id: &str) -> Result<String, DomainError> {
        self.ensure_known(node)?;
        if let Some(error) = self.refusal() {
            return Err(error);
        }
        self.record(format!("install_logs {provider_id}"));
        Ok(format!("install output for {provider_id}"))
    }

    async fn transfer_instance(
        &self,
        node: NodeId,
        provider_id: &str,
        target_node: NodeId,
        allocations: &[String],
        credential: &str,
    ) -> Result<(), DomainError> {
        self.ensure_known(node)?;
        self.record(format!(
            "transfer_instance {provider_id} {target_node} {} {credential}",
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
        _source_kind: &str,
        image_kind: &str,
    ) -> Result<(), DomainError> {
        self.ensure_known(node)?;
        self.record(format!(
            "download_media {kind} {id} {name} {source} {image_kind}"
        ));
        Ok(())
    }

    async fn delete_media(&self, node: NodeId, kind: &str, id: &str) -> Result<(), DomainError> {
        self.ensure_known(node)?;
        self.record(format!("delete_media {kind} {id}"));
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
            exit_code: *self
                .exec_exit_code
                .lock()
                .expect("the exec lock is not poisoned"),
            stdout: self
                .exec_stdout
                .lock()
                .expect("no test panics while holding it")
                .clone(),
            stderr: String::new(),
        })
    }

    async fn list_files(
        &self,
        node: NodeId,
        provider_id: &str,
        path: &str,
    ) -> Result<Vec<FileEntry>, DomainError> {
        self.ensure_known(node)?;
        self.record(format!("list_files {provider_id} {path}"));
        let path = fake_path(path)?;
        let files = self.file_map();
        if !fake_is_directory(&files, provider_id, &path) {
            return Err(DomainError::not_found("file"));
        }
        let mut entries: Vec<FileEntry> = files
            .iter()
            .filter(|((owner, entry_path), _)| {
                owner == provider_id && parent_path(entry_path).as_deref() == Some(path.as_str())
            })
            .map(|((_, entry_path), file)| fake_entry(entry_path, file))
            .collect();
        entries.sort_by(|left, right| left.path.cmp(&right.path));
        Ok(entries)
    }

    async fn search_files(
        &self,
        node: NodeId,
        provider_id: &str,
        path: &str,
        pattern: &str,
    ) -> Result<Vec<FileEntry>, DomainError> {
        self.ensure_known(node)?;
        self.record(format!("search_files {provider_id} {path} {pattern}"));
        let root = fake_path(path)?;
        let files = self.file_map();
        if !fake_is_directory(&files, provider_id, &root) {
            return Err(DomainError::not_found("file"));
        }
        let prefix = if root == "/" {
            "/".to_owned()
        } else {
            format!("{root}/")
        };
        let wildcard = pattern.contains('*') || pattern.contains('?');
        let mut entries: Vec<FileEntry> = files
            .iter()
            .filter(|((owner, entry_path), file)| {
                if owner != provider_id || file.kind != "file" {
                    return false;
                }
                if root != "/" && !entry_path.starts_with(&prefix) {
                    return false;
                }
                let name = file_name(entry_path);
                if wildcard {
                    glob_match(&name, pattern)
                } else {
                    name.contains(pattern) || entry_path.contains(pattern)
                }
            })
            .map(|((_, entry_path), file)| fake_entry(entry_path, file))
            .collect();
        entries.sort_by(|left, right| left.path.cmp(&right.path));
        Ok(entries)
    }

    async fn read_file(
        &self,
        node: NodeId,
        provider_id: &str,
        path: &str,
        max_bytes: u64,
    ) -> Result<FileContent, DomainError> {
        self.ensure_known(node)?;
        self.record(format!("read_file {provider_id} {path}"));
        let path = fake_path(path)?;
        let files = self.file_map();
        let file = files
            .get(&(provider_id.to_owned(), path.clone()))
            .ok_or_else(|| DomainError::not_found("file"))?;
        if file.kind != "file" {
            return Err(DomainError::validation("path", "is not a file"));
        }
        let size = u64::try_from(file.content.len()).unwrap_or(u64::MAX);
        if max_bytes > 0 && size > max_bytes {
            return Err(DomainError::validation(
                "content",
                "the file exceeds the edit limit",
            ));
        }
        Ok(FileContent {
            content: file.content.clone(),
            entry: fake_entry(&path, file),
        })
    }

    async fn write_file(
        &self,
        node: NodeId,
        provider_id: &str,
        path: &str,
        content: &[u8],
    ) -> Result<FileEntry, DomainError> {
        self.ensure_known(node)?;
        self.record(format!("write_file {provider_id} {path}"));
        let path = fake_path(path)?;
        if path == "/" {
            return Err(DomainError::validation("path", "cannot write the root"));
        }
        let mut files = self.file_map();
        let key = (provider_id.to_owned(), path.clone());
        let permissions = if let Some(existing) = files.get(&key) {
            if existing.kind == "directory" {
                return Err(DomainError::conflict("a directory exists at that path"));
            }
            if !existing.editable {
                return Err(DomainError::conflict("the file is not editable"));
            }
            existing.permissions.clone()
        } else {
            "644".to_owned()
        };
        ensure_fake_parents(&mut files, provider_id, &path);
        let file = FakeFile {
            kind: "file",
            content: content.to_vec(),
            permissions,
            editable: true,
            archive: None,
        };
        let entry = fake_entry(&path, &file);
        files.insert(key, file);
        Ok(entry)
    }

    async fn create_directory(
        &self,
        node: NodeId,
        provider_id: &str,
        path: &str,
    ) -> Result<FileEntry, DomainError> {
        self.ensure_known(node)?;
        self.record(format!("create_directory {provider_id} {path}"));
        let path = fake_path(path)?;
        if path == "/" {
            return Err(DomainError::conflict("file already exists"));
        }
        let mut files = self.file_map();
        if files.contains_key(&(provider_id.to_owned(), path.clone())) {
            return Err(DomainError::conflict("file already exists"));
        }
        ensure_fake_parents(&mut files, provider_id, &path);
        let file = FakeFile {
            kind: "directory",
            content: Vec::new(),
            permissions: "755".to_owned(),
            editable: false,
            archive: None,
        };
        let entry = fake_entry(&path, &file);
        files.insert((provider_id.to_owned(), path), file);
        Ok(entry)
    }

    async fn rename_file(
        &self,
        node: NodeId,
        provider_id: &str,
        source: &str,
        destination: &str,
    ) -> Result<FileEntry, DomainError> {
        self.ensure_known(node)?;
        self.record(format!("rename_file {provider_id} {source} {destination}"));
        let source = fake_path(source)?;
        let destination = fake_path(destination)?;
        if source == "/" || destination == "/" {
            return Err(DomainError::validation("path", "cannot move the root"));
        }
        let mut files = self.file_map();
        if !files.contains_key(&(provider_id.to_owned(), source.clone())) {
            return Err(DomainError::not_found("file"));
        }
        if files.contains_key(&(provider_id.to_owned(), destination.clone())) {
            return Err(DomainError::conflict("file already exists"));
        }
        ensure_fake_parents(&mut files, provider_id, &destination);
        let prefix = format!("{source}/");
        let keys: Vec<(String, String)> = files
            .keys()
            .filter(|(owner, entry_path)| {
                owner == provider_id && (entry_path == &source || entry_path.starts_with(&prefix))
            })
            .cloned()
            .collect();
        for key in keys {
            if let Some(file) = files.remove(&key) {
                let moved = if key.1 == source {
                    destination.clone()
                } else {
                    format!("{destination}{}", &key.1[source.len()..])
                };
                files.insert((provider_id.to_owned(), moved), file);
            }
        }
        files
            .get(&(provider_id.to_owned(), destination.clone()))
            .map(|file| fake_entry(&destination, file))
            .ok_or_else(|| DomainError::not_found("file"))
    }

    async fn copy_file(
        &self,
        node: NodeId,
        provider_id: &str,
        source: &str,
        destination: &str,
    ) -> Result<FileEntry, DomainError> {
        self.ensure_known(node)?;
        self.record(format!("copy_file {provider_id} {source} {destination}"));
        let source = fake_path(source)?;
        let destination = fake_path(destination)?;
        if source == "/" || destination == "/" {
            return Err(DomainError::validation("path", "cannot copy the root"));
        }
        let mut files = self.file_map();
        if !files.contains_key(&(provider_id.to_owned(), source.clone())) {
            return Err(DomainError::not_found("file"));
        }
        if files.contains_key(&(provider_id.to_owned(), destination.clone())) {
            return Err(DomainError::conflict("file already exists"));
        }
        ensure_fake_parents(&mut files, provider_id, &destination);
        let prefix = format!("{source}/");
        let copies: Vec<(String, FakeFile)> = files
            .iter()
            .filter(|((owner, entry_path), _)| {
                owner == provider_id && (entry_path == &source || entry_path.starts_with(&prefix))
            })
            .map(|((_, entry_path), file)| (entry_path.clone(), file.clone()))
            .collect();
        for (old_path, file) in copies {
            let target = if old_path == source {
                destination.clone()
            } else {
                format!("{destination}{}", &old_path[source.len()..])
            };
            files.insert((provider_id.to_owned(), target), file);
        }
        files
            .get(&(provider_id.to_owned(), destination.clone()))
            .map(|file| fake_entry(&destination, file))
            .ok_or_else(|| DomainError::not_found("file"))
    }

    async fn delete_files(
        &self,
        node: NodeId,
        provider_id: &str,
        paths: &[String],
    ) -> Result<Vec<String>, DomainError> {
        self.ensure_known(node)?;
        self.record(format!("delete_files {provider_id} {}", paths.join(",")));
        let mut files = self.file_map();
        let mut deleted = Vec::new();
        for raw in paths {
            let pattern = fake_path(raw)?;
            if pattern == "/" {
                return Err(DomainError::validation("path", "cannot delete the root"));
            }
            let (parent, name) = split_parent_name(&pattern);
            let wildcard = name.contains('*') || name.contains('?');
            let mut matched: Vec<String> = if wildcard {
                files
                    .keys()
                    .filter(|(owner, entry_path)| {
                        owner == provider_id
                            && parent_path(entry_path).as_deref() == Some(parent.as_str())
                            && glob_match(&file_name(entry_path), &name)
                    })
                    .map(|(_, entry_path)| entry_path.clone())
                    .collect()
            } else if files.contains_key(&(provider_id.to_owned(), pattern.clone())) {
                vec![pattern.clone()]
            } else {
                Vec::new()
            };
            if matched.is_empty() {
                return Err(DomainError::not_found("file"));
            }
            matched.sort();
            for path in matched {
                let prefix = format!("{path}/");
                let keys: Vec<(String, String)> = files
                    .keys()
                    .filter(|(owner, entry_path)| {
                        owner == provider_id
                            && (entry_path == &path || entry_path.starts_with(&prefix))
                    })
                    .cloned()
                    .collect();
                for key in keys {
                    files.remove(&key);
                }
                deleted.push(path);
            }
        }
        deleted.sort();
        deleted.dedup();
        Ok(deleted)
    }

    async fn chmod_file(
        &self,
        node: NodeId,
        provider_id: &str,
        path: &str,
        permissions: &str,
    ) -> Result<FileEntry, DomainError> {
        self.ensure_known(node)?;
        self.record(format!("chmod_file {provider_id} {path} {permissions}"));
        let path = fake_path(path)?;
        validate_fake_permissions(permissions)?;
        let mut files = self.file_map();
        let file = files
            .get_mut(&(provider_id.to_owned(), path.clone()))
            .ok_or_else(|| DomainError::not_found("file"))?;
        permissions.clone_into(&mut file.permissions);
        Ok(fake_entry(&path, file))
    }

    async fn compress_files(
        &self,
        node: NodeId,
        provider_id: &str,
        destination: &str,
        sources: &[String],
        format: &str,
    ) -> Result<FileEntry, DomainError> {
        self.ensure_known(node)?;
        self.record(format!(
            "compress_files {provider_id} {destination} {} {format}",
            sources.join(",")
        ));
        let destination = fake_path(destination)?;
        if destination == "/" {
            return Err(DomainError::validation("path", "cannot archive the root"));
        }
        if format.trim().is_empty() {
            return Err(DomainError::validation("format", "must not be empty"));
        }
        let mut files = self.file_map();
        let mut members: Vec<(String, Vec<u8>, String)> = Vec::new();
        for source in sources {
            let source = fake_path(source)?;
            let file = files
                .get(&(provider_id.to_owned(), source.clone()))
                .ok_or_else(|| DomainError::not_found("file"))?;
            if file.kind == "directory" {
                let prefix = format!("{source}/");
                let base = file_name(&source);
                let mut children: Vec<(String, &FakeFile)> = files
                    .iter()
                    .filter(|((owner, entry_path), child)| {
                        owner == provider_id
                            && entry_path.starts_with(&prefix)
                            && child.kind == "file"
                    })
                    .map(|((_, entry_path), child)| (entry_path.clone(), child))
                    .collect();
                children.sort_by(|left, right| left.0.cmp(&right.0));
                for (child_path, child) in children {
                    let relative = format!("{base}/{}", &child_path[prefix.len()..]);
                    members.push((relative, child.content.clone(), child.permissions.clone()));
                }
            } else {
                members.push((
                    file_name(&source),
                    file.content.clone(),
                    file.permissions.clone(),
                ));
            }
        }
        if members.is_empty() {
            return Err(DomainError::not_found("file"));
        }
        ensure_fake_parents(&mut files, provider_id, &destination);
        let key = (provider_id.to_owned(), destination.clone());
        if files.get(&key).is_some_and(|file| file.kind == "directory") {
            return Err(DomainError::conflict("a directory exists at that path"));
        }
        let content = format!("archive:{}", members.len()).into_bytes();
        let archive = FakeFile {
            kind: "file",
            content,
            permissions: "644".to_owned(),
            editable: true,
            archive: Some(members),
        };
        let entry = fake_entry(&destination, &archive);
        files.insert(key, archive);
        Ok(entry)
    }

    async fn decompress_file(
        &self,
        node: NodeId,
        provider_id: &str,
        source: &str,
        destination: &str,
    ) -> Result<Vec<FileEntry>, DomainError> {
        self.ensure_known(node)?;
        self.record(format!(
            "decompress_file {provider_id} {source} {destination}"
        ));
        let source = fake_path(source)?;
        let destination = fake_path(destination)?;
        let mut files = self.file_map();
        let archive = files
            .get(&(provider_id.to_owned(), source))
            .ok_or_else(|| DomainError::not_found("file"))?;
        let Some(members) = archive.archive.clone() else {
            return Err(DomainError::validation("source", "is not an archive"));
        };
        if !fake_is_directory(&files, provider_id, &destination) {
            return Err(DomainError::not_found("file"));
        }
        let mut created = Vec::new();
        for (name, content, permissions) in members {
            let member_path = fake_path(&format!("{destination}/{name}"))?;
            if member_path == destination {
                return Err(DomainError::validation("source", "has an invalid member"));
            }
            ensure_fake_parents(&mut files, provider_id, &member_path);
            let file = FakeFile {
                kind: "file",
                content,
                permissions,
                editable: true,
                archive: None,
            };
            created.push(fake_entry(&member_path, &file));
            files.insert((provider_id.to_owned(), member_path), file);
        }
        created.sort_by(|left, right| left.path.cmp(&right.path));
        Ok(created)
    }

    async fn pull_file(
        &self,
        node: NodeId,
        provider_id: &str,
        url: &str,
        directory: &str,
        filename: &str,
        header: &str,
    ) -> Result<FileEntry, DomainError> {
        self.ensure_known(node)?;
        self.record(format!(
            "pull_file {provider_id} {url} {directory} {filename} {header}"
        ));
        let directory = fake_path(directory)?;
        let mut files = self.file_map();
        if !fake_is_directory(&files, provider_id, &directory) {
            return Err(DomainError::not_found("file"));
        }
        if filename.is_empty()
            || filename == "."
            || filename == ".."
            || filename.contains('/')
            || filename.contains('\0')
        {
            return Err(DomainError::validation(
                "filename",
                "must be a single path segment",
            ));
        }
        let path = fake_path(&format!("{directory}/{filename}"))?;
        let file = FakeFile {
            kind: "file",
            content: format!("pulled from {url}").into_bytes(),
            permissions: "644".to_owned(),
            editable: true,
            archive: None,
        };
        let entry = fake_entry(&path, &file);
        files.insert((provider_id.to_owned(), path), file);
        Ok(entry)
    }

    async fn download_file(
        &self,
        node: NodeId,
        provider_id: &str,
        path: &str,
        token: &str,
    ) -> Result<Vec<u8>, DomainError> {
        self.ensure_known(node)?;
        self.record(format!("download_file {provider_id} {path} {token}"));
        let path = fake_path(path)?;
        if token.is_empty() {
            return Err(DomainError::Forbidden);
        }
        let files = self.file_map();
        let file = files
            .get(&(provider_id.to_owned(), path))
            .filter(|file| file.kind == "file")
            .ok_or_else(|| DomainError::not_found("file"))?;
        Ok(file.content.clone())
    }

    async fn upload_file(
        &self,
        node: NodeId,
        provider_id: &str,
        path: &str,
        content: &[u8],
        token: &str,
        max_bytes: u64,
    ) -> Result<FileEntry, DomainError> {
        self.ensure_known(node)?;
        self.record(format!("upload_file {provider_id} {path} {token}"));
        let path = fake_path(path)?;
        if token.is_empty() {
            return Err(DomainError::Forbidden);
        }
        let size = u64::try_from(content.len()).unwrap_or(u64::MAX);
        if max_bytes > 0 && size > max_bytes {
            return Err(DomainError::validation(
                "content",
                "the upload exceeds the size limit",
            ));
        }
        if path == "/" {
            return Err(DomainError::validation("path", "cannot write the root"));
        }
        let mut files = self.file_map();
        ensure_fake_parents(&mut files, provider_id, &path);
        let file = FakeFile {
            kind: "file",
            content: content.to_vec(),
            permissions: "644".to_owned(),
            editable: true,
            archive: None,
        };
        let entry = fake_entry(&path, &file);
        files.insert((provider_id.to_owned(), path), file);
        Ok(entry)
    }

    async fn relay_download_file(
        &self,
        node: NodeId,
        provider_id: &str,
        path: &str,
    ) -> Result<Vec<u8>, DomainError> {
        self.record(format!("relay_download_file {provider_id} {path}"));
        <Self as NodeGatewayParity>::download_file(
            self,
            node,
            provider_id,
            path,
            "panel-certificate",
        )
        .await
    }

    async fn relay_upload_file(
        &self,
        node: NodeId,
        provider_id: &str,
        path: &str,
        content: &[u8],
    ) -> Result<FileEntry, DomainError> {
        self.record(format!("relay_upload_file {provider_id} {path}"));
        <Self as NodeGatewayParity>::upload_file(
            self,
            node,
            provider_id,
            path,
            content,
            "panel-certificate",
            0,
        )
        .await
    }

    async fn create_backup(
        &self,
        node: NodeId,
        provider_id: &str,
        spec: &CreateBackupSpec,
    ) -> Result<BackupArchive, DomainError> {
        self.ensure_known(node)?;
        if let Some(error) = self.refusal() {
            return Err(error);
        }
        self.record(format!(
            "create_backup {provider_id} {} {}",
            spec.backup_id, spec.store.schema
        ));
        Ok(BackupArchive {
            backup_id: spec.backup_id.clone(),
            status: self
                .backup_status
                .lock()
                .expect("no test panics while holding it")
                .clone(),
            size_bytes: 1024 + u64::try_from(spec.configuration.len()).unwrap_or(0),
            checksum: "fake-checksum".to_owned(),
            location: if spec.store.location.is_empty() {
                format!("/backups/{}.tar.gz", spec.backup_id)
            } else {
                spec.store.location.clone()
            },
            completed_at_unix_ms: 0,
        })
    }

    async fn delete_backup(
        &self,
        node: NodeId,
        provider_id: &str,
        backup_id: &str,
        store: &BackupStore,
    ) -> Result<(), DomainError> {
        self.ensure_known(node)?;
        self.record(format!(
            "delete_backup {provider_id} {backup_id} {} {}",
            store.schema, store.location
        ));
        Ok(())
    }

    async fn restore_backup_from_store(
        &self,
        node: NodeId,
        provider_id: &str,
        backup_id: &str,
        store: &BackupStore,
        truncate: bool,
    ) -> Result<(), DomainError> {
        self.ensure_known(node)?;
        if let Some(error) = self.refusal() {
            return Err(error);
        }
        self.record(format!(
            "restore_backup_from_store {provider_id} {backup_id} {} {} truncate={truncate}",
            store.schema, store.location
        ));
        Ok(())
    }

    async fn restore_backup_from_key(
        &self,
        node: NodeId,
        provider_id: &str,
        store: &BackupStore,
        truncate: bool,
    ) -> Result<(), DomainError> {
        self.ensure_known(node)?;
        if let Some(error) = self.refusal() {
            return Err(error);
        }
        self.record(format!(
            "restore_backup_from_key {provider_id} {} {} truncate={truncate}",
            store.schema, store.location
        ));
        Ok(())
    }

    async fn restore_backup_from_url(
        &self,
        node: NodeId,
        provider_id: &str,
        url: &str,
        truncate: bool,
    ) -> Result<(), DomainError> {
        self.ensure_known(node)?;
        if let Some(error) = self.refusal() {
            return Err(error);
        }
        self.record(format!(
            "restore_backup_from_url {provider_id} {url} truncate={truncate}"
        ));
        Ok(())
    }

    async fn download_backup(
        &self,
        node: NodeId,
        provider_id: &str,
        backup_id: &str,
        store: &BackupStore,
    ) -> Result<Vec<u8>, DomainError> {
        self.ensure_known(node)?;
        if let Some(error) = self.refusal() {
            return Err(error);
        }
        self.record(format!(
            "download_backup {provider_id} {backup_id} {} {}",
            store.schema, store.location
        ));
        Ok(self
            .backup_archive
            .lock()
            .expect("no test panics while holding it")
            .clone())
    }

    async fn create_pool(
        &self,
        node: NodeId,
        spec: &NewPoolSpec,
    ) -> Result<PoolConfig, DomainError> {
        self.ensure_known(node)?;
        if let Some(error) = self.refusal() {
            return Err(error);
        }
        self.record(format!("pool_create:{}:{}", spec.name, spec.driver));
        Ok(PoolConfig {
            name: spec.name.clone(),
            driver: spec.driver.clone(),
            source: spec.source.clone(),
            configuration: spec.configuration.clone(),
            total_bytes: Some(100 * 1_073_741_824),
            used_bytes: Some(10 * 1_073_741_824),
        })
    }

    async fn update_pool(
        &self,
        node: NodeId,
        name: &str,
        source: Option<&PoolSource>,
        configuration: &BTreeMap<String, String>,
    ) -> Result<PoolConfig, DomainError> {
        self.ensure_known(node)?;
        if let Some(error) = self.refusal() {
            return Err(error);
        }
        self.record(format!("pool_update:{name}"));
        Ok(PoolConfig {
            name: name.to_owned(),
            driver: "dir".to_owned(),
            source: source.cloned().unwrap_or(PoolSource::Directory {
                path: "/data/default".to_owned(),
            }),
            configuration: configuration.clone(),
            total_bytes: Some(100 * 1_073_741_824),
            used_bytes: Some(10 * 1_073_741_824),
        })
    }

    async fn delete_pool(&self, node: NodeId, name: &str) -> Result<(), DomainError> {
        self.ensure_known(node)?;
        if let Some(error) = self.refusal() {
            return Err(error);
        }
        self.record(format!("pool_delete:{name}"));
        Ok(())
    }

    async fn pool_config(&self, node: NodeId, name: &str) -> Result<PoolConfig, DomainError> {
        self.ensure_known(node)?;
        if let Some(error) = self.refusal() {
            return Err(error);
        }
        Ok(PoolConfig {
            name: name.to_owned(),
            driver: "dir".to_owned(),
            source: PoolSource::Directory {
                path: "/data/default".to_owned(),
            },
            configuration: BTreeMap::new(),
            total_bytes: Some(100 * 1_073_741_824),
            used_bytes: Some(10 * 1_073_741_824),
        })
    }

    async fn console_ticket(
        &self,
        node: NodeId,
        provider_id: &str,
        vnc: bool,
    ) -> Result<crate::DataPortTicket, DomainError> {
        self.ensure_known(node)?;
        if let Some(error) = self.refusal() {
            return Err(error);
        }
        self.record(format!("console_ticket:{provider_id}:{vnc}"));
        self.console_ticket
            .lock()
            .expect("not poisoned")
            .clone()
            .ok_or_else(|| DomainError::unsupported("console ticket"))
    }

    async fn file_ticket(
        &self,
        node: NodeId,
        provider_id: &str,
        action: crate::FileTicketAction,
        path: &str,
    ) -> Result<crate::DataPortTicket, DomainError> {
        self.ensure_known(node)?;
        if let Some(error) = self.refusal() {
            return Err(error);
        }
        let _ = action;
        self.record(format!("file_ticket:{provider_id}:{path}"));
        self.file_ticket
            .lock()
            .expect("not poisoned")
            .clone()
            .ok_or_else(|| DomainError::unsupported("file ticket"))
    }
}

/// One entry in a fake node's in-memory filesystem.
#[derive(Debug, Clone)]
struct FakeFile {
    kind: &'static str,
    content: Vec<u8>,
    permissions: String,
    editable: bool,
    archive: Option<Vec<(String, Vec<u8>, String)>>,
}

/// A [`NodeIdentityRepository`] that keeps identity rows in memory.
#[derive(Debug, Default)]
pub struct InMemoryNodeIdentityRepository {
    rows: Mutex<Vec<NodeIdentity>>,
}

impl InMemoryNodeIdentityRepository {
    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<NodeIdentity>> {
        self.rows
            .lock()
            .expect("the node identity lock is not poisoned")
    }
}

#[async_trait]
impl NodeIdentityRepository for InMemoryNodeIdentityRepository {
    async fn bind(&self, identity: &NodeIdentity) -> Result<(), DomainError> {
        let mut rows = self.lock();
        let now = identity.enrolled_at();
        for row in rows.iter_mut() {
            if row.node_id() == identity.node_id() && row.is_active() {
                row.revoke(now);
            }
        }
        rows.push(identity.clone());
        Ok(())
    }

    async fn find_active(&self, node_id: NodeId) -> Result<Option<NodeIdentity>, DomainError> {
        Ok(self
            .lock()
            .iter()
            .rev()
            .find(|row| row.node_id() == node_id && row.is_active())
            .cloned())
    }

    async fn find_active_by_fingerprint(
        &self,
        fingerprint: &str,
    ) -> Result<Option<NodeIdentity>, DomainError> {
        Ok(self
            .lock()
            .iter()
            .rev()
            .find(|row| row.is_active() && row.fingerprint() == fingerprint)
            .cloned())
    }

    async fn revoke(&self, node_id: NodeId, at: jiff::Timestamp) -> Result<(), DomainError> {
        for row in self.lock().iter_mut() {
            if row.node_id() == node_id {
                row.revoke(at);
            }
        }
        Ok(())
    }

    async fn delete_for_node(&self, node_id: NodeId) -> Result<(), DomainError> {
        self.lock().retain(|row| row.node_id() != node_id);
        Ok(())
    }

    async fn list_for_node(&self, node_id: NodeId) -> Result<Vec<NodeIdentity>, DomainError> {
        let mut rows: Vec<NodeIdentity> = self
            .lock()
            .iter()
            .filter(|row| row.node_id() == node_id)
            .cloned()
            .collect();
        rows.reverse();
        Ok(rows)
    }
}

/// A panel identity that signs bindings and opens sealed messages in memory.
#[derive(Debug)]
pub struct FakePanelIdentity {
    keypair: Arc<pq_envelope::IdentityKeypair>,
}

impl FakePanelIdentity {
    /// Generate a fresh fake panel identity.
    ///
    /// # Panics
    ///
    /// Panics when the test identity cannot be generated.
    #[must_use]
    pub fn new() -> Self {
        Self {
            keypair: Arc::new(
                pq_envelope::IdentityKeypair::generate().expect("a fake panel identity"),
            ),
        }
    }

    /// The underlying keypair, for tests that seal to the panel.
    #[must_use]
    pub fn keypair(&self) -> &pq_envelope::IdentityKeypair {
        &self.keypair
    }

    /// The shared keypair, for tests that wire the panel E2EE state.
    #[must_use]
    pub fn shared_keypair(&self) -> Arc<pq_envelope::IdentityKeypair> {
        Arc::clone(&self.keypair)
    }
}

impl Default for FakePanelIdentity {
    fn default() -> Self {
        Self::new()
    }
}

impl PanelIdentityPort for FakePanelIdentity {
    fn public(&self) -> pq_envelope::IdentityPublic {
        self.keypair.public()
    }

    fn sign_node_binding(
        &self,
        node_id: &str,
        identity: &pq_envelope::IdentityPublic,
        issued_at_ms: i64,
    ) -> Result<pq_envelope::NodeBinding, DomainError> {
        pq_envelope::sign_node_binding(&self.keypair, node_id, identity, issued_at_ms)
            .map_err(|error| DomainError::unavailable(error.to_string()))
    }

    fn open_bootstrap(
        &self,
        purpose: &str,
        sealed: &pq_envelope::SealedBootstrap,
    ) -> Result<Vec<u8>, DomainError> {
        pq_envelope::open_bootstrap(self.keypair.kem(), purpose, sealed)
            .map_err(|error| DomainError::validation("enrollment", error.to_string()))
    }
}

/// A [`NodeCertificateAuthority`] that records signing requests.
#[derive(Debug, Clone, Default)]
pub struct FakeNodeCertificateAuthority {
    calls: Arc<Mutex<Vec<(String, String)>>>,
}

impl FakeNodeCertificateAuthority {
    /// A CA that signs every non-blank CSR with the node's name.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The `(node_name, csr_pem)` pairs signed so far, oldest first.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    #[must_use]
    pub fn calls(&self) -> Vec<(String, String)> {
        self.calls
            .lock()
            .expect("no test panics while holding it")
            .clone()
    }
}

#[async_trait]
impl NodeCertificateAuthority for FakeNodeCertificateAuthority {
    async fn sign_node_csr(&self, node_name: &str, csr_pem: &str) -> Result<String, DomainError> {
        if csr_pem.trim().is_empty() {
            return Err(DomainError::validation("csr_pem", "blank"));
        }
        self.calls
            .lock()
            .expect("no test panics while holding it")
            .push((node_name.to_owned(), csr_pem.to_owned()));
        Ok(format!(
            "-----BEGIN CERTIFICATE-----\n{node_name}\n-----END CERTIFICATE-----"
        ))
    }

    fn ca_pem(&self) -> String {
        "-----BEGIN CERTIFICATE-----\nfake-ca\n-----END CERTIFICATE-----".to_owned()
    }
}

/// Build a file entry for a fake gateway response.
fn fake_entry(path: &str, file: &FakeFile) -> FileEntry {
    FileEntry {
        path: path.to_owned(),
        name: file_name(path),
        kind: file.kind.to_owned(),
        size_bytes: u64::try_from(file.content.len()).unwrap_or(u64::MAX),
        permissions: file.permissions.clone(),
        modified_at_unix_ms: 0,
        editable: file.editable,
    }
}

/// Normalize a path inside the fake node's root, rejecting escapes.
fn fake_path(path: &str) -> Result<String, DomainError> {
    if !path.starts_with('/') {
        return Err(DomainError::validation("path", "must be absolute"));
    }
    if path.contains('\0') {
        return Err(DomainError::validation(
            "path",
            "must not contain a NUL byte",
        ));
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return Err(DomainError::validation("path", "escapes the server root"));
                }
            }
            other => parts.push(other),
        }
    }
    Ok(if parts.is_empty() {
        "/".to_owned()
    } else {
        format!("/{}", parts.join("/"))
    })
}

fn parent_path(path: &str) -> Option<String> {
    if path == "/" {
        return None;
    }
    let (parent, _) = path.rsplit_once('/')?;
    Some(if parent.is_empty() {
        "/".to_owned()
    } else {
        parent.to_owned()
    })
}

fn split_parent_name(path: &str) -> (String, String) {
    let parent = parent_path(path).unwrap_or_else(|| "/".to_owned());
    (parent, file_name(path))
}

fn file_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_owned()
}

fn validate_fake_permissions(permissions: &str) -> Result<(), DomainError> {
    if permissions.len() < 3
        || permissions.len() > 4
        || !permissions
            .chars()
            .all(|character| ('0'..='7').contains(&character))
    {
        return Err(DomainError::validation(
            "permissions",
            "must be three or four octal digits",
        ));
    }
    Ok(())
}

fn fake_is_directory(
    files: &BTreeMap<(String, String), FakeFile>,
    provider_id: &str,
    path: &str,
) -> bool {
    path == "/"
        || files
            .get(&(provider_id.to_owned(), path.to_owned()))
            .is_some_and(|file| file.kind == "directory")
}

fn ensure_fake_parents(
    files: &mut BTreeMap<(String, String), FakeFile>,
    provider_id: &str,
    path: &str,
) {
    let mut directories = Vec::new();
    let mut current = parent_path(path);
    while let Some(directory) = current {
        if directory == "/" {
            break;
        }
        current = parent_path(&directory);
        directories.push(directory);
    }
    for directory in directories.into_iter().rev() {
        files
            .entry((provider_id.to_owned(), directory))
            .or_insert_with(|| FakeFile {
                kind: "directory",
                content: Vec::new(),
                permissions: "755".to_owned(),
                editable: false,
                archive: None,
            });
    }
}

fn glob_match(text: &str, pattern: &str) -> bool {
    let text: Vec<char> = text.chars().collect();
    let pattern: Vec<char> = pattern.chars().collect();
    let (mut text_index, mut pattern_index) = (0, 0);
    let mut star: Option<usize> = None;
    let mut matched = 0;
    while text_index < text.len() {
        if pattern_index < pattern.len()
            && (pattern[pattern_index] == '?' || pattern[pattern_index] == text[text_index])
        {
            text_index += 1;
            pattern_index += 1;
        } else if pattern_index < pattern.len() && pattern[pattern_index] == '*' {
            star = Some(pattern_index);
            matched = text_index;
            pattern_index += 1;
        } else if let Some(star_index) = star {
            pattern_index = star_index + 1;
            matched += 1;
            text_index = matched;
        } else {
            return false;
        }
    }
    while pattern_index < pattern.len() && pattern[pattern_index] == '*' {
        pattern_index += 1;
    }
    pattern_index == pattern.len()
}
