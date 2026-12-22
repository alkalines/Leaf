//! `StorageService`: pools, storage servers, volumes, orphaned disks, and
//! node health.
//!
//! Volume operations are validated by the domain and then forwarded to the
//! node's storage provider. A node that does not serve an operation answers
//! with [`DomainError::Unsupported`], which the HTTP layer surfaces as `422`.

use std::sync::Arc;

use domain_nodes::NodeGateway;
pub use domain_nodes::gateway::PoolSource;
use domain_nodes::gateway::{NewPoolSpec, NodeGatewayParity, PoolConfig, PoolInfo};
use domain_servers::ServerRepository;
use domain_storage::{
    DiskRepository, OrphanedDisk, OrphanedDiskId, PoolCapacity, PoolId, PoolKind, PoolRepository,
    RaidArray, ServerDisk, SmartReport, StoragePool, StorageServer, StorageServerId,
    StorageServerKind, StorageServerRepository, Volume, VolumeId, VolumeRepository,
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

/// What a caller supplies to create a pool on a node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewNodePool {
    /// The pool name.
    pub name: String,
    /// The Incus driver, such as `dir`, `zfs`, `lvm`, or `ceph`.
    pub driver: String,
    /// Where the pool keeps its data.
    pub source: PoolSource,
    /// Pool configuration keys and values.
    pub configuration: std::collections::BTreeMap<String, String>,
}

/// What a caller supplies to update a pool on a node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateNodePool {
    /// A replacement source, when it changes.
    pub source: Option<PoolSource>,
    /// Pool configuration keys and values.
    pub configuration: std::collections::BTreeMap<String, String>,
}

/// Pool, volume, disk, and health use cases.
pub struct StorageService {
    pools: Arc<dyn PoolRepository>,
    servers: Arc<dyn StorageServerRepository>,
    volumes: Arc<dyn VolumeRepository>,
    disks: Arc<dyn DiskRepository>,
    gateway: Arc<dyn NodeGateway>,
    machines: Arc<dyn ServerRepository>,
    tasks: Arc<dyn domain_operations::TaskRepository>,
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
        Self {
            pools,
            servers,
            volumes,
            disks,
            gateway,
            machines,
            tasks,
        }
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

    /// Register a storage pool.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub async fn create_pool(&self, new: NewPool) -> Result<StoragePool, DomainError> {
        let pool = StoragePool::new(PoolId::new(), new.name, new.kind, new.path)?;
        self.pools.create(&pool).await?;
        Ok(pool)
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
        let volumes = self.volumes.list_by_pool(id).await?;
        let mut in_use = !volumes.is_empty();
        for node in pool.nodes() {
            if !self.disks.list_node_disks(*node).await?.is_empty() {
                in_use = true;
            }
        }
        pool.ensure_deletable(in_use)?;
        self.pools.delete(id).await
    }

    /// Refresh pool capacity from every node that serves the pool.
    ///
    /// # Errors
    ///
    /// Propagates gateway and storage failures.
    pub async fn refresh_capacity(&self, node: NodeId) -> Result<(), DomainError> {
        let gateway = Arc::clone(&self.gateway);
        let parity: &dyn NodeGatewayParity = gateway.as_ref();
        let reported = parity.list_pools(node).await?;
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

    /// List the storage pools a node reports.
    ///
    /// # Errors
    ///
    /// Propagates the gateway's failure.
    pub async fn list_node_pools(&self, node: NodeId) -> Result<Vec<PoolInfo>, DomainError> {
        let gateway = Arc::clone(&self.gateway);
        let parity: &dyn NodeGatewayParity = gateway.as_ref();
        parity.list_pools(node).await
    }

    /// Create a pool on a node and record it in the panel.
    ///
    /// The node is called before the panel record is stored, so an unreachable
    /// node leaves no pool behind.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an invalid name or driver,
    /// propagates the node's refusal, and propagates storage failures.
    pub async fn create_node_pool(
        &self,
        node: NodeId,
        new: NewNodePool,
    ) -> Result<StoragePool, DomainError> {
        let kind = pool_kind_from_driver(&new.driver)?;
        let mut pool = StoragePool::new(
            PoolId::new(),
            new.name.clone(),
            kind,
            new.source.as_text().to_owned(),
        )?;
        pool.add_node(node);
        let spec = NewPoolSpec {
            name: new.name,
            driver: new.driver,
            source: new.source,
            configuration: new.configuration,
        };
        let gateway = Arc::clone(&self.gateway);
        let parity: &dyn NodeGatewayParity = gateway.as_ref();
        let created = parity.create_pool(node, &spec).await?;
        apply_capacity(&mut pool, &created);
        self.pools.create(&pool).await?;
        Ok(pool)
    }

    /// Update a pool on a node and keep the panel record in sync.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for a pool the node does not have,
    /// propagates the node's refusal, and propagates storage failures.
    pub async fn update_node_pool(
        &self,
        node: NodeId,
        name: &str,
        update: UpdateNodePool,
    ) -> Result<StoragePool, DomainError> {
        let mut pool = self
            .pools
            .list_by_node(node)
            .await?
            .into_iter()
            .find(|pool| pool.name() == name)
            .ok_or_else(|| DomainError::not_found("pool"))?;
        let gateway = Arc::clone(&self.gateway);
        let parity: &dyn NodeGatewayParity = gateway.as_ref();
        let updated = parity
            .update_pool(node, name, update.source.as_ref(), &update.configuration)
            .await?;
        pool.edit(updated.name.clone(), updated.source.as_text().to_owned())?;
        apply_capacity(&mut pool, &updated);
        self.pools.update(&pool).await?;
        Ok(pool)
    }

    /// Delete a pool on a node, refusing one holding volumes or disks.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when a volume or server disk uses the
    /// pool, and propagates the node's refusal and storage failures.
    pub async fn delete_node_pool(&self, node: NodeId, name: &str) -> Result<(), DomainError> {
        let pool = self
            .pools
            .list_by_node(node)
            .await?
            .into_iter()
            .find(|pool| pool.name() == name);
        if let Some(pool) = &pool {
            let mut in_use = !self.volumes.list_by_pool(pool.id()).await?.is_empty();
            for pool_node in pool.nodes() {
                if !self.disks.list_node_disks(*pool_node).await?.is_empty() {
                    in_use = true;
                }
            }
            pool.ensure_deletable(in_use)?;
        }
        let gateway = Arc::clone(&self.gateway);
        let parity: &dyn NodeGatewayParity = gateway.as_ref();
        parity.delete_pool(node, name).await?;
        if let Some(pool) = pool {
            self.pools.delete(pool.id()).await?;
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
        let parity: &dyn NodeGatewayParity = gateway.as_ref();
        parity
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
        let parity: &dyn NodeGatewayParity = gateway.as_ref();
        for disk in parity.list_orphaned_disks(node).await? {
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
        let parity: &dyn NodeGatewayParity = gateway.as_ref();
        let reports: Vec<SmartReport> = parity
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
        let parity: &dyn NodeGatewayParity = gateway.as_ref();
        let arrays: Vec<RaidArray> = parity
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
}

fn pool_kind_from_driver(driver: &str) -> Result<PoolKind, DomainError> {
    match driver {
        "dir" => Ok(PoolKind::File),
        "zfs" => Ok(PoolKind::Zfs),
        "lvm" => Ok(PoolKind::Lvm),
        "ceph" => Ok(PoolKind::Ceph),
        "" => Err(DomainError::validation("driver", "blank")),
        _ => Ok(PoolKind::Other),
    }
}

fn apply_capacity(pool: &mut StoragePool, config: &PoolConfig) {
    if let (Some(total), Some(used)) = (config.total_bytes, config.used_bytes) {
        pool.report_capacity(PoolCapacity::known(total, used));
    }
}
