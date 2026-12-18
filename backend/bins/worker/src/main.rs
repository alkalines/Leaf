//! Composition root for the job worker: provisioning, deletion, power actions
//! and the node heartbeat.
//!
//! The worker is the only process that talks to an agent for instance work, so
//! the HTTP layer can answer `202` and return. Jobs are durable in Postgres, and
//! every handler is idempotent: a retried job finds the work done.

use std::sync::Arc;
use std::time::Duration;

use agent_client::{AgentPool, NodeAddress, NodeLookup, PkiMaterial};
use anyhow::Context;
use apalis::prelude::WorkerBuilder;
use app_backups::BackupService;
use app_operations::ActivityService;
use app_servers::{ProvisioningService, ScheduleRunner, TokioSleeper};
use app_settings::SettingsService;
use domain_backups::ScheduledBackup;
use domain_nodes::{NodeGateway, NodeRepository};
use domain_servers::job::Job;
use domain_servers::{JobQueue, ServerRepository};
use leaf_config::WorkerConfig;
use leaf_kernel::clock::Clock;
use leaf_kernel::clock::SystemClock;
use leaf_kernel::id::NodeId;
use leaf_kernel::transfer::TransferSigner;
use persistence::{
    PgActivityRepository, PgBackupHostRepository, PgBackupPlanRepository, PgBackupServerRepository,
    PgBackupSettingsRepository, PgNodeRepository, PgScheduleRepository, PgServerRepository,
    PgSettingsRepository, PgTaskRepository, PgTransferBatchRepository, PgTransferRepository,
};
use sea_orm::Database;

#[expect(
    clippy::too_many_lines,
    reason = "the worker main composes repositories, restore recovery, notifications, and the heartbeat in one place"
)]
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = WorkerConfig::load().context("loading the worker config")?;
    leaf_telemetry::init_writing(&config.log_dir, "worker.log")
        .context("initialising the worker log file")?;
    let connection = Database::connect(&config.database_url)
        .await
        .context("connecting to the database")?;

    let pool = sea_orm::sqlx::postgres::PgPoolOptions::new()
        .max_connections(4)
        .connect(&config.database_url)
        .await
        .context("opening the job pool")?;
    let queue: Arc<dyn JobQueue> = Arc::new(
        jobs::ApalisJobQueue::new(pool.clone())
            .await
            .context("opening the job queue")?,
    );

    let nodes = Arc::new(PgNodeRepository::new(connection.clone()));
    let servers: Arc<dyn ServerRepository> = Arc::new(PgServerRepository::new(connection.clone()));

    let material = PkiMaterial::load(std::path::Path::new(&config.pki_dir))
        .context("loading the panel's certificate material")?;
    let lookup = node_lookup(Arc::clone(&nodes));
    let gateway: Arc<dyn NodeGateway> = Arc::new(AgentPool::new(material, lookup));

    let node_repository: Arc<dyn domain_nodes::NodeRepository> = nodes.clone();
    let backups: Arc<dyn domain_backups::BackupRepository> =
        Arc::new(persistence::PgBackupRepository::new(connection.clone()));
    let restores: Arc<dyn domain_backups::RestoreRepository> =
        Arc::new(persistence::PgRestoreRepository::new(connection.clone()));
    let hosts: Arc<dyn domain_backups::BackupHostRepository> =
        Arc::new(persistence::PgBackupHostRepository::new(connection.clone()));
    let logs: Arc<dyn domain_operations::AuditLogRepository> =
        Arc::new(persistence::PgAuditLogRepository::new(connection.clone()));
    let cipher: Arc<dyn leaf_kernel::cipher::SecretCipher> = Arc::new(
        crypto::AeadCipher::new(&config.secret_key).context("building the secret cipher")?,
    );
    let panel_settings = Arc::new(persistence::PgPanelSettingsRepository::new(
        connection.clone(),
    ));
    let mailer: Arc<dyn leaf_kernel::mail::Mailer> = Arc::new(panel_adapters::SmtpMailer::new(
        panel_settings.clone(),
        Arc::clone(&cipher),
    ));
    let notifications: Arc<dyn domain_notifications::Notifier> =
        Arc::new(app_notifications::NotificationService::new(
            Arc::new(persistence::PgUserRepository::new(connection.clone())),
            Arc::new(persistence::PgNotificationPreferenceRepository::new(
                connection.clone(),
            )),
            Arc::new(app_notifications::PanelNotificationSettings::new(
                panel_settings,
            )),
            mailer,
        ));
    let activity: Arc<dyn app_operations::ActivitySink> = Arc::new(ActivityService::new(
        Arc::new(PgActivityRepository::new(connection.clone())),
        Arc::new(SystemClock),
    ));
    let settings = Arc::new(SettingsService::new(Arc::new(PgSettingsRepository::new(
        connection.clone(),
    ))));
    let ports = WorkerPorts {
        connection,
        servers,
        nodes: node_repository,
        gateway: Arc::clone(&gateway),
        backups,
        restores,
        hosts,
        logs,
        queue,
        cipher,
        activity,
        notifications,
        secret_key: config.secret_key.clone(),
    };
    let backup = build_backup_service(&ports);
    let provisioning = Arc::new(build_provisioning_service(&ports));
    provisioning
        .recover_interrupted_installs()
        .await
        .context("recovering interrupted installs")?;
    let schedule_runner = Arc::new(build_schedule_runner(&ports, Arc::clone(&backup)));
    provisioning
        .recover_interrupted_restores()
        .await
        .context("recovering interrupted restores")?;
    let transfers = Arc::new(app_servers::transfer::TransferService::new(
        Arc::clone(&ports.servers),
        Arc::clone(&ports.nodes),
        Arc::new(PgTransferRepository::new(ports.connection.clone())),
        Arc::new(PgTransferBatchRepository::new(ports.connection.clone())),
        Arc::clone(&ports.gateway),
        Arc::clone(&ports.activity),
        Arc::clone(&ports.backups),
        Arc::new(SystemClock),
    ));

    spawn_background(
        nodes,
        gateway,
        Arc::clone(&schedule_runner),
        backup,
        transfers,
        settings,
        &config,
    );

    tracing::info!(
        heartbeat_seconds = config.heartbeat_seconds,
        schedule_poll_seconds = config.schedule_poll_seconds,
        job_poll_interval_ms = config.job_poll_interval_ms,
        "leaf-worker serving"
    );

    run_job_worker(
        pool,
        provisioning,
        schedule_runner,
        config.job_poll_interval_ms,
    )
    .await?;

    Ok(())
}

/// Run the apalis job worker over the shared Postgres pool.
async fn run_job_worker(
    pool: apalis_postgres::PgPool,
    provisioning: Arc<ProvisioningService>,
    schedule_runner: Arc<ScheduleRunner>,
    job_poll_interval_ms: u64,
) -> anyhow::Result<()> {
    // `heartbeat_interval` is how long the backend waits between job fetches, so
    // it is the worker's job latency, not just a liveness setting: the apalis
    // default of 30s makes every queued action feel hung.
    //
    // `with_config` replaces the whole config, and `new` had set the queue to the
    // job type's name, which is how enqueue and dequeue agree on a queue. A fresh
    // `Config::default()` would point the worker at the empty `default` queue and
    // no job would ever run, so the queue is carried over explicitly.
    let storage = apalis_postgres::PostgresStorage::<Job>::new(&pool);
    let storage = storage.clone().with_config(
        storage
            .config()
            .clone()
            .heartbeat_interval(Duration::from_millis(job_poll_interval_ms)),
    );
    let worker = WorkerBuilder::new("leaf-worker")
        .backend(storage)
        .data(provisioning)
        .data(schedule_runner)
        .build(handle);

    worker.run().await.context("running the worker")
}

/// Start the node heartbeat, the schedule ticker, the backup pruner, and the
/// transfer batch driver.
fn spawn_background(
    nodes: Arc<PgNodeRepository>,
    gateway: Arc<dyn NodeGateway>,
    schedule_runner: Arc<ScheduleRunner>,
    backup: Arc<BackupService>,
    transfers: Arc<app_servers::transfer::TransferService>,
    settings: Arc<SettingsService>,
    config: &WorkerConfig,
) {
    let heartbeat = Arc::new(Heartbeat {
        nodes,
        gateway,
        clock: Arc::new(SystemClock),
        interval: Duration::from_secs(config.heartbeat_seconds),
    });
    tokio::spawn({
        let heartbeat = Arc::clone(&heartbeat);

        async move { heartbeat.run().await }
    });
    let schedule_ticker = Arc::new(ScheduleTicker {
        runner: schedule_runner,
        interval: Duration::from_secs(config.schedule_poll_seconds),
    });
    tokio::spawn({
        let schedule_ticker = Arc::clone(&schedule_ticker);

        async move { schedule_ticker.run().await }
    });
    let pruner = Arc::new(BackupPruner {
        service: backup,
        interval: Duration::from_secs(config.backup_prune_seconds.max(1)),
    });
    tokio::spawn({
        let pruner = Arc::clone(&pruner);

        async move { pruner.run().await }
    });
    let batch_driver = Arc::new(TransferBatchTicker {
        service: transfers,
        settings,
        interval: Duration::from_millis(config.job_poll_interval_ms.max(1)),
    });
    tokio::spawn({
        let batch_driver = Arc::clone(&batch_driver);

        async move { batch_driver.run().await }
    });
}

/// The repositories and adapters every worker service shares.
struct WorkerPorts {
    connection: sea_orm::DatabaseConnection,
    servers: Arc<dyn ServerRepository>,
    nodes: Arc<dyn NodeRepository>,
    gateway: Arc<dyn NodeGateway>,
    backups: Arc<dyn domain_backups::BackupRepository>,
    restores: Arc<dyn domain_backups::RestoreRepository>,
    hosts: Arc<dyn domain_backups::BackupHostRepository>,
    logs: Arc<dyn domain_operations::AuditLogRepository>,
    queue: Arc<dyn JobQueue>,
    cipher: Arc<dyn leaf_kernel::cipher::SecretCipher>,
    activity: Arc<dyn app_operations::ActivitySink>,
    notifications: Arc<dyn domain_notifications::Notifier>,
    secret_key: String,
}

fn build_backup_service(ports: &WorkerPorts) -> Arc<BackupService> {
    Arc::new(
        BackupService::new(
            Arc::new(PgBackupServerRepository::new(ports.connection.clone())),
            Arc::new(PgBackupPlanRepository::new(ports.connection.clone())),
            Arc::clone(&ports.backups),
            Arc::clone(&ports.restores),
            Arc::clone(&ports.servers),
            Arc::clone(&ports.queue),
            Arc::new(PgTaskRepository::new(ports.connection.clone())),
            Arc::new(PgBackupHostRepository::new(ports.connection.clone())),
            Arc::new(PgBackupSettingsRepository::new(ports.connection.clone())),
            Arc::clone(&ports.gateway),
            Arc::clone(&ports.cipher),
            Arc::clone(&ports.activity),
            Arc::new(TransferSigner::new(
                ports.secret_key.clone().into_bytes(),
                Arc::new(SystemClock),
                900,
            )),
            Arc::new(SystemClock),
        )
        .with_notifier(Arc::clone(&ports.notifications))
        .with_host_resolver(Arc::new(panel_adapters::SystemHostResolver)),
    )
}

fn build_provisioning_service(ports: &WorkerPorts) -> ProvisioningService {
    ProvisioningService::new(
        Arc::clone(&ports.servers),
        Arc::clone(&ports.nodes),
        Arc::clone(&ports.gateway),
        Arc::clone(&ports.backups),
        Arc::clone(&ports.logs),
        Arc::new(PgTaskRepository::new(ports.connection.clone())),
        Arc::new(persistence::PgInstalledApplicationRepository::new(
            ports.connection.clone(),
        )),
        Arc::new(SystemClock),
        Arc::clone(&ports.restores),
        Arc::clone(&ports.hosts),
        Arc::clone(&ports.cipher),
        Arc::clone(&ports.activity),
    )
    .with_notifier(Arc::clone(&ports.notifications))
}

fn build_schedule_runner(ports: &WorkerPorts, backup: Arc<BackupService>) -> ScheduleRunner {
    let scheduled_backup: Arc<dyn ScheduledBackup> = backup;
    ScheduleRunner::new(
        Arc::new(PgScheduleRepository::new(ports.connection.clone())),
        Arc::clone(&ports.servers),
        Arc::clone(&ports.nodes),
        Arc::clone(&ports.gateway),
        scheduled_backup,
        Arc::new(SystemClock),
        Arc::new(TokioSleeper),
    )
}

/// One job, as apalis calls it.
async fn handle(
    job: Job,
    provisioning: apalis::prelude::Data<Arc<ProvisioningService>>,
    schedules: apalis::prelude::Data<Arc<ScheduleRunner>>,
) -> Result<(), apalis::prelude::BoxDynError> {
    match job {
        Job::RunSchedule { schedule_id } => schedules
            .run(schedule_id)
            .await
            .map_err(|error| format!("the schedule run failed: {error}").into()),
        job => provisioning
            .run(job)
            .await
            .map_err(|error| format!("the job failed: {error}").into()),
    }
}

/// The schedule ticker: every tick, run the schedules whose next run arrived.
struct ScheduleTicker {
    runner: Arc<ScheduleRunner>,
    interval: Duration,
}

impl ScheduleTicker {
    async fn run(&self) {
        let mut tick = tokio::time::interval(self.interval);

        loop {
            tick.tick().await;

            if let Err(error) = self.runner.run_due().await {
                tracing::warn!(%error, "the schedule runner failed");
            }
        }
    }
}

/// The backup pruner: every tick, fail backups left in progress past the
/// configured prune age.
struct BackupPruner {
    service: Arc<BackupService>,
    interval: Duration,
}

impl BackupPruner {
    async fn run(&self) {
        let mut tick = tokio::time::interval(self.interval);

        loop {
            tick.tick().await;

            match self.service.prune_stale_backups().await {
                Ok(pruned) if !pruned.is_empty() => {
                    tracing::info!(count = pruned.len(), "pruned stale backups");
                }
                Ok(_) => {}
                Err(error) => tracing::warn!(%error, "the backup pruner failed"),
            }
        }
    }
}

/// The transfer batch driver: every tick, expire timed-out items and advance
/// active batches.
struct TransferBatchTicker {
    service: Arc<app_servers::transfer::TransferService>,
    settings: Arc<SettingsService>,
    interval: Duration,
}

impl TransferBatchTicker {
    async fn run(&self) {
        let mut tick = tokio::time::interval(self.interval);

        loop {
            tick.tick().await;

            let timeout = match self.settings.refresh_panel_settings().await {
                Ok(settings) => settings.transfer_batch_timeout_minutes(),
                Err(error) => {
                    tracing::warn!(%error, "loading panel settings for transfer batches failed");
                    0
                }
            };
            if let Err(error) = self.service.drive_batches(timeout).await {
                tracing::warn!(%error, "the transfer batch driver failed");
            }
        }
    }
}
/// The node heartbeat: every tick, ask each node's agent who it is and record
/// the answer, which is what turns a node `online`.
struct Heartbeat {
    nodes: Arc<PgNodeRepository>,
    gateway: Arc<dyn NodeGateway>,
    clock: Arc<dyn Clock>,
    interval: Duration,
}

impl Heartbeat {
    async fn run(&self) {
        let mut tick = tokio::time::interval(self.interval);

        loop {
            tick.tick().await;

            if let Err(error) = self.beat().await {
                tracing::warn!(%error, "the node heartbeat failed");
            }
        }
    }

    /// Probe every node once.
    ///
    /// A node whose agent refuses is marked offline; a node in maintenance is
    /// left alone, because only an administrator lifts that.
    async fn beat(&self) -> Result<(), leaf_kernel::error::DomainError> {
        let nodes = NodeRepository::list(self.nodes.as_ref()).await?;

        for mut node in nodes {
            match self.gateway.info(node.id()).await {
                Ok(_) => {
                    node.record_heartbeat(self.clock.as_ref());
                    node.set_status(domain_nodes::NodeStatus::Online);
                }
                Err(_) => node.set_status(domain_nodes::NodeStatus::Offline),
            }

            NodeRepository::update(self.nodes.as_ref(), &node).await?;
        }

        Ok(())
    }
}

/// Resolve a node id to the address its agent listens on.
fn node_lookup(nodes: Arc<PgNodeRepository>) -> Arc<dyn Fn(NodeId) -> NodeLookup + Send + Sync> {
    Arc::new(move |id| {
        let repository = Arc::clone(&nodes);

        Box::pin(async move {
            let node = NodeRepository::find_by_id(repository.as_ref(), id).await?;

            Ok(node.map(|node| NodeAddress {
                host: node.hostname().to_owned(),
                port: node.port(),
                server_name: node.name().to_owned(),
            }))
        })
    })
}
