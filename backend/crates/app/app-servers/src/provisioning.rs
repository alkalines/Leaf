//! `ProvisioningService`: the handlers the worker runs.
//!
//! Every handler is state-driven and idempotent: it reads the server, decides
//! from the record what still has to happen, and writes the outcome. A job that
//! arrives twice finds the work done and does nothing, which is what makes a
//! retried job safe.

use std::sync::Arc;

use domain_nodes::NodeGateway;
use domain_nodes::gateway::{InstanceRequest, PowerAction as NodePowerAction};
use domain_servers::job::Job;
use domain_servers::{PowerAction, Server, ServerRepository, ServerStatus};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::ServerId;

/// The instance a node is asked to create, from the panel's own record.
fn instance_request(server: &Server) -> InstanceRequest {
    InstanceRequest {
        kind: server.kind().as_str().to_owned(),
        cores: server.spec().cores(),
        memory_mb: server.spec().memory_mb(),
        disk_gb: server.spec().disk_gb(),
        image: server.spec().image().to_owned(),
    }
}

/// The node-side action for a panel action.
fn node_action(action: PowerAction) -> NodePowerAction {
    match action {
        PowerAction::Start => NodePowerAction::Start,
        PowerAction::Stop => NodePowerAction::Stop,
        PowerAction::Restart => NodePowerAction::Restart,
        PowerAction::Kill => NodePowerAction::Kill,
    }
}

/// Runs the work a job describes against the node that hosts the server.
pub struct ProvisioningService {
    servers: Arc<dyn ServerRepository>,
    nodes: Arc<dyn domain_nodes::NodeRepository>,
    gateway: Arc<dyn NodeGateway>,
    backups: Arc<dyn domain_backups::BackupRepository>,
    logs: Arc<dyn domain_operations::AuditLogRepository>,
    tasks: Arc<dyn domain_operations::TaskRepository>,
    applications: Arc<dyn domain_platform::tools_ports::ApplicationStore>,
    clock: Arc<dyn leaf_kernel::clock::Clock>,
}

impl ProvisioningService {
    /// Build the service over its ports.
    #[expect(
        clippy::too_many_arguments,
        reason = "the provisioning service composes every worker port in one place"
    )]
    #[must_use]
    pub fn new(
        servers: Arc<dyn ServerRepository>,
        nodes: Arc<dyn domain_nodes::NodeRepository>,
        gateway: Arc<dyn NodeGateway>,
        backups: Arc<dyn domain_backups::BackupRepository>,
        logs: Arc<dyn domain_operations::AuditLogRepository>,
        tasks: Arc<dyn domain_operations::TaskRepository>,
        applications: Arc<dyn domain_platform::tools_ports::ApplicationStore>,
        clock: Arc<dyn leaf_kernel::clock::Clock>,
    ) -> Self {
        Self {
            servers,
            nodes,
            gateway,
            backups,
            logs,
            tasks,
            applications,
            clock,
        }
    }

    async fn audit(
        &self,
        action: &str,
        subject: &str,
        parameters: serde_json::Value,
        success: bool,
    ) -> Result<(), DomainError> {
        let entry = domain_operations::AuditLogEntry::new(
            domain_operations::AuditLogId::new(),
            domain_operations::AuditLogKind::Server,
            None,
            action.to_owned(),
            Some(subject.to_owned()),
            parameters,
            success,
            self.clock.now(),
        )?;
        self.logs.append(&entry).await
    }

    /// Execute one job.
    ///
    /// # Errors
    ///
    /// Propagates storage failures. A node failure is recorded on the server and
    /// reported as `Ok`, because the job did what it could: the server now says
    /// what went wrong.
    pub async fn run(&self, job: Job) -> Result<(), DomainError> {
        match job {
            Job::Provision { server } => self.provision(server).await,
            Job::Delete { server_id } => self.delete(server_id).await,
            Job::Power { server_id, action } => self.power(server_id, action).await,
            Job::Rebuild {
                server_id,
                template,
                root_password,
                hostname,
            } => {
                self.rebuild(server_id, &template, &root_password, hostname.as_deref())
                    .await
            }
            Job::Resize { server_id, spec } => self.resize(server_id, spec).await,
            Job::Migrate { server_id, live } => self.migrate(server_id, live).await,
            Job::Restore {
                server_id,
                backup_id,
                archive,
            } => self.restore(server_id, backup_id, &archive).await,
            Job::InstallApplication {
                server_id,
                installer,
                command,
            } => {
                self.install_application(server_id, &installer, &command)
                    .await
            }
        }
    }
    /// Drive a server to `running`, or to `error` with the reason.
    async fn provision(&self, server: Server) -> Result<(), DomainError> {
        let Some(mut stored) = self.servers.find_by_id(server.id()).await? else {
            // The record was removed while the job was queued; nothing to do.
            return Ok(());
        };

        // Idempotence: a retried job finds the work done.
        if stored.status() != ServerStatus::Provisioning {
            return Ok(());
        }

        let external = match self
            .gateway
            .create_instance(stored.node_id(), &instance_request(&stored))
            .await
        {
            Ok(external) => external,
            Err(error) => {
                stored.mark_failed(error.to_string());
                self.servers.update(&stored).await?;
                return Ok(());
            }
        };

        stored.set_provider_id(Some(external.clone()));
        if let Err(error) = stored.mark_running() {
            stored.mark_failed(error.to_string());
        }
        self.servers.update(&stored).await
    }

    /// Remove a server from its node and then from the panel.
    async fn delete(&self, id: ServerId) -> Result<(), DomainError> {
        let Some(mut stored) = self.servers.find_by_id(id).await? else {
            return Ok(());
        };

        if stored.status() != ServerStatus::Deleting {
            return Ok(());
        }

        if let Some(provider_id) = stored.provider_id() {
            match self
                .gateway
                .delete_instance(stored.node_id(), provider_id)
                .await
            {
                Ok(()) | Err(DomainError::NotFound { .. }) => {}
                Err(error) => {
                    stored.mark_failed(error.to_string());
                    self.servers.update(&stored).await?;
                    return Ok(());
                }
            }
        }

        self.servers.delete(id).await
    }

    /// Apply a power action and leave the server in the state it produced.
    async fn power(&self, id: ServerId, action: PowerAction) -> Result<(), DomainError> {
        let Some(mut stored) = self.servers.find_by_id(id).await? else {
            return Ok(());
        };

        let Some(provider_id) = stored.provider_id().map(ToOwned::to_owned) else {
            stored.mark_failed("the server has no instance on its node");
            self.servers.update(&stored).await?;
            return Ok(());
        };

        let outcome = self
            .gateway
            .power_instance(stored.node_id(), &provider_id, node_action(action))
            .await;

        match outcome {
            Ok(()) => {
                let transition = match action {
                    PowerAction::Start | PowerAction::Restart => stored.mark_running(),
                    PowerAction::Stop | PowerAction::Kill => stored.mark_stopped(),
                };

                if let Err(error) = transition {
                    stored.mark_failed(error.to_string());
                }
            }
            Err(error) => stored.mark_failed(error.to_string()),
        }

        self.servers.update(&stored).await?;
        self.close_power_record(id, action).await
    }

    /// Close the pending power record with the outcome the node produced.
    async fn close_power_record(
        &self,
        id: ServerId,
        action: PowerAction,
    ) -> Result<(), DomainError> {
        let server = self.servers.find_by_id(id).await?;
        let Some(server) = server else {
            return Ok(());
        };

        let pending = self
            .servers
            .list_power_actions(id)
            .await?
            .into_iter()
            .rev()
            .find(|record| {
                record.action() == action
                    && record.status() == domain_servers::PowerActionStatus::Requested
            });
        let Some(mut outcome) = pending else {
            return Ok(());
        };
        match server.status() {
            ServerStatus::Error => outcome.fail(
                server
                    .error_reason()
                    .unwrap_or("the node refused the action")
                    .to_owned(),
            ),
            _ => outcome.complete(),
        }

        self.servers
            .complete_power_action(id, action, &outcome)
            .await?;

        Ok(())
    }

    /// Reinstall a server's OS, leaving it running or errored.
    async fn rebuild(
        &self,
        id: ServerId,
        template: &str,
        root_password: &str,
        hostname: Option<&str>,
    ) -> Result<(), DomainError> {
        let Some(mut stored) = self.servers.find_by_id(id).await? else {
            return Ok(());
        };
        if stored.status() != ServerStatus::Installing {
            return Ok(());
        }
        let Some(provider_id) = stored.provider_id().map(ToOwned::to_owned) else {
            let _ = stored.fail_install("the server has no instance on its node");
            self.servers.update(&stored).await?;
            return Ok(());
        };
        let gateway = self.gateway.clone();
        let parity: &dyn domain_nodes::NodeGatewayParity = gateway.as_ref();
        match parity
            .rebuild(
                stored.node_id(),
                &provider_id,
                template,
                root_password,
                hostname,
            )
            .await
        {
            Ok(()) => {
                if let Err(error) = stored.finish_install() {
                    let _ = stored.fail_install(error.to_string());
                }
            }
            Err(error) => {
                let _ = stored.fail_install(error.to_string());
            }
        }
        self.servers.update(&stored).await
    }

    /// Report the outcome of an install or reinstall to the panel.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn report_install_outcome(
        &self,
        id: ServerId,
        failure: Option<String>,
    ) -> Result<Option<Server>, DomainError> {
        let Some(mut stored) = self.servers.find_by_id(id).await? else {
            return Ok(None);
        };
        if stored.status() != ServerStatus::Installing {
            return Ok(Some(stored));
        }
        match failure {
            Some(reason) => {
                let _ = stored.fail_install(reason);
            }
            None => {
                let _ = stored.finish_install();
            }
        }
        self.servers.update(&stored).await?;
        Ok(Some(stored))
    }

    /// Fail installs interrupted by a node or worker restart.
    ///
    /// Returns the number of servers moved to a failed install state.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn recover_interrupted_installs(&self) -> Result<usize, DomainError> {
        let mut recovered = 0;
        for mut server in self.servers.list().await? {
            if server.status() != ServerStatus::Installing {
                continue;
            }
            if server
                .fail_install("the node restarted during the install")
                .is_ok()
            {
                self.servers.update(&server).await?;
                recovered += 1;
            }
        }
        Ok(recovered)
    }

    /// Apply a resize, leaving the server in its prior state or errored.
    async fn resize(
        &self,
        id: ServerId,
        spec: domain_servers::ServerSpec,
    ) -> Result<(), DomainError> {
        let Some(mut stored) = self.servers.find_by_id(id).await? else {
            return Ok(());
        };
        if stored.status() != ServerStatus::Resizing {
            return Ok(());
        }
        let live = stored.previous_status() == Some(ServerStatus::Running);
        let Some(provider_id) = stored.provider_id().map(ToOwned::to_owned) else {
            stored.mark_failed("the server has no instance on its node");
            self.servers.update(&stored).await?;
            return Ok(());
        };
        let gateway = self.gateway.clone();
        let parity: &dyn domain_nodes::NodeGatewayParity = gateway.as_ref();
        match parity
            .resize(
                stored.node_id(),
                &provider_id,
                spec.cores(),
                spec.memory_mb(),
                spec.disk_gb(),
                live,
            )
            .await
        {
            Ok(()) => {
                if let Err(error) = stored.complete_resize(spec) {
                    stored.mark_failed(error.to_string());
                }
            }
            Err(error) => stored.mark_failed(error.to_string()),
        }
        self.servers.update(&stored).await
    }

    /// Move a server to its pending node, or record the failure.
    async fn migrate(&self, id: ServerId, live: bool) -> Result<(), DomainError> {
        let Some(mut stored) = self.servers.find_by_id(id).await? else {
            return Ok(());
        };
        if stored.status() != ServerStatus::Migrating {
            return Ok(());
        }
        let Some(target) = stored.pending_node() else {
            stored.mark_failed("the migration has no destination");
            self.servers.update(&stored).await?;
            return Ok(());
        };
        let Some(provider_id) = stored.provider_id().map(ToOwned::to_owned) else {
            stored.mark_failed("the server has no instance on its node");
            self.servers.update(&stored).await?;
            return Ok(());
        };
        let Some(destination) = self.nodes.find_by_id(target).await? else {
            stored.mark_failed("the migration destination is unknown");
            self.servers.update(&stored).await?;
            return Ok(());
        };
        let spec = domain_nodes::gateway::MigrateSpec {
            target_node: destination.name().to_owned(),
            live,
            disk_only: false,
            pool: None,
            format: None,
        };
        match self
            .gateway
            .migrate(stored.node_id(), &provider_id, &spec)
            .await
        {
            Ok(()) => {
                if let Err(error) = stored.complete_migrate() {
                    stored.mark_failed(error.to_string());
                }
                self.servers.update(&stored).await?;
                self.audit(
                    "migrate server completed",
                    &id.to_string(),
                    serde_json::json!({ "live": live }),
                    true,
                )
                .await
            }
            Err(error) => {
                stored.fail_migrate(error.to_string());
                self.servers.update(&stored).await?;
                self.audit(
                    "migrate server failed",
                    &id.to_string(),
                    serde_json::json!({ "live": live, "reason": error.to_string() }),
                    false,
                )
                .await
            }
        }
    }

    /// Restore a server from a backup archive, returning it to running.
    async fn restore(
        &self,
        id: ServerId,
        backup_id: Option<uuid::Uuid>,
        archive: &str,
    ) -> Result<(), DomainError> {
        let Some(mut stored) = self.servers.find_by_id(id).await? else {
            self.finish_task(
                domain_operations::TaskType::Restore,
                id,
                Err("the server no longer exists".to_owned()),
            )
            .await?;
            return Ok(());
        };
        if stored.status() != ServerStatus::RestoringBackup {
            return Ok(());
        }
        let Some(provider_id) = stored.provider_id().map(ToOwned::to_owned) else {
            let _ = stored.fail_restore("the server has no instance on its node");
            self.servers.update(&stored).await?;
            self.finish_task(
                domain_operations::TaskType::Restore,
                stored.id(),
                Err("the server has no instance on its node".to_owned()),
            )
            .await?;
            return Ok(());
        };
        let gateway = self.gateway.clone();
        let parity: &dyn domain_nodes::NodeGatewayParity = gateway.as_ref();
        match parity
            .restore_backup(stored.node_id(), &provider_id, archive)
            .await
        {
            Ok(()) => {
                if let Err(error) = stored.complete_restore() {
                    let _ = stored.fail_restore(error.to_string());
                }
                self.servers.update(&stored).await?;
                if let Some(backup_id) = backup_id
                    && let Some(mut backup) = self
                        .backups
                        .find_by_id(domain_backups::BackupId::from_uuid(backup_id))
                        .await?
                {
                    backup.mark_restored();
                    self.backups.update(&backup).await?;
                }
                self.finish_task(
                    domain_operations::TaskType::Restore,
                    stored.id(),
                    Ok(serde_json::json!({ "backup_id": backup_id })),
                )
                .await?;
                Ok(())
            }
            Err(error) => {
                let _ = stored.fail_restore(error.to_string());
                self.servers.update(&stored).await?;
                self.finish_task(
                    domain_operations::TaskType::Restore,
                    stored.id(),
                    Err(error.to_string()),
                )
                .await?;
                Ok(())
            }
        }
    }

    /// Run a control panel or application installer inside the server and
    /// record the installed application only when the installer succeeds.
    async fn install_application(
        &self,
        server_id: ServerId,
        installer: &str,
        command: &str,
    ) -> Result<(), DomainError> {
        let Some(stored) = self.servers.find_by_id(server_id).await? else {
            self.finish_task(
                domain_operations::TaskType::Install,
                server_id,
                Err("the server no longer exists".to_owned()),
            )
            .await?;
            return Ok(());
        };
        let Some(provider_id) = stored.provider_id().map(ToOwned::to_owned) else {
            self.finish_task(
                domain_operations::TaskType::Install,
                server_id,
                Err("the server has no instance on its node".to_owned()),
            )
            .await?;
            return Ok(());
        };
        let gateway = self.gateway.clone();
        let parity: &dyn domain_nodes::NodeGatewayParity = gateway.as_ref();
        let outcome = parity
            .exec(
                stored.node_id(),
                &provider_id,
                &["sh".to_owned(), "-c".to_owned(), command.to_owned()],
            )
            .await;
        match outcome {
            Ok(output) if output.exit_code == 0 => {
                let Some(installer) = domain_platform::find_installer(installer) else {
                    self.finish_task(
                        domain_operations::TaskType::Install,
                        server_id,
                        Err(format!("unknown installer `{installer}`")),
                    )
                    .await?;
                    return Ok(());
                };
                let mut details = std::collections::BTreeMap::new();
                details.insert("url".to_owned(), installer.access_url.clone());
                details.insert("name".to_owned(), installer.name.clone());
                let application = domain_platform::InstalledApplication {
                    installer: installer.id.clone(),
                    server_id,
                    details,
                };
                self.applications.create(&application).await?;
                self.finish_task(
                    domain_operations::TaskType::Install,
                    server_id,
                    Ok(serde_json::json!({ "installer": installer.id })),
                )
                .await?;
            }
            Ok(output) => {
                self.finish_task(
                    domain_operations::TaskType::Install,
                    server_id,
                    Err(format!(
                        "the installer exited with {}: {}",
                        output.exit_code,
                        output.stderr.trim()
                    )),
                )
                .await?;
            }
            Err(error) => {
                self.finish_task(
                    domain_operations::TaskType::Install,
                    server_id,
                    Err(error.to_string()),
                )
                .await?;
            }
        }
        Ok(())
    }

    /// Close the server's active task of one type with the outcome.
    async fn finish_task(
        &self,
        task_type: domain_operations::TaskType,
        server_id: ServerId,
        outcome: Result<serde_json::Value, String>,
    ) -> Result<(), DomainError> {
        let filter = domain_operations::TaskFilter {
            task_type: Some(task_type),
            subject: Some(domain_operations::TaskSubject::Server(server_id)),
            status: None,
            actor: None,
        };
        let Some(mut task) = self
            .tasks
            .list(&filter)
            .await?
            .into_iter()
            .rev()
            .find(|task| task.status().is_active())
        else {
            return Ok(());
        };
        let now = self.clock.now();
        if task.status() == domain_operations::TaskStatus::Queued {
            task.start(now)?;
        }
        match outcome {
            Ok(result) => task.succeed(result, now)?,
            Err(error) => task.fail(error, now)?,
        }
        self.tasks.update(&task).await
    }
}
