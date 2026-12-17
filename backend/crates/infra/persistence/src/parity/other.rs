//! `Pg` adapters for the firewall, backup, operations, and platform ports.

use async_trait::async_trait;
use db_entities::parity::{
    acl as row_acl, api_credential as row_api_credential, backup_plan as row_backup_plan,
    backup_server as row_backup_server, baremetal_server as row_baremetal_server,
    datacenter as row_datacenter, dns_plan as row_dns_plan, email_template as row_email_template,
    firewall_plan as row_firewall_plan, import_source as row_import_source,
    load_balancer as row_load_balancer, node_group as row_node_group, notice as row_notice,
    passthrough_device as row_passthrough_device, recipe as row_recipe,
    server_group as row_server_group, user_plan as row_user_plan,
};
use domain_backups::{
    Backup, BackupId, BackupPlan, BackupPlanId, BackupPlanRepository, BackupRepository,
    BackupServer, BackupServerId, BackupServerRepository, PanelDatabaseBackup,
};
use domain_firewall::{
    FirewallPlan, FirewallPlanId, FirewallPlanRepository, NodeFirewall, ServerFirewall,
    ServerFirewallRepository,
};
use domain_operations::{
    Alert, AlertId, AuditLogEntry, AuditLogFilter, AuditLogRepository, MonitoringRepository,
    MonitoringSample, Task, TaskFilter, TaskId, TaskRepository, TaskStatus, TaskSubject,
};
use domain_platform::{
    AclId, AclRepository, AdminAcl, ApiCredential, ApiCredentialId, ApiCredentialRepository,
    BaremetalId, BaremetalRepository, BaremetalServer, Datacenter, DatacenterId,
    DatacenterRepository, DnsPlan, DnsPlanId, DnsPlanRepository, EmailTemplate, EmailTemplateId,
    EmailTemplateRepository, HighAvailability, HighAvailabilityRepository, HookRegistration,
    HookRepository, ImportSource, ImportSourceId, ImportSourceRepository, LoadBalancer,
    LoadBalancerId, LoadBalancerRepository, NodeGroup, NodeGroupId, NodeGroupRepository, Notice,
    NoticeId, NoticeRepository, PassthroughDevice, PassthroughDeviceId,
    PassthroughDeviceRepository, Recipe, RecipeId, RecipeRepository, ServerGroup, ServerGroupId,
    ServerGroupRepository, UserPlan, UserPlanId, UserPlanRepository, VpsPlan, VpsPlanId,
    VpsPlanRepository,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId};
use sea_orm::{ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, Set};

use crate::aggregate::{decode, encode, pg_crud_repository};

use domain_servers::{ConsoleSession, ConsoleSessionRepository};

pg_crud_repository!(
    /// `firewall_plans` behind `FirewallPlanRepository`.
    PgFirewallPlanRepository,
    FirewallPlanRepository,
    FirewallPlan,
    row_firewall_plan,
    FirewallPlanId,
    "firewall plan"
);

pg_crud_repository!(
    /// `backup_servers` behind `BackupServerRepository`.
    PgBackupServerRepository,
    BackupServerRepository,
    BackupServer,
    row_backup_server,
    BackupServerId,
    "backup server"
);

pg_crud_repository!(
    /// `backup_plans` behind `BackupPlanRepository`.
    PgBackupPlanRepository,
    BackupPlanRepository,
    BackupPlan,
    row_backup_plan,
    BackupPlanId,
    "backup plan"
);

/// `vps_plans` behind `VpsPlanRepository`.
#[derive(Debug, Clone)]
pub struct PgVpsPlanRepository {
    connection: DatabaseConnection,
}

impl PgVpsPlanRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl VpsPlanRepository for PgVpsPlanRepository {
    async fn create(&self, plan: &VpsPlan) -> Result<(), DomainError> {
        db_entities::parity::vps_plan::ActiveModel {
            id: Set(plan.id().as_uuid()),
            name: Set(plan.name().to_owned()),
            payload: Set(encode(plan)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn find_by_id(&self, id: VpsPlanId) -> Result<Option<VpsPlan>, DomainError> {
        let row = db_entities::parity::vps_plan::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn update(&self, plan: &VpsPlan) -> Result<(), DomainError> {
        let existing = db_entities::parity::vps_plan::Entity::find_by_id(plan.id().as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("vps plan"))?;
        let mut active: db_entities::parity::vps_plan::ActiveModel = existing.into();
        active.name = Set(plan.name().to_owned());
        active.payload = Set(encode(plan)?);
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn delete(&self, id: VpsPlanId) -> Result<(), DomainError> {
        db_entities::parity::vps_plan::Entity::delete_by_id(id.as_uuid())
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn list(&self) -> Result<Vec<VpsPlan>, DomainError> {
        let rows = db_entities::parity::vps_plan::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }
}

pg_crud_repository!(
    /// `user_plans` behind `UserPlanRepository`.
    PgUserPlanRepository,
    UserPlanRepository,
    UserPlan,
    row_user_plan,
    UserPlanId,
    "user plan"
);

pg_crud_repository!(
    /// `dns_plans` behind `DnsPlanRepository`.
    PgDnsPlanRepository,
    DnsPlanRepository,
    DnsPlan,
    row_dns_plan,
    DnsPlanId,
    "dns plan"
);

pg_crud_repository!(
    /// `acls` behind `AclRepository`.
    PgAclRepository,
    AclRepository,
    AdminAcl,
    row_acl,
    AclId,
    "acl"
);

pg_crud_repository!(
    /// `api_credentials` behind `ApiCredentialRepository`.
    PgApiCredentialRepository,
    ApiCredentialRepository,
    ApiCredential,
    row_api_credential,
    ApiCredentialId,
    "api credential"
);

pg_crud_repository!(
    /// `node_groups` behind `NodeGroupRepository`.
    PgNodeGroupRepository,
    NodeGroupRepository,
    NodeGroup,
    row_node_group,
    NodeGroupId,
    "node group"
);

pg_crud_repository!(
    /// `server_groups` behind `ServerGroupRepository`.
    PgServerGroupRepository,
    ServerGroupRepository,
    ServerGroup,
    row_server_group,
    ServerGroupId,
    "server group"
);

pg_crud_repository!(
    /// `import_sources` behind `ImportSourceRepository`.
    PgImportSourceRepository,
    ImportSourceRepository,
    ImportSource,
    row_import_source,
    ImportSourceId,
    "import source"
);

pg_crud_repository!(
    /// `datacenters` behind `DatacenterRepository`.
    PgDatacenterRepository,
    DatacenterRepository,
    Datacenter,
    row_datacenter,
    DatacenterId,
    "datacenter"
);

pg_crud_repository!(
    /// `baremetal_servers` behind `BaremetalRepository`.
    PgBaremetalRepository,
    BaremetalRepository,
    BaremetalServer,
    row_baremetal_server,
    BaremetalId,
    "baremetal server"
);

pg_crud_repository!(
    /// `load_balancers` behind `LoadBalancerRepository`.
    PgLoadBalancerRepository,
    LoadBalancerRepository,
    LoadBalancer,
    row_load_balancer,
    LoadBalancerId,
    "load balancer"
);

pg_crud_repository!(
    /// `passthrough_devices` behind `PassthroughDeviceRepository`.
    PgPassthroughDeviceRepository,
    PassthroughDeviceRepository,
    PassthroughDevice,
    row_passthrough_device,
    PassthroughDeviceId,
    "passthrough device"
);

pg_crud_repository!(
    /// `notices` behind `NoticeRepository`.
    PgNoticeRepository,
    NoticeRepository,
    Notice,
    row_notice,
    NoticeId,
    "notice"
);

pg_crud_repository!(
    /// `email_templates` behind `EmailTemplateRepository`.
    PgEmailTemplateRepository,
    EmailTemplateRepository,
    EmailTemplate,
    row_email_template,
    EmailTemplateId,
    "email template"
);

pg_crud_repository!(
    /// `recipes` behind `RecipeRepository`.
    PgRecipeRepository,
    RecipeRepository,
    Recipe,
    row_recipe,
    RecipeId,
    "recipe"
);

/// `server_firewalls` and `node_firewalls` behind `ServerFirewallRepository`.
#[derive(Debug, Clone)]
pub struct PgServerFirewallRepository {
    connection: DatabaseConnection,
}

impl PgServerFirewallRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl ServerFirewallRepository for PgServerFirewallRepository {
    async fn save_server_firewall(&self, firewall: &ServerFirewall) -> Result<(), DomainError> {
        let existing = db_entities::parity::server_firewall::Entity::find_by_id(
            firewall.server_id().as_uuid(),
        )
        .one(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        match existing {
            Some(row) => {
                let mut active: db_entities::parity::server_firewall::ActiveModel = row.into();
                active.payload = Set(encode(firewall)?);
                active
                    .update(&self.connection)
                    .await
                    .map_err(crate::error::from_db_err)?;
            }
            None => {
                db_entities::parity::server_firewall::ActiveModel {
                    id: Set(firewall.server_id().as_uuid()),
                    payload: Set(encode(firewall)?),
                }
                .insert(&self.connection)
                .await
                .map_err(crate::error::from_db_err)?;
            }
        }
        Ok(())
    }

    async fn find_server_firewall(
        &self,
        server_id: ServerId,
    ) -> Result<Option<ServerFirewall>, DomainError> {
        let row = db_entities::parity::server_firewall::Entity::find_by_id(server_id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn save_node_firewall(&self, firewall: &NodeFirewall) -> Result<(), DomainError> {
        let existing =
            db_entities::parity::node_firewall::Entity::find_by_id(firewall.node_id().as_uuid())
                .one(&self.connection)
                .await
                .map_err(crate::error::from_db_err)?;
        match existing {
            Some(row) => {
                let mut active: db_entities::parity::node_firewall::ActiveModel = row.into();
                active.payload = Set(encode(firewall)?);
                active
                    .update(&self.connection)
                    .await
                    .map_err(crate::error::from_db_err)?;
            }
            None => {
                db_entities::parity::node_firewall::ActiveModel {
                    id: Set(firewall.node_id().as_uuid()),
                    payload: Set(encode(firewall)?),
                }
                .insert(&self.connection)
                .await
                .map_err(crate::error::from_db_err)?;
            }
        }
        Ok(())
    }

    async fn find_node_firewall(
        &self,
        node_id: NodeId,
    ) -> Result<Option<NodeFirewall>, DomainError> {
        let row = db_entities::parity::node_firewall::Entity::find_by_id(node_id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }
}

/// `backups` and `panel_database_backups` behind `BackupRepository`.
#[derive(Debug, Clone)]
pub struct PgBackupRepository {
    connection: DatabaseConnection,
}

impl PgBackupRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl BackupRepository for PgBackupRepository {
    async fn create(&self, backup: &Backup) -> Result<(), DomainError> {
        db_entities::parity::backup::ActiveModel {
            id: Set(backup.id().as_uuid()),
            server_id: Set(backup.server_id().as_uuid()),
            payload: Set(encode(backup)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn find_by_id(&self, id: BackupId) -> Result<Option<Backup>, DomainError> {
        let row = db_entities::parity::backup::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn update(&self, backup: &Backup) -> Result<(), DomainError> {
        let existing = db_entities::parity::backup::Entity::find_by_id(backup.id().as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("backup"))?;
        let mut active: db_entities::parity::backup::ActiveModel = existing.into();
        active.payload = Set(encode(backup)?);
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn delete(&self, id: BackupId) -> Result<(), DomainError> {
        db_entities::parity::backup::Entity::delete_by_id(id.as_uuid())
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn list_by_server(&self, server_id: ServerId) -> Result<Vec<Backup>, DomainError> {
        let rows = db_entities::parity::backup::Entity::find()
            .filter(db_entities::parity::backup::Column::ServerId.eq(server_id.as_uuid()))
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        let mut backups: Vec<Backup> = rows
            .into_iter()
            .map(|row| decode(&row.payload))
            .collect::<Result<_, _>>()?;
        backups.sort_by_key(Backup::created_at);
        Ok(backups)
    }

    async fn list_all(&self) -> Result<Vec<Backup>, DomainError> {
        let rows = db_entities::parity::backup::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        let mut backups: Vec<Backup> = rows
            .into_iter()
            .map(|row| decode(&row.payload))
            .collect::<Result<_, _>>()?;
        backups.sort_by_key(Backup::created_at);
        Ok(backups)
    }

    async fn record_panel_backup(&self, backup: &PanelDatabaseBackup) -> Result<(), DomainError> {
        db_entities::parity::panel_database_backup::ActiveModel {
            id: Set(uuid::Uuid::now_v7()),
            payload: Set(encode(backup)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn list_panel_backups(&self) -> Result<Vec<PanelDatabaseBackup>, DomainError> {
        let rows = db_entities::parity::panel_database_backup::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }
}

/// `tasks` behind `TaskRepository`.
#[derive(Debug, Clone)]
pub struct PgTaskRepository {
    connection: DatabaseConnection,
}

impl PgTaskRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl TaskRepository for PgTaskRepository {
    async fn create(&self, task: &Task) -> Result<(), DomainError> {
        db_entities::parity::task::ActiveModel {
            id: Set(task.id().as_uuid()),
            actor: Set(task.actor().map(|actor| actor.as_uuid())),
            status: Set(task.status().as_str().to_owned()),
            payload: Set(encode(task)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn find_by_id(&self, id: TaskId) -> Result<Option<Task>, DomainError> {
        let row = db_entities::parity::task::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn update(&self, task: &Task) -> Result<(), DomainError> {
        let existing = db_entities::parity::task::Entity::find_by_id(task.id().as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("task"))?;
        let mut active: db_entities::parity::task::ActiveModel = existing.into();
        active.actor = Set(task.actor().map(|actor| actor.as_uuid()));
        active.status = Set(task.status().as_str().to_owned());
        active.payload = Set(encode(task)?);
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn list(&self, filter: &TaskFilter) -> Result<Vec<Task>, DomainError> {
        let rows = db_entities::parity::task::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        let mut tasks: Vec<Task> = rows
            .into_iter()
            .map(|row| decode(&row.payload))
            .collect::<Result<_, _>>()?;
        tasks.retain(|task| filter.matches(task));
        tasks.sort_by_key(Task::created_at);
        Ok(tasks)
    }

    async fn next_queued_for(&self, subject: TaskSubject) -> Result<Option<Task>, DomainError> {
        let rows = db_entities::parity::task::Entity::find()
            .filter(db_entities::parity::task::Column::Status.eq(TaskStatus::Queued.as_str()))
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        let mut queued: Vec<Task> = rows
            .into_iter()
            .map(|row| decode(&row.payload))
            .collect::<Result<_, _>>()?;
        queued.retain(|task| task.subject() == subject && task.status() == TaskStatus::Queued);
        queued.sort_by_key(Task::created_at);
        Ok(queued.into_iter().next())
    }
}

/// `audit_logs` behind `AuditLogRepository`.
#[derive(Debug, Clone)]
pub struct PgAuditLogRepository {
    connection: DatabaseConnection,
}

impl PgAuditLogRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl AuditLogRepository for PgAuditLogRepository {
    async fn append(&self, entry: &AuditLogEntry) -> Result<(), DomainError> {
        db_entities::parity::audit_log::ActiveModel {
            id: Set(entry.id().as_uuid()),
            kind: Set(entry.kind().as_str().to_owned()),
            actor: Set(entry.actor().map(|actor| actor.as_uuid())),
            at: Set(to_db_timestamp(entry.at())),
            payload: Set(encode(entry)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn list(&self, filter: &AuditLogFilter) -> Result<Vec<AuditLogEntry>, DomainError> {
        let rows = db_entities::parity::audit_log::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        let mut entries: Vec<AuditLogEntry> = rows
            .into_iter()
            .map(|row| decode(&row.payload))
            .collect::<Result<_, _>>()?;
        entries.retain(|entry| filter.matches(entry));
        entries.sort_by_key(AuditLogEntry::at);
        Ok(entries)
    }

    async fn prune_before(&self, cutoff: jiff::Timestamp) -> Result<u64, DomainError> {
        let deleted = db_entities::parity::audit_log::Entity::delete_many()
            .filter(db_entities::parity::audit_log::Column::At.lt(to_db_timestamp(cutoff)))
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(deleted.rows_affected)
    }
}

/// `monitoring_samples` and `alerts` behind `MonitoringRepository`.
#[derive(Debug, Clone)]
pub struct PgMonitoringRepository {
    connection: DatabaseConnection,
}

impl PgMonitoringRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl MonitoringRepository for PgMonitoringRepository {
    async fn append_sample(&self, sample: &MonitoringSample) -> Result<(), DomainError> {
        db_entities::parity::monitoring_sample::ActiveModel {
            id: Set(sample.id().as_uuid()),
            node_id: Set(sample.node_id().map(|id| id.as_uuid())),
            server_id: Set(sample.server_id().map(|id| id.as_uuid())),
            metric: Set(sample.metric().to_owned()),
            payload: Set(encode(sample)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn list_node_samples(
        &self,
        node_id: NodeId,
        metric: &str,
        from: jiff::Timestamp,
        to: jiff::Timestamp,
    ) -> Result<Vec<MonitoringSample>, DomainError> {
        let rows = db_entities::parity::monitoring_sample::Entity::find()
            .filter(db_entities::parity::monitoring_sample::Column::NodeId.eq(node_id.as_uuid()))
            .filter(db_entities::parity::monitoring_sample::Column::Metric.eq(metric))
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        let mut samples: Vec<MonitoringSample> = rows
            .into_iter()
            .map(|row| decode(&row.payload))
            .collect::<Result<_, _>>()?;
        samples.retain(|sample| sample.at() >= from && sample.at() <= to);
        samples.sort_by_key(MonitoringSample::at);
        Ok(samples)
    }

    async fn list_server_samples(
        &self,
        server_id: ServerId,
        metric: &str,
        from: jiff::Timestamp,
        to: jiff::Timestamp,
    ) -> Result<Vec<MonitoringSample>, DomainError> {
        let rows = db_entities::parity::monitoring_sample::Entity::find()
            .filter(
                db_entities::parity::monitoring_sample::Column::ServerId.eq(server_id.as_uuid()),
            )
            .filter(db_entities::parity::monitoring_sample::Column::Metric.eq(metric))
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        let mut samples: Vec<MonitoringSample> = rows
            .into_iter()
            .map(|row| decode(&row.payload))
            .collect::<Result<_, _>>()?;
        samples.retain(|sample| sample.at() >= from && sample.at() <= to);
        samples.sort_by_key(MonitoringSample::at);
        Ok(samples)
    }

    async fn save_alert(&self, alert: &Alert) -> Result<(), DomainError> {
        let existing = db_entities::parity::alert::Entity::find_by_id(alert.id().as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        match existing {
            Some(row) => {
                let mut active: db_entities::parity::alert::ActiveModel = row.into();
                active.payload = Set(encode(alert)?);
                active
                    .update(&self.connection)
                    .await
                    .map_err(crate::error::from_db_err)?;
            }
            None => {
                db_entities::parity::alert::ActiveModel {
                    id: Set(alert.id().as_uuid()),
                    payload: Set(encode(alert)?),
                }
                .insert(&self.connection)
                .await
                .map_err(crate::error::from_db_err)?;
            }
        }
        Ok(())
    }

    async fn find_alert(&self, id: AlertId) -> Result<Option<Alert>, DomainError> {
        let row = db_entities::parity::alert::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn list_alerts(&self, since: Option<jiff::Timestamp>) -> Result<Vec<Alert>, DomainError> {
        let rows = db_entities::parity::alert::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        let mut alerts: Vec<Alert> = rows
            .into_iter()
            .map(|row| decode(&row.payload))
            .collect::<Result<_, _>>()?;
        alerts.retain(|alert| since.is_none_or(|cutoff| alert.raised_at() >= cutoff));
        alerts.sort_by_key(Alert::raised_at);
        Ok(alerts)
    }
}

/// `ha_records` behind `HighAvailabilityRepository`.
#[derive(Debug, Clone)]
pub struct PgHighAvailabilityRepository {
    connection: DatabaseConnection,
}

impl PgHighAvailabilityRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl HighAvailabilityRepository for PgHighAvailabilityRepository {
    async fn save(&self, record: &HighAvailability) -> Result<(), DomainError> {
        let existing =
            db_entities::parity::ha_record::Entity::find_by_id(record.server_id().as_uuid())
                .one(&self.connection)
                .await
                .map_err(crate::error::from_db_err)?;
        match existing {
            Some(row) => {
                let mut active: db_entities::parity::ha_record::ActiveModel = row.into();
                active.payload = Set(encode(record)?);
                active
                    .update(&self.connection)
                    .await
                    .map_err(crate::error::from_db_err)?;
            }
            None => {
                db_entities::parity::ha_record::ActiveModel {
                    id: Set(record.server_id().as_uuid()),
                    payload: Set(encode(record)?),
                }
                .insert(&self.connection)
                .await
                .map_err(crate::error::from_db_err)?;
            }
        }
        Ok(())
    }

    async fn find_by_server(
        &self,
        server_id: ServerId,
    ) -> Result<Option<HighAvailability>, DomainError> {
        let row = db_entities::parity::ha_record::Entity::find_by_id(server_id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn list(&self) -> Result<Vec<HighAvailability>, DomainError> {
        let rows = db_entities::parity::ha_record::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }
}

/// `hooks` behind `HookRepository`.
#[derive(Debug, Clone)]
pub struct PgHookRepository {
    connection: DatabaseConnection,
}

impl PgHookRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl HookRepository for PgHookRepository {
    async fn register(&self, registration: &HookRegistration) -> Result<(), DomainError> {
        let rows = db_entities::parity::hook::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        for row in rows {
            let stored: HookRegistration = decode(&row.payload)?;
            if stored.point() == registration.point()
                && stored.extension() == registration.extension()
            {
                let mut active: db_entities::parity::hook::ActiveModel = row.into();
                active.payload = Set(encode(registration)?);
                active
                    .update(&self.connection)
                    .await
                    .map_err(crate::error::from_db_err)?;
                return Ok(());
            }
        }
        db_entities::parity::hook::ActiveModel {
            id: Set(uuid::Uuid::now_v7()),
            payload: Set(encode(registration)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn unregister(
        &self,
        point: domain_platform::HookPoint,
        extension: &str,
    ) -> Result<(), DomainError> {
        let rows = db_entities::parity::hook::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        for row in rows {
            let stored: HookRegistration = decode(&row.payload)?;
            if stored.point() == point && stored.extension() == extension {
                db_entities::parity::hook::Entity::delete_by_id(row.id)
                    .exec(&self.connection)
                    .await
                    .map_err(crate::error::from_db_err)?;
            }
        }
        Ok(())
    }

    async fn list(&self) -> Result<Vec<HookRegistration>, DomainError> {
        let rows = db_entities::parity::hook::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }
}

/// `panel_settings` behind `PanelSettingsRepository`.
#[derive(Debug, Clone)]
pub struct PgPanelSettingsRepository {
    connection: DatabaseConnection,
}

impl PgPanelSettingsRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }

    async fn find_by_key(
        &self,
        key: &str,
    ) -> Result<Option<db_entities::parity::panel_setting::Model>, DomainError> {
        let rows = db_entities::parity::panel_setting::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        for row in rows {
            if row.payload.get("key").and_then(serde_json::Value::as_str) == Some(key) {
                return Ok(Some(row));
            }
        }
        Ok(None)
    }
}

#[async_trait]
impl domain_platform::PanelSettingsRepository for PgPanelSettingsRepository {
    async fn save(&self, setting: &domain_platform::PanelSetting) -> Result<(), DomainError> {
        match self.find_by_key(setting.key()).await? {
            Some(row) => {
                let mut active: db_entities::parity::panel_setting::ActiveModel = row.into();
                active.payload = Set(encode(setting)?);
                active
                    .update(&self.connection)
                    .await
                    .map_err(crate::error::from_db_err)?;
            }
            None => {
                db_entities::parity::panel_setting::ActiveModel {
                    id: Set(uuid::Uuid::now_v7()),
                    payload: Set(encode(setting)?),
                }
                .insert(&self.connection)
                .await
                .map_err(crate::error::from_db_err)?;
            }
        }
        Ok(())
    }

    async fn find(&self, key: &str) -> Result<Option<domain_platform::PanelSetting>, DomainError> {
        self.find_by_key(key)
            .await?
            .map(|row| decode(&row.payload))
            .transpose()
    }

    async fn delete(&self, key: &str) -> Result<(), DomainError> {
        if let Some(row) = self.find_by_key(key).await? {
            db_entities::parity::panel_setting::Entity::delete_by_id(row.id)
                .exec(&self.connection)
                .await
                .map_err(crate::error::from_db_err)?;
        }
        Ok(())
    }

    async fn list(&self) -> Result<Vec<domain_platform::PanelSetting>, DomainError> {
        let rows = db_entities::parity::panel_setting::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }

    async fn load_branding(&self) -> Result<domain_platform::Branding, DomainError> {
        let row = self.find_by_key("branding").await?;
        match row {
            Some(row) => serde_json::from_value(
                row.payload
                    .get("branding")
                    .cloned()
                    .unwrap_or(serde_json::Value::Null),
            )
            .map_err(|error| DomainError::validation("branding", error.to_string())),
            None => Ok(domain_platform::Branding::default()),
        }
    }

    async fn save_branding(&self, branding: &domain_platform::Branding) -> Result<(), DomainError> {
        let row = self.find_by_key("branding").await?;
        let payload = serde_json::json!({ "key": "branding", "branding": branding });
        match row {
            Some(row) => {
                let mut active: db_entities::parity::panel_setting::ActiveModel = row.into();
                active.payload = Set(payload);
                active
                    .update(&self.connection)
                    .await
                    .map_err(crate::error::from_db_err)?;
            }
            None => {
                db_entities::parity::panel_setting::ActiveModel {
                    id: Set(uuid::Uuid::now_v7()),
                    payload: Set(payload),
                }
                .insert(&self.connection)
                .await
                .map_err(crate::error::from_db_err)?;
            }
        }
        Ok(())
    }

    async fn load_email_settings(
        &self,
    ) -> Result<Option<domain_platform::EmailSettings>, DomainError> {
        let row = self.find_by_key("email").await?;
        match row {
            Some(row) => serde_json::from_value(
                row.payload
                    .get("email")
                    .cloned()
                    .unwrap_or(serde_json::Value::Null),
            )
            .map(Some)
            .map_err(|error| DomainError::validation("email", error.to_string())),
            None => Ok(None),
        }
    }

    async fn save_email_settings(
        &self,
        settings: &domain_platform::EmailSettings,
    ) -> Result<(), DomainError> {
        let row = self.find_by_key("email").await?;
        let payload = serde_json::json!({ "key": "email", "email": settings });
        match row {
            Some(row) => {
                let mut active: db_entities::parity::panel_setting::ActiveModel = row.into();
                active.payload = Set(payload);
                active
                    .update(&self.connection)
                    .await
                    .map_err(crate::error::from_db_err)?;
            }
            None => {
                db_entities::parity::panel_setting::ActiveModel {
                    id: Set(uuid::Uuid::now_v7()),
                    payload: Set(payload),
                }
                .insert(&self.connection)
                .await
                .map_err(crate::error::from_db_err)?;
            }
        }
        Ok(())
    }
}

/// Store a `jiff` instant in the column Postgres uses.
fn to_db_timestamp(instant: jiff::Timestamp) -> sea_orm::entity::prelude::DateTimeWithTimeZone {
    let seconds = instant.as_second();
    let nanos = u32::try_from(instant.subsec_nanosecond()).unwrap_or_default();
    sea_orm::entity::prelude::DateTimeUtc::from_timestamp(seconds, nanos)
        .unwrap_or_default()
        .fixed_offset()
}

/// `console_sessions` behind `ConsoleSessionRepository`.
#[derive(Debug, Clone)]
pub struct PgConsoleSessionRepository {
    connection: DatabaseConnection,
}

impl PgConsoleSessionRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl ConsoleSessionRepository for PgConsoleSessionRepository {
    async fn create(&self, session: &ConsoleSession) -> Result<(), DomainError> {
        db_entities::parity::console_session::ActiveModel {
            id: Set(session.id()),
            payload: Set(encode(session)?),
            server_id: Set(session.server_id().as_uuid()),
            started_at: Set(to_db_timestamp(session.started_at())),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn find_by_id(&self, id: uuid::Uuid) -> Result<Option<ConsoleSession>, DomainError> {
        let row = db_entities::parity::console_session::Entity::find_by_id(id)
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn finish(&self, id: uuid::Uuid, at: jiff::Timestamp) -> Result<(), DomainError> {
        let row = db_entities::parity::console_session::Entity::find_by_id(id)
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("console session"))?;
        let mut session: ConsoleSession = decode(&row.payload)?;
        session.finish(at);
        let mut active: db_entities::parity::console_session::ActiveModel = row.into();
        active.payload = Set(encode(&session)?);
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn list_by_server(
        &self,
        server_id: ServerId,
    ) -> Result<Vec<ConsoleSession>, DomainError> {
        let rows = db_entities::parity::console_session::Entity::find()
            .filter(db_entities::parity::console_session::Column::ServerId.eq(server_id.as_uuid()))
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }
}
