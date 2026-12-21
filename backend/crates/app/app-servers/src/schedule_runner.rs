//! `ScheduleRunner`: the worker side of per-server cron schedules.
//!
//! The runner scans due schedules, claims each with the processing flag,
//! executes the tasks in sequence order with their offsets, and releases the
//! flag even when a task fails or the server is in a conflict state.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use domain_backups::ScheduledBackup;
use domain_extensions::{ExtensionExecutor, ExtensionPointRegistry};
use domain_nodes::gateway::{InstanceRef, InstanceState, PowerAction as NodePowerAction};
use domain_nodes::{NodeGateway, NodeRepository, NodeStatus};
use domain_servers::{
    PowerAction, Schedule, ScheduleRepository, ScheduleTask, Server, ServerRepository, ServerStatus,
};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::ScheduleId;

/// Waits between a schedule start and a task's offset.
#[async_trait]
pub trait Sleeper: Send + Sync {
    /// Sleep for `duration`.
    async fn sleep(&self, duration: Duration);
}

/// The host sleeper.
#[derive(Debug, Clone, Copy, Default)]
pub struct TokioSleeper;

#[async_trait]
impl Sleeper for TokioSleeper {
    async fn sleep(&self, duration: Duration) {
        tokio::time::sleep(duration).await;
    }
}

/// Runs due schedules and manual schedule runs against their nodes.
pub struct ScheduleRunner {
    schedules: Arc<dyn ScheduleRepository>,
    servers: Arc<dyn ServerRepository>,
    nodes: Arc<dyn NodeRepository>,
    gateway: Arc<dyn NodeGateway>,
    backups: Arc<dyn ScheduledBackup>,
    extensions: Option<Arc<ExtensionPointRegistry>>,
    extension_executor: Option<Arc<dyn ExtensionExecutor>>,
    clock: Arc<dyn Clock>,
    sleeper: Arc<dyn Sleeper>,
}

impl ScheduleRunner {
    /// Build the runner over its ports.
    #[must_use]
    pub fn new(
        schedules: Arc<dyn ScheduleRepository>,
        servers: Arc<dyn ServerRepository>,
        nodes: Arc<dyn NodeRepository>,
        gateway: Arc<dyn NodeGateway>,
        backups: Arc<dyn ScheduledBackup>,
        clock: Arc<dyn Clock>,
        sleeper: Arc<dyn Sleeper>,
    ) -> Self {
        Self {
            schedules,
            servers,
            nodes,
            gateway,
            backups,
            extensions: None,
            extension_executor: None,
            clock,
            sleeper,
        }
    }

    /// Dispatch extension-contributed task actions through `executor`, resolving
    /// the owning extension from `registry`.
    #[must_use]
    pub fn with_extensions(
        mut self,
        registry: Arc<ExtensionPointRegistry>,
        executor: Arc<dyn ExtensionExecutor>,
    ) -> Self {
        self.extensions = Some(registry);
        self.extension_executor = Some(executor);
        self
    }

    /// Run every schedule whose next run time has arrived.
    ///
    /// An inactive schedule is skipped and its next run time advances. A
    /// schedule already processing is left alone so no second run starts.
    ///
    /// # Errors
    ///
    /// Propagates storage failures. Task failures end the schedule and are not
    /// returned as errors.
    pub async fn run_due(&self) -> Result<(), DomainError> {
        let now = self.clock.now();
        for schedule in self.schedules.list_due(now).await? {
            self.tick(schedule, false).await?;
        }
        Ok(())
    }

    /// Run one schedule immediately, regardless of its active flag.
    ///
    /// # Errors
    ///
    /// Propagates storage failures. An unknown schedule is a no-op.
    pub async fn run(&self, id: ScheduleId) -> Result<(), DomainError> {
        let Some(schedule) = self.schedules.find_by_id(id).await? else {
            return Ok(());
        };
        self.tick(schedule, true).await
    }

    async fn tick(&self, mut schedule: Schedule, manual: bool) -> Result<(), DomainError> {
        if schedule.is_processing() {
            return Ok(());
        }
        let started = self.clock.now();
        if !manual && !schedule.is_active() {
            schedule.advance_next_run(started)?;
            self.schedules.update(&schedule).await?;
            return Ok(());
        }

        if !self.schedules.claim_processing(schedule.id()).await? {
            return Ok(());
        }
        schedule.begin_processing()?;

        let outcome = self.run_tasks(&schedule).await;

        schedule.finish_processing();
        if !manual {
            schedule.advance_next_run(started)?;
        }
        self.schedules.update(&schedule).await?;

        outcome
    }

    async fn run_tasks(&self, schedule: &Schedule) -> Result<(), DomainError> {
        let Some(server) = self.servers.find_by_id(schedule.server_id()).await? else {
            return Ok(());
        };
        if schedule.is_online_only() && !self.server_online(&server).await {
            return Ok(());
        }

        let tasks = self.schedules.list_tasks(schedule.id()).await?;
        let started = self.clock.now();
        for task in tasks {
            self.wait_for_offset(started, &task).await;

            let Some(server) = self.servers.find_by_id(schedule.server_id()).await? else {
                return Ok(());
            };
            if task.is_queued() && self.in_conflict(&server).await? {
                return Ok(());
            }

            let outcome = self.run_task(&server, &task).await;
            match &outcome {
                Ok(()) => tracing::info!(
                    server = %server.id(),
                    action = task.action(),
                    "schedule task completed"
                ),
                Err(error) => tracing::warn!(
                    server = %server.id(),
                    action = task.action(),
                    %error,
                    "schedule task failed"
                ),
            }
            if outcome.is_err() && !task.continue_on_failure() {
                return Ok(());
            }
        }
        Ok(())
    }

    async fn wait_for_offset(&self, started: jiff::Timestamp, task: &ScheduleTask) {
        let target = started.as_second() + i64::from(task.offset_seconds());
        let remaining = target - self.clock.now().as_second();
        if remaining > 0 {
            let seconds = u64::try_from(remaining).unwrap_or(0);
            self.sleeper.sleep(Duration::from_secs(seconds)).await;
        }
    }

    /// Online-only schedules require the node to report the instance running.
    async fn server_online(&self, server: &Server) -> bool {
        let Some(provider_id) = server.provider_id() else {
            return false;
        };
        let Ok(instance) = InstanceRef::parse(server.kind().as_str(), provider_id) else {
            return false;
        };
        matches!(
            self.gateway
                .instance_state(server.node_id(), &instance)
                .await,
            Ok(InstanceState::Running)
        )
    }

    async fn in_conflict(&self, server: &Server) -> Result<bool, DomainError> {
        if server.is_conflict() {
            return Ok(true);
        }
        let node = self.nodes.find_by_id(server.node_id()).await?;
        Ok(node.is_some_and(|node| node.status() == NodeStatus::Maintenance))
    }

    async fn run_task(&self, server: &Server, task: &ScheduleTask) -> Result<(), String> {
        match task.action().trim() {
            "power" => self.run_power(server, task.payload()).await,
            "command" => self.run_command(server, task.payload()).await,
            "delete_files" => self.run_delete_files(server, task.payload()).await,
            "backup" => self
                .backups
                .run_scheduled_backup(server.id())
                .await
                .map_err(|error| error.to_string()),
            other => self.run_extension_task(other, task.payload()),
        }
    }

    fn run_extension_task(&self, action: &str, payload: &str) -> Result<(), String> {
        let Some(registry) = &self.extensions else {
            return Err(format!(
                "no executor is registered for task action `{action}`"
            ));
        };
        let Some(executor) = &self.extension_executor else {
            return Err(format!(
                "no executor is registered for task action `{action}`"
            ));
        };
        let Some((extension, _)) = registry.task_type(action) else {
            return Err(format!(
                "no executor is registered for task action `{action}`"
            ));
        };
        executor
            .execute_task(&extension, action, payload)
            .map_err(|error| error.to_string())
    }

    async fn run_power(&self, server: &Server, payload: &str) -> Result<(), String> {
        let action = match payload.trim() {
            "start" => PowerAction::Start,
            "stop" => PowerAction::Stop,
            "restart" => PowerAction::Restart,
            "kill" => PowerAction::Kill,
            other => return Err(format!("unknown power action `{other}`")),
        };
        let provider_id = server
            .provider_id()
            .ok_or_else(|| "the server has no instance on its node".to_owned())?;
        let instance = InstanceRef::parse(server.kind().as_str(), provider_id)
            .map_err(|error| error.to_string())?;
        self.gateway
            .power_instance(server.node_id(), &instance, node_action(action))
            .await
            .map_err(|error| error.to_string())?;

        let mut stored = self
            .servers
            .find_by_id(server.id())
            .await
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "the server no longer exists".to_owned())?;
        match action {
            PowerAction::Start => {
                let _ = stored.mark_running();
            }
            PowerAction::Restart => {
                if stored.status() != ServerStatus::Running {
                    let _ = stored.mark_running();
                }
            }
            PowerAction::Stop | PowerAction::Kill => {
                let _ = stored.mark_stopped();
            }
        }
        self.servers
            .update(&stored)
            .await
            .map_err(|error| error.to_string())
    }

    async fn run_command(&self, server: &Server, command: &str) -> Result<(), String> {
        let provider_id = server
            .provider_id()
            .ok_or_else(|| "the server has no instance on its node".to_owned())?;
        let instance = InstanceRef::parse(server.kind().as_str(), provider_id)
            .map_err(|error| error.to_string())?;
        let output = self
            .gateway
            .exec(
                server.node_id(),
                &instance,
                &["sh".to_owned(), "-c".to_owned(), command.to_owned()],
            )
            .await
            .map_err(|error| error.to_string())?;
        if output.exit_code == 0 {
            Ok(())
        } else {
            Err(format!(
                "the command exited with {}: {}",
                output.exit_code,
                output.stderr.trim()
            ))
        }
    }

    async fn run_delete_files(&self, server: &Server, payload: &str) -> Result<(), String> {
        let provider_id = server
            .provider_id()
            .ok_or_else(|| "the server has no instance on its node".to_owned())?;
        let instance = InstanceRef::parse(server.kind().as_str(), provider_id)
            .map_err(|error| error.to_string())?;
        let paths: Vec<String> = payload
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        if paths.is_empty() {
            return Err("the delete_files payload has no paths".to_owned());
        }
        self.gateway
            .delete_files(server.node_id(), &instance, &paths)
            .await
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
}

fn node_action(action: PowerAction) -> NodePowerAction {
    match action {
        PowerAction::Start => NodePowerAction::Start,
        PowerAction::Stop => NodePowerAction::Stop,
        PowerAction::Restart => NodePowerAction::Restart,
        PowerAction::Kill => NodePowerAction::Kill,
    }
}
