//! `StorageService`: pools, storage servers, volumes, orphaned disks, and
//! node health.
//!
//! Volume operations are validated by the domain and then forwarded to the
//! node's storage provider. A node that does not serve an operation answers
//! with [`DomainError::Unsupported`], which the HTTP layer surfaces as `422`.

use std::collections::HashSet;
use std::sync::{Arc, RwLock, RwLockReadGuard, RwLockWriteGuard};

use domain_nodes::gateway::{NodeGateway, NodeResourceGateway};
use domain_servers::ServerRepository;
use domain_storage::{
    DataRoot, DataRootMigrationPort, DataRootMigrationStatus, DiskRepository, NodeDataRoot,
    OrphanedDisk, OrphanedDiskId, PoolExecutor, PoolId, PoolKind, PoolRepository, PoolRequest,
    PoolRootBinding, RaidArray, RootMigration, RootPlacement, ServerDisk, SmartReport, StoragePool,
    StorageServer, StorageServerId, StorageServerKind, StorageServerRepository, Volume, VolumeId,
    VolumeRepository, validate_pool_binding,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId};

/// What a caller supplies to register a pool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPool {
    /// The pool name.
    pub name: String,
    /// The backend kind.
    pub kind: PoolKind,
    /// The path or backend configuration.
    pub path: String,
}

/// What a caller supplies to create a volume.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewVolume {
    /// The volume name, unique per user.
    pub name: String,
    /// The size in gigabytes.
    pub size_gb: u64,
    /// The pool holding it.
    pub pool_id: PoolId,
    /// The disk format (`raw` or `qcow2`).
    pub format: String,
}

/// Pool, volume, disk, and health use cases.
pub struct StorageService {
    pools: Arc<dyn PoolRepository>,
    servers: Arc<dyn StorageServerRepository>,
    volumes: Arc<dyn VolumeRepository>,
    disks: Arc<dyn DiskRepository>,
    gateway: Arc<dyn NodeResourceGateway>,
    machines: Arc<dyn ServerRepository>,
    tasks: Arc<dyn domain_operations::TaskRepository>,
    migration: Option<Arc<dyn DataRootMigrationPort>>,
    pool_executor: Option<Arc<dyn PoolExecutor>>,
    data_roots: RwLock<Vec<NodeDataRoot>>,
    placements: RwLock<Vec<RootPlacement>>,
}

impl StorageService {
    /// Build the service over its ports.
    #[must_use]
    pub fn new(
        pools: Arc<dyn PoolRepository>,
        servers: Arc<dyn StorageServerRepository>,
        volumes: Arc<dyn VolumeRepository>,
        disks: Arc<dyn DiskRepository>,
        gateway: Arc<dyn NodeGateway>,
        machines: Arc<dyn ServerRepository>,
        tasks: Arc<dyn domain_operations::TaskRepository>,
    ) -> Self {
        let gateway: Arc<dyn NodeResourceGateway> = gateway;
        Self {
            pools,
            servers,
            volumes,
            disks,
            gateway,
            machines,
            tasks,
            migration: None,
            pool_executor: None,
            data_roots: RwLock::new(Vec::new()),
            placements: RwLock::new(Vec::new()),
        }
    }

    /// Installs the node port that drives migrations between data roots.
    #[must_use]
    pub fn with_root_migration(mut self, port: Arc<dyn DataRootMigrationPort>) -> Self {
        self.migration = Some(port);
        self
    }

    /// Installs the node port that creates and removes storage pools.
    #[must_use]
    pub fn with_pool_executor(mut self, port: Arc<dyn PoolExecutor>) -> Self {
        self.pool_executor = Some(port);
        self
    }

    /// Queue and start a task for a volume operation.
    async fn start_volume_task(
        &self,
        subject: domain_operations::TaskSubject,
    ) -> Result<domain_operations::Task, DomainError> {
        let now = jiff::Timestamp::now();
        let mut task = domain_operations::Task::queued(
            domain_operations::TaskId::new(),
            domain_operations::TaskType::Volume,
            subject,
            None,
            now,
        );
        self.tasks.create(&task).await?;
        task.start(now)?;
        self.tasks.update(&task).await?;
        Ok(task)
    }

    /// Close a task with its outcome.
    async fn finish_volume_task(
        &self,
        mut task: domain_operations::Task,
        outcome: Result<serde_json::Value, String>,
    ) -> Result<(), DomainError> {
        let now = jiff::Timestamp::now();
        match outcome {
            Ok(result) => task.succeed(result, now)?,
            Err(error) => task.fail(error, now)?,
        }
        self.tasks.update(&task).await
    }

    /// Register a storage pool record without contacting a node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub async fn register_pool(&self, new: NewPool) -> Result<StoragePool, DomainError> {
        let pool = StoragePool::new(PoolId::new(), new.name, new.kind, new.path)?;
        self.pools.create(&pool).await?;
        Ok(pool)
    }

    /// Creates a storage pool bound to a data root on `node_id`.
    ///
    /// The binding is validated against the node's recorded data roots, then
    /// the node's pool executor creates the pool. A driver change on an
    /// existing pool and an executor that cannot apply the change are refused
    /// as restart-required; an unreachable executor is reported as
    /// unavailable.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the pool or root name is blank
    /// or the root is unknown, belongs to another node, or does not serve
    /// volumes, [`DomainError::NotAcceptable`] when the root's health is
    /// unknown, unavailable, read-only, or full or when the change requires a
    /// restart, [`DomainError::Conflict`] when a pool with this name already
    /// exists on the node, [`DomainError::Unsupported`] when no pool executor
    /// is installed, and [`DomainError::Unavailable`] when the executor is
    /// unreachable.
    pub async fn create_pool(
        &self,
        node_id: NodeId,
        name: &str,
        driver: PoolKind,
        root_name: &str,
    ) -> Result<StoragePool, DomainError> {
        let binding = PoolRootBinding::new(node_id, root_name)?;
        let mut pool = {
            let roots = read_lock(&self.data_roots);
            let source = lookup_root(&roots, node_id, root_name)
                .map_or_else(String::new, |root| root.path().to_owned());
            let pool =
                StoragePool::new_bound(PoolId::new(), name.to_owned(), driver, source, binding)?;
            validate_pool_binding(&pool, node_id, &roots)?;
            pool
        };
        if let Some(existing) = self
            .pools
            .list_by_node(node_id)
            .await?
            .into_iter()
            .find(|pool| pool.name() == name)
        {
            existing.ensure_driver_unchanged(driver)?;
            return Err(DomainError::conflict(format!(
                "a pool named `{name}` already exists on this node"
            )));
        }
        let executor = Arc::clone(
            self.pool_executor
                .as_ref()
                .ok_or_else(|| DomainError::unsupported("storage pool executor"))?,
        );
        let request = PoolRequest::new(name, driver, root_name, pool.path().to_owned())?;
        executor
            .create_pool(node_id, request)
            .await
            .map_err(map_pool_executor_error)?;
        pool.add_node(node_id);
        self.pools.create(&pool).await?;
        Ok(pool)
    }

    /// Removes a pool from `node_id` through the node's pool executor.
    ///
    /// The pool is refused while a volume or server disk uses it, matching
    /// [`Self::delete_pool`]. Placements name data roots, not pools, so a
    /// workload placed on the bound root does not block removal.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the node has no such pool,
    /// [`DomainError::Conflict`] when in use, [`DomainError::NotAcceptable`]
    /// when the change requires a restart, [`DomainError::Unsupported`] when
    /// no pool executor is installed, and [`DomainError::Unavailable`] when
    /// the executor is unreachable.
    pub async fn remove_pool(&self, node_id: NodeId, name: &str) -> Result<(), DomainError> {
        let pool = self
            .pools
            .list_by_node(node_id)
            .await?
            .into_iter()
            .find(|pool| pool.name() == name)
            .ok_or_else(|| DomainError::not_found("pool"))?;
        self.ensure_pool_unused(&pool).await?;
        let executor = Arc::clone(
            self.pool_executor
                .as_ref()
                .ok_or_else(|| DomainError::unsupported("storage pool executor"))?,
        );
        executor
            .delete_pool(node_id, name)
            .await
            .map_err(map_pool_executor_error)?;
        self.pools.delete(pool.id()).await
    }

    /// Every pool.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_pools(&self) -> Result<Vec<StoragePool>, DomainError> {
        self.pools.list().await
    }

    /// Pools associated with a node.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn pools_on(&self, node: NodeId) -> Result<Vec<StoragePool>, DomainError> {
        self.pools.list_by_node(node).await
    }

    /// Delete a pool, refusing one still used by a server disk or volume.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown pool and
    /// [`DomainError::Conflict`] when in use.
    pub async fn delete_pool(&self, id: PoolId) -> Result<(), DomainError> {
        let pool = self
            .pools
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("pool"))?;
        self.ensure_pool_unused(&pool).await?;
        self.pools.delete(id).await
    }

    /// Refuses a pool still referenced by a volume or a server disk.
    async fn ensure_pool_unused(&self, pool: &StoragePool) -> Result<(), DomainError> {
        let mut in_use = !self.volumes.list_by_pool(pool.id()).await?.is_empty();
        for node in pool.nodes() {
            if !self.disks.list_node_disks(*node).await?.is_empty() {
                in_use = true;
            }
        }
        pool.ensure_deletable(in_use)
    }

    /// Refresh pool capacity from every node that serves the pool.
    ///
    /// # Errors
    ///
    /// Propagates gateway and storage failures.
    pub async fn refresh_capacity(&self, node: NodeId) -> Result<(), DomainError> {
        let gateway = Arc::clone(&self.gateway);
        let reported = gateway.list_pools(node).await?;
        for info in reported {
            let pools = self.pools.list_by_node(node).await?;
            let Some(mut pool) = pools.into_iter().find(|pool| pool.name() == info.name) else {
                continue;
            };
            if let (Some(total), Some(used)) = (info.total_bytes, info.used_bytes) {
                pool.report_capacity(domain_storage::PoolCapacity::known(total, used));
                self.pools.update(&pool).await?;
            }
        }
        Ok(())
    }

    /// Register a remote storage server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name or address is blank.
    pub async fn create_storage_server(
        &self,
        name: String,
        kind: StorageServerKind,
        address: String,
    ) -> Result<StorageServer, DomainError> {
        let server = StorageServer::new(StorageServerId::new(), name, kind, address)?;
        self.servers.create(&server).await?;
        Ok(server)
    }

    /// Every storage server.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_storage_servers(&self) -> Result<Vec<StorageServer>, DomainError> {
        self.servers.list().await
    }

    /// Create a volume in a pool, validating free space, name uniqueness, and
    /// format.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown pool,
    /// [`DomainError::Conflict`] when the pool lacks free space or the name is
    /// taken, and [`DomainError::Validation`] for a blank name, zero size, or
    /// unsupported format.
    pub async fn create_volume(&self, new: NewVolume) -> Result<Volume, DomainError> {
        if !matches!(new.format.as_str(), "raw" | "qcow2") {
            return Err(DomainError::validation(
                "format",
                format!("unsupported disk format `{}`", new.format),
            ));
        }
        let pool = self
            .pools
            .find_by_id(new.pool_id)
            .await?
            .ok_or_else(|| DomainError::not_found("pool"))?;
        pool.ensure_free_space(new.size_gb.saturating_mul(1_073_741_824))?;
        if self
            .volumes
            .list_by_pool(new.pool_id)
            .await?
            .iter()
            .any(|volume| volume.name() == new.name)
        {
            return Err(DomainError::conflict("a volume with this name exists"));
        }
        let volume = Volume::new(
            VolumeId::new(),
            new.name,
            new.size_gb,
            new.pool_id,
            new.format,
        )?;
        let task = self
            .start_volume_task(domain_operations::TaskSubject::Volume(
                volume.id().as_uuid(),
            ))
            .await?;
        if let Err(error) = self.volumes.create(&volume).await {
            let _ = self.finish_volume_task(task, Err(error.to_string())).await;
            return Err(error);
        }
        self.finish_volume_task(
            task,
            Ok(serde_json::json!({
                "volume": volume.id().to_string(),
                "name": volume.name(),
            })),
        )
        .await?;
        Ok(volume)
    }

    /// Every volume.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_volumes(&self) -> Result<Vec<Volume>, DomainError> {
        self.volumes.list().await
    }

    /// Volumes attached to a server.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn server_volumes(&self, server_id: ServerId) -> Result<Vec<Volume>, DomainError> {
        self.volumes.list_by_server(server_id).await
    }

    /// Attach a volume to a server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown volume or server,
    /// [`DomainError::Conflict`] when the volume belongs to another server, the
    /// server holds too many volumes, or the server is locked or rescuing, and
    /// [`DomainError::Unsupported`] when the node cannot hot-plug.
    pub async fn attach_volume(
        &self,
        id: VolumeId,
        server_id: ServerId,
        hot_plug: bool,
    ) -> Result<Volume, DomainError> {
        let mut volume = self
            .volumes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("volume"))?;
        let server = self
            .machines
            .find_by_id(server_id)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        if server.is_locked() {
            return Err(DomainError::conflict("the server is locked"));
        }
        if server.rescue_enabled() {
            return Err(DomainError::conflict("the server is in rescue mode"));
        }
        if hot_plug
            && server.status() == domain_servers::ServerStatus::Running
            && self
                .gateway
                .create_volume(server.node_id(), "probe", "probe", 1)
                .await
                .is_err()
        {
            return Err(DomainError::unsupported("volume hot-plug"));
        }
        let attached = self.volumes.list_by_server(server_id).await?.len();
        volume.attach(server_id, attached)?;
        let task = self
            .start_volume_task(domain_operations::TaskSubject::Server(server_id))
            .await?;
        if let Err(error) = self.volumes.update(&volume).await {
            let _ = self.finish_volume_task(task, Err(error.to_string())).await;
            return Err(error);
        }
        self.finish_volume_task(
            task,
            Ok(serde_json::json!({
                "volume": volume.id().to_string(),
                "server": server_id.to_string(),
            })),
        )
        .await?;
        Ok(volume)
    }

    /// Detach a volume from its server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown volume,
    /// [`DomainError::Conflict`] when not attached or the server is running and
    /// the node does not support hot-unplug.
    pub async fn detach_volume(
        &self,
        id: VolumeId,
        hot_unplug_supported: bool,
    ) -> Result<Volume, DomainError> {
        let mut volume = self
            .volumes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("volume"))?;
        let running = match volume.server_id() {
            Some(server_id) => self
                .machines
                .find_by_id(server_id)
                .await?
                .is_some_and(|server| server.status() == domain_servers::ServerStatus::Running),
            None => false,
        };
        let subject = match volume.server_id() {
            Some(server_id) => domain_operations::TaskSubject::Server(server_id),
            None => domain_operations::TaskSubject::Volume(volume.id().as_uuid()),
        };
        volume.detach(running, hot_unplug_supported)?;
        let task = self.start_volume_task(subject).await?;
        if let Err(error) = self.volumes.update(&volume).await {
            let _ = self.finish_volume_task(task, Err(error.to_string())).await;
            return Err(error);
        }
        self.finish_volume_task(
            task,
            Ok(serde_json::json!({ "volume": volume.id().to_string() })),
        )
        .await?;
        Ok(volume)
    }

    /// Grow a volume. Refuses an attached volume.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown volume,
    /// [`DomainError::Conflict`] when attached or the pool lacks space, and
    /// [`DomainError::Validation`] for a shrinking or zero target size.
    pub async fn resize_volume(
        &self,
        id: VolumeId,
        new_size_gb: u64,
    ) -> Result<Volume, DomainError> {
        let mut volume = self
            .volumes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("volume"))?;
        if volume.is_attached() {
            return Err(DomainError::conflict(
                "an attached volume cannot be resized",
            ));
        }
        volume.resize(new_size_gb)?;
        if let Some(pool) = self.pools.find_by_id(volume.pool_id()).await? {
            let delta = new_size_gb
                .saturating_sub(volume.size_gb())
                .saturating_mul(1_073_741_824);
            pool.ensure_free_space(delta)?;
        }
        let task = self
            .start_volume_task(domain_operations::TaskSubject::Volume(
                volume.id().as_uuid(),
            ))
            .await?;
        if let Err(error) = self.volumes.update(&volume).await {
            let _ = self.finish_volume_task(task, Err(error.to_string())).await;
            return Err(error);
        }
        self.finish_volume_task(
            task,
            Ok(serde_json::json!({
                "volume": volume.id().to_string(),
                "size_gb": volume.size_gb(),
            })),
        )
        .await?;
        Ok(volume)
    }

    /// Delete a detached volume.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown volume and
    /// [`DomainError::Conflict`] when attached.
    pub async fn delete_volume(&self, id: VolumeId) -> Result<(), DomainError> {
        let volume = self
            .volumes
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("volume"))?;
        volume.ensure_deletable()?;
        let task = self
            .start_volume_task(domain_operations::TaskSubject::Volume(
                volume.id().as_uuid(),
            ))
            .await?;
        if let Err(error) = self.volumes.delete(id).await {
            let _ = self.finish_volume_task(task, Err(error.to_string())).await;
            return Err(error);
        }
        self.finish_volume_task(task, Ok(serde_json::json!({ "volume": id.to_string() })))
            .await
    }

    /// Record a server disk.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn record_server_disk(&self, disk: ServerDisk) -> Result<(), DomainError> {
        self.disks.record_server_disk(&disk).await
    }

    /// Disks attached to a server.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn server_disks(&self, server_id: ServerId) -> Result<Vec<ServerDisk>, DomainError> {
        let mut disks = self.disks.list_server_disks(server_id).await?;
        if disks.is_empty()
            && let Some(server) = self.machines.find_by_id(server_id).await?
            && server.provider_id().is_some()
        {
            disks.push(ServerDisk::new(
                server.id(),
                server.node_id(),
                PoolId::from_uuid(uuid::Uuid::from_bytes(*b"leaf-root-pool!!")),
                "root".to_owned(),
                server.spec().disk_gb(),
                "raw".to_owned(),
            ));
        }
        Ok(disks)
    }

    /// Every orphaned disk.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_orphans(&self) -> Result<Vec<OrphanedDisk>, DomainError> {
        self.disks.list_orphans().await
    }

    /// Remove an orphaned disk, requiring explicit confirmation.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown orphan,
    /// [`DomainError::Validation`] without confirmation, and propagates the
    /// node's failure.
    pub async fn remove_orphan(
        &self,
        id: OrphanedDiskId,
        confirmed: bool,
    ) -> Result<(), DomainError> {
        let orphan = self
            .disks
            .find_orphan(id)
            .await?
            .ok_or_else(|| DomainError::not_found("orphaned disk"))?;
        orphan.ensure_confirmed(confirmed)?;
        let gateway = Arc::clone(&self.gateway);
        gateway
            .remove_orphaned_disk(orphan.node_id(), orphan.name())
            .await?;
        self.disks.delete_orphan(id).await
    }

    /// Refresh orphaned disks from a node.
    ///
    /// # Errors
    ///
    /// Propagates gateway and storage failures.
    pub async fn refresh_orphans(&self, node: NodeId) -> Result<(), DomainError> {
        let gateway = Arc::clone(&self.gateway);
        for disk in gateway.list_orphaned_disks(node).await? {
            let pool = self
                .pools
                .list_by_node(node)
                .await?
                .into_iter()
                .find(|pool| pool.name() == disk.pool)
                .map_or_else(PoolId::new, |pool| pool.id());
            let orphan = OrphanedDisk::new(
                OrphanedDiskId::new(),
                node,
                pool,
                disk.id,
                disk.size_gb,
                "raw".to_owned(),
            )?;
            self.disks.record_orphan(&orphan).await?;
        }
        Ok(())
    }

    /// Refresh SMART reports for a node.
    ///
    /// # Errors
    ///
    /// Propagates gateway and storage failures.
    pub async fn refresh_smart(&self, node: NodeId) -> Result<(), DomainError> {
        let gateway = Arc::clone(&self.gateway);
        let reports: Vec<SmartReport> = gateway
            .list_smart(node)
            .await?
            .into_iter()
            .map(|disk| {
                let status = match disk.health.as_str() {
                    "healthy" => domain_storage::SmartStatus::Healthy,
                    "failing" => domain_storage::SmartStatus::Failing,
                    _ => domain_storage::SmartStatus::Unknown,
                };
                SmartReport::new(disk.device, status)
            })
            .collect();
        self.disks.record_smart(node, &reports).await
    }

    /// Refresh RAID arrays for a node.
    ///
    /// # Errors
    ///
    /// Propagates gateway and storage failures.
    pub async fn refresh_raid(&self, node: NodeId) -> Result<(), DomainError> {
        let gateway = Arc::clone(&self.gateway);
        let arrays: Vec<RaidArray> = gateway
            .list_raid(node)
            .await?
            .into_iter()
            .map(|array| {
                let status = match array.state.as_str() {
                    "healthy" | "clean" | "active" => domain_storage::RaidStatus::Healthy,
                    "degraded" => domain_storage::RaidStatus::Degraded,
                    "failed" => domain_storage::RaidStatus::Failed,
                    _ => domain_storage::RaidStatus::Unknown,
                };
                RaidArray::new(array.device, String::new(), status)
            })
            .collect();
        self.disks.record_raid(node, &arrays).await
    }

    /// SMART reports for a node.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn smart_reports(&self, node: NodeId) -> Result<Vec<SmartReport>, DomainError> {
        self.disks.list_smart(node).await
    }

    /// RAID arrays for a node.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn raid_arrays(&self, node: NodeId) -> Result<Vec<RaidArray>, DomainError> {
        self.disks.list_raid(node).await
    }

    /// Records the latest data root health report for a node, replacing the
    /// node's previous roots.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a root belongs to another node
    /// or two roots share a name.
    pub fn record_data_roots(
        &self,
        node_id: NodeId,
        roots: Vec<NodeDataRoot>,
    ) -> Result<(), DomainError> {
        let mut seen = HashSet::new();
        for root in &roots {
            if root.node_id() != node_id {
                return Err(DomainError::validation(
                    "root",
                    format!("data root `{}` belongs to another node", root.name()),
                ));
            }
            if !seen.insert(root.name()) {
                return Err(DomainError::validation(
                    "root",
                    format!("duplicate data root `{}`", root.name()),
                ));
            }
        }
        let mut stored = write_lock(&self.data_roots);
        stored.retain(|root| root.node_id() != node_id);
        stored.extend(roots);
        Ok(())
    }

    /// The data roots last reported for a node.
    #[must_use]
    pub fn data_roots_on(&self, node_id: NodeId) -> Vec<NodeDataRoot> {
        read_lock(&self.data_roots)
            .iter()
            .filter(|root| root.node_id() == node_id)
            .cloned()
            .collect()
    }

    /// The recorded placement of a workload on a node.
    #[must_use]
    pub fn placement_for(&self, workload: &str, node_id: NodeId) -> Option<RootPlacement> {
        read_lock(&self.placements)
            .iter()
            .find(|placement| placement.workload() == workload && placement.node_id() == node_id)
            .cloned()
    }

    /// Places a workload on a data root of the same node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the workload or root name is
    /// blank, the root is unknown, belongs to another node, or does not serve
    /// `purpose`, and [`DomainError::NotAcceptable`] when the root's health is
    /// unknown, unavailable, read-only, or lacks `required_bytes` of
    /// unreserved free space.
    pub fn place_workload(
        &self,
        workload: &str,
        node_id: NodeId,
        purpose: domain_storage::DataRootPurpose,
        root_name: &str,
        required_bytes: u64,
    ) -> Result<RootPlacement, DomainError> {
        let placement = RootPlacement::new(workload, node_id, root_name)?;
        let root = {
            let roots = read_lock(&self.data_roots);
            lookup_root(&roots, node_id, root_name).cloned()
        };
        DataRoot::validate_placement(root_name, root.as_ref(), node_id, purpose, required_bytes)?;
        self.replace_placement(placement.clone());
        Ok(placement)
    }

    /// Moves a workload's data between two roots of its node.
    ///
    /// `progress` receives each progress percentage reported by the node. The
    /// new placement is committed only after the node reports verification; a
    /// failed migration keeps the original placement and the source data.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no migration port is
    /// installed, [`DomainError::Validation`] or [`DomainError::NotAcceptable`]
    /// when either root is invalid, [`DomainError::Conflict`] when the workload
    /// is not placed on `from_root`, and propagates node port failures.
    pub async fn migrate_between_roots(
        &self,
        workload: &str,
        node_id: NodeId,
        from_root: &str,
        to_root: &str,
        mut progress: impl FnMut(u8) + Send,
    ) -> Result<RootMigration, DomainError> {
        let port = Arc::clone(
            self.migration
                .as_ref()
                .ok_or_else(|| DomainError::unsupported("data root migration"))?,
        );
        let mut migration = RootMigration::new(workload, node_id, from_root, to_root)?;
        self.validate_migration_roots(workload, node_id, from_root, to_root)?;
        port.start_migration(workload, node_id, from_root, to_root)
            .await?;

        loop {
            match port.migration_status(workload, node_id).await? {
                DataRootMigrationStatus::InProgress { progress_percent } => {
                    migration.report_progress(progress_percent)?;
                    progress(progress_percent);
                }
                DataRootMigrationStatus::Verified => {
                    migration.verify()?;
                    migration.commit()?;
                    self.replace_placement(RootPlacement::new(workload, node_id, to_root)?);
                    return Ok(migration);
                }
                DataRootMigrationStatus::Failed { reason } => {
                    migration.fail(reason)?;
                    return Ok(migration);
                }
            }
        }
    }

    /// Replaces the stored placement for the workload and node.
    fn replace_placement(&self, placement: RootPlacement) {
        let mut stored = write_lock(&self.placements);
        stored.retain(|existing| {
            !(existing.workload() == placement.workload()
                && existing.node_id() == placement.node_id())
        });
        stored.push(placement);
    }

    /// Validates both roots and the workload's current placement before a
    /// migration starts.
    fn validate_migration_roots(
        &self,
        workload: &str,
        node_id: NodeId,
        from_root: &str,
        to_root: &str,
    ) -> Result<(), DomainError> {
        let roots = read_lock(&self.data_roots);
        DataRoot::validate_migration_source(
            from_root,
            lookup_root(&roots, node_id, from_root),
            node_id,
        )?;
        DataRoot::validate_migration_target(
            to_root,
            lookup_root(&roots, node_id, to_root),
            node_id,
        )?;
        drop(roots);

        let placed_on_source = read_lock(&self.placements).iter().any(|placement| {
            placement.workload() == workload
                && placement.node_id() == node_id
                && placement.root_name() == from_root
        });
        if !placed_on_source {
            return Err(DomainError::conflict(format!(
                "workload `{workload}` is not placed on data root `{from_root}`"
            )));
        }
        Ok(())
    }
}

/// Finds a root by name, preferring the root on `node_id` so a root with the
/// same name on another node still reports the node mismatch.
fn lookup_root<'a>(
    roots: &'a [NodeDataRoot],
    node_id: NodeId,
    root_name: &str,
) -> Option<&'a NodeDataRoot> {
    roots
        .iter()
        .find(|root| root.node_id() == node_id && root.name() == root_name)
        .or_else(|| roots.iter().find(|root| root.name() == root_name))
}

/// Reports an executor that cannot apply a pool change as restart-required;
/// an unreachable executor stays unavailable.
fn map_pool_executor_error(error: DomainError) -> DomainError {
    match error {
        DomainError::Unsupported(reason) => DomainError::not_acceptable(format!(
            "applying this pool change requires a restart: {reason}"
        )),
        other => other,
    }
}

fn read_lock<T>(lock: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    lock.read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn write_lock<T>(lock: &RwLock<T>) -> RwLockWriteGuard<'_, T> {
    lock.write()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
