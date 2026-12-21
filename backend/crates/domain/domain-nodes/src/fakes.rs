//! In-memory doubles for the ports this crate owns, behind the `fakes` feature.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use jiff::Timestamp;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;

use crate::config::{IssuedNodeCertificate, NodeCertificateAuthority, NodeConfig, NodePqPublicKey};
use crate::config_revision::{
    ConfigApplyReport, DesiredNodeConfig, NodeConfigRevision, RevisionApplyStatus,
};
use crate::config_revision_repository::NodeConfigRevisionRepository;
use crate::gateway::{
    BackupArchive, BackupStore, CapabilityOperation, CapabilityScope, CapabilityState, CloneSpec,
    ConsoleFrame, CreateBackupSpec, DynamicMapping, DynamicMappingRequest, FileContent, FileEntry,
    FirewallRuleSpec, FirewallTargetSpec, InstanceConfiguration, InstanceFirewallState,
    InstanceKind, InstanceRef, InstanceRequest, InstanceState, InstanceStats, MediaEntry,
    MigrateSpec, NodeCapabilities, NodeChannelControl, NodeDiagnostics, NodeFirewallGateway,
    NodeInfo, NodeInstanceGateway, NodeResourceGateway, NodeStats, NodeSystemGateway,
    NodeSystemInfo, NodeTransferGateway, OsImage, PowerAction, StoragePoolReading,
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

/// A [`NodeConfigRevisionRepository`] that keeps revisions in memory.
#[derive(Debug, Default)]
pub struct InMemoryNodeConfigRevisionRepository {
    revisions: Mutex<Vec<NodeConfigRevision>>,
}

impl InMemoryNodeConfigRevisionRepository {
    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<NodeConfigRevision>> {
        self.revisions
            .lock()
            .expect("the revision store lock is not poisoned")
    }
}

#[async_trait]
impl NodeConfigRevisionRepository for InMemoryNodeConfigRevisionRepository {
    async fn latest_revision(
        &self,
        node_id: NodeId,
    ) -> Result<Option<NodeConfigRevision>, DomainError> {
        Ok(self
            .lock()
            .iter()
            .filter(|stored| stored.node_id() == node_id)
            .max_by_key(|stored| stored.revision())
            .cloned())
    }

    async fn list_revisions(
        &self,
        node_id: NodeId,
    ) -> Result<Vec<NodeConfigRevision>, DomainError> {
        let mut revisions: Vec<NodeConfigRevision> = self
            .lock()
            .iter()
            .filter(|stored| stored.node_id() == node_id)
            .cloned()
            .collect();
        revisions.sort_by_key(NodeConfigRevision::revision);
        Ok(revisions)
    }

    async fn save_revision(&self, revision: &NodeConfigRevision) -> Result<(), DomainError> {
        let mut revisions = self.lock();
        let latest = revisions
            .iter()
            .filter(|stored| stored.node_id() == revision.node_id())
            .map(NodeConfigRevision::revision)
            .max();
        if latest.is_some_and(|latest| revision.revision() <= latest) {
            return Err(DomainError::conflict(
                "node configuration revision is not newer than the latest",
            ));
        }
        revisions.push(revision.clone());
        Ok(())
    }

    async fn record_apply_status(
        &self,
        node_id: NodeId,
        revision: u64,
        status: RevisionApplyStatus,
        applied_revision: Option<u64>,
        last_error: Option<String>,
        at: Timestamp,
    ) -> Result<NodeConfigRevision, DomainError> {
        let mut revisions = self.lock();
        let stored = revisions
            .iter_mut()
            .find(|stored| stored.node_id() == node_id && stored.revision() == revision)
            .ok_or_else(|| DomainError::not_found("node configuration revision"))?;
        stored.record_apply_status(status, applied_revision, last_error, at)?;
        Ok(stored.clone())
    }

    async fn applied_revision(&self, node_id: NodeId) -> Result<Option<u64>, DomainError> {
        Ok(self
            .lock()
            .iter()
            .filter(|stored| stored.node_id() == node_id)
            .filter_map(NodeConfigRevision::applied_revision)
            .max())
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
    pushed_desired_configs: Arc<Mutex<Vec<DesiredNodeConfig>>>,
    pushed_config_keys: Arc<Mutex<Vec<NodePqPublicKey>>>,
    config_apply_report: Arc<Mutex<Option<ConfigApplyReport>>>,
    instance_state: Arc<Mutex<InstanceState>>,
    exec_exit_code: Arc<Mutex<i32>>,
    install_failure: Arc<Mutex<Option<String>>>,
    instance_configs: Arc<Mutex<Vec<(String, InstanceConfiguration)>>>,
    instance_requests: Arc<Mutex<Vec<InstanceRequest>>>,
    firewall_calls: Arc<Mutex<Vec<FirewallCall>>>,
    firewall_removals: Arc<Mutex<Vec<String>>>,
    instance_calls: Arc<Mutex<Vec<(String, InstanceRef)>>>,
    capabilities: NodeCapabilities,
}

type FirewallCall = (String, FirewallTargetSpec, Vec<FirewallRuleSpec>);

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
            pushed_desired_configs: Arc::new(Mutex::new(Vec::new())),
            pushed_config_keys: Arc::new(Mutex::new(Vec::new())),
            config_apply_report: Arc::new(Mutex::new(None)),
            instance_state: Arc::new(Mutex::new(InstanceState::Running)),
            exec_exit_code: Arc::new(Mutex::new(0)),
            extra_known: Arc::new(Mutex::new(Vec::new())),
            install_failure: Arc::new(Mutex::new(None)),
            instance_configs: Arc::new(Mutex::new(Vec::new())),
            instance_requests: Arc::new(Mutex::new(Vec::new())),
            firewall_calls: Arc::new(Mutex::new(Vec::new())),
            firewall_removals: Arc::new(Mutex::new(Vec::new())),
            instance_calls: Arc::new(Mutex::new(Vec::new())),
            capabilities: fake_capabilities(),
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

    /// The instance-addressed calls recorded, oldest first, paired with their
    /// operation name and the kind and id the panel sent.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    #[must_use]
    pub fn instance_calls(&self) -> Vec<(String, InstanceRef)> {
        self.instance_calls
            .lock()
            .expect("no test panics while holding it")
            .clone()
    }

    fn note_instance(&self, operation: &str, instance: &InstanceRef) {
        self.instance_calls
            .lock()
            .expect("no test panics while holding it")
            .push((operation.to_owned(), instance.clone()));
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
    fn ensure_known(&self, node: NodeId) -> Result<(), DomainError> {
        if node == self.known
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

    /// The desired configuration revisions the panel pushed, oldest first.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    #[must_use]
    pub fn pushed_desired_configs(&self) -> Vec<DesiredNodeConfig> {
        self.pushed_desired_configs
            .lock()
            .expect("no test panics while holding it")
            .clone()
    }

    /// Make the next apply return `report` instead of the default applied
    /// report.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    pub fn set_config_apply_report(&self, report: ConfigApplyReport) {
        self.config_apply_report
            .lock()
            .expect("no test panics while holding it")
            .replace(report);
    }

    /// The node PQ public keys passed with each configuration push, oldest
    /// first.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    #[must_use]
    pub fn pushed_config_keys(&self) -> Vec<NodePqPublicKey> {
        self.pushed_config_keys
            .lock()
            .expect("no test panics while holding it")
            .clone()
    }

    /// Return to the default applied report for configuration pushes.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    pub fn clear_config_apply_report(&self) {
        self.config_apply_report
            .lock()
            .expect("no test panics while holding it")
            .take();
    }
}

#[async_trait]
impl NodeSystemGateway for FakeNodeGateway {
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

    async fn apply_config(
        &self,
        node: NodeId,
        desired: &DesiredNodeConfig,
        public_key: &NodePqPublicKey,
    ) -> Result<ConfigApplyReport, DomainError> {
        self.ensure_known(node)?;

        if let Some(error) = self.refusal() {
            return Err(error);
        }

        self.record(format!(
            "apply-config:{}:{}",
            desired.revision(),
            desired.digest()
        ));
        self.pushed_desired_configs
            .lock()
            .expect("no test panics while holding it")
            .push(desired.clone());
        self.pushed_config_keys
            .lock()
            .expect("no test panics while holding it")
            .push(public_key.clone());
        let report = self
            .config_apply_report
            .lock()
            .expect("no test panics while holding it")
            .clone();

        Ok(report
            .unwrap_or_else(|| ConfigApplyReport::applied(desired.revision(), desired.digest())))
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

    async fn capabilities(&self, node: NodeId) -> Result<NodeCapabilities, DomainError> {
        self.ensure_known(node)?;
        self.ensure_reachable()?;
        Ok(self.capabilities.clone())
    }
}

#[async_trait]
impl NodeInstanceGateway for FakeNodeGateway {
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
        instance: &InstanceRef,
    ) -> Result<(), DomainError> {
        let provider_id = instance.id();
        self.note_instance("delete_instance", instance);
        self.ensure_known(node)?;

        if let Some(error) = self.refusal() {
            return Err(error);
        }

        self.record(format!("delete:{provider_id}"));

        Ok(())
    }

    async fn power_instance(
        &self,
        node: NodeId,
        instance: &InstanceRef,
        action: PowerAction,
    ) -> Result<(), DomainError> {
        let provider_id = instance.id();
        self.note_instance("power_instance", instance);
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
        instance: &InstanceRef,
    ) -> Result<InstanceStats, DomainError> {
        let provider_id = instance.id();
        self.note_instance("instance_stats", instance);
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
        instance: &InstanceRef,
        mut input: tokio::sync::mpsc::UnboundedReceiver<ConsoleFrame>,
        output: tokio::sync::mpsc::UnboundedSender<ConsoleFrame>,
    ) -> Result<(), DomainError> {
        let provider_id = instance.id();
        self.note_instance("open_console", instance);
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
    async fn instance_state(
        &self,
        node: NodeId,
        instance: &InstanceRef,
    ) -> Result<InstanceState, DomainError> {
        let provider_id = instance.id();
        self.note_instance("instance_state", instance);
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
}

#[async_trait]
impl NodeFirewallGateway for FakeNodeGateway {
    async fn apply_firewall(
        &self,
        node: NodeId,
        instance: &InstanceRef,
        target: &FirewallTargetSpec,
        rules: &[FirewallRuleSpec],
    ) -> Result<(), DomainError> {
        let provider_id = instance.id();
        self.note_instance("apply_firewall", instance);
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

    async fn remove_firewall(
        &self,
        node: NodeId,
        instance: &InstanceRef,
    ) -> Result<(), DomainError> {
        let provider_id = instance.id();
        self.note_instance("remove_firewall", instance);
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

    async fn get_instance_firewall(
        &self,
        node: NodeId,
        instance: &InstanceRef,
    ) -> Result<InstanceFirewallState, DomainError> {
        self.note_instance("get_instance_firewall", instance);
        self.ensure_known(node)?;
        if let Some(error) = self.refusal() {
            return Err(error);
        }
        Ok(InstanceFirewallState {
            public_ip: None,
            public_ipv6: None,
            public_ipv6_prefix: None,
            private_cidr: "10.0.0.0/24".to_owned(),
            private_ip: "10.0.0.2".to_owned(),
            enabled: true,
            rules: Vec::new(),
            mappings: Vec::new(),
        })
    }

    async fn add_dynamic_mapping(
        &self,
        node: NodeId,
        instance: &InstanceRef,
        request: &DynamicMappingRequest,
    ) -> Result<DynamicMapping, DomainError> {
        self.note_instance("add_dynamic_mapping", instance);
        self.ensure_known(node)?;
        if let Some(error) = self.refusal() {
            return Err(error);
        }
        Ok(DynamicMapping {
            protocol: request.protocol.clone(),
            public_port: request.public_port,
            private_port: request.private_port,
            description: request.description.clone(),
            expires_at_unix_ms: 0,
        })
    }

    async fn remove_dynamic_mapping(
        &self,
        node: NodeId,
        instance: &InstanceRef,
        _protocol: &str,
        _public_port: u16,
    ) -> Result<(), DomainError> {
        self.note_instance("remove_dynamic_mapping", instance);
        self.ensure_known(node)?;
        if let Some(error) = self.refusal() {
            return Err(error);
        }
        Ok(())
    }
}

#[async_trait]
impl NodeTransferGateway for FakeNodeGateway {
    async fn cancel_transfer(
        &self,
        node: NodeId,
        instance: &InstanceRef,
    ) -> Result<(), DomainError> {
        let provider_id = instance.id();
        self.note_instance("cancel_transfer", instance);
        let _ = node;
        self.record(format!("cancel_transfer {provider_id}"));
        Ok(())
    }
}

#[async_trait]
impl NodeResourceGateway for FakeNodeGateway {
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
        instance: &InstanceRef,
        iso_id: &str,
        slot: &str,
        boot: bool,
    ) -> Result<(), DomainError> {
        let provider_id = instance.id();
        self.note_instance("attach_iso", instance);
        self.ensure_known(node)?;
        self.record(format!("attach_iso {provider_id} {iso_id} {slot} {boot}"));
        Ok(())
    }

    async fn detach_iso(
        &self,
        node: NodeId,
        instance: &InstanceRef,
        slot: &str,
    ) -> Result<(), DomainError> {
        let provider_id = instance.id();
        self.note_instance("detach_iso", instance);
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
        instance: &InstanceRef,
        keymap: &str,
    ) -> Result<crate::gateway::VncSessionInfo, DomainError> {
        let provider_id = instance.id();
        self.note_instance("open_vnc", instance);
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
        instance: &InstanceRef,
        password: &str,
    ) -> Result<(), DomainError> {
        let provider_id = instance.id();
        self.note_instance("set_vnc_password", instance);
        self.ensure_known(node)?;
        self.record(format!("set_vnc_password {provider_id} {password}"));
        Ok(())
    }

    async fn clone(
        &self,
        node: NodeId,
        instance: &InstanceRef,
        spec: &CloneSpec,
    ) -> Result<String, DomainError> {
        let provider_id = instance.id();
        self.note_instance("clone", instance);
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
        instance: &InstanceRef,
        template: &str,
        _root_password: &str,
        hostname: Option<&str>,
    ) -> Result<(), DomainError> {
        let provider_id = instance.id();
        self.note_instance("rebuild", instance);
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
        instance: &InstanceRef,
        spec: &MigrateSpec,
    ) -> Result<(), DomainError> {
        let provider_id = instance.id();
        self.note_instance("migrate", instance);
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
        instance: &InstanceRef,
        cores: u32,
        memory_mb: u64,
        disk_gb: u64,
        live: bool,
    ) -> Result<(), DomainError> {
        let provider_id = instance.id();
        self.note_instance("resize", instance);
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
        instance: &InstanceRef,
        archive: &str,
    ) -> Result<(), DomainError> {
        let provider_id = instance.id();
        self.note_instance("restore_backup", instance);
        self.ensure_known(node)?;
        self.record(format!("restore_backup {provider_id} {archive}"));
        Ok(())
    }

    async fn update_instance_config(
        &self,
        node: NodeId,
        instance: &InstanceRef,
        config: &InstanceConfiguration,
    ) -> Result<(), DomainError> {
        let provider_id = instance.id();
        self.note_instance("update_instance_config", instance);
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

    async fn run_install_script(
        &self,
        node: NodeId,
        instance: &InstanceRef,
    ) -> Result<(), DomainError> {
        let provider_id = instance.id();
        self.note_instance("run_install_script", instance);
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
        instance: &InstanceRef,
        suspended: bool,
    ) -> Result<(), DomainError> {
        let provider_id = instance.id();
        self.note_instance("set_suspended", instance);
        self.ensure_known(node)?;
        if let Some(error) = self.refusal() {
            return Err(error);
        }
        self.record(format!("set_suspended {provider_id} {suspended}"));
        Ok(())
    }

    async fn install_logs(
        &self,
        node: NodeId,
        instance: &InstanceRef,
    ) -> Result<String, DomainError> {
        let provider_id = instance.id();
        self.note_instance("install_logs", instance);
        self.ensure_known(node)?;
        if let Some(error) = self.refusal() {
            return Err(error);
        }
        self.record(format!("install_logs {provider_id}"));
        Ok(format!("install output for {provider_id}"))
    }

    async fn apply_speed_caps(
        &self,
        node: NodeId,
        instance: &InstanceRef,
        upload_kbps: u64,
        download_kbps: u64,
    ) -> Result<(), DomainError> {
        let provider_id = instance.id();
        self.note_instance("apply_speed_caps", instance);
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
        instance: &InstanceRef,
        name: &str,
        description: &str,
    ) -> Result<(), DomainError> {
        let provider_id = instance.id();
        self.note_instance("create_template", instance);
        self.ensure_known(node)?;
        self.record(format!(
            "create_template {provider_id} {name} {description}"
        ));
        Ok(())
    }

    async fn exec(
        &self,
        node: NodeId,
        instance: &InstanceRef,
        command: &[String],
    ) -> Result<crate::gateway::ExecOutput, DomainError> {
        let provider_id = instance.id();
        self.note_instance("exec", instance);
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
        instance: &InstanceRef,
        path: &str,
    ) -> Result<Vec<FileEntry>, DomainError> {
        let provider_id = instance.id();
        self.note_instance("list_files", instance);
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
        instance: &InstanceRef,
        path: &str,
        pattern: &str,
    ) -> Result<Vec<FileEntry>, DomainError> {
        let provider_id = instance.id();
        self.note_instance("search_files", instance);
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
        instance: &InstanceRef,
        path: &str,
        max_bytes: u64,
    ) -> Result<FileContent, DomainError> {
        let provider_id = instance.id();
        self.note_instance("read_file", instance);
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
        instance: &InstanceRef,
        path: &str,
        content: &[u8],
    ) -> Result<FileEntry, DomainError> {
        let provider_id = instance.id();
        self.note_instance("write_file", instance);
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
        instance: &InstanceRef,
        path: &str,
    ) -> Result<FileEntry, DomainError> {
        let provider_id = instance.id();
        self.note_instance("create_directory", instance);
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
        instance: &InstanceRef,
        source: &str,
        destination: &str,
    ) -> Result<FileEntry, DomainError> {
        let provider_id = instance.id();
        self.note_instance("rename_file", instance);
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
        instance: &InstanceRef,
        source: &str,
        destination: &str,
    ) -> Result<FileEntry, DomainError> {
        let provider_id = instance.id();
        self.note_instance("copy_file", instance);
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
        instance: &InstanceRef,
        paths: &[String],
    ) -> Result<Vec<String>, DomainError> {
        let provider_id = instance.id();
        self.note_instance("delete_files", instance);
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
        instance: &InstanceRef,
        path: &str,
        permissions: &str,
    ) -> Result<FileEntry, DomainError> {
        let provider_id = instance.id();
        self.note_instance("chmod_file", instance);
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
        instance: &InstanceRef,
        destination: &str,
        sources: &[String],
        format: &str,
    ) -> Result<FileEntry, DomainError> {
        let provider_id = instance.id();
        self.note_instance("compress_files", instance);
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
        instance: &InstanceRef,
        source: &str,
        destination: &str,
    ) -> Result<Vec<FileEntry>, DomainError> {
        let provider_id = instance.id();
        self.note_instance("decompress_file", instance);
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
        instance: &InstanceRef,
        url: &str,
        directory: &str,
        filename: &str,
        header: &str,
    ) -> Result<FileEntry, DomainError> {
        let provider_id = instance.id();
        self.note_instance("pull_file", instance);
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
        instance: &InstanceRef,
        path: &str,
        token: &str,
    ) -> Result<Vec<u8>, DomainError> {
        let provider_id = instance.id();
        self.note_instance("download_file", instance);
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
        instance: &InstanceRef,
        path: &str,
        content: &[u8],
        token: &str,
        max_bytes: u64,
    ) -> Result<FileEntry, DomainError> {
        let provider_id = instance.id();
        self.note_instance("upload_file", instance);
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

    async fn create_backup(
        &self,
        node: NodeId,
        instance: &InstanceRef,
        spec: &CreateBackupSpec,
    ) -> Result<BackupArchive, DomainError> {
        let provider_id = instance.id();
        self.note_instance("create_backup", instance);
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
        instance: &InstanceRef,
        backup_id: &str,
        store: &BackupStore,
    ) -> Result<(), DomainError> {
        let provider_id = instance.id();
        self.note_instance("delete_backup", instance);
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
        instance: &InstanceRef,
        backup_id: &str,
        store: &BackupStore,
        truncate: bool,
    ) -> Result<(), DomainError> {
        let provider_id = instance.id();
        self.note_instance("restore_backup_from_store", instance);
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
        instance: &InstanceRef,
        store: &BackupStore,
        truncate: bool,
    ) -> Result<(), DomainError> {
        let provider_id = instance.id();
        self.note_instance("restore_backup_from_key", instance);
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
        instance: &InstanceRef,
        url: &str,
        truncate: bool,
    ) -> Result<(), DomainError> {
        let provider_id = instance.id();
        self.note_instance("restore_backup_from_url", instance);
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
        instance: &InstanceRef,
        backup_id: &str,
        store: &BackupStore,
    ) -> Result<Vec<u8>, DomainError> {
        let provider_id = instance.id();
        self.note_instance("download_backup", instance);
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
}

fn fake_capabilities() -> NodeCapabilities {
    let mut entries = BTreeMap::new();
    for operation in [
        CapabilityOperation::SystemInfo,
        CapabilityOperation::Diagnostics,
        CapabilityOperation::Firewall,
        CapabilityOperation::DynamicMapping,
    ] {
        entries.insert((CapabilityScope::Node, operation), CapabilityState::Ready);
    }
    for kind in [InstanceKind::Container, InstanceKind::Vm] {
        for operation in CapabilityOperation::all() {
            entries.insert(
                (CapabilityScope::Instance(kind), operation),
                CapabilityState::Ready,
            );
        }
    }
    NodeCapabilities::from_entries(entries).unwrap_or_default()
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

/// One signed PQ public key object the fake authority remembers.
#[derive(Debug, Clone)]
struct FakePqObject {
    node_id: String,
    public_key: Vec<u8>,
    not_after: Timestamp,
}

/// The fake authority's recorded state.
#[derive(Debug, Default)]
struct FakeAuthorityState {
    calls: Vec<(String, String)>,
    ttls: Vec<i64>,
    revoked: BTreeSet<String>,
    pq_calls: Vec<(String, Vec<u8>)>,
    pq_objects: BTreeMap<String, FakePqObject>,
    next_serial: u64,
}

/// A [`NodeCertificateAuthority`] that records signing requests.
#[derive(Debug, Clone, Default)]
pub struct FakeNodeCertificateAuthority {
    state: Arc<Mutex<FakeAuthorityState>>,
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
        self.state
            .lock()
            .expect("no test panics while holding it")
            .calls
            .clone()
    }

    /// The lifetimes requested by every signing call, oldest first.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    #[must_use]
    pub fn ttls(&self) -> Vec<i64> {
        self.state
            .lock()
            .expect("no test panics while holding it")
            .ttls
            .clone()
    }

    /// The `(node_id, public_key)` pairs published so far, oldest first.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    #[must_use]
    pub fn pq_calls(&self) -> Vec<(String, Vec<u8>)> {
        self.state
            .lock()
            .expect("no test panics while holding it")
            .pq_calls
            .clone()
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, FakeAuthorityState>, DomainError> {
        self.state
            .lock()
            .map_err(|_| DomainError::unavailable("the fake authority lock is poisoned"))
    }
}

/// A deterministic 64-character hex digest for the fake authority.
fn fake_fingerprint(value: &str) -> String {
    use std::fmt::Write as _;

    let mut state: u64 = 0xcbf2_9ce4_8422_2325;
    let mut digest = String::with_capacity(64);
    for round in 0..4u64 {
        state ^= round;
        for byte in value.bytes() {
            state ^= u64::from(byte);
            state = state.wrapping_mul(0x0000_0100_0000_01b3);
        }
        let _ = write!(digest, "{state:016x}");
    }
    digest
}

#[async_trait]
impl NodeCertificateAuthority for FakeNodeCertificateAuthority {
    async fn sign_node_csr(
        &self,
        node_name: &str,
        csr_pem: &str,
        now: Timestamp,
        ttl_seconds: i64,
    ) -> Result<IssuedNodeCertificate, DomainError> {
        if node_name.trim().is_empty() {
            return Err(DomainError::validation("node_name", "blank"));
        }
        if csr_pem.trim().is_empty() {
            return Err(DomainError::validation("csr_pem", "blank"));
        }
        if ttl_seconds <= 0 {
            return Err(DomainError::validation("ttl_seconds", "must be positive"));
        }
        let not_after = Timestamp::from_second(now.as_second() + ttl_seconds)
            .map_err(|_| DomainError::validation("ttl_seconds", "out of range"))?;

        let mut state = self.lock()?;
        state.next_serial += 1;
        let serial = state.next_serial;
        state.calls.push((node_name.to_owned(), csr_pem.to_owned()));
        state.ttls.push(ttl_seconds);
        let certificate_pem = format!(
            "-----BEGIN CERTIFICATE-----\n{node_name}\n{serial}\n-----END CERTIFICATE-----"
        );
        let fingerprint_sha256 = fake_fingerprint(&certificate_pem);

        Ok(IssuedNodeCertificate {
            certificate_pem,
            serial: serial.to_string(),
            fingerprint_sha256,
            not_before: now,
            not_after,
        })
    }

    async fn revoke_certificate(&self, fingerprint_sha256: &str) -> Result<(), DomainError> {
        let fingerprint = fingerprint_sha256.trim().to_ascii_lowercase();
        if fingerprint.is_empty() {
            return Err(DomainError::validation(
                "fingerprint_sha256",
                "must not be blank",
            ));
        }
        self.lock()?.revoked.insert(fingerprint);
        Ok(())
    }

    async fn is_revoked(&self, fingerprint_sha256: &str) -> Result<bool, DomainError> {
        let fingerprint = fingerprint_sha256.trim().to_ascii_lowercase();
        Ok(self.lock()?.revoked.contains(&fingerprint))
    }

    async fn sign_pq_public_key(
        &self,
        node_id: &str,
        pq_public_key: &[u8],
        now: Timestamp,
        ttl_seconds: i64,
    ) -> Result<String, DomainError> {
        if node_id.trim().is_empty() {
            return Err(DomainError::validation("node_id", "blank"));
        }
        if pq_public_key.is_empty() {
            return Err(DomainError::validation("pq_public_key", "empty"));
        }
        if ttl_seconds <= 0 {
            return Err(DomainError::validation("ttl_seconds", "must be positive"));
        }
        let not_after = Timestamp::from_second(now.as_second() + ttl_seconds)
            .map_err(|_| DomainError::validation("ttl_seconds", "out of range"))?;

        let mut state = self.lock()?;
        state.next_serial += 1;
        let serial = state.next_serial;
        state
            .pq_calls
            .push((node_id.to_owned(), pq_public_key.to_vec()));
        let object_pem = format!(
            "-----BEGIN CERTIFICATE-----\npq\n{node_id}\n{serial}\n-----END CERTIFICATE-----"
        );
        state.pq_objects.insert(
            object_pem.clone(),
            FakePqObject {
                node_id: node_id.to_owned(),
                public_key: pq_public_key.to_vec(),
                not_after,
            },
        );

        Ok(object_pem)
    }

    async fn verify_pq_public_key(
        &self,
        object_pem: &str,
        expected_node_id: &str,
        now: Timestamp,
    ) -> Result<Vec<u8>, DomainError> {
        let state = self.lock()?;
        let object = state
            .pq_objects
            .get(object_pem)
            .ok_or_else(|| DomainError::validation("object_pem", "unknown signed object"))?;
        if object.node_id != expected_node_id {
            return Err(DomainError::validation(
                "object_pem",
                "the object names another node",
            ));
        }
        if now > object.not_after {
            return Err(DomainError::validation(
                "object_pem",
                "the object has expired",
            ));
        }
        if state.revoked.contains(&fake_fingerprint(object_pem)) {
            return Err(DomainError::validation(
                "object_pem",
                "the object is revoked",
            ));
        }

        Ok(object.public_key.clone())
    }

    async fn certificate_fingerprint(&self, certificate_pem: &str) -> Result<String, DomainError> {
        if certificate_pem.trim().is_empty() {
            return Err(DomainError::validation("certificate_pem", "blank"));
        }

        Ok(fake_fingerprint(certificate_pem))
    }

    fn ca_pem(&self) -> String {
        "-----BEGIN CERTIFICATE-----\nfake-ca\n-----END CERTIFICATE-----".to_owned()
    }
}

/// A [`NodeChannelControl`] that records which nodes were evicted.
#[derive(Debug, Clone, Default)]
pub struct FakeNodeChannelControl {
    evicted: Arc<Mutex<Vec<NodeId>>>,
}

impl FakeNodeChannelControl {
    /// An evictor that records every eviction.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The nodes evicted so far, oldest first.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    #[must_use]
    pub fn evicted(&self) -> Vec<NodeId> {
        self.evicted
            .lock()
            .expect("no test panics while holding it")
            .clone()
    }
}

#[async_trait]
impl NodeChannelControl for FakeNodeChannelControl {
    async fn evict(&self, node: NodeId) {
        if let Ok(mut evicted) = self.evicted.lock() {
            evicted.push(node);
        }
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
