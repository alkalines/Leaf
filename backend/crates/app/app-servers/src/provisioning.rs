//! `ProvisioningService`: the handlers the worker runs.
//!
//! Every handler is state-driven and idempotent: it reads the server, decides
//! from the record what still has to happen, and writes the outcome. A job that
//! arrives twice finds the work done and does nothing, which is what makes a
//! retried job safe.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::configuration::{ServerConfiguration, ServerConfigurator};
use domain_audit::{AuditContext, AuditEvent, AuditOutcome, AuditSink, AuditSubject};

use domain_backups::{
    BackupHostRepository, BackupId, BackupRepository, BackupServerRepository, RestoreRecord,
    RestoreRepository, RestoreStatus,
};
use domain_nodes::gateway::{InstanceRef, InstanceRequest, PowerAction as NodePowerAction};
use domain_nodes::{BackupStore, NodeGateway};
use domain_notifications::{NotificationEvent, Notifier};
use domain_servers::job::Job;
use domain_servers::{
    INTERRUPTED_BY_RESTART, ObservedLifecycle, PowerAction, Server, ServerKind, ServerOwner,
    ServerRepository, ServerStatus,
};
use leaf_kernel::cipher::SecretCipher;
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

/// The instance a node is asked to create, from the panel's own record and,
/// for a game server, its assembled configuration and egg.
fn instance_request(
    server: &Server,
    configuration: Option<&ServerConfiguration>,
    egg: Option<&domain_eggs::Egg>,
) -> InstanceRequest {
    let extras = crate::configuration::instance_extras(server, configuration, egg);
    InstanceRequest {
        kind: server.kind().as_str().to_owned(),
        cores: server.spec().cores(),
        memory_mb: server.spec().memory_mb(),
        disk_gb: server.spec().disk_gb(),
        image: server.spec().image().to_owned(),
        template_id: server.template_id().map(|id| id.to_string()),
        iso_id: server.iso_id().map(|id| id.to_string()),
        skip_install_scripts: server.skip_install_scripts(),
        extras,
    }
}

/// Turn an install outcome report into a task result.
fn install_outcome(
    outcome: Option<Server>,
    success: serde_json::Value,
    failure: &str,
) -> Result<serde_json::Value, String> {
    match outcome {
        Some(updated)
            if matches!(
                updated.status(),
                ServerStatus::InstallFailed | ServerStatus::ReinstallFailed | ServerStatus::Error
            ) =>
        {
            Err(updated.error_reason().unwrap_or(failure).to_owned())
        }
        Some(_) => Ok(success),
        None => Err("the server no longer exists".to_owned()),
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
    backups: Arc<dyn BackupRepository>,
    restores: Arc<dyn RestoreRepository>,
    hosts: Arc<dyn BackupHostRepository>,
    destinations: Arc<dyn BackupServerRepository>,
    cipher: Arc<dyn SecretCipher>,
    tasks: Arc<dyn domain_operations::TaskRepository>,
    applications: Arc<dyn domain_platform::tools_ports::ApplicationStore>,
    clock: Arc<dyn leaf_kernel::clock::Clock>,
    notifier: Option<Arc<dyn Notifier>>,
    audit: Arc<dyn AuditSink>,
    databases: Arc<app_databases::DatabaseService>,
    configurator: Option<Arc<ServerConfigurator>>,
}

/// The observed progress of a provisioning or install operation, correlated by
/// the operation id the node reported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProvisioningProgress {
    operation_id: String,
    progress: u8,
    step: Option<String>,
    lifecycle: ObservedLifecycle,
}

impl ProvisioningProgress {
    /// The node's operation id the progress belongs to.
    #[must_use]
    pub fn operation_id(&self) -> &str {
        &self.operation_id
    }

    /// The observed progress percentage.
    #[must_use]
    pub fn progress(&self) -> u8 {
        self.progress
    }

    /// The current observed step, when the node reports one.
    #[must_use]
    pub fn step(&self) -> Option<&str> {
        self.step.as_deref()
    }

    /// The observed lifecycle the progress belongs to.
    #[must_use]
    pub fn lifecycle(&self) -> ObservedLifecycle {
        self.lifecycle
    }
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
        backups: Arc<dyn BackupRepository>,
        tasks: Arc<dyn domain_operations::TaskRepository>,
        applications: Arc<dyn domain_platform::tools_ports::ApplicationStore>,
        clock: Arc<dyn leaf_kernel::clock::Clock>,
        restores: Arc<dyn RestoreRepository>,
        hosts: Arc<dyn BackupHostRepository>,
        destinations: Arc<dyn BackupServerRepository>,
        cipher: Arc<dyn SecretCipher>,
        audit: Arc<dyn AuditSink>,
        databases: Arc<app_databases::DatabaseService>,
    ) -> Self {
        Self {
            servers,
            nodes,
            gateway,
            backups,
            restores,
            hosts,
            destinations,
            cipher,
            tasks,
            applications,
            clock,
            notifier: None,
            audit,
            databases,
            configurator: None,
        }
    }

    /// Attach the configurator that assembles a game server's configuration.
    #[must_use]
    pub fn with_configurator(mut self, configurator: Arc<ServerConfigurator>) -> Self {
        self.configurator = Some(configurator);
        self
    }

    /// Attach the notifier used for install, reinstall, and restore events.
    ///
    /// The notifier's contract is infallible, so a delivery failure never
    /// fails the job that triggered it.
    #[must_use]
    pub fn with_notifier(mut self, notifier: Arc<dyn Notifier>) -> Self {
        self.notifier = Some(notifier);
        self
    }

    async fn notify_owner(&self, server: &Server, event: NotificationEvent) {
        if let Some(notifier) = &self.notifier
            && let ServerOwner::User(owner) = server.owner()
        {
            notifier.notify(owner, event).await;
        }
    }

    async fn notify_restore(&self, server: &Server, outcome: Result<(), String>) {
        let event = match outcome {
            Ok(()) => NotificationEvent::RestoreCompleted {
                server_id: server.id(),
                server_name: server.name().to_owned(),
            },
            Err(reason) => NotificationEvent::RestoreFailed {
                server_id: server.id(),
                server_name: server.name().to_owned(),
                reason,
            },
        };
        self.notify_owner(server, event).await;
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
            Job::RunSchedule { .. } => Err(DomainError::unsupported(
                "the worker dispatches schedule runs to the schedule runner",
            )),
            Job::Backup { .. } | Job::RestoreHosted { .. } | Job::Transfer { .. } => Err(
                DomainError::unsupported("the worker dispatches this job to its owning service"),
            ),
            Job::NodeReset { node_id } => {
                self.recover_node_reset(node_id).await?;
                Ok(())
            }
        }
    }
    /// Drive a server to `running`, or to `error` with the reason.
    #[expect(
        clippy::too_many_lines,
        reason = "provisioning drives idempotence, node creation, game installs, and both audit outcomes in one flow"
    )]
    async fn provision(&self, server: Server) -> Result<(), DomainError> {
        let task_type = domain_operations::TaskType::Provision;
        let Some(mut stored) = self.servers.find_by_id(server.id()).await? else {
            // The record was removed while the job was queued; nothing to do.
            self.finish_task(
                task_type,
                server.id(),
                Err("the server no longer exists".to_owned()),
            )
            .await?;
            return Ok(());
        };

        // Idempotence: a retried job finds the work done.
        if stored.status() != ServerStatus::Provisioning {
            let outcome = if stored.status() == ServerStatus::Running {
                Ok(serde_json::json!({ "provider_id": stored.provider_id() }))
            } else {
                Err(stored
                    .error_reason()
                    .unwrap_or("the server is no longer provisioning")
                    .to_owned())
            };
            self.finish_task(task_type, stored.id(), outcome).await?;
            return Ok(());
        }

        self.start_operation_task(task_type, stored.id()).await?;
        self.report_task_progress(task_type, stored.id(), 10)
            .await?;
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

        // A game server enters `installing` before the node creates it: the
        // provider runs the egg install script and starts the process as part
        // of creation, so a failure there is an install failure.
        let game = stored.kind() == ServerKind::Game;
        if game {
            if let Err(error) = stored.start_install() {
                let reason = error.to_string();
                stored.mark_failed(reason.clone());
                self.servers.update(&stored).await?;
                self.finish_task(task_type, stored.id(), Err(reason.clone()))
                    .await?;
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
            self.servers.update(&stored).await?;
        }

        let request = match self.instance_request(&stored).await {
            Ok(request) => request,
            Err(error) => {
                let reason = error.to_string();
                let result = self
                    .fail_provision(task_type, &mut stored, game, reason.clone())
                    .await;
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
                return result;
            }
        };
        let external = match self
            .gateway
            .create_instance(stored.node_id(), &request)
            .await
        {
            Ok(external) => external,
            Err(error) => {
                let reason = error.to_string();
                let result = self
                    .fail_provision(task_type, &mut stored, game, reason.clone())
                    .await;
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
                return result;
            }
        };

        self.report_task_progress(task_type, stored.id(), 60)
            .await?;
        stored.set_provider_id(Some(external.clone()));
        if game {
            let outcome = stored.finish_install();
            if outcome.is_ok() {
                stored.set_installed(true, self.clock.now());
            } else if let Err(error) = &outcome {
                stored.mark_failed(error.to_string());
            }
            self.servers.update(&stored).await?;
            match outcome {
                Ok(()) => {
                    self.finish_task(
                        task_type,
                        stored.id(),
                        Ok(serde_json::json!({ "provider_id": external })),
                    )
                    .await?;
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
                    self.notify_owner(
                        &stored,
                        NotificationEvent::InstallCompleted {
                            server_id: stored.id(),
                            server_name: stored.name().to_owned(),
                        },
                    )
                    .await;
                    self.continue_pending_restore(&mut stored).await?;
                }
                Err(error) => {
                    let reason = error.to_string();
                    self.finish_task(task_type, stored.id(), Err(reason.clone()))
                        .await?;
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
                }
            }
            return Ok(());
        }

        let outcome = stored.mark_running();
        if let Err(error) = &outcome {
            stored.mark_failed(error.to_string());
        }
        self.servers.update(&stored).await?;
        match outcome {
            Ok(()) => {
                self.finish_task(
                    task_type,
                    stored.id(),
                    Ok(serde_json::json!({ "provider_id": external })),
                )
                .await?;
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
                self.notify_owner(
                    &stored,
                    NotificationEvent::InstallCompleted {
                        server_id: stored.id(),
                        server_name: stored.name().to_owned(),
                    },
                )
                .await;
                self.continue_pending_restore(&mut stored).await?;
            }
            Err(error) => {
                let reason = error.to_string();
                self.finish_task(task_type, stored.id(), Err(reason.clone()))
                    .await?;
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
            }
        }
        Ok(())
    }

    /// Build the node's create request, assembling the game configuration
    /// when the worker holds a configurator.
    async fn instance_request(&self, server: &Server) -> Result<InstanceRequest, DomainError> {
        let (configuration, egg) = match (&self.configurator, server.kind()) {
            (Some(configurator), ServerKind::Game) => {
                let configuration = configurator.server_configuration(server).await?;
                let egg = configurator.egg_for(server).await?;
                (Some(configuration), egg)
            }
            _ => (None, None),
        };
        Ok(instance_request(
            server,
            configuration.as_ref(),
            egg.as_ref(),
        ))
    }

    /// Record a provisioning failure: an install failure for a game server, a
    /// general error otherwise.
    async fn fail_provision(
        &self,
        task_type: domain_operations::TaskType,
        stored: &mut Server,
        game: bool,
        reason: String,
    ) -> Result<(), DomainError> {
        if game {
            let _ = stored.fail_install(reason.clone());
            stored.set_installed(false, self.clock.now());
        } else {
            stored.mark_failed(reason.clone());
        }
        self.servers.update(stored).await?;
        self.finish_task(task_type, stored.id(), Err(reason))
            .await?;
        Ok(())
    }

    /// Run the server's install script on its node, honoring the skip flag.
    async fn run_install(&self, server: &Server, provider_id: &str) -> Result<(), DomainError> {
        if server.skip_install_scripts() {
            return Ok(());
        }
        let instance = InstanceRef::parse(server.kind().as_str(), provider_id)?;
        self.gateway
            .run_install_script(server.node_id(), &instance)
            .await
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

        if let Some(provider_id) = stored.provider_id() {
            let instance = InstanceRef::parse(stored.kind().as_str(), provider_id)?;
            match self
                .gateway
                .delete_instance(stored.node_id(), &instance)
                .await
            {
                Ok(()) | Err(DomainError::NotFound { .. }) => {}
                Err(error) => {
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
            }
        }

        self.databases.delete_for_server(id).await?;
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

    /// Push a game server's configuration before asking the node to power it,
    /// so a node that lost its state can restore the server Wings syncs.
    async fn power_outcome(
        &self,
        stored: &Server,
        provider_id: &str,
        action: PowerAction,
    ) -> Result<(), DomainError> {
        if let (Some(configurator), ServerKind::Game) = (&self.configurator, stored.kind()) {
            configurator.apply_configuration(stored).await?;
        }
        let instance = InstanceRef::parse(stored.kind().as_str(), provider_id)?;
        self.gateway
            .power_instance(stored.node_id(), &instance, node_action(action))
            .await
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

        let outcome = self.power_outcome(&stored, &provider_id, action).await;

        match outcome {
            Ok(()) => {
                if !stored.is_suspended() {
                    let transition = match action {
                        PowerAction::Start => stored.mark_running(),
                        PowerAction::Stop | PowerAction::Kill => stored.mark_stopped(),
                        PowerAction::Restart => {
                            if stored.status() == ServerStatus::Running {
                                Ok(())
                            } else {
                                stored.mark_running()
                            }
                        }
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
    #[expect(
        clippy::too_many_lines,
        reason = "reinstall covers idempotence, the node rebuild call, and both audit outcomes"
    )]
    async fn rebuild(
        &self,
        id: ServerId,
        template: &str,
        root_password: &str,
        hostname: Option<&str>,
    ) -> Result<(), DomainError> {
        let task_type = domain_operations::TaskType::Rebuild;
        let Some(mut stored) = self.servers.find_by_id(id).await? else {
            self.finish_task(task_type, id, Err("the server no longer exists".to_owned()))
                .await?;
            return Ok(());
        };
        if stored.status() != ServerStatus::Installing {
            let outcome = if matches!(
                stored.status(),
                ServerStatus::Running | ServerStatus::Stopped | ServerStatus::Suspended
            ) {
                Ok(serde_json::json!({}))
            } else {
                Err(stored
                    .error_reason()
                    .unwrap_or("the server is no longer installing")
                    .to_owned())
            };
            self.finish_task(task_type, id, outcome).await?;
            return Ok(());
        }
        self.start_operation_task(task_type, id).await?;
        self.report_task_progress(task_type, id, 10).await?;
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
            let _ = stored.fail_install(reason.clone());
            self.servers.update(&stored).await?;
            self.finish_task(task_type, id, Err(reason.clone())).await?;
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
        if stored.kind() == ServerKind::Game {
            return self.rebuild_game(&stored, &provider_id).await;
        }
        let instance = InstanceRef::parse(stored.kind().as_str(), &provider_id)?;
        if let Err(error) = self
            .gateway
            .rebuild(
                stored.node_id(),
                &instance,
                template,
                root_password,
                hostname,
            )
            .await
        {
            let reason = error.to_string();
            let _ = stored.fail_install(reason.clone());
            self.servers.update(&stored).await?;
            self.finish_task(task_type, id, Err(reason.clone())).await?;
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
        }
        self.report_task_progress(task_type, id, 80).await?;
        if let Err(error) = stored.finish_install() {
            let reason = error.to_string();
            let _ = stored.fail_install(reason.clone());
            self.servers.update(&stored).await?;
            self.finish_task(task_type, id, Err(reason.clone())).await?;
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
        }
        self.servers.update(&stored).await?;
        self.finish_task(
            task_type,
            id,
            Ok(serde_json::json!({ "template": template })),
        )
        .await?;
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
        self.notify_owner(
            &stored,
            NotificationEvent::ReinstallCompleted {
                server_id: stored.id(),
                server_name: stored.name().to_owned(),
            },
        )
        .await;
        Ok(())
    }

    /// Reinstall a game server through its egg install script.
    async fn rebuild_game(&self, stored: &Server, provider_id: &str) -> Result<(), DomainError> {
        let task_type = domain_operations::TaskType::Rebuild;
        let failure = self
            .run_install(stored, provider_id)
            .await
            .err()
            .map(|error| error.to_string());
        self.report_task_progress(task_type, stored.id(), 80)
            .await?;
        let outcome = self.report_install_outcome(stored.id(), failure).await?;
        let result = install_outcome(outcome, serde_json::json!({}), "the reinstall failed");
        self.finish_task(task_type, stored.id(), result).await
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
        let now = self.clock.now();
        let completed = if let Some(reason) = failure {
            let _ = stored.fail_install(reason);
            stored.set_installed(false, now);
            None
        } else {
            let installed = stored.finish_install().is_ok();
            if installed {
                stored.set_installed(true, now);
            }
            installed.then_some(stored.reinstall_count() > 0)
        };
        self.servers.update(&stored).await?;
        match completed {
            Some(true) => {
                self.notify_owner(
                    &stored,
                    NotificationEvent::ReinstallCompleted {
                        server_id: stored.id(),
                        server_name: stored.name().to_owned(),
                    },
                )
                .await;
            }
            Some(false) => {
                self.notify_owner(
                    &stored,
                    NotificationEvent::InstallCompleted {
                        server_id: stored.id(),
                        server_name: stored.name().to_owned(),
                    },
                )
                .await;
            }
            None => {}
        }
        if completed.is_some() {
            self.continue_pending_restore(&mut stored).await?;
        }
        Ok(Some(stored))
    }

    /// Read a provisioning server's progress from the node's observed state.
    ///
    /// Progress and step come from the observed instance record for the
    /// operation id the node reported; a server that is not provisioning or
    /// installing has no provisioning progress.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn observed_progress(
        &self,
        id: ServerId,
    ) -> Result<Option<ProvisioningProgress>, DomainError> {
        let Some(server) = self.servers.find_by_id(id).await? else {
            return Ok(None);
        };
        if !matches!(
            server.status(),
            ServerStatus::Provisioning | ServerStatus::Installing
        ) {
            return Ok(None);
        }
        let Some(observed) = server.observed_instance() else {
            return Ok(None);
        };
        let Some(operation_id) = observed.operation_id() else {
            return Ok(None);
        };
        Ok(Some(ProvisioningProgress {
            operation_id: operation_id.to_owned(),
            progress: observed.progress().unwrap_or(0),
            step: observed.step().map(ToOwned::to_owned),
            lifecycle: observed.lifecycle(),
        }))
    }

    /// Fail installs interrupted by a node or worker restart.
    ///
    /// Returns the number of servers moved to a failed install state.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn recover_interrupted_installs(&self) -> Result<usize, DomainError> {
        self.recover_interrupted_installs_on(None).await
    }

    /// Fail installs interrupted by a restart of `node`, or by any node when
    /// `node` is `None`.
    async fn recover_interrupted_installs_on(
        &self,
        node: Option<leaf_kernel::id::NodeId>,
    ) -> Result<usize, DomainError> {
        let mut recovered = 0;
        for mut server in self.servers.list().await? {
            if node.is_some_and(|node| server.node_id() != node) {
                continue;
            }
            if server.status() != ServerStatus::Installing {
                continue;
            }
            if server
                .fail_install(format!(
                    "{INTERRUPTED_BY_RESTART}: the node restarted during the install"
                ))
                .is_ok()
            {
                self.servers.update(&server).await?;
                recovered += 1;
            }
        }
        Ok(recovered)
    }

    /// Fail restores interrupted by a node or worker restart.
    ///
    /// Every pending or running restore record becomes failed, and every server
    /// left in the restoring state returns to its prior state.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn recover_interrupted_restores(&self) -> Result<usize, DomainError> {
        self.recover_interrupted_restores_on(None).await
    }

    /// Fail restores interrupted by a restart of `node`, or by any node when
    /// `node` is `None`.
    async fn recover_interrupted_restores_on(
        &self,
        node: Option<leaf_kernel::id::NodeId>,
    ) -> Result<usize, DomainError> {
        let now = self.clock.now();
        let mut recovered = 0;
        for mut restore in self.restores.list_all().await? {
            if !restore.is_in_progress() {
                continue;
            }
            if let Some(node) = node {
                let Some(server) = self.servers.find_by_id(restore.server_id()).await? else {
                    continue;
                };
                if server.node_id() != node {
                    continue;
                }
            }
            restore.fail(
                format!("{INTERRUPTED_BY_RESTART}: the node restarted during the restore"),
                now,
            )?;
            self.restores.update(&restore).await?;
            recovered += 1;
        }
        for mut server in self.servers.list().await? {
            if node.is_some_and(|node| server.node_id() != node) {
                continue;
            }
            if server.status() != ServerStatus::RestoringBackup {
                continue;
            }
            if server
                .fail_restore(format!(
                    "{INTERRUPTED_BY_RESTART}: the node restarted during the restore"
                ))
                .is_ok()
            {
                self.servers.update(&server).await?;
                self.finish_task(
                    domain_operations::TaskType::Restore,
                    server.id(),
                    Err(format!(
                        "{INTERRUPTED_BY_RESTART}: the node restarted during the restore"
                    )),
                )
                .await?;
            }
        }
        Ok(recovered)
    }

    /// Recover work interrupted by a node reset report: fail its installs and
    /// restores and return how many records changed.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn recover_node_reset(
        &self,
        node: leaf_kernel::id::NodeId,
    ) -> Result<usize, DomainError> {
        let installs = self.recover_interrupted_installs_on(Some(node)).await?;
        let restores = self.recover_interrupted_restores_on(Some(node)).await?;
        Ok(installs + restores)
    }

    /// Apply a resize, leaving the server in its prior state or errored.
    #[expect(
        clippy::too_many_lines,
        reason = "resize covers idempotence, the node resize call, and both audit outcomes"
    )]
    async fn resize(
        &self,
        id: ServerId,
        spec: domain_servers::ServerSpec,
    ) -> Result<(), DomainError> {
        let task_type = domain_operations::TaskType::Resize;
        let Some(mut stored) = self.servers.find_by_id(id).await? else {
            self.finish_task(task_type, id, Err("the server no longer exists".to_owned()))
                .await?;
            return Ok(());
        };
        if stored.status() != ServerStatus::Resizing {
            let outcome = if matches!(
                stored.status(),
                ServerStatus::Running | ServerStatus::Stopped | ServerStatus::Suspended
            ) {
                Ok(serde_json::json!({}))
            } else {
                Err(stored
                    .error_reason()
                    .unwrap_or("the server is no longer resizing")
                    .to_owned())
            };
            self.finish_task(task_type, id, outcome).await?;
            return Ok(());
        }
        self.start_operation_task(task_type, id).await?;
        self.report_task_progress(task_type, id, 10).await?;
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
            self.finish_task(task_type, id, Err(reason.clone())).await?;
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
        let instance = InstanceRef::parse(stored.kind().as_str(), &provider_id)?;
        let outcome = match self
            .gateway
            .resize(
                stored.node_id(),
                &instance,
                spec.cores(),
                spec.memory_mb(),
                spec.disk_gb(),
                live,
            )
            .await
        {
            Ok(()) => {
                self.report_task_progress(task_type, id, 80).await?;
                let result = serde_json::json!({
                    "cores": spec.cores(),
                    "memory_mb": spec.memory_mb(),
                    "disk_gb": spec.disk_gb(),
                });
                match stored.complete_resize(spec) {
                    Ok(()) => Ok(result),
                    Err(error) => {
                        let reason = error.to_string();
                        stored.mark_failed(reason.clone());
                        Err(reason)
                    }
                }
            }
            Err(error) => {
                let reason = error.to_string();
                stored.mark_failed(reason.clone());
                Err(reason)
            }
        };
        self.servers.update(&stored).await?;
        let failed = outcome.is_err();
        self.finish_task(task_type, id, outcome).await?;
        if failed {
            let reason = stored
                .error_reason()
                .unwrap_or("the resize failed")
                .to_owned();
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
        let task_type = domain_operations::TaskType::Migrate;
        let Some(mut stored) = self.servers.find_by_id(id).await? else {
            self.finish_task(task_type, id, Err("the server no longer exists".to_owned()))
                .await?;
            return Ok(());
        };
        if stored.status() != ServerStatus::Migrating {
            let outcome = if matches!(
                stored.status(),
                ServerStatus::Running | ServerStatus::Stopped | ServerStatus::Suspended
            ) {
                Ok(serde_json::json!({}))
            } else {
                Err(stored
                    .error_reason()
                    .unwrap_or("the server is no longer migrating")
                    .to_owned())
            };
            self.finish_task(task_type, id, outcome).await?;
            return Ok(());
        }
        self.start_operation_task(task_type, id).await?;
        self.report_task_progress(task_type, id, 10).await?;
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
            self.finish_task(task_type, id, Err(reason.clone())).await?;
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
            self.finish_task(task_type, id, Err(reason.clone())).await?;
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
            self.finish_task(task_type, id, Err(reason.clone())).await?;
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
        let instance = InstanceRef::parse(stored.kind().as_str(), &provider_id)?;
        let failure = match self
            .gateway
            .migrate(stored.node_id(), &instance, &spec)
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
            self.finish_task(task_type, id, Err(reason.clone())).await?;
            self.record_outcome(
                AuditEvent::ServerMigrationFailed,
                &stored,
                intent_id,
                AuditOutcome::Failure,
                json!({ "reason": reason.clone() }),
            )
            .await?;
            self.record_status_change(&stored, previous, "migration_failed")
                .await?;
            let activity = Self::worker_context()
                .activity(AuditEvent::ServerMigrationFail, self.clock.now())
                .with_server(id)
                .with_subject(AuditSubject::server(id, Some(stored.name().to_owned())))
                .with_properties(json!({ "live": live, "reason": reason }));
            self.audit.append_activity(&activity).await?;
        } else {
            self.report_task_progress(task_type, id, 80).await?;
            self.finish_task(
                task_type,
                id,
                Ok(serde_json::json!({
                    "target_node": destination.name(),
                    "live": live,
                })),
            )
            .await?;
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
            let activity = Self::worker_context()
                .activity(AuditEvent::ServerMigrationComplete, self.clock.now())
                .with_server(id)
                .with_subject(AuditSubject::server(id, Some(stored.name().to_owned())))
                .with_properties(json!({ "live": live }));
            self.audit.append_activity(&activity).await?;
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
        let record = self
            .restores
            .list_by_server(stored.id())
            .await?
            .into_iter()
            .rev()
            .find(RestoreRecord::is_in_progress);
        if let Some(mut restore) = record {
            if restore.status() == RestoreStatus::Pending {
                restore.start(self.clock.now())?;
                self.restores.update(&restore).await?;
            }
            return self.execute_restore(&mut stored, &mut restore).await;
        }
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
            self.notify_restore(&stored, Err(reason.clone())).await;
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
        let instance = InstanceRef::parse(stored.kind().as_str(), &provider_id)?;
        match self
            .gateway
            .restore_backup(stored.node_id(), &instance, archive)
            .await
        {
            Ok(()) => {
                let restored = stored.complete_restore().map_err(|error| error.to_string());
                if let Err(reason) = &restored {
                    let _ = stored.fail_restore(reason.clone());
                }
                self.servers.update(&stored).await?;
                if let Err(reason) = &restored {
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
                        json!({ "reason": reason.clone() }),
                    )
                    .await?;
                    self.record_status_change(&stored, previous, "restore_failed")
                        .await?;
                } else {
                    if let Some(backup_id) = backup_id
                        && let Some(mut backup) = self
                            .backups
                            .find_by_id(BackupId::from_uuid(backup_id))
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
                self.notify_restore(&stored, restored).await;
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
                self.notify_restore(&stored, Err(reason.clone())).await;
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

    /// Start the server's pending restore, if it has one, after provisioning.
    async fn continue_pending_restore(&self, server: &mut Server) -> Result<(), DomainError> {
        let Some(mut restore) = self
            .restores
            .list_by_server(server.id())
            .await?
            .into_iter()
            .rev()
            .find(|record| record.status() == RestoreStatus::Pending)
        else {
            return Ok(());
        };
        if let Err(error) = server.begin_restore() {
            let _ = restore.fail(error.to_string(), self.clock.now());
            let _ = self.restores.update(&restore).await;
            return Err(error);
        }
        restore.start(self.clock.now())?;
        self.restores.update(&restore).await?;
        self.servers.update(server).await?;
        self.execute_restore(server, &mut restore).await
    }

    /// Run one started restore against the node and record the outcome.
    async fn execute_restore(
        &self,
        server: &mut Server,
        restore: &mut RestoreRecord,
    ) -> Result<(), DomainError> {
        let Some(provider_id) = server.provider_id().map(ToOwned::to_owned) else {
            return self
                .fail_restore_record(
                    server,
                    restore,
                    "the server has no instance on its node".to_owned(),
                )
                .await;
        };
        let outcome = self.dispatch_restore(server, restore, &provider_id).await;
        match outcome {
            Ok(()) => {
                let completed = server.complete_restore();
                if let Err(error) = &completed {
                    let _ = server.fail_restore(error.to_string());
                }
                self.servers.update(server).await?;
                if let Some(backup_id) = restore.backup_id()
                    && let Some(mut backup) = self.backups.find_by_id(backup_id).await?
                {
                    backup.mark_restored();
                    self.backups.update(&backup).await?;
                }
                restore.complete(self.clock.now())?;
                self.restores.update(restore).await?;
                self.finish_task(
                    domain_operations::TaskType::Restore,
                    server.id(),
                    Ok(serde_json::json!({
                        "backup_id": restore.backup_id().map(|id| id.as_uuid()),
                    })),
                )
                .await?;
                self.notify_restore(server, completed.map_err(|error| error.to_string()))
                    .await;
                Ok(())
            }
            Err(error) => {
                self.fail_restore_record(server, restore, error.to_string())
                    .await
            }
        }
    }

    /// Restore a hosted backup archive from its backup host.
    async fn restore_from_host(
        &self,
        server: &Server,
        restore: &RestoreRecord,
        host_id: domain_backups::BackupHostId,
        provider_id: &str,
    ) -> Result<(), DomainError> {
        let Some(host) = self.hosts.find_by_id(host_id).await? else {
            return Err(DomainError::not_found("backup host"));
        };
        let Some(location) = restore.archive() else {
            return Err(DomainError::conflict("the restore has no archive"));
        };
        let document = self.cipher.decrypt(host.configuration_ciphertext())?;
        let configuration: BTreeMap<String, String> = serde_json::from_str(&document)
            .map_err(|error| DomainError::validation("configuration", error.to_string()))?;
        let store = BackupStore {
            schema: host.schema().as_str().to_owned(),
            configuration,
            location: location.to_owned(),
        };
        let instance = InstanceRef::parse(server.kind().as_str(), provider_id)?;
        if let Some(backup_id) = restore.backup_id() {
            self.gateway
                .restore_backup_from_store(
                    server.node_id(),
                    &instance,
                    &backup_id.to_string(),
                    &store,
                    restore.truncate(),
                )
                .await
        } else {
            self.gateway
                .restore_backup_from_key(server.node_id(), &instance, &store, restore.truncate())
                .await
        }
    }

    /// Ask the node to restore the archive the record names, from its URL,
    /// backup host, legacy destination, or node-local path.
    async fn dispatch_restore(
        &self,
        server: &Server,
        restore: &RestoreRecord,
        provider_id: &str,
    ) -> Result<(), DomainError> {
        let instance = InstanceRef::parse(server.kind().as_str(), provider_id)?;
        if let Some(url) = restore.source_url() {
            return self
                .gateway
                .restore_backup_from_url(server.node_id(), &instance, url, restore.truncate())
                .await;
        }
        if let Some(host_id) = restore.host_id() {
            return self
                .restore_from_host(server, restore, host_id, provider_id)
                .await;
        }
        if let Some(destination_id) = restore.destination_id() {
            return self
                .restore_from_destination(server, restore, destination_id, provider_id)
                .await;
        }
        let Some(archive) = restore.archive() else {
            return Err(DomainError::conflict("the restore has no archive"));
        };
        self.gateway
            .restore_backup(server.node_id(), &instance, archive)
            .await
    }

    /// Restore a legacy destination backup archive through its destination
    /// store.
    async fn restore_from_destination(
        &self,
        server: &Server,
        restore: &RestoreRecord,
        destination_id: domain_backups::BackupServerId,
        provider_id: &str,
    ) -> Result<(), DomainError> {
        let Some(destination) = self.destinations.find_by_id(destination_id).await? else {
            return Err(DomainError::not_found("backup server"));
        };
        let Some(location) = restore.archive() else {
            return Err(DomainError::conflict("the restore has no archive"));
        };
        let credentials = destination
            .credentials_ciphertext()
            .map(|ciphertext| self.cipher.decrypt(ciphertext))
            .transpose()?;
        let store = BackupStore {
            schema: destination.store_schema().to_owned(),
            configuration: destination.store_configuration(credentials.as_deref()),
            location: location.to_owned(),
        };
        let instance = InstanceRef::parse(server.kind().as_str(), provider_id)?;
        if let Some(backup_id) = restore.backup_id() {
            self.gateway
                .restore_backup_from_store(
                    server.node_id(),
                    &instance,
                    &backup_id.to_string(),
                    &store,
                    restore.truncate(),
                )
                .await
        } else {
            self.gateway
                .restore_backup_from_key(server.node_id(), &instance, &store, restore.truncate())
                .await
        }
    }

    /// Record a failed restore on the server, its record, and its task.
    async fn fail_restore_record(
        &self,
        server: &mut Server,
        restore: &mut RestoreRecord,
        reason: String,
    ) -> Result<(), DomainError> {
        let _ = server.fail_restore(reason.clone());
        self.servers.update(server).await?;
        let _ = restore.fail(reason.clone(), self.clock.now());
        self.restores.update(restore).await?;
        self.finish_task(
            domain_operations::TaskType::Restore,
            server.id(),
            Err(reason.clone()),
        )
        .await?;
        self.notify_restore(server, Err(reason)).await;
        Ok(())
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
        let instance = InstanceRef::parse(stored.kind().as_str(), &provider_id)?;
        let outcome = self
            .gateway
            .exec(
                stored.node_id(),
                &instance,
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

    /// Start the active task for a server operation, creating it when absent.
    async fn start_operation_task(
        &self,
        task_type: domain_operations::TaskType,
        server_id: ServerId,
    ) -> Result<(), DomainError> {
        crate::tasks::start(
            self.tasks.as_ref(),
            self.clock.as_ref(),
            task_type,
            domain_operations::TaskSubject::Server(server_id),
            None,
        )
        .await
        .map(|_| ())
    }

    /// Record progress on the active task for a server operation.
    async fn report_task_progress(
        &self,
        task_type: domain_operations::TaskType,
        server_id: ServerId,
        percent: u8,
    ) -> Result<(), DomainError> {
        crate::tasks::report_progress(
            self.tasks.as_ref(),
            self.clock.as_ref(),
            task_type,
            domain_operations::TaskSubject::Server(server_id),
            percent,
        )
        .await
    }

    /// Close the server's active task of one type with the outcome.
    async fn finish_task(
        &self,
        task_type: domain_operations::TaskType,
        server_id: ServerId,
        outcome: Result<serde_json::Value, String>,
    ) -> Result<(), DomainError> {
        crate::tasks::finish(
            self.tasks.as_ref(),
            self.clock.as_ref(),
            task_type,
            domain_operations::TaskSubject::Server(server_id),
            outcome,
        )
        .await
    }
}
