//! `BackupService`: destinations, plans, manual and scheduled backups,
//! rotation, restore, history, and panel database backups.

use std::sync::Arc;

use domain_audit::{
    AuditContext, AuditDraft, AuditEvent, AuditOutcome, AuditSink, AuditSubject, FieldChange,
    SubjectType,
};
use domain_backups::{
    Backup, BackupCredentials, BackupHistoryEntry, BackupId, BackupPlan, BackupPlanId,
    BackupPlanRepository, BackupRepository, BackupServer, BackupServerId, BackupServerKind,
    BackupServerRepository, BackupStatus, BackupType, PanelDatabaseBackup, plan_rotation,
};
use domain_servers::job::{Job, JobQueue};
use domain_servers::{ServerOwner, ServerRepository};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};
use serde_json::json;

/// What a caller supplies to register a backup destination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewBackupServer {
    /// The display name.
    pub name: String,
    /// The storage kind.
    pub kind: BackupServerKind,
    /// The bucket for object storage.
    pub bucket: String,
    /// The directory or prefix.
    pub directory: String,
    /// The remote host (with optional port) the destination answers on.
    pub endpoint: Option<String>,
    /// Encrypted credentials, when the destination needs them.
    pub credentials: Option<BackupCredentials>,
    /// The nodes allowed to use the destination.
    pub nodes: Vec<NodeId>,
}

/// What a caller supplies to create a backup plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewBackupPlan {
    /// The plan name.
    pub name: String,
    /// The backup type.
    pub backup_type: BackupType,
    /// The cron schedule.
    pub frequency_cron: String,
    /// The run time.
    pub run_time: String,
    /// The rotation count.
    pub rotation: u32,
    /// Whether archives are compressed.
    pub compression: bool,
    /// The destination backups go to.
    pub target: BackupServerId,
    /// The maximum number of backups, when limited.
    pub backup_limit: Option<u32>,
    /// The maximum number of restores, when limited.
    pub restore_limit: Option<u32>,
}

/// Backup destination, plan, record, and restore use cases.
pub struct BackupService {
    destinations: Arc<dyn BackupServerRepository>,
    plans: Arc<dyn BackupPlanRepository>,
    backups: Arc<dyn BackupRepository>,
    servers: Arc<dyn ServerRepository>,
    jobs: Arc<dyn JobQueue>,
    tasks: Arc<dyn domain_operations::TaskRepository>,
    audit: Arc<dyn AuditSink>,
}

impl BackupService {
    /// Build the service over its ports.
    #[must_use]
    pub fn new(
        destinations: Arc<dyn BackupServerRepository>,
        plans: Arc<dyn BackupPlanRepository>,
        backups: Arc<dyn BackupRepository>,
        servers: Arc<dyn ServerRepository>,
        jobs: Arc<dyn JobQueue>,
        tasks: Arc<dyn domain_operations::TaskRepository>,
        audit: Arc<dyn AuditSink>,
    ) -> Self {
        Self {
            destinations,
            plans,
            backups,
            servers,
            jobs,
            tasks,
            audit,
        }
    }

    /// Register a backup destination.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank name or an S3
    /// destination without a bucket.
    pub async fn create_destination(
        &self,
        new: NewBackupServer,
    ) -> Result<BackupServer, DomainError> {
        let mut destination = BackupServer::new(
            BackupServerId::new(),
            new.name,
            new.kind,
            new.bucket,
            new.directory,
        )?;
        destination.set_credentials(new.credentials);
        destination.set_endpoint(new.endpoint);
        for node in new.nodes {
            destination.add_node(node);
        }
        self.destinations.create(&destination).await?;
        Ok(destination)
    }

    /// Every destination.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_destinations(&self) -> Result<Vec<BackupServer>, DomainError> {
        self.destinations.list().await
    }

    /// Delete a destination.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown destination.
    pub async fn delete_destination(&self, id: BackupServerId) -> Result<(), DomainError> {
        self.destinations.delete(id).await
    }

    /// Test a destination's connectivity with a real probe.
    ///
    /// A local destination checks its directory exists; a remote destination
    /// opens a TCP connection to its endpoint within two seconds.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown destination.
    pub async fn test_destination(
        &self,
        id: BackupServerId,
    ) -> Result<domain_backups::ConnectivityResult, DomainError> {
        let destination = self
            .destinations
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("backup server"))?;
        if destination.kind() != BackupServerKind::Local && !destination.has_credentials() {
            return Ok(domain_backups::ConnectivityResult::Failed(
                "the destination has no credentials".to_owned(),
            ));
        }
        if destination.directory().trim().is_empty() {
            return Ok(domain_backups::ConnectivityResult::Failed(
                "the destination has no directory".to_owned(),
            ));
        }
        if destination.kind() == BackupServerKind::Local {
            return Ok(if std::path::Path::new(destination.directory()).is_dir() {
                domain_backups::ConnectivityResult::Reachable
            } else {
                domain_backups::ConnectivityResult::Failed(
                    "the backup directory does not exist".to_owned(),
                )
            });
        }
        let Some(endpoint) = destination.endpoint() else {
            return Ok(domain_backups::ConnectivityResult::Failed(
                "the destination has no endpoint".to_owned(),
            ));
        };
        let default_port = match destination.kind() {
            BackupServerKind::Ssh => 22,
            BackupServerKind::Ftp => 21,
            _ => 443,
        };
        let address = if endpoint.contains(':') {
            endpoint.to_owned()
        } else {
            format!("{endpoint}:{default_port}")
        };
        let probe = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            tokio::net::TcpStream::connect(&address),
        )
        .await;
        Ok(match probe {
            Ok(Ok(_stream)) => domain_backups::ConnectivityResult::Reachable,
            Ok(Err(error)) => {
                domain_backups::ConnectivityResult::Failed(format!("{address}: {error}"))
            }
            Err(_) => domain_backups::ConnectivityResult::Failed(format!(
                "{address}: the connection timed out"
            )),
        })
    }

    /// Create a backup plan.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown destination,
    /// [`DomainError::Validation`] for a blank name or cron, a zero rotation or
    /// limit, or a directory containing spaces.
    pub async fn create_plan(&self, new: NewBackupPlan) -> Result<BackupPlan, DomainError> {
        let destination = self
            .destinations
            .find_by_id(new.target)
            .await?
            .ok_or_else(|| DomainError::not_found("backup server"))?;
        if destination.directory().contains(' ') {
            return Err(DomainError::validation(
                "directory",
                "the backup directory must not contain spaces",
            ));
        }
        if new.frequency_cron.split_whitespace().count() < 5 {
            return Err(DomainError::validation(
                "frequency_cron",
                "a cron field needs five parts",
            ));
        }
        let mut plan = BackupPlan::new(
            BackupPlanId::new(),
            new.name,
            new.backup_type,
            new.frequency_cron,
            new.run_time,
            new.rotation,
            new.compression,
            new.target,
        )?;
        plan.set_limits(new.backup_limit, new.restore_limit)?;
        self.plans.create(&plan).await?;
        Ok(plan)
    }

    /// Every backup plan.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_plans(&self) -> Result<Vec<BackupPlan>, DomainError> {
        self.plans.list().await
    }

    /// Delete a backup plan.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown plan.
    pub async fn delete_plan(&self, id: BackupPlanId) -> Result<(), DomainError> {
        self.plans.delete(id).await
    }

    /// Record a pending manual backup of a server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server or destination,
    /// [`DomainError::Conflict`] when the destination refuses the node, and
    /// propagates storage or audit failures.
    pub async fn create_backup(
        &self,
        server: ServerId,
        destination: BackupServerId,
        plan: Option<BackupPlanId>,
        backup_type: BackupType,
        created_by: Option<UserId>,
        now: jiff::Timestamp,
    ) -> Result<Backup, DomainError> {
        let server_record = self
            .servers
            .find_by_id(server)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        let destination_record = self
            .destinations
            .find_by_id(destination)
            .await?
            .ok_or_else(|| DomainError::not_found("backup server"))?;
        if !destination_record.is_allowed_for(server_record.node_id()) {
            return Err(DomainError::conflict(
                "the destination is not allowed for the server's node",
            ));
        }
        let backup = Backup::new(
            BackupId::new(),
            server,
            plan,
            destination,
            backup_type,
            created_by,
            now,
        );
        self.backups.create(&backup).await?;
        let context = created_by.map_or_else(
            || AuditContext::system("backup-scheduler", Some("scheduled_backup")),
            AuditContext::user,
        );
        let draft = scoped_to_server(
            context
                .draft(AuditEvent::ServerBackupRequested, now)
                .with_outcome(AuditOutcome::Pending)
                .with_subject(backup_subject(&backup)?)
                .with_properties(json!({
                    "backup_id": backup.id().to_string(),
                    "backup_type": backup.backup_type().as_str(),
                    "destination_id": destination.to_string(),
                    "plan_id": plan.map(|id| id.to_string()),
                    "server_id": server.to_string(),
                })),
            Some(&server_record),
        );
        self.audit.append(&draft).await?;
        Ok(backup)
    }

    /// Complete a backup with its archive path and size, then apply rotation.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown backup and propagates
    /// storage or audit failures.
    pub async fn complete_backup(
        &self,
        id: BackupId,
        archive_path: String,
        size_bytes: u64,
        actor: impl Into<AuditContext>,
    ) -> Result<Backup, DomainError> {
        let context: AuditContext = actor.into();
        let mut backup = self
            .backups
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("backup"))?;
        let previous_status = backup_status_name(backup.status());
        let archive = archive_path.clone();
        backup.mark_successful(archive_path, size_bytes);
        self.backups.update(&backup).await?;
        let server_record = self.servers.find_by_id(backup.server_id()).await?;
        let changes: Vec<FieldChange> = FieldChange::diff(
            "status",
            Some(json!(previous_status)),
            Some(json!("successful")),
        )
        .into_iter()
        .collect();
        let draft = scoped_to_server(
            context
                .draft(AuditEvent::ServerBackupSucceeded, jiff::Timestamp::now())
                .with_outcome(AuditOutcome::Success)
                .with_subject(backup_subject(&backup)?)
                .with_changes(changes)
                .with_properties(json!({
                    "backup_id": backup.id().to_string(),
                    "server_id": backup.server_id().to_string(),
                    "archive_path": archive,
                    "size_bytes": size_bytes,
                })),
            server_record.as_ref(),
        );
        self.audit.append(&draft).await?;
        self.rotate(backup.server_id()).await?;
        Ok(backup)
    }

    /// Record a failed backup.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown backup and propagates
    /// storage or audit failures.
    pub async fn fail_backup(
        &self,
        id: BackupId,
        reason: String,
        actor: impl Into<AuditContext>,
    ) -> Result<Backup, DomainError> {
        let context: AuditContext = actor.into();
        let mut backup = self
            .backups
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("backup"))?;
        let previous_status = backup_status_name(backup.status());
        backup.mark_failed(reason.clone());
        self.backups.update(&backup).await?;
        let server_record = self.servers.find_by_id(backup.server_id()).await?;
        let changes: Vec<FieldChange> = FieldChange::diff(
            "status",
            Some(json!(previous_status)),
            Some(json!("failed")),
        )
        .into_iter()
        .collect();
        let draft = scoped_to_server(
            context
                .draft(AuditEvent::ServerBackupFailed, jiff::Timestamp::now())
                .with_outcome(AuditOutcome::Failure)
                .with_subject(backup_subject(&backup)?)
                .with_changes(changes)
                .with_properties(json!({
                    "backup_id": backup.id().to_string(),
                    "server_id": backup.server_id().to_string(),
                    "reason": reason,
                })),
            server_record.as_ref(),
        );
        self.audit.append(&draft).await?;
        Ok(backup)
    }

    /// Delete the oldest backups beyond every plan's rotation count.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn rotate(&self, server: ServerId) -> Result<Vec<BackupId>, DomainError> {
        let backups = self.backups.list_by_server(server).await?;
        let mut deleted = Vec::new();
        for plan in self.plans.list().await? {
            let members: Vec<Backup> = backups
                .iter()
                .filter(|backup| backup.plan_id() == Some(plan.id()))
                .cloned()
                .collect();
            for id in plan_rotation(&members, plan.rotation()) {
                self.backups.delete(id).await?;
                deleted.push(id);
            }
        }
        Ok(deleted)
    }

    /// Restore a server from a completed backup.
    ///
    /// The server enters `restoring_backup` and the worker restores the archive
    /// on the node, returning the server to running or recording the failure.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown backup or server,
    /// [`DomainError::Conflict`] when the backup did not succeed,
    /// [`DomainError::Conflict`] when the server cannot enter restoring, and
    /// propagates storage, queue, or audit failures.
    pub async fn restore(
        &self,
        id: BackupId,
        actor: impl Into<AuditContext>,
    ) -> Result<Backup, DomainError> {
        let context: AuditContext = actor.into();
        let backup = self
            .backups
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("backup"))?;
        if *backup.status() != BackupStatus::Successful {
            return Err(DomainError::conflict(
                "only a successful backup can be restored",
            ));
        }
        let archive = backup
            .archive_path()
            .ok_or_else(|| DomainError::conflict("the backup has no archive"))?
            .to_owned();
        let mut server = self
            .servers
            .find_by_id(backup.server_id())
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        server.begin_restore()?;
        let mut task = domain_operations::Task::queued(
            domain_operations::TaskId::new(),
            domain_operations::TaskType::Restore,
            domain_operations::TaskSubject::Server(server.id()),
            None,
            jiff::Timestamp::now(),
        );
        self.tasks.create(&task).await?;
        self.servers.update(&server).await?;
        let subject = backup_subject(&backup)?;
        let requested = scoped_to_server(
            context
                .draft(AuditEvent::ServerRestoreRequested, jiff::Timestamp::now())
                .with_outcome(AuditOutcome::Pending)
                .with_subject(subject.clone())
                .with_properties(json!({
                    "backup_id": id.to_string(),
                    "server_id": server.id().to_string(),
                    "archive_path": archive.clone(),
                })),
            Some(&server),
        );
        self.audit.append(&requested).await?;
        if let Err(error) = self
            .jobs
            .enqueue(Job::Restore {
                server_id: server.id(),
                backup_id: Some(id.as_uuid()),
                archive: archive.clone(),
            })
            .await
        {
            let _ = server.fail_restore(error.to_string());
            let _ = self.servers.update(&server).await;
            let now = jiff::Timestamp::now();
            let _ = task.start(now);
            let _ = task.fail(error.to_string(), now);
            let _ = self.tasks.update(&task).await;
            let failed = scoped_to_server(
                context
                    .draft(AuditEvent::ServerRestoreFailed, now)
                    .with_outcome(AuditOutcome::Failure)
                    .with_subject(subject)
                    .with_properties(json!({
                        "backup_id": id.to_string(),
                        "server_id": server.id().to_string(),
                        "archive_path": archive,
                        "reason": error.to_string(),
                    })),
                Some(&server),
            );
            self.audit.append(&failed).await?;
            return Err(error);
        }
        Ok(backup)
    }

    /// A server's backup history.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn server_history(&self, server: ServerId) -> Result<Vec<Backup>, DomainError> {
        self.backups.list_by_server(server).await
    }

    /// The master backup history across servers.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn master_history(&self) -> Result<Vec<BackupHistoryEntry>, DomainError> {
        let servers = self.servers.list().await?;
        let backups = self.backups.list_all().await?;
        Ok(backups
            .into_iter()
            .map(|backup| {
                let server_name = servers
                    .iter()
                    .find(|server| server.id() == backup.server_id())
                    .map_or_else(String::new, |server| server.name().to_owned());
                BackupHistoryEntry {
                    backup,
                    server_name,
                }
            })
            .collect())
    }

    /// Record a panel database backup.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank location.
    pub async fn record_panel_backup(
        &self,
        location: String,
        size_bytes: u64,
        now: jiff::Timestamp,
    ) -> Result<PanelDatabaseBackup, DomainError> {
        let record = PanelDatabaseBackup::new(location, size_bytes, now)?;
        self.backups.record_panel_backup(&record).await?;
        Ok(record)
    }

    /// Every panel database backup.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn panel_backups(&self) -> Result<Vec<PanelDatabaseBackup>, DomainError> {
        self.backups.list_panel_backups().await
    }

    /// Whether a backup can be restored now.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown backup and
    /// [`DomainError::Conflict`] when the backup did not succeed.
    pub async fn ensure_restorable(&self, id: BackupId) -> Result<Backup, DomainError> {
        let backup = self
            .backups
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("backup"))?;
        if !matches!(backup.status(), BackupStatus::Successful) {
            return Err(DomainError::conflict(
                "only a successful backup can be restored",
            ));
        }
        Ok(backup)
    }
}

fn backup_status_name(status: &BackupStatus) -> &'static str {
    match status {
        BackupStatus::Pending => "pending",
        BackupStatus::Successful => "successful",
        BackupStatus::Failed(_) => "failed",
        BackupStatus::Skipped(_) => "skipped",
        BackupStatus::Restored => "restored",
    }
}

fn backup_subject(backup: &Backup) -> Result<AuditSubject, DomainError> {
    AuditSubject::new(
        SubjectType::Backup,
        backup.id().to_string(),
        Some(backup.backup_type().as_str().to_owned()),
    )
}

fn scoped_to_server(mut draft: AuditDraft, server: Option<&domain_servers::Server>) -> AuditDraft {
    if let Some(server) = server {
        draft = draft
            .with_server(server.id())
            .with_node(server.node_id())
            .with_subject(AuditSubject::server(
                server.id(),
                Some(server.name().to_owned()),
            ));
        if let ServerOwner::Organization(organization) = server.owner() {
            draft = draft
                .with_organization(organization)
                .with_subject(AuditSubject::organization(organization, None));
        }
    }
    draft
}
