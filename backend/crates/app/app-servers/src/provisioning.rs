//! `ProvisioningService`: the handlers the worker runs.
//!
//! Every handler is state-driven and idempotent: it reads the server, decides
//! from the record what still has to happen, and writes the outcome. A job that
//! arrives twice finds the work done and does nothing, which is what makes a
//! retried job safe.

use std::sync::Arc;

use domain_audit::{AuditContext, AuditEvent, AuditOutcome, AuditSink, AuditSubject};
use domain_nodes::NodeGateway;
use domain_nodes::gateway::{InstanceRequest, PowerAction as NodePowerAction};
use domain_servers::job::Job;
use domain_servers::{PowerAction, Server, ServerRepository, ServerStatus};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{IntentId, ServerId};
use serde_json::{Value, json};

use crate::service::{server_audit_draft, status_change_draft};

fn spec_properties(server: &Server) -> Value {
    json!({
        "cores": server.spec().cores(),
        "memory_mb": server.spec().memory_mb(),
        "disk_gb": server.spec().disk_gb(),
        "image": server.spec().image(),
    })
}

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
    tasks: Arc<dyn domain_operations::TaskRepository>,
    applications: Arc<dyn domain_platform::tools_ports::ApplicationStore>,
    clock: Arc<dyn leaf_kernel::clock::Clock>,
    audit: Arc<dyn AuditSink>,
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
        tasks: Arc<dyn domain_operations::TaskRepository>,
        applications: Arc<dyn domain_platform::tools_ports::ApplicationStore>,
        clock: Arc<dyn leaf_kernel::clock::Clock>,
        audit: Arc<dyn AuditSink>,
    ) -> Self {
        Self {
            servers,
            nodes,
            gateway,
            backups,
            tasks,
            applications,
            clock,
            audit,
        }
    }

    fn worker_context() -> AuditContext {
        AuditContext::system("worker", None)
    }

    async fn record_intent(
        &self,
        event: AuditEvent,
        server: &Server,
        intent_id: IntentId,
        properties: Value,
    ) -> Result<(), DomainError> {
        let draft = server_audit_draft(
            &Self::worker_context(),
            event,
            self.clock.now(),
            server,
            AuditOutcome::Pending,
        )
        .with_intent(intent_id)
        .with_properties(properties);
        self.audit.append(&draft).await?;
        Ok(())
    }

    async fn record_outcome(
        &self,
        event: AuditEvent,
        server: &Server,
        intent_id: IntentId,
        outcome: AuditOutcome,
        properties: Value,
    ) -> Result<(), DomainError> {
        let draft = server_audit_draft(
            &Self::worker_context(),
            event,
            self.clock.now(),
            server,
            outcome,
        )
        .with_intent(intent_id)
        .with_properties(properties);
        self.audit.append(&draft).await?;
        Ok(())
    }

    async fn record_status_change(
        &self,
        server: &Server,
        previous: ServerStatus,
        cause: &str,
    ) -> Result<(), DomainError> {
        if server.status() == previous {
            return Ok(());
        }
        let draft = status_change_draft(
            &Self::worker_context(),
            self.clock.now(),
            server,
            previous,
            cause,
        );
        self.audit.append(&draft).await?;
        Ok(())
    }

    async fn record_missing_server_failure(
        &self,
        event: AuditEvent,
        server_id: ServerId,
        reason: String,
    ) -> Result<(), DomainError> {
        let draft = Self::worker_context()
            .draft(event, self.clock.now())
            .with_outcome(AuditOutcome::Failure)
            .with_server(server_id)
            .with_subject(AuditSubject::server(server_id, None))
            .with_properties(json!({ "reason": reason }));
        self.audit.append(&draft).await?;
        Ok(())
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

        let intent_id = IntentId::new();
        let previous = stored.status();
        self.record_intent(
            AuditEvent::ServerProvisioningRequested,
            &stored,
            intent_id,
            json!({
                "node_id": stored.node_id().to_string(),
                "spec": spec_properties(&stored),
            }),
        )
        .await?;

        let external = match self
            .gateway
            .create_instance(stored.node_id(), &instance_request(&stored))
            .await
        {
            Ok(external) => external,
            Err(error) => {
                let reason = error.to_string();
                stored.mark_failed(reason.clone());
                self.servers.update(&stored).await?;
                self.record_outcome(
                    AuditEvent::ServerProvisioningFailed,
                    &stored,
                    intent_id,
                    AuditOutcome::Failure,
                    json!({ "reason": reason }),
                )
                .await?;
                self.record_status_change(&stored, previous, "provisioning_failed")
                    .await?;
                return Ok(());
            }
        };

        stored.set_provider_id(Some(external.clone()));
        let failure = stored.mark_running().err().map(|error| error.to_string());
        if let Some(reason) = &failure {
            stored.mark_failed(reason.clone());
        }
        self.servers.update(&stored).await?;
        if let Some(reason) = failure {
            self.record_outcome(
                AuditEvent::ServerProvisioningFailed,
                &stored,
                intent_id,
                AuditOutcome::Failure,
                json!({ "reason": reason }),
            )
            .await?;
            self.record_status_change(&stored, previous, "provisioning_failed")
                .await?;
        } else {
            self.record_outcome(
                AuditEvent::ServerProvisioningSucceeded,
                &stored,
                intent_id,
                AuditOutcome::Success,
                json!({ "provider_id": external }),
            )
            .await?;
            self.record_status_change(&stored, previous, "provisioned")
                .await?;
        }
        Ok(())
    }

    /// Remove a server from its node and then from the panel.
    async fn delete(&self, id: ServerId) -> Result<(), DomainError> {
        let Some(mut stored) = self.servers.find_by_id(id).await? else {
            return Ok(());
        };

        if stored.status() != ServerStatus::Deleting {
            return Ok(());
        }

        let intent_id = IntentId::new();
        let previous = stored.status();
        self.record_intent(
            AuditEvent::ServerDeletionRequested,
            &stored,
            intent_id,
            json!({ "provider_id": stored.provider_id() }),
        )
        .await?;

        if let Some(provider_id) = stored.provider_id().map(ToOwned::to_owned)
            && let Err(error) = self
                .gateway
                .delete_instance(stored.node_id(), &provider_id)
                .await
        {
            let reason = error.to_string();
            stored.mark_failed(reason.clone());
            self.servers.update(&stored).await?;
            self.record_outcome(
                AuditEvent::ServerDeletionFailed,
                &stored,
                intent_id,
                AuditOutcome::Failure,
                json!({ "reason": reason }),
            )
            .await?;
            self.record_status_change(&stored, previous, "deletion_failed")
                .await?;
            return Ok(());
        }

        self.servers.delete(id).await?;
        self.record_outcome(
            AuditEvent::ServerDeletionSucceeded,
            &stored,
            intent_id,
            AuditOutcome::Success,
            json!({}),
        )
        .await?;
        Ok(())
    }

    /// Apply a power action and leave the server in the state it produced.
    async fn power(&self, id: ServerId, action: PowerAction) -> Result<(), DomainError> {
        let Some(mut stored) = self.servers.find_by_id(id).await? else {
            return Ok(());
        };

        let intent_id = IntentId::new();
        let previous = stored.status();
        self.record_intent(
            AuditEvent::ServerPowerRequested,
            &stored,
            intent_id,
            json!({ "action": action.as_str() }),
        )
        .await?;

        let Some(provider_id) = stored.provider_id().map(ToOwned::to_owned) else {
            let reason = "the server has no instance on its node".to_owned();
            stored.mark_failed(reason.clone());
            self.servers.update(&stored).await?;
            self.record_outcome(
                AuditEvent::ServerPowerFailed,
                &stored,
                intent_id,
                AuditOutcome::Failure,
                json!({ "reason": reason, "action": action.as_str() }),
            )
            .await?;
            self.record_status_change(&stored, previous, "power_failed")
                .await?;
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
                    let reason = error.to_string();
                    stored.mark_failed(reason.clone());
                    self.servers.update(&stored).await?;
                    self.record_outcome(
                        AuditEvent::ServerPowerFailed,
                        &stored,
                        intent_id,
                        AuditOutcome::Failure,
                        json!({ "reason": reason, "action": action.as_str() }),
                    )
                    .await?;
                    self.record_status_change(&stored, previous, "power_failed")
                        .await?;
                } else {
                    self.servers.update(&stored).await?;
                    self.record_outcome(
                        AuditEvent::ServerPowerSucceeded,
                        &stored,
                        intent_id,
                        AuditOutcome::Success,
                        json!({ "action": action.as_str() }),
                    )
                    .await?;
                    self.record_status_change(&stored, previous, "power_action")
                        .await?;
                }
            }
            Err(error) => {
                let reason = error.to_string();
                stored.mark_failed(reason.clone());
                self.servers.update(&stored).await?;
                self.record_outcome(
                    AuditEvent::ServerPowerFailed,
                    &stored,
                    intent_id,
                    AuditOutcome::Failure,
                    json!({ "reason": reason, "action": action.as_str() }),
                )
                .await?;
                self.record_status_change(&stored, previous, "power_failed")
                    .await?;
            }
        }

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
        if stored.status() != ServerStatus::Rebuilding {
            return Ok(());
        }
        let intent_id = IntentId::new();
        let previous = stored.status();
        self.record_intent(
            AuditEvent::ServerReinstallRequested,
            &stored,
            intent_id,
            json!({ "template": template, "hostname": hostname }),
        )
        .await?;
        let Some(provider_id) = stored.provider_id().map(ToOwned::to_owned) else {
            let reason = "the server has no instance on its node".to_owned();
            stored.mark_failed(reason.clone());
            self.servers.update(&stored).await?;
            self.record_outcome(
                AuditEvent::ServerReinstallFailed,
                &stored,
                intent_id,
                AuditOutcome::Failure,
                json!({ "reason": reason }),
            )
            .await?;
            self.record_status_change(&stored, previous, "reinstall_failed")
                .await?;
            return Ok(());
        };
        let gateway = self.gateway.clone();
        let parity: &dyn domain_nodes::NodeGatewayParity = gateway.as_ref();
        let failure = match parity
            .rebuild(
                stored.node_id(),
                &provider_id,
                template,
                root_password,
                hostname,
            )
            .await
        {
            Ok(()) => stored
                .complete_operation()
                .err()
                .map(|error| error.to_string()),
            Err(error) => Some(error.to_string()),
        };
        if let Some(reason) = &failure {
            stored.mark_failed(reason.clone());
        }
        self.servers.update(&stored).await?;
        if let Some(reason) = failure {
            self.record_outcome(
                AuditEvent::ServerReinstallFailed,
                &stored,
                intent_id,
                AuditOutcome::Failure,
                json!({ "reason": reason }),
            )
            .await?;
            self.record_status_change(&stored, previous, "reinstall_failed")
                .await?;
        } else {
            self.record_outcome(
                AuditEvent::ServerReinstallSucceeded,
                &stored,
                intent_id,
                AuditOutcome::Success,
                json!({ "template": template }),
            )
            .await?;
            self.record_status_change(&stored, previous, "reinstall_completed")
                .await?;
        }
        Ok(())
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
        let intent_id = IntentId::new();
        let previous = stored.status();
        let spec_values = json!({
            "cores": spec.cores(),
            "memory_mb": spec.memory_mb(),
            "disk_gb": spec.disk_gb(),
            "live": live,
        });
        self.record_intent(
            AuditEvent::ServerResizeRequested,
            &stored,
            intent_id,
            spec_values.clone(),
        )
        .await?;
        let Some(provider_id) = stored.provider_id().map(ToOwned::to_owned) else {
            let reason = "the server has no instance on its node".to_owned();
            stored.mark_failed(reason.clone());
            self.servers.update(&stored).await?;
            self.record_outcome(
                AuditEvent::ServerResizeFailed,
                &stored,
                intent_id,
                AuditOutcome::Failure,
                json!({ "reason": reason }),
            )
            .await?;
            self.record_status_change(&stored, previous, "resize_failed")
                .await?;
            return Ok(());
        };
        let gateway = self.gateway.clone();
        let parity: &dyn domain_nodes::NodeGatewayParity = gateway.as_ref();
        let failure = match parity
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
            Ok(()) => stored
                .complete_resize(spec.clone())
                .err()
                .map(|error| error.to_string()),
            Err(error) => Some(error.to_string()),
        };
        if let Some(reason) = &failure {
            stored.mark_failed(reason.clone());
        }
        self.servers.update(&stored).await?;
        if let Some(reason) = failure {
            self.record_outcome(
                AuditEvent::ServerResizeFailed,
                &stored,
                intent_id,
                AuditOutcome::Failure,
                json!({ "reason": reason }),
            )
            .await?;
            self.record_status_change(&stored, previous, "resize_failed")
                .await?;
        } else {
            self.record_outcome(
                AuditEvent::ServerResizeSucceeded,
                &stored,
                intent_id,
                AuditOutcome::Success,
                spec_values,
            )
            .await?;
            self.record_status_change(&stored, previous, "resize_completed")
                .await?;
        }
        Ok(())
    }

    /// Move a server to its pending node, or record the failure.
    #[expect(
        clippy::too_many_lines,
        reason = "migration checks each precondition, records its intent, and audits the outcome"
    )]
    async fn migrate(&self, id: ServerId, live: bool) -> Result<(), DomainError> {
        let Some(mut stored) = self.servers.find_by_id(id).await? else {
            return Ok(());
        };
        if stored.status() != ServerStatus::Migrating {
            return Ok(());
        }
        let intent_id = IntentId::new();
        let previous = stored.status();
        self.record_intent(
            AuditEvent::ServerMigrationRequested,
            &stored,
            intent_id,
            json!({
                "target_node": stored.pending_node().map(|node| node.to_string()),
                "live": live,
            }),
        )
        .await?;
        let Some(target) = stored.pending_node() else {
            let reason = "the migration has no destination".to_owned();
            stored.mark_failed(reason.clone());
            self.servers.update(&stored).await?;
            self.record_outcome(
                AuditEvent::ServerMigrationFailed,
                &stored,
                intent_id,
                AuditOutcome::Failure,
                json!({ "reason": reason }),
            )
            .await?;
            self.record_status_change(&stored, previous, "migration_failed")
                .await?;
            return Ok(());
        };
        let Some(provider_id) = stored.provider_id().map(ToOwned::to_owned) else {
            let reason = "the server has no instance on its node".to_owned();
            stored.mark_failed(reason.clone());
            self.servers.update(&stored).await?;
            self.record_outcome(
                AuditEvent::ServerMigrationFailed,
                &stored,
                intent_id,
                AuditOutcome::Failure,
                json!({ "reason": reason }),
            )
            .await?;
            self.record_status_change(&stored, previous, "migration_failed")
                .await?;
            return Ok(());
        };
        let Some(destination) = self.nodes.find_by_id(target).await? else {
            let reason = "the migration destination is unknown".to_owned();
            stored.mark_failed(reason.clone());
            self.servers.update(&stored).await?;
            self.record_outcome(
                AuditEvent::ServerMigrationFailed,
                &stored,
                intent_id,
                AuditOutcome::Failure,
                json!({ "reason": reason }),
            )
            .await?;
            self.record_status_change(&stored, previous, "migration_failed")
                .await?;
            return Ok(());
        };
        let spec = domain_nodes::gateway::MigrateSpec {
            target_node: destination.name().to_owned(),
            live,
            disk_only: false,
            pool: None,
            format: None,
        };
        let failure = match self
            .gateway
            .migrate(stored.node_id(), &provider_id, &spec)
            .await
        {
            Ok(()) => stored
                .complete_migrate()
                .err()
                .map(|error| error.to_string()),
            Err(error) => {
                let reason = error.to_string();
                stored.fail_migrate(reason.clone());
                Some(reason)
            }
        };
        if let Some(reason) = &failure {
            stored.mark_failed(reason.clone());
        }
        self.servers.update(&stored).await?;
        if let Some(reason) = failure {
            self.record_outcome(
                AuditEvent::ServerMigrationFailed,
                &stored,
                intent_id,
                AuditOutcome::Failure,
                json!({ "reason": reason }),
            )
            .await?;
            self.record_status_change(&stored, previous, "migration_failed")
                .await?;
        } else {
            self.record_outcome(
                AuditEvent::ServerMigrationSucceeded,
                &stored,
                intent_id,
                AuditOutcome::Success,
                json!({ "target_node": target.to_string() }),
            )
            .await?;
            self.record_status_change(&stored, previous, "migration_completed")
                .await?;
        }
        Ok(())
    }

    /// Restore a server from a backup archive, returning it to running.
    #[expect(
        clippy::too_many_lines,
        reason = "restore records an intent, closes the task, and audits both outcomes"
    )]
    async fn restore(
        &self,
        id: ServerId,
        backup_id: Option<uuid::Uuid>,
        archive: &str,
    ) -> Result<(), DomainError> {
        let Some(mut stored) = self.servers.find_by_id(id).await? else {
            let reason = "the server no longer exists".to_owned();
            self.finish_task(
                domain_operations::TaskType::Restore,
                id,
                Err(reason.clone()),
            )
            .await?;
            self.record_missing_server_failure(AuditEvent::ServerRestoreFailed, id, reason)
                .await?;
            return Ok(());
        };
        if stored.status() != ServerStatus::RestoringBackup {
            return Ok(());
        }
        let intent_id = IntentId::new();
        let previous = stored.status();
        self.record_intent(
            AuditEvent::ServerRestoreRequested,
            &stored,
            intent_id,
            json!({
                "archive": archive,
                "backup_id": backup_id.map(|value| value.to_string()),
            }),
        )
        .await?;
        let Some(provider_id) = stored.provider_id().map(ToOwned::to_owned) else {
            let reason = "the server has no instance on its node".to_owned();
            let _ = stored.fail_restore(reason.clone());
            self.servers.update(&stored).await?;
            self.finish_task(
                domain_operations::TaskType::Restore,
                stored.id(),
                Err(reason.clone()),
            )
            .await?;
            self.record_outcome(
                AuditEvent::ServerRestoreFailed,
                &stored,
                intent_id,
                AuditOutcome::Failure,
                json!({ "reason": reason }),
            )
            .await?;
            self.record_status_change(&stored, previous, "restore_failed")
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
                let failure = stored
                    .complete_restore()
                    .err()
                    .map(|error| error.to_string());
                if let Some(reason) = &failure {
                    let _ = stored.fail_restore(reason.clone());
                }
                self.servers.update(&stored).await?;
                if let Some(reason) = failure {
                    self.finish_task(
                        domain_operations::TaskType::Restore,
                        stored.id(),
                        Err(reason.clone()),
                    )
                    .await?;
                    self.record_outcome(
                        AuditEvent::ServerRestoreFailed,
                        &stored,
                        intent_id,
                        AuditOutcome::Failure,
                        json!({ "reason": reason }),
                    )
                    .await?;
                    self.record_status_change(&stored, previous, "restore_failed")
                        .await?;
                } else {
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
                    self.record_outcome(
                        AuditEvent::ServerRestoreSucceeded,
                        &stored,
                        intent_id,
                        AuditOutcome::Success,
                        json!({ "backup_id": backup_id.map(|value| value.to_string()) }),
                    )
                    .await?;
                    self.record_status_change(&stored, previous, "restore_completed")
                        .await?;
                }
                Ok(())
            }
            Err(error) => {
                let reason = error.to_string();
                let _ = stored.fail_restore(reason.clone());
                self.servers.update(&stored).await?;
                self.finish_task(
                    domain_operations::TaskType::Restore,
                    stored.id(),
                    Err(reason.clone()),
                )
                .await?;
                self.record_outcome(
                    AuditEvent::ServerRestoreFailed,
                    &stored,
                    intent_id,
                    AuditOutcome::Failure,
                    json!({ "reason": reason }),
                )
                .await?;
                self.record_status_change(&stored, previous, "restore_failed")
                    .await?;
                Ok(())
            }
        }
    }

    /// Run a control panel or application installer inside the server and
    /// record the installed application only when the installer succeeds.
    #[expect(
        clippy::too_many_lines,
        reason = "application install records an intent, closes the task, and audits each failure"
    )]
    async fn install_application(
        &self,
        server_id: ServerId,
        installer: &str,
        command: &str,
    ) -> Result<(), DomainError> {
        let Some(stored) = self.servers.find_by_id(server_id).await? else {
            let reason = "the server no longer exists".to_owned();
            self.finish_task(
                domain_operations::TaskType::Install,
                server_id,
                Err(reason.clone()),
            )
            .await?;
            self.record_missing_server_failure(
                AuditEvent::ServerInstallationFailed,
                server_id,
                reason,
            )
            .await?;
            return Ok(());
        };
        let intent_id = IntentId::new();
        self.record_intent(
            AuditEvent::ServerInstallationRequested,
            &stored,
            intent_id,
            json!({ "installer": installer }),
        )
        .await?;
        let Some(provider_id) = stored.provider_id().map(ToOwned::to_owned) else {
            let reason = "the server has no instance on its node".to_owned();
            self.finish_task(
                domain_operations::TaskType::Install,
                server_id,
                Err(reason.clone()),
            )
            .await?;
            self.record_outcome(
                AuditEvent::ServerInstallationFailed,
                &stored,
                intent_id,
                AuditOutcome::Failure,
                json!({ "reason": reason }),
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
                    let reason = format!("unknown installer `{installer}`");
                    self.finish_task(
                        domain_operations::TaskType::Install,
                        server_id,
                        Err(reason.clone()),
                    )
                    .await?;
                    self.record_outcome(
                        AuditEvent::ServerInstallationFailed,
                        &stored,
                        intent_id,
                        AuditOutcome::Failure,
                        json!({ "reason": reason }),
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
                self.record_outcome(
                    AuditEvent::ServerInstallationSucceeded,
                    &stored,
                    intent_id,
                    AuditOutcome::Success,
                    json!({ "installer": installer.id, "name": installer.name }),
                )
                .await?;
            }
            Ok(output) => {
                let reason = format!(
                    "the installer exited with {}: {}",
                    output.exit_code,
                    output.stderr.trim()
                );
                self.finish_task(
                    domain_operations::TaskType::Install,
                    server_id,
                    Err(reason.clone()),
                )
                .await?;
                self.record_outcome(
                    AuditEvent::ServerInstallationFailed,
                    &stored,
                    intent_id,
                    AuditOutcome::Failure,
                    json!({ "reason": reason }),
                )
                .await?;
            }
            Err(error) => {
                let reason = error.to_string();
                self.finish_task(
                    domain_operations::TaskType::Install,
                    server_id,
                    Err(reason.clone()),
                )
                .await?;
                self.record_outcome(
                    AuditEvent::ServerInstallationFailed,
                    &stored,
                    intent_id,
                    AuditOutcome::Failure,
                    json!({ "reason": reason }),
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
