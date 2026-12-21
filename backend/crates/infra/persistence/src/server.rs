//! `PgServerRepository`: the `servers`, `allocations` and `power_actions`
//! tables behind the `ServerRepository` port.

use crate::timestamp::{from_db, to_db};
use async_trait::async_trait;
use db_entities::{allocation, power_action, server};
use domain_servers::{
    Allocation, DriftRecord, ObservedInstanceState, PlacementLock, PowerAction, PowerActionRecord,
    PowerActionStatus, Server, ServerKind, ServerOwner, ServerRepository, ServerSpec, ServerStatus,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{AllocationId, EggId, NodeId, OrganizationId, ServerId, UserId};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseConnection, DatabaseTransaction,
    EntityTrait, QueryFilter, QueryOrder, Set, TransactionTrait,
};

/// Stores servers, their allocations and their power-action history.
#[derive(Debug, Clone)]
pub struct PgServerRepository {
    connection: DatabaseConnection,
}

impl PgServerRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl ServerRepository for PgServerRepository {
    async fn create(&self, server: &Server) -> Result<(), DomainError> {
        let (owner_type, owner_id) = owner_columns(server.owner());
        server::ActiveModel {
            id: Set(server.id().as_uuid()),
            owner_type: Set(owner_type),
            owner_id: Set(owner_id),
            node_id: Set(server.node_id().as_uuid()),
            name: Set(server.name().to_owned()),
            kind: Set(server.kind().as_str().to_owned()),
            cores: Set(i32::try_from(server.spec().cores()).unwrap_or(i32::MAX)),
            memory_mb: Set(i64::try_from(server.spec().memory_mb()).unwrap_or(i64::MAX)),
            disk_gb: Set(i64::try_from(server.spec().disk_gb()).unwrap_or(i64::MAX)),
            image: Set(server.spec().image().to_owned()),
            status: Set(server.status().as_str().to_owned()),
            error_reason: Set(server.error_reason().map(str::to_owned)),
            provider_id: Set(server.provider_id().map(str::to_owned)),
            extras: Set(to_json(server.extras())),
            hostname: Set(server.hostname().map(str::to_owned)),
            template_id: Set(server.template_id()),
            iso_id: Set(server.iso_id()),
            description: Set(server.description().map(str::to_owned)),
            short_id: Set(server.short_id().to_owned()),
            external_id: Set(server.external_id().map(str::to_owned)),
            icon: Set(server.icon().map(str::to_owned)),
            skip_install_scripts: Set(server.skip_install_scripts()),
            installed: Set(server.is_installed()),
            install_time: Set(server.install_time().map(to_db)),
            docker_labels: Set(to_json(server.docker_labels())),
            notes: Set(server.notes().to_owned()),
            tags: Set(tags_to_json(server)),
            locked: Set(server.is_locked()),
            rescue_enabled: Set(server.rescue_enabled()),
            rescue_password: Set(server.rescue_password().map(str::to_owned)),
            suspended: Set(server.is_suspended()),
            bandwidth_limit_gb: Set(
                i64::try_from(server.bandwidth_limit().as_gb()).unwrap_or(i64::MAX)
            ),
            bandwidth_used_bytes: Set(
                i64::try_from(server.bandwidth_usage().used_bytes()).unwrap_or(i64::MAX)
            ),
            bandwidth_suspended: Set(server.is_bandwidth_suspended()),
            speed_caps: Set(speed_caps_to_json(server)),
            plan_id: Set(server.plan_id()),
            reinstall_limit: Set(i32::try_from(server.reinstall_limit()).unwrap_or(i32::MAX)),
            reinstall_count: Set(i32::try_from(server.reinstall_count()).unwrap_or(i32::MAX)),
            swap_mb: Set(server.resource_limits().swap_mb()),
            io_weight: Set(i32::from(server.resource_limits().io_weight())),
            cpu_percent: Set(
                i32::try_from(server.resource_limits().cpu_percent()).unwrap_or(i32::MAX)
            ),
            cpu_threads: Set(server.resource_limits().cpu_threads().map(str::to_owned)),
            oom_killer: Set(server.resource_limits().oom_killer()),
            database_limit: Set(
                i32::try_from(server.feature_limits().databases()).unwrap_or(i32::MAX)
            ),
            allocation_limit: Set(
                i32::try_from(server.feature_limits().allocations()).unwrap_or(i32::MAX)
            ),
            backup_limit: Set(i32::try_from(server.feature_limits().backups()).unwrap_or(i32::MAX)),
            advanced: Set(advanced_to_json(server)),
            self_shutdown: Set(self_shutdown_to_json(server)),
            previous_status: Set(server
                .previous_status()
                .map(|status| status.as_str().to_owned())),
            pending_node: Set(server.pending_node().map(|node| node.as_uuid())),
            vnc_keymap: Set(server.vnc_keymap().to_owned()),
            vnc_password_ciphertext: Set(server.vnc_password_ciphertext().map(str::to_owned)),
            egg_id: Set(server.egg_id().map(|id| id.as_uuid())),
            startup: Set(server.startup().map(str::to_owned)),
            egg_variables: Set(to_json(server.egg_variables())),
            observed_instance: Set(observed_instance_to_json(server)?),
            drift: Set(drift_to_json(server)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn find_by_id(&self, id: ServerId) -> Result<Option<Server>, DomainError> {
        let row = server::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        row.map(to_domain).transpose()
    }

    async fn update(&self, server: &Server) -> Result<(), DomainError> {
        let existing = server::Entity::find_by_id(server.id().as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("server"))?;

        let mut active: server::ActiveModel = existing.into();
        active.description = Set(server.description().map(str::to_owned));
        let (owner_type, owner_id) = owner_columns(server.owner());
        active.owner_type = Set(owner_type);
        active.owner_id = Set(owner_id);
        active.cores = Set(i32::try_from(server.spec().cores()).unwrap_or(i32::MAX));
        active.memory_mb = Set(i64::try_from(server.spec().memory_mb()).unwrap_or(i64::MAX));
        active.disk_gb = Set(i64::try_from(server.spec().disk_gb()).unwrap_or(i64::MAX));
        active.image = Set(server.spec().image().to_owned());
        active.name = Set(server.name().to_owned());
        active.node_id = Set(server.node_id().as_uuid());
        active.description = Set(server.description().map(str::to_owned));
        active.short_id = Set(server.short_id().to_owned());
        active.external_id = Set(server.external_id().map(str::to_owned));
        active.icon = Set(server.icon().map(str::to_owned));
        active.skip_install_scripts = Set(server.skip_install_scripts());
        active.installed = Set(server.is_installed());
        active.install_time = Set(server.install_time().map(to_db));
        active.docker_labels = Set(to_json(server.docker_labels()));
        active.status = Set(server.status().as_str().to_owned());
        active.error_reason = Set(server.error_reason().map(str::to_owned));
        active.provider_id = Set(server.provider_id().map(str::to_owned));
        active.extras = Set(to_json(server.extras()));
        active.hostname = Set(server.hostname().map(str::to_owned));
        active.template_id = Set(server.template_id());
        active.iso_id = Set(server.iso_id());
        active.notes = Set(server.notes().to_owned());
        active.tags = Set(tags_to_json(server));
        active.locked = Set(server.is_locked());
        active.rescue_enabled = Set(server.rescue_enabled());
        active.rescue_password = Set(server.rescue_password().map(str::to_owned));
        active.suspended = Set(server.is_suspended());
        active.bandwidth_limit_gb =
            Set(i64::try_from(server.bandwidth_limit().as_gb()).unwrap_or(i64::MAX));
        active.bandwidth_used_bytes =
            Set(i64::try_from(server.bandwidth_usage().used_bytes()).unwrap_or(i64::MAX));
        active.bandwidth_suspended = Set(server.is_bandwidth_suspended());
        active.speed_caps = Set(speed_caps_to_json(server));
        active.plan_id = Set(server.plan_id());
        active.reinstall_limit = Set(i32::try_from(server.reinstall_limit()).unwrap_or(i32::MAX));
        active.reinstall_count = Set(i32::try_from(server.reinstall_count()).unwrap_or(i32::MAX));
        active.swap_mb = Set(server.resource_limits().swap_mb());
        active.io_weight = Set(i32::from(server.resource_limits().io_weight()));
        active.cpu_percent =
            Set(i32::try_from(server.resource_limits().cpu_percent()).unwrap_or(i32::MAX));
        active.cpu_threads = Set(server.resource_limits().cpu_threads().map(str::to_owned));
        active.oom_killer = Set(server.resource_limits().oom_killer());
        active.database_limit =
            Set(i32::try_from(server.feature_limits().databases()).unwrap_or(i32::MAX));
        active.allocation_limit =
            Set(i32::try_from(server.feature_limits().allocations()).unwrap_or(i32::MAX));
        active.backup_limit =
            Set(i32::try_from(server.feature_limits().backups()).unwrap_or(i32::MAX));
        active.advanced = Set(advanced_to_json(server));
        active.self_shutdown = Set(self_shutdown_to_json(server));
        active.previous_status = Set(server
            .previous_status()
            .map(|status| status.as_str().to_owned()));
        active.pending_node = Set(server.pending_node().map(|node| node.as_uuid()));
        active.vnc_keymap = Set(server.vnc_keymap().to_owned());
        active.vnc_password_ciphertext = Set(server.vnc_password_ciphertext().map(str::to_owned));
        active.egg_id = Set(server.egg_id().map(|id| id.as_uuid()));
        active.startup = Set(server.startup().map(str::to_owned));
        active.egg_variables = Set(to_json(server.egg_variables()));
        active.observed_instance = Set(observed_instance_to_json(server)?);
        active.drift = Set(drift_to_json(server)?);
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn delete(&self, id: ServerId) -> Result<(), DomainError> {
        let transaction = self
            .connection
            .begin()
            .await
            .map_err(crate::error::from_db_err)?;

        let outcome = delete_in(&transaction, id).await;

        match outcome {
            Ok(()) => transaction
                .commit()
                .await
                .map_err(crate::error::from_db_err),
            Err(error) => {
                let _ = transaction.rollback().await;
                Err(error)
            }
        }
    }

    async fn list_by_node(&self, node: NodeId) -> Result<Vec<Server>, DomainError> {
        let rows = server::Entity::find()
            .filter(server::Column::NodeId.eq(node.as_uuid()))
            .order_by_asc(server::Column::Name)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        rows.into_iter().map(to_domain).collect()
    }

    async fn list_by_owner(&self, owner: UserId) -> Result<Vec<Server>, DomainError> {
        let rows = server::Entity::find()
            .filter(server::Column::OwnerType.eq("user"))
            .filter(server::Column::OwnerId.eq(owner.as_uuid()))
            .order_by_asc(server::Column::Name)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        rows.into_iter().map(to_domain).collect()
    }

    async fn list_by_organization(
        &self,
        organization: OrganizationId,
    ) -> Result<Vec<Server>, DomainError> {
        let rows = server::Entity::find()
            .filter(server::Column::OwnerType.eq("organization"))
            .filter(server::Column::OwnerId.eq(organization.as_uuid()))
            .order_by_asc(server::Column::Name)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        rows.into_iter().map(to_domain).collect()
    }

    async fn list(&self) -> Result<Vec<Server>, DomainError> {
        let rows = server::Entity::find()
            .order_by_asc(server::Column::Name)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        rows.into_iter().map(to_domain).collect()
    }

    async fn create_allocation(&self, allocation: &Allocation) -> Result<(), DomainError> {
        allocation::ActiveModel {
            id: Set(allocation.id().as_uuid()),
            node_id: Set(allocation.node_id().as_uuid()),
            ip: Set(allocation.ip().to_string()),
            port: Set(i32::from(allocation.port())),
            server_id: Set(allocation.server_id().map(|id| id.as_uuid())),
            alias: Set(allocation.alias().map(str::to_owned)),
            notes: Set(allocation.notes().to_owned()),
            primary: Set(allocation.is_primary()),
            locked: Set(allocation.is_locked()),
            show_port: Set(allocation.show_port()),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn find_allocation(&self, id: AllocationId) -> Result<Option<Allocation>, DomainError> {
        let row = allocation::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        row.map(to_allocation).transpose()
    }

    async fn bind_allocation(
        &self,
        id: AllocationId,
        server_id: ServerId,
    ) -> Result<(), DomainError> {
        // The read and the write share one transaction, so a concurrent bind
        // cannot slip between them and hand the same port to two servers.
        let transaction = self
            .connection
            .begin()
            .await
            .map_err(crate::error::from_db_err)?;

        let outcome = bind_in(&transaction, id, server_id).await;

        match outcome {
            Ok(()) => transaction
                .commit()
                .await
                .map_err(crate::error::from_db_err),
            Err(error) => {
                let _ = transaction.rollback().await;
                Err(error)
            }
        }
    }

    async fn release_allocation(&self, id: AllocationId) -> Result<(), DomainError> {
        let existing = allocation::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("allocation"))?;
        let mut active: allocation::ActiveModel = existing.into();
        active.server_id = Set(None);
        active.alias = Set(None);
        active.notes = Set(String::new());
        active.primary = Set(false);
        active.locked = Set(false);
        active.show_port = Set(true);
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn update_allocation(&self, allocation: &Allocation) -> Result<(), DomainError> {
        let existing = allocation::Entity::find_by_id(allocation.id().as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("allocation"))?;
        let mut active: allocation::ActiveModel = existing.into();
        active.server_id = Set(allocation.server_id().map(|id| id.as_uuid()));
        active.alias = Set(allocation.alias().map(str::to_owned));
        active.notes = Set(allocation.notes().to_owned());
        active.primary = Set(allocation.is_primary());
        active.locked = Set(allocation.is_locked());
        active.show_port = Set(allocation.show_port());
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn delete_allocation(&self, id: AllocationId) -> Result<(), DomainError> {
        let affected = allocation::Entity::delete_by_id(id.as_uuid())
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        if affected.rows_affected == 0 {
            return Err(DomainError::not_found("allocation"));
        }
        Ok(())
    }

    async fn list_allocations(&self, node: NodeId) -> Result<Vec<Allocation>, DomainError> {
        let rows = allocation::Entity::find()
            .filter(allocation::Column::NodeId.eq(node.as_uuid()))
            .order_by_asc(allocation::Column::Port)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        rows.into_iter().map(to_allocation).collect()
    }

    async fn record_power_action(&self, record: &PowerActionRecord) -> Result<(), DomainError> {
        power_action::ActiveModel {
            server_id: Set(record.server_id().as_uuid()),
            requested_by: Set(record.requested_by().as_uuid()),
            action: Set(record.action().as_str().to_owned()),
            status: Set(status_str(record.status()).to_owned()),
            error: Set(record.error().map(str::to_owned)),
            ..Default::default()
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn complete_power_action(
        &self,
        server_id: ServerId,
        action: PowerAction,
        outcome: &PowerActionRecord,
    ) -> Result<bool, DomainError> {
        let pending = power_action::Entity::find()
            .filter(power_action::Column::ServerId.eq(server_id.as_uuid()))
            .filter(power_action::Column::Action.eq(action.as_str()))
            .filter(power_action::Column::Status.eq(status_str(PowerActionStatus::Requested)))
            .order_by_desc(power_action::Column::Id)
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        let Some(row) = pending else {
            return Ok(false);
        };

        let mut active: power_action::ActiveModel = row.into();
        active.status = Set(status_str(outcome.status()).to_owned());
        active.error = Set(outcome.error().map(str::to_owned));
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(true)
    }

    async fn list_power_actions(
        &self,
        server_id: ServerId,
    ) -> Result<Vec<PowerActionRecord>, DomainError> {
        let rows = power_action::Entity::find()
            .filter(power_action::Column::ServerId.eq(server_id.as_uuid()))
            .order_by_asc(power_action::Column::Id)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        rows.into_iter().map(to_power_action).collect()
    }

    async fn lock_placement(&self, node: NodeId) -> Result<Box<dyn PlacementLock>, DomainError> {
        let transaction = self
            .connection
            .begin()
            .await
            .map_err(crate::error::from_db_err)?;
        let key = placement_lock_key(node);
        transaction
            .execute_unprepared(&format!("SELECT pg_advisory_xact_lock({key})"))
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(Box::new(PgPlacementLock {
            transaction: Some(transaction),
        }))
    }
}

/// A held node placement lock backed by a transaction-scoped advisory lock.
struct PgPlacementLock {
    transaction: Option<DatabaseTransaction>,
}

#[async_trait]
impl PlacementLock for PgPlacementLock {
    async fn release(mut self: Box<Self>) -> Result<(), DomainError> {
        if let Some(transaction) = self.transaction.take() {
            transaction
                .rollback()
                .await
                .map_err(crate::error::from_db_err)?;
        }
        Ok(())
    }
}

/// A stable advisory lock key for one node.
fn placement_lock_key(node: NodeId) -> i64 {
    let bytes = node.as_uuid();
    let bytes = bytes.as_bytes();
    i64::from_be_bytes([
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ])
}

/// Release the server's allocations with their attributes reset, then remove
/// the server row, inside one transaction.
async fn delete_in(transaction: &DatabaseTransaction, id: ServerId) -> Result<(), DomainError> {
    let bound = allocation::Entity::find()
        .filter(allocation::Column::ServerId.eq(id.as_uuid()))
        .all(transaction)
        .await
        .map_err(crate::error::from_db_err)?;
    for row in bound {
        let mut active: allocation::ActiveModel = row.into();
        active.server_id = Set(None);
        active.alias = Set(None);
        active.notes = Set(String::new());
        active.primary = Set(false);
        active.locked = Set(false);
        active.show_port = Set(true);
        active
            .update(transaction)
            .await
            .map_err(crate::error::from_db_err)?;
    }

    server::Entity::delete_by_id(id.as_uuid())
        .exec(transaction)
        .await
        .map_err(crate::error::from_db_err)?;
    Ok(())
}
/// Bind inside an open transaction, reading the current holder first.
async fn bind_in(
    transaction: &DatabaseTransaction,
    id: AllocationId,
    server_id: ServerId,
) -> Result<(), DomainError> {
    let existing = allocation::Entity::find_by_id(id.as_uuid())
        .one(transaction)
        .await
        .map_err(crate::error::from_db_err)?
        .ok_or_else(|| DomainError::not_found("allocation"))?;

    let mut current = to_allocation(existing)?;
    current.bind(server_id)?;

    let mut active: allocation::ActiveModel = current_row(id, transaction).await?;
    active.server_id = Set(Some(server_id.as_uuid()));
    active
        .update(transaction)
        .await
        .map_err(crate::error::from_db_err)?;

    Ok(())
}

/// Re-read the row so the update carries every column.
async fn current_row(
    id: AllocationId,
    transaction: &DatabaseTransaction,
) -> Result<allocation::ActiveModel, DomainError> {
    let row = allocation::Entity::find_by_id(id.as_uuid())
        .one(transaction)
        .await
        .map_err(crate::error::from_db_err)?
        .ok_or_else(|| DomainError::not_found("allocation"))?;

    Ok(row.into())
}

/// Map a server row onto the domain entity.
#[expect(
    clippy::too_many_lines,
    reason = "the row-to-entity mapping restores every server column in one place"
)]
fn to_domain(row: server::Model) -> Result<Server, DomainError> {
    let cores = u32::try_from(row.cores)
        .map_err(|_| DomainError::validation("cores", "negative in storage"))?;
    let memory_mb = u64::try_from(row.memory_mb)
        .map_err(|_| DomainError::validation("memory_mb", "negative in storage"))?;
    let disk_gb = u64::try_from(row.disk_gb)
        .map_err(|_| DomainError::validation("disk_gb", "negative in storage"))?;

    let spec = ServerSpec::builder()
        .cores(cores)
        .memory_mb(memory_mb)
        .disk_gb(disk_gb)
        .image(row.image)
        .build()?;

    let owner = owner_from_columns(&row.owner_type, row.owner_id)?;
    let mut server = Server::new(
        ServerId::from_uuid(row.id),
        owner,
        NodeId::from_uuid(row.node_id),
        row.name,
        row.kind.parse::<ServerKind>()?,
        spec,
    )?;

    server.set_provider_id(row.provider_id);
    server.set_extras(from_json(&row.extras));
    server.set_notes(row.notes);
    server.set_tags(from_string_json(&row.tags)).ok();
    server.set_template_id(row.template_id);
    server.set_iso_id(row.iso_id);
    server.set_description(row.description);
    server.set_short_id(row.short_id);
    server.set_external_id(row.external_id);
    server.set_icon(row.icon);
    server.set_skip_install_scripts(row.skip_install_scripts);
    if let Some(at) = row.install_time {
        server.set_installed(row.installed, from_db(at));
    } else if !row.installed {
        server.set_installed(false, jiff::Timestamp::UNIX_EPOCH);
    }
    server.set_docker_labels(serde_json::from_value(row.docker_labels).unwrap_or_default());
    if let Some(hostname) = row.hostname {
        server.set_hostname(hostname)?;
    }
    if row.locked {
        server.lock();
    }
    server.restore_rescue(row.rescue_enabled, row.rescue_password)?;
    if row.suspended {
        let _ = server.suspend();
    }
    let limit = u64::try_from(row.bandwidth_limit_gb)
        .map_err(|_| DomainError::validation("bandwidth_limit_gb", "negative in storage"))?;
    server.set_bandwidth_limit(domain_servers::BandwidthLimitGb::from_gb(limit)?);
    let used = u64::try_from(row.bandwidth_used_bytes)
        .map_err(|_| DomainError::validation("bandwidth_used_bytes", "negative in storage"))?;
    server.restore_bandwidth_usage(domain_servers::BandwidthUsage::new(
        used,
        row.bandwidth_suspended,
    ));
    server.set_speed_caps(from_speed_caps(&row.speed_caps)?);
    server.set_plan_id(row.plan_id);
    server.set_reinstall_limit(
        u32::try_from(row.reinstall_limit)
            .map_err(|_| DomainError::validation("reinstall_limit", "negative in storage"))?,
    );
    server.restore_reinstall_count(
        u32::try_from(row.reinstall_count)
            .map_err(|_| DomainError::validation("reinstall_count", "negative in storage"))?,
    );
    let io_weight = u16::try_from(row.io_weight)
        .map_err(|_| DomainError::validation("io_weight", "out of range in storage"))?;
    let cpu_percent = u32::try_from(row.cpu_percent)
        .map_err(|_| DomainError::validation("cpu_percent", "out of range in storage"))?;
    server.set_resource_limits(domain_servers::ResourceLimits::new(
        row.swap_mb,
        io_weight,
        cpu_percent,
        row.cpu_threads,
        row.oom_killer,
    )?);
    let databases = u32::try_from(row.database_limit)
        .map_err(|_| DomainError::validation("database_limit", "negative in storage"))?;
    let allocations = u32::try_from(row.allocation_limit)
        .map_err(|_| DomainError::validation("allocation_limit", "negative in storage"))?;
    let backups = u32::try_from(row.backup_limit)
        .map_err(|_| DomainError::validation("backup_limit", "negative in storage"))?;
    server.set_feature_limits(domain_servers::FeatureLimits::new(
        databases,
        allocations,
        backups,
    ));
    server.set_advanced(from_advanced(&row.advanced)?);
    server.restore_self_shutdown(from_self_shutdown(row.self_shutdown.as_ref())?);
    let previous = row
        .previous_status
        .map(|status| status.parse::<ServerStatus>())
        .transpose()?;
    server.restore_state(
        row.status.parse::<ServerStatus>()?,
        row.error_reason,
        previous,
        row.pending_node.map(NodeId::from_uuid),
    )?;
    server.restore_vnc(row.vnc_keymap, row.vnc_password_ciphertext);
    server.set_egg_id(row.egg_id.map(EggId::from_uuid));
    server.set_startup(row.startup);
    server.set_egg_variables(from_json(&row.egg_variables));
    let observed = row
        .observed_instance
        .map(from_observed_instance)
        .transpose()?;
    let drift = row.drift.map(from_drift).transpose()?;
    server.restore_observed(observed, drift);
    Ok(server)
}

/// Encode the tag set as a json array.
fn tags_to_json(server: &Server) -> serde_json::Value {
    serde_json::to_value(server.tags()).unwrap_or_else(|_| serde_json::Value::Array(Vec::new()))
}

/// Decode a json array of strings.
fn from_string_json(value: &serde_json::Value) -> Vec<String> {
    serde_json::from_value(value.clone()).unwrap_or_default()
}

/// Encode the speed caps as json.
fn speed_caps_to_json(server: &Server) -> serde_json::Value {
    serde_json::to_value(server.speed_caps()).unwrap_or_else(|_| serde_json::json!({}))
}

/// Decode the speed caps, defaulting to no caps when the column is empty.
fn from_speed_caps(value: &serde_json::Value) -> Result<domain_servers::SpeedCaps, DomainError> {
    if value.as_object().is_some_and(serde_json::Map::is_empty) {
        return Ok(domain_servers::SpeedCaps::none());
    }
    serde_json::from_value(value.clone())
        .map_err(|error| DomainError::validation("speed_caps", error.to_string()))
}

/// Encode the observed instance record as json, or null when absent.
fn observed_instance_to_json(server: &Server) -> Result<Option<serde_json::Value>, DomainError> {
    server
        .observed_instance()
        .map(serde_json::to_value)
        .transpose()
        .map_err(|error| DomainError::validation("observed_instance", error.to_string()))
}

/// Encode the drift record as json, or null when absent.
fn drift_to_json(server: &Server) -> Result<Option<serde_json::Value>, DomainError> {
    server
        .drift()
        .map(serde_json::to_value)
        .transpose()
        .map_err(|error| DomainError::validation("drift", error.to_string()))
}

/// Decode a stored observed instance record.
fn from_observed_instance(value: serde_json::Value) -> Result<ObservedInstanceState, DomainError> {
    serde_json::from_value(value)
        .map_err(|error| DomainError::validation("observed_instance", error.to_string()))
}

/// Decode a stored drift record.
fn from_drift(value: serde_json::Value) -> Result<DriftRecord, DomainError> {
    serde_json::from_value(value)
        .map_err(|error| DomainError::validation("drift", error.to_string()))
}

/// Encode the advanced configuration as json.
fn advanced_to_json(server: &Server) -> serde_json::Value {
    serde_json::to_value(server.advanced()).unwrap_or_else(|_| serde_json::json!({}))
}

/// Decode the advanced configuration, defaulting when the column is empty.
fn from_advanced(value: &serde_json::Value) -> Result<domain_servers::AdvancedConfig, DomainError> {
    if value.as_object().is_some_and(serde_json::Map::is_empty) {
        return Ok(domain_servers::AdvancedConfig::default());
    }
    serde_json::from_value(value.clone())
        .map_err(|error| DomainError::validation("advanced", error.to_string()))
}

/// Encode the self-shutdown time as json, or null when unset.
fn self_shutdown_to_json(server: &Server) -> Option<serde_json::Value> {
    server
        .self_shutdown()
        .and_then(|at| serde_json::to_value(at).ok())
}

/// Decode the self-shutdown time from json.
fn from_self_shutdown(
    value: Option<&serde_json::Value>,
) -> Result<Option<domain_servers::SelfShutdown>, DomainError> {
    match value {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(json) => serde_json::from_value(json.clone())
            .map(Some)
            .map_err(|error| DomainError::validation("self_shutdown", error.to_string())),
    }
}

/// Map an allocation row onto the domain entity.
///
/// `row` is consumed because the caller owns the fetched row and its fields move
/// into the domain value.
fn to_allocation(row: allocation::Model) -> Result<Allocation, DomainError> {
    let port = u16::try_from(row.port)
        .map_err(|_| DomainError::validation("port", "outside 1..=65535"))?;
    let ip = row
        .ip
        .parse()
        .map_err(|_| DomainError::validation("ip", "not an address"))?;

    let mut allocation = Allocation::new(
        AllocationId::from_uuid(row.id),
        NodeId::from_uuid(row.node_id),
        ip,
        port,
    );
    allocation.restore_attributes(row.notes, row.primary, row.locked, row.show_port);
    allocation.set_alias(row.alias);

    if let Some(server_id) = row.server_id {
        let _ = allocation.bind(ServerId::from_uuid(server_id));
    }

    Ok(allocation)
}

/// Map a power-action row onto the domain record.
fn to_power_action(row: power_action::Model) -> Result<PowerActionRecord, DomainError> {
    let server_id = ServerId::from_uuid(row.server_id);
    let requested_by = UserId::from_uuid(row.requested_by);
    let action = match row.action.as_str() {
        "start" => PowerAction::Start,
        "stop" => PowerAction::Stop,
        "restart" => PowerAction::Restart,
        "kill" => PowerAction::Kill,
        other => {
            return Err(DomainError::validation(
                "action",
                format!("unknown power action `{other}`"),
            ));
        }
    };

    let mut record = PowerActionRecord::requested(server_id, requested_by, action);

    match row.status.as_str() {
        "requested" => {}
        "completed" => record.complete(),
        "failed" => record.fail(row.error.unwrap_or_else(|| "unknown".to_owned())),
        other => {
            return Err(DomainError::validation(
                "status",
                format!("unknown power action status `{other}`"),
            ));
        }
    }

    Ok(record)
}

fn status_str(status: PowerActionStatus) -> &'static str {
    match status {
        PowerActionStatus::Requested => "requested",
        PowerActionStatus::Completed => "completed",
        PowerActionStatus::Failed => "failed",
    }
}

/// Encode an owner as the `owner_type` and `owner_id` columns store it.
fn owner_columns(owner: ServerOwner) -> (String, uuid::Uuid) {
    match owner {
        ServerOwner::User(id) => ("user".to_owned(), id.as_uuid()),
        ServerOwner::Organization(id) => ("organization".to_owned(), id.as_uuid()),
    }
}

/// Decode the owner columns, rejecting an unknown owner kind.
fn owner_from_columns(kind: &str, id: uuid::Uuid) -> Result<ServerOwner, DomainError> {
    match kind {
        "user" => Ok(ServerOwner::User(UserId::from_uuid(id))),
        "organization" => Ok(ServerOwner::Organization(OrganizationId::from_uuid(id))),
        other => Err(DomainError::validation(
            "owner_type",
            format!("unknown owner type `{other}`"),
        )),
    }
}

/// Encode the extras as the jsonb column stores them.
fn to_json(extras: &std::collections::BTreeMap<String, String>) -> serde_json::Value {
    serde_json::to_value(extras)
        .unwrap_or_else(|_| serde_json::Value::Object(serde_json::Map::default()))
}

/// Decode the extras, treating a malformed column as empty.
fn from_json(value: &serde_json::Value) -> std::collections::BTreeMap<String, String> {
    serde_json::from_value(value.clone()).unwrap_or_default()
}
