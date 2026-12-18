//! `OperationsService`: tasks, cancellation, bulk operations, audit logs, and
//! monitoring with CPU-threshold auto-suspension.

pub mod activity;
pub mod webhooks;

use std::collections::BTreeMap;
use std::sync::Arc;

pub use activity::{ActivityDraft, ActivityService, ActivitySink, NodeActivityEvent};
pub use domain_operations::ActivitySubject;
use domain_operations::{
    Alert, AlertId, AlertKind, AlertSeverity, AuditLogEntry, AuditLogFilter, AuditLogId,
    AuditLogKind, AuditLogRepository, AutoSuspendOutcome, BulkAction, BulkOperationReport,
    CpuAutoSuspendPolicy, MonitoringRepository, MonitoringSample, MonitoringSampleId, Task,
    TaskFilter, TaskId, TaskRepository, TaskSubject, TaskType,
};
use domain_platform::{EmailTemplateKind, TemplateMailer};
use domain_servers::{Server, ServerOwner, ServerRepository, ServerStatus};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};
pub use webhooks::{
    DisabledDispatcher, HttpWebhookDispatcher, SendOutcome, WebhookDispatcher, WebhookService,
    WebhookType,
};

/// Task, audit, and monitoring use cases.
pub struct OperationsService {
    tasks: Arc<dyn TaskRepository>,
    logs: Arc<dyn AuditLogRepository>,
    monitoring: Arc<dyn MonitoringRepository>,
    servers: Arc<dyn ServerRepository>,
    template_mailer: Option<Arc<dyn TemplateMailer>>,
}

impl OperationsService {
    /// Build the service over its ports.
    #[must_use]
    pub fn new(
        tasks: Arc<dyn TaskRepository>,
        logs: Arc<dyn AuditLogRepository>,
        monitoring: Arc<dyn MonitoringRepository>,
        servers: Arc<dyn ServerRepository>,
    ) -> Self {
        Self {
            tasks,
            logs,
            monitoring,
            servers,
            template_mailer: None,
        }
    }

    /// Attach the mailer that renders and sends operational system messages.
    #[must_use]
    pub fn with_template_mailer(mut self, mailer: Arc<dyn TemplateMailer>) -> Self {
        self.template_mailer = Some(mailer);
        self
    }

    async fn send_server_template(
        &self,
        server: &Server,
        kind: EmailTemplateKind,
        variables: BTreeMap<String, String>,
    ) {
        let Some(mailer) = &self.template_mailer else {
            return;
        };
        let ServerOwner::User(owner) = server.owner() else {
            return;
        };
        mailer.send_template(owner, kind, variables).await;
    }

    async fn send_cpu_template(&self, server: &Server, kind: EmailTemplateKind, value: f64) {
        let mut variables = BTreeMap::new();
        variables.insert(
            "hostname".to_owned(),
            server
                .hostname()
                .unwrap_or_else(|| server.name())
                .to_owned(),
        );
        variables.insert("usage".to_owned(), format!("{value}%"));
        self.send_server_template(server, kind, variables).await;
    }

    async fn send_task_failure(&self, task: &Task) {
        let Some(mailer) = &self.template_mailer else {
            return;
        };
        let recipient = match task.actor() {
            Some(actor) => Some(actor),
            None => match task.subject() {
                TaskSubject::Server(server_id) => match self.servers.find_by_id(server_id).await {
                    Ok(Some(server)) => match server.owner() {
                        ServerOwner::User(owner) => Some(owner),
                        ServerOwner::Organization(_) => None,
                    },
                    Ok(None) => None,
                    Err(error) => {
                        tracing::warn!(
                            task = %task.id(),
                            error = %error,
                            "could not read the server owner for a task failure email"
                        );
                        None
                    }
                },
                _ => None,
            },
        };
        let Some(recipient) = recipient else {
            return;
        };
        let mut variables = BTreeMap::new();
        variables.insert("name".to_owned(), task.task_type().as_str().to_owned());
        variables.insert("status".to_owned(), task.status().as_str().to_owned());
        variables.insert(
            "error".to_owned(),
            task.error().unwrap_or_default().to_owned(),
        );
        mailer
            .send_template(recipient, EmailTemplateKind::TaskFailure, variables)
            .await;
    }

    /// Queue a task.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn queue_task(
        &self,
        task_type: TaskType,
        subject: TaskSubject,
        actor: Option<UserId>,
        now: jiff::Timestamp,
    ) -> Result<Task, DomainError> {
        let task = Task::queued(TaskId::new(), task_type, subject, actor, now);
        self.tasks.create(&task).await?;
        Ok(task)
    }

    /// A task by id.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown task.
    pub async fn task(&self, id: TaskId) -> Result<Task, DomainError> {
        self.tasks
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("task"))
    }

    /// Tasks matching a filter.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_tasks(&self, filter: &TaskFilter) -> Result<Vec<Task>, DomainError> {
        self.tasks.list(filter).await
    }

    /// Start a queued task.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown task and
    /// [`DomainError::Conflict`] when it is not queued.
    pub async fn start_task(&self, id: TaskId, now: jiff::Timestamp) -> Result<Task, DomainError> {
        let mut task = self.task(id).await?;
        task.start(now)?;
        self.tasks.update(&task).await?;
        Ok(task)
    }

    /// Record progress on a running task.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown task and
    /// [`DomainError::Conflict`] when it is not running.
    pub async fn report_progress(&self, id: TaskId, percent: u8) -> Result<Task, DomainError> {
        let mut task = self.task(id).await?;
        task.report_progress(percent)?;
        self.tasks.update(&task).await?;
        Ok(task)
    }

    /// Complete a running task.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown task and
    /// [`DomainError::Conflict`] when it is not running.
    pub async fn succeed_task(
        &self,
        id: TaskId,
        result: serde_json::Value,
        now: jiff::Timestamp,
    ) -> Result<Task, DomainError> {
        let mut task = self.task(id).await?;
        task.succeed(result, now)?;
        self.tasks.update(&task).await?;
        Ok(task)
    }

    /// Fail a running task.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown task and
    /// [`DomainError::Conflict`] when it is not running.
    pub async fn fail_task(
        &self,
        id: TaskId,
        reason: String,
        now: jiff::Timestamp,
    ) -> Result<Task, DomainError> {
        let mut task = self.task(id).await?;
        task.fail(reason, now)?;
        self.tasks.update(&task).await?;
        self.send_task_failure(&task).await;
        Ok(task)
    }

    /// Cancel a task whose operation can be stopped.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown task and
    /// [`DomainError::Conflict`] when it has finished or cannot be stopped.
    pub async fn cancel_task(&self, id: TaskId, now: jiff::Timestamp) -> Result<Task, DomainError> {
        let mut task = self.task(id).await?;
        task.cancel(now)?;
        self.tasks.update(&task).await?;
        Ok(task)
    }

    /// Apply a bulk action to several servers, recording a task per accepted
    /// server and a failure per refused one.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn bulk_action(
        &self,
        action: BulkAction,
        servers: &[ServerId],
        actor: UserId,
        now: jiff::Timestamp,
    ) -> Result<BulkOperationReport, DomainError> {
        let mut report = BulkOperationReport::new(action);
        for server_id in servers {
            let Some(mut server) = self.servers.find_by_id(*server_id).await? else {
                report.record_failure(*server_id, "server not found");
                continue;
            };
            let outcome = match action {
                BulkAction::Start => server.mark_running(),
                BulkAction::Stop | BulkAction::Poweroff => server.mark_stopped(),
                BulkAction::Restart => server.mark_stopped().and_then(|()| server.mark_running()),
                BulkAction::Suspend => server.suspend(),
                BulkAction::Unsuspend => {
                    server.unsuspend();
                    Ok(())
                }
                BulkAction::Delete => server.mark_deleting(),
                BulkAction::FirewallApply => Ok(()),
            };
            match outcome {
                Ok(()) => {
                    self.servers.update(&server).await?;
                    let task = Task::queued(
                        TaskId::new(),
                        task_type_for(action),
                        TaskSubject::Server(*server_id),
                        Some(actor),
                        now,
                    );
                    self.tasks.create(&task).await?;
                    report.record_task(*server_id, task.id());
                }
                Err(error) => report.record_failure(*server_id, error.to_string()),
            }
        }
        Ok(report)
    }

    /// Append an audit log entry.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank action.
    #[expect(
        clippy::too_many_arguments,
        reason = "an audit entry carries the full record as one value"
    )]
    pub async fn log(
        &self,
        kind: AuditLogKind,
        actor: Option<UserId>,
        action: String,
        subject: Option<String>,
        parameters: serde_json::Value,
        success: bool,
        now: jiff::Timestamp,
    ) -> Result<AuditLogEntry, DomainError> {
        let entry = AuditLogEntry::new(
            AuditLogId::new(),
            kind,
            actor,
            action,
            subject,
            parameters,
            success,
            now,
        )?;
        self.logs.append(&entry).await?;
        Ok(entry)
    }

    /// Audit log entries matching a filter.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn logs(&self, filter: &AuditLogFilter) -> Result<Vec<AuditLogEntry>, DomainError> {
        self.logs.list(filter).await
    }

    /// Prune entries older than a cutoff.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn prune_logs(&self, cutoff: jiff::Timestamp) -> Result<u64, DomainError> {
        self.logs.prune_before(cutoff).await
    }

    /// Record a node monitoring sample.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank metric or non-finite
    /// value.
    pub async fn record_node_sample(
        &self,
        node: NodeId,
        metric: String,
        value: f64,
        now: jiff::Timestamp,
    ) -> Result<MonitoringSample, DomainError> {
        let sample = MonitoringSample::new(
            MonitoringSampleId::new(),
            Some(node),
            None,
            metric,
            value,
            now,
        )?;
        self.monitoring.append_sample(&sample).await?;
        Ok(sample)
    }

    /// Record a server monitoring sample and evaluate the CPU auto-suspend
    /// policy, suspending the server when the policy decides to.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank metric or non-finite
    /// value, and propagates storage failures.
    pub async fn record_server_sample(
        &self,
        server: ServerId,
        metric: String,
        value: f64,
        policy: &CpuAutoSuspendPolicy,
        sustained_minutes: u32,
        now: jiff::Timestamp,
    ) -> Result<MonitoringSample, DomainError> {
        let sample = MonitoringSample::new(
            MonitoringSampleId::new(),
            None,
            Some(server),
            metric.clone(),
            value,
            now,
        )?;
        self.monitoring.append_sample(&sample).await?;

        if metric == "cpu" {
            let outcome = policy.evaluate(
                sustained_minutes,
                value >= f64::from(policy.threshold_percent()),
            );
            match outcome {
                AutoSuspendOutcome::Warn => {
                    if let Some(record) = self.servers.find_by_id(server).await? {
                        self.send_cpu_template(
                            &record,
                            EmailTemplateKind::AutoSuspendWarning,
                            value,
                        )
                        .await;
                    }
                }
                AutoSuspendOutcome::Suspend => {
                    if let Some(mut record) = self.servers.find_by_id(server).await?
                        && record.status() == ServerStatus::Running
                    {
                        record.suspend()?;
                        self.servers.update(&record).await?;
                        let alert = Alert::raise(
                            AlertId::new(),
                            AlertKind::CpuAutoSuspend,
                            AlertSeverity::Critical,
                            None,
                            Some(server),
                            format!(
                                "CPU above {}% for {} minutes; server suspended",
                                policy.threshold_percent(),
                                sustained_minutes
                            ),
                            now,
                        );
                        self.monitoring.save_alert(&alert).await?;
                        self.send_cpu_template(&record, EmailTemplateKind::AutoSuspended, value)
                            .await;
                    }
                }
                AutoSuspendOutcome::Nothing | AutoSuspendOutcome::AlertOnly => {}
            }
        }
        Ok(sample)
    }

    /// Node samples for a metric in a time range.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn node_samples(
        &self,
        node: NodeId,
        metric: &str,
        from: jiff::Timestamp,
        to: jiff::Timestamp,
    ) -> Result<Vec<MonitoringSample>, DomainError> {
        self.monitoring
            .list_node_samples(node, metric, from, to)
            .await
    }

    /// Server samples for a metric in a time range.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn server_samples(
        &self,
        server: ServerId,
        metric: &str,
        from: jiff::Timestamp,
        to: jiff::Timestamp,
    ) -> Result<Vec<MonitoringSample>, DomainError> {
        self.monitoring
            .list_server_samples(server, metric, from, to)
            .await
    }

    /// Raise an alert.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn raise_alert(&self, alert: Alert) -> Result<Alert, DomainError> {
        self.monitoring.save_alert(&alert).await?;
        Ok(alert)
    }

    /// Alerts raised at or after `since`.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn alerts(&self, since: Option<jiff::Timestamp>) -> Result<Vec<Alert>, DomainError> {
        self.monitoring.list_alerts(since).await
    }

    /// Acknowledge an alert.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown alert and
    /// [`DomainError::Conflict`] when already acknowledged.
    pub async fn acknowledge_alert(
        &self,
        id: AlertId,
        actor: UserId,
        now: jiff::Timestamp,
    ) -> Result<Alert, DomainError> {
        let mut alert = self
            .monitoring
            .find_alert(id)
            .await?
            .ok_or_else(|| DomainError::not_found("alert"))?;
        alert.acknowledge(actor, now)?;
        self.monitoring.save_alert(&alert).await?;
        Ok(alert)
    }
}

/// The task type a bulk action creates.
fn task_type_for(action: BulkAction) -> TaskType {
    match action {
        BulkAction::Start | BulkAction::Stop | BulkAction::Restart | BulkAction::Poweroff => {
            TaskType::Resize
        }
        BulkAction::Suspend | BulkAction::Unsuspend => TaskType::Migrate,
        BulkAction::Delete => TaskType::Convert,
        BulkAction::FirewallApply => TaskType::FirewallApply,
    }
}
