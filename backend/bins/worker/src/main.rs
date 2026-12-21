//! Composition root for the job worker: provisioning, deletion, power actions
//! and the node heartbeat.
//!
//! The worker is the only process that talks to an agent for instance work, so
//! the HTTP layer can answer `202` and return. Jobs are durable in Postgres, and
//! every handler is idempotent: a retried job finds the work done.

use std::sync::Arc;
use std::time::Duration;

use agent_client::{
    AgentEventChannel, AgentPool, AgentTunnelTransport, NodeAddress, NodeLookup,
    PanelNodeEventHandler, PkiMaterial,
};
use anyhow::Context;
use apalis::prelude::WorkerBuilder;
use app_audit::{ActivityIngestionService, AuditService};
use app_backups::BackupService;
use app_extensions::BackgroundTaskRunner;
use app_mounts::MountService;
use app_nodes::NodeService;
use app_operations::{HttpWebhookDispatcher, WebhookAuditSink, WebhookService};
use app_servers::configuration::ServerConfigurator;
use app_servers::transfer::TransferService;
use app_servers::transfer_relay::{PanelTransferRelay, TransferEventChannel, TransferRelay};
use app_servers::{
    NodePqKeySource, NodeReportService, ProvisioningService, ScheduleRunner, TokioSleeper,
};
use app_settings::SettingsService;
use domain_audit::{AuditRepository, AuditSink, AuditUnitOfWork};
use domain_backups::{BackupId, RestoreId, ScheduledBackup};
use domain_extensions::{ExtensionExecutor, ExtensionPointRegistry};
use domain_nodes::{
    NodeCertificateAuthority, NodeGateway, NodeGrantSigner, NodePqPublicKey, NodeRepository,
};
use domain_organizations::OrganizationRepository;
use domain_servers::job::Job;
use domain_servers::{JobQueue, ServerRepository};
use domain_settings::SettingsRepository;
use leaf_config::WorkerConfig;
use leaf_kernel::clock::Clock;
use leaf_kernel::clock::SystemClock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use leaf_kernel::transfer::TransferSigner;
use persistence::{
    PgAuditRepository, PgAuditSink, PgAuditUnitOfWork, PgBackupHostRepository,
    PgBackupPlanRepository, PgBackupServerRepository, PgBackupSettingsRepository, PgEggRepository,
    PgEggVariableRepository, PgEmailTemplateRepository, PgMountRepository, PgNodeRepository,
    PgOrganizationRepository, PgPanelSettingsRepository, PgPendingUploadRepository,
    PgScheduleRepository, PgServerRepository, PgSettingsRepository, PgTaskRepository,
    PgTransferBatchRepository, PgTransferRepository, PgWebhookRepository,
};
use plugin_host::{ExtensionHostAdapter, HostConfig};
use sea_orm::Database;
use semver::Version;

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

    let audit_repository: Arc<dyn AuditRepository> =
        Arc::new(PgAuditRepository::new(connection.clone()));
    let base_sink: Arc<dyn AuditSink> = Arc::new(PgAuditSink::new(connection.clone()));
    let audit_unit: Arc<dyn AuditUnitOfWork> = Arc::new(PgAuditUnitOfWork::new(connection.clone()));
    let organizations: Arc<dyn OrganizationRepository> =
        Arc::new(PgOrganizationRepository::new(connection.clone()));
    let material = PkiMaterial::load(std::path::Path::new(&config.pki_dir))
        .context("loading the panel's certificate material")?;
    let lookup = node_lookup(Arc::clone(&nodes));
    let agent_pool = Arc::new(AgentPool::new(material, lookup));
    let gateway: Arc<dyn NodeGateway> = agent_pool.clone();
    let node_repository: Arc<dyn domain_nodes::NodeRepository> = nodes.clone();
    let heartbeat_service = Arc::new(NodeService::for_heartbeat(
        Arc::clone(&node_repository),
        Arc::clone(&servers),
        Arc::clone(&gateway),
        Arc::new(SystemClock),
        base_sink.clone(),
    ));
    let backups: Arc<dyn domain_backups::BackupRepository> =
        Arc::new(persistence::PgBackupRepository::new(connection.clone()));
    let restores: Arc<dyn domain_backups::RestoreRepository> =
        Arc::new(persistence::PgRestoreRepository::new(connection.clone()));
    let hosts: Arc<dyn domain_backups::BackupHostRepository> =
        Arc::new(persistence::PgBackupHostRepository::new(connection.clone()));
    let cipher: Arc<dyn leaf_kernel::cipher::SecretCipher> = Arc::new(
        crypto::AeadCipher::new(&config.secret_key).context("building the secret cipher")?,
    );
    let panel_settings = Arc::new(PgPanelSettingsRepository::new(connection.clone()));
    let settings_repository: Arc<dyn SettingsRepository> = Arc::new(
        PgSettingsRepository::new(connection.clone())
            .with_default_language(config.default_language.clone()),
    );
    let current_settings = settings_repository
        .load_panel_settings()
        .await
        .context("loading panel settings")?;
    let email_templates: Arc<dyn domain_platform::EmailTemplateRepository> =
        Arc::new(PgEmailTemplateRepository::new(connection.clone()));
    app_platform::ensure_default_email_templates(email_templates.as_ref())
        .await
        .context("seeding email templates")?;
    let extensions = Arc::new(ExtensionPointRegistry::new());
    let extension_host = build_extension_host(&config, &current_settings, Arc::clone(&extensions))?;
    let extension_executor: Arc<dyn ExtensionExecutor> = extension_host;
    let settings_environment = app_settings::SettingsEnvironment::from_process(false, false);
    let mail_overrides = settings_environment.mail_overrides();
    let mailer: Arc<dyn leaf_kernel::mail::Mailer> = Arc::new(
        panel_adapters::SmtpMailer::new(panel_settings.clone(), Arc::clone(&cipher))
            .with_overrides(mail_overrides),
    );
    let notifications: Arc<dyn domain_notifications::Notifier> =
        Arc::new(app_notifications::NotificationService::new(
            Arc::new(persistence::PgUserRepository::new(connection.clone())),
            Arc::new(persistence::PgNotificationPreferenceRepository::new(
                connection.clone(),
            )),
            Arc::new(
                app_notifications::PanelNotificationSettings::new(
                    settings_repository.clone(),
                    panel_settings.clone(),
                )
                .with_overrides(settings_environment.overrides().clone()),
            ),
            mailer,
            email_templates.clone(),
        ));
    let settings = Arc::new(SettingsService::new(Arc::new(
        PgSettingsRepository::new(connection.clone())
            .with_default_language(config.default_language.clone()),
    )));
    let webhook_dispatcher = Arc::new(
        HttpWebhookDispatcher::new(Duration::from_secs(u64::from(
            current_settings.webhook_timeout_seconds(),
        )))
        .context("building the webhook dispatcher")?,
    );
    let webhook_service = Arc::new(build_webhook_service(
        Arc::new(PgWebhookRepository::new(connection.clone())),
        Arc::new(SystemClock),
        webhook_dispatcher,
        current_settings.webhook_retention_days(),
        Arc::clone(&extensions),
    ));
    let audit_sink: Arc<dyn AuditSink> = Arc::new(WebhookAuditSink::new(
        base_sink,
        Arc::clone(&webhook_service),
    ));
    let audit = Arc::new(AuditService::new(
        audit_repository,
        audit_sink.clone(),
        audit_unit,
        organizations,
        Arc::new(SystemClock),
    ));
    let activity_ingestion = Arc::new(ActivityIngestionService::new(
        audit_sink.clone(),
        Arc::clone(&servers),
        Arc::new(SystemClock),
    ));
    let activity: Arc<dyn AuditSink> = audit_sink.clone();
    let databases = Arc::new(app_databases::DatabaseService::new(
        Arc::new(persistence::PgDatabaseHostRepository::new(
            connection.clone(),
        )),
        Arc::new(persistence::PgServerDatabaseRepository::new(
            connection.clone(),
        )),
        Arc::new(panel_adapters::SqlxDatabaseHost::new()),
        servers.clone(),
        cipher.clone(),
        activity.clone(),
    ));
    let eggs = Arc::new(PgEggRepository::new(connection.clone()));
    let egg_variables = Arc::new(PgEggVariableRepository::new(connection.clone()));
    let mounts = Arc::new(MountService::new(Arc::new(PgMountRepository::new(
        connection.clone(),
    ))));
    let configurator = Arc::new(
        ServerConfigurator::new(
            Arc::clone(&servers),
            eggs,
            egg_variables,
            mounts,
            Arc::clone(&gateway),
        )
        .with_extension_points(&extensions)
        .context("applying extension egg features")?,
    );
    let ports = WorkerPorts {
        connection,
        servers,
        nodes: node_repository,
        gateway: Arc::clone(&gateway),
        backups,
        restores,
        hosts,
        queue,
        cipher,
        activity,
        databases,
        notifications,
        panel_settings: settings_repository.clone(),
        secret_key: config.secret_key.clone(),
        signed_url_ttl_seconds: config.signed_url_ttl_seconds,
    };
    let backup = build_backup_service(&ports);
    let provisioning = Arc::new(build_provisioning_service(&ports, configurator));
    let transfer_events_slot: Arc<std::sync::OnceLock<Arc<TransferService>>> =
        Arc::new(std::sync::OnceLock::new());
    let reports = Arc::new(NodeReportService::new(
        Arc::clone(&ports.servers),
        Arc::clone(&ports.restores),
        Arc::clone(&ports.queue),
        Arc::clone(&ports.activity),
        Arc::new(SystemClock),
    ));
    let event_channel = Arc::new(AgentEventChannel::new(
        Arc::clone(&agent_pool),
        Arc::new(PanelNodeEventHandler::new(
            Arc::clone(&activity_ingestion),
            reports,
            Arc::clone(&transfer_events_slot),
        )),
    ));
    let grant_key = pki::GrantSigningKey::load_or_init(&config.pki_dir)
        .context("loading the panel grant signing key")?;
    let grant_signer: Arc<dyn NodeGrantSigner> = Arc::new(WorkerGrantSigner { key: grant_key });
    let authority = pki::CertificateAuthority::load(&config.pki_dir)
        .with_context(|| format!("loading the certificate authority from {}", config.pki_dir))?;
    let node_authority: Arc<dyn NodeCertificateAuthority> =
        Arc::new(panel_adapters::NodePki::new(authority));
    let node_keys: Arc<dyn NodePqKeySource> = Arc::new(WorkerNodeKeys {
        nodes: Arc::clone(&ports.nodes),
        authority: node_authority,
        clock: Arc::new(SystemClock),
    });
    let tunnel_transport: Arc<dyn app_tunnel::TunnelTransport> =
        Arc::new(AgentTunnelTransport::new(Arc::clone(&agent_pool)));
    let transfer_relay = Arc::new(
        PanelTransferRelay::new(
            tunnel_transport,
            grant_signer,
            Arc::clone(&node_keys),
            Arc::new(SystemClock),
            ports.signed_url_ttl_seconds,
        )
        .context("building the transfer relay")?
        .with_event_channel(Arc::new(WorkerTransferEvents {
            channel: Arc::clone(&event_channel),
        })),
    );
    let transfers = Arc::new(build_transfer_service(&ports, transfer_relay));
    let _ = transfer_events_slot.set(Arc::clone(&transfers));
    tokio::spawn({
        let nodes = Arc::clone(&nodes);
        let node_keys = Arc::clone(&node_keys);
        let event_channel = Arc::clone(&event_channel);
        async move { node_event_loop(nodes, node_keys, event_channel).await }
    });
    provisioning
        .recover_interrupted_installs()
        .await
        .context("recovering interrupted installs")?;
    let schedule_runner = Arc::new(build_schedule_runner(
        &ports,
        Arc::clone(&backup),
        Arc::clone(&extensions),
        Arc::clone(&extension_executor),
    ));
    let background_tasks = Arc::new(BackgroundTaskRunner::new(
        Arc::clone(&extensions),
        Arc::clone(&extension_executor),
        Arc::new(SystemClock),
    ));
    provisioning
        .recover_interrupted_restores()
        .await
        .context("recovering interrupted restores")?;
    let retention = Arc::new(RetentionPruner {
        audit: Arc::clone(&audit),
        webhooks: webhook_service,
        settings: settings_repository,
        interval: Duration::from_secs(config.retention_prune_seconds.max(1)),
    });
    spawn_background(
        heartbeat_service,
        Arc::clone(&schedule_runner),
        Arc::clone(&backup),
        Arc::clone(&transfers),
        background_tasks,
        settings,
        retention,
        &config,
    );
    tokio::spawn({
        let audit = Arc::clone(&audit);
        async move { reconcile_loop(audit).await }
    });
    tracing::info!(
        heartbeat_seconds = config.heartbeat_seconds,
        schedule_poll_seconds = config.schedule_poll_seconds,
        job_poll_interval_ms = config.job_poll_interval_ms,
        retention_prune_seconds = config.retention_prune_seconds,
        "leaf-worker serving"
    );

    run_job_worker(
        pool,
        provisioning,
        schedule_runner,
        backup,
        transfers,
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
    backup: Arc<BackupService>,
    transfers: Arc<TransferService>,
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
        .data(backup)
        .data(transfers)
        .build(handle);

    worker.run().await.context("running the worker")
}

/// Start the node heartbeat, the schedule ticker, the backup pruner, and the
/// transfer batch driver.
#[expect(
    clippy::too_many_arguments,
    reason = "the worker spawns every background loop from one place"
)]
fn spawn_background(
    heartbeat: Arc<NodeService>,
    schedule_runner: Arc<ScheduleRunner>,
    backup: Arc<BackupService>,
    transfers: Arc<app_servers::transfer::TransferService>,
    background_tasks: Arc<BackgroundTaskRunner>,
    settings: Arc<SettingsService>,
    retention: Arc<RetentionPruner>,
    config: &WorkerConfig,
) {
    let heartbeat = Arc::new(Heartbeat {
        service: heartbeat,
        interval: Duration::from_secs(config.heartbeat_seconds),
    });
    tokio::spawn({
        let heartbeat = Arc::clone(&heartbeat);

        async move { heartbeat.run().await }
    });
    let schedule_ticker = Arc::new(ScheduleTicker {
        runner: schedule_runner,
        interval: Duration::from_secs(config.schedule_poll_seconds),
        heartbeat_path: std::path::PathBuf::from(&config.data_dir).join("scheduler.last-run"),
        clock: Arc::new(SystemClock),
    });
    tokio::spawn({
        let schedule_ticker = Arc::clone(&schedule_ticker);

        async move { schedule_ticker.run().await }
    });
    let background_ticker = Arc::new(BackgroundTaskTicker {
        runner: background_tasks,
        interval: Duration::from_secs(1),
    });
    tokio::spawn({
        let background_ticker = Arc::clone(&background_ticker);

        async move { background_ticker.run().await }
    });
    let pruner = Arc::new(BackupPruner {
        service: Arc::clone(&backup),
        interval: Duration::from_secs(config.backup_prune_seconds.max(1)),
    });
    tokio::spawn({
        let pruner = Arc::clone(&pruner);

        async move { pruner.run().await }
    });
    let plan_ticker = Arc::new(BackupPlanTicker {
        service: backup,
        interval: Duration::from_secs(config.schedule_poll_seconds.max(1)),
    });
    tokio::spawn({
        let plan_ticker = Arc::clone(&plan_ticker);

        async move { plan_ticker.run().await }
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
    tokio::spawn(async move { retention.run().await });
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
    queue: Arc<dyn JobQueue>,
    cipher: Arc<dyn leaf_kernel::cipher::SecretCipher>,
    activity: Arc<dyn AuditSink>,
    databases: Arc<app_databases::DatabaseService>,
    notifications: Arc<dyn domain_notifications::Notifier>,
    panel_settings: Arc<dyn SettingsRepository>,
    secret_key: String,
    signed_url_ttl_seconds: i64,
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
            Arc::new(app_operations::AuditedTaskRepository::new(
                Arc::new(PgTaskRepository::new(ports.connection.clone())),
                Arc::clone(&ports.activity),
                Arc::new(SystemClock),
            )),
            Arc::clone(&ports.activity),
            Arc::new(PgBackupHostRepository::new(ports.connection.clone())),
            Arc::new(PgBackupSettingsRepository::new(ports.connection.clone())),
            Arc::clone(&ports.gateway),
            Arc::clone(&ports.cipher),
            Arc::new(TransferSigner::new(
                ports.secret_key.clone().into_bytes(),
                Arc::new(SystemClock),
                900,
            )),
            Arc::new(SystemClock),
            Arc::new(PgPendingUploadRepository::new(ports.connection.clone())),
        )
        .with_backup_storage_access(Arc::new(panel_adapters::S3BackupTransport))
        .with_notifier(Arc::clone(&ports.notifications))
        .with_host_resolver(Arc::new(panel_adapters::SystemHostResolver))
        .with_panel_settings(Arc::clone(&ports.panel_settings)),
    )
}

fn build_provisioning_service(
    ports: &WorkerPorts,
    configurator: Arc<ServerConfigurator>,
) -> ProvisioningService {
    ProvisioningService::new(
        Arc::clone(&ports.servers),
        Arc::clone(&ports.nodes),
        Arc::clone(&ports.gateway),
        Arc::clone(&ports.backups),
        Arc::new(app_operations::AuditedTaskRepository::new(
            Arc::new(PgTaskRepository::new(ports.connection.clone())),
            Arc::clone(&ports.activity),
            Arc::new(SystemClock),
        )),
        Arc::new(persistence::PgInstalledApplicationRepository::new(
            ports.connection.clone(),
        )),
        Arc::new(SystemClock),
        Arc::clone(&ports.restores),
        Arc::clone(&ports.hosts),
        Arc::new(PgBackupServerRepository::new(ports.connection.clone())),
        Arc::clone(&ports.cipher),
        Arc::clone(&ports.activity),
        Arc::clone(&ports.databases),
    )
    .with_notifier(Arc::clone(&ports.notifications))
    .with_configurator(configurator)
}

fn build_schedule_runner(
    ports: &WorkerPorts,
    backup: Arc<BackupService>,
    extensions: Arc<ExtensionPointRegistry>,
    extension_executor: Arc<dyn ExtensionExecutor>,
) -> ScheduleRunner {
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
    .with_extensions(extensions, extension_executor)
}

/// Open the extension host over the panel's managed extensions directory so
/// enabled extensions register their points and can be invoked.
fn build_extension_host(
    config: &WorkerConfig,
    settings: &domain_settings::PanelSettings,
    registry: Arc<ExtensionPointRegistry>,
) -> anyhow::Result<Arc<ExtensionHostAdapter>> {
    let extensions_dir = std::path::Path::new(&config.data_dir).join("extensions");
    let panel_version =
        Version::parse(env!("CARGO_PKG_VERSION")).context("parsing the panel version")?;
    let host_config = HostConfig::new(extensions_dir)
        .with_versions(panel_version, Version::new(1, 0, 0))
        .with_safe_mode(settings.extension_safe_mode())
        .with_development_mode(settings.extension_development_mode());
    let host =
        ExtensionHostAdapter::open(host_config, registry).context("opening the extension host")?;
    Ok(Arc::new(host))
}

fn build_transfer_service(ports: &WorkerPorts, relay: Arc<dyn TransferRelay>) -> TransferService {
    TransferService::new(
        Arc::clone(&ports.servers),
        Arc::clone(&ports.nodes),
        Arc::new(PgTransferRepository::new(ports.connection.clone())),
        Arc::new(PgTransferBatchRepository::new(ports.connection.clone())),
        Arc::clone(&ports.gateway),
        Arc::clone(&ports.activity),
        Arc::clone(&ports.backups),
        Arc::new(SystemClock),
        Arc::clone(&ports.queue),
        relay,
    )
}

/// Append interrupted outcomes for orphaned intents at startup and
/// periodically.
async fn reconcile_loop(audit: Arc<AuditService>) {
    let mut interval = tokio::time::interval(Duration::from_secs(60));
    loop {
        interval.tick().await;
        let cutoff = SystemClock.now() - jiff::SignedDuration::from_secs(60);
        match audit.reconcile_interrupted(cutoff).await {
            Ok(appended) if !appended.is_empty() => {
                tracing::warn!(
                    count = appended.len(),
                    "reconciled interrupted audit intents"
                );
            }
            Ok(_) => {}
            Err(error) => tracing::warn!(%error, "audit reconciliation failed"),
        }
    }
}

/// Keep the node event channel open for every node with a published PQ key so
/// activity, install, status, and callback events flow without polling.
async fn node_event_loop(
    nodes: Arc<PgNodeRepository>,
    node_keys: Arc<dyn NodePqKeySource>,
    channel: Arc<AgentEventChannel>,
) {
    let mut interval = tokio::time::interval(Duration::from_secs(10));
    loop {
        interval.tick().await;
        let Ok(node_list) = NodeRepository::list(nodes.as_ref()).await else {
            continue;
        };
        for node in node_list {
            let Ok(key) = node_keys.public_key(node.id()).await else {
                continue;
            };
            let Ok(public) = agent_client::NodePublicKey::from_bytes(key.as_bytes()) else {
                continue;
            };
            if let Err(error) = channel.ensure(node.id(), &public).await {
                tracing::debug!(%error, node = %node.id(), "opening the node event channel failed");
            }
        }
    }
}
/// Build the webhook service with the extension points so extension webhook
/// types keep their payload templates and retry limits in the worker.
fn build_webhook_service(
    repository: Arc<dyn domain_operations::WebhookRepository>,
    clock: Arc<dyn Clock>,
    dispatcher: Arc<dyn app_operations::WebhookDispatcher>,
    retention_days: u32,
    extensions: Arc<ExtensionPointRegistry>,
) -> WebhookService {
    let service =
        WebhookService::new(repository, clock, dispatcher).with_extension_points(extensions);
    service.set_retention(i64::from(retention_days));
    service
}

/// One job, as apalis calls it.
async fn handle(
    job: Job,
    provisioning: apalis::prelude::Data<Arc<ProvisioningService>>,
    schedules: apalis::prelude::Data<Arc<ScheduleRunner>>,
    backup: apalis::prelude::Data<Arc<BackupService>>,
    transfers: apalis::prelude::Data<Arc<TransferService>>,
) -> Result<(), apalis::prelude::BoxDynError> {
    match job {
        Job::RunSchedule { schedule_id } => schedules
            .run(schedule_id)
            .await
            .map_err(|error| format!("the schedule run failed: {error}").into()),
        Job::Backup { backup_id } => backup
            .run_backup(BackupId::from_uuid(backup_id))
            .await
            .map_err(|error| format!("the backup failed: {error}").into()),
        Job::RestoreHosted { restore_id, actor } => backup
            .run_hosted_restore(RestoreId::from_uuid(restore_id), actor)
            .await
            .map_err(|error| format!("the restore failed: {error}").into()),
        Job::Transfer { transfer_id } => transfers
            .run_transfer(transfer_id)
            .await
            .map_err(|error| format!("the transfer failed: {error}").into()),
        job => provisioning
            .run(job)
            .await
            .map_err(|error| format!("the job failed: {error}").into()),
    }
}

/// The schedule ticker: every tick, run the schedules whose next run arrived
/// and record the scheduler heartbeat for the health probe.
struct ScheduleTicker {
    runner: Arc<ScheduleRunner>,
    interval: Duration,
    heartbeat_path: std::path::PathBuf,
    clock: Arc<dyn Clock>,
}

impl ScheduleTicker {
    async fn run(&self) {
        let mut tick = tokio::time::interval(self.interval);

        loop {
            tick.tick().await;
            self.tick_once().await;
        }
    }

    async fn tick_once(&self) {
        if let Err(error) = self.runner.run_due().await {
            tracing::warn!(%error, "the schedule runner failed");
        }
        if let Err(error) =
            write_scheduler_heartbeat(&self.heartbeat_path, &self.clock.now().to_string())
        {
            tracing::warn!(%error, path = %self.heartbeat_path.display(), "writing the scheduler heartbeat failed");
        }
    }
}

fn write_scheduler_heartbeat(path: &std::path::Path, at: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, at)
}

/// The extension background task ticker: every tick, run the registered
/// extension background tasks whose interval has elapsed.
struct BackgroundTaskTicker {
    runner: Arc<BackgroundTaskRunner>,
    interval: Duration,
}

impl BackgroundTaskTicker {
    async fn run(&self) {
        let mut tick = tokio::time::interval(self.interval);

        loop {
            tick.tick().await;

            for outcome in self.runner.run_due() {
                match outcome.result {
                    Ok(()) => tracing::info!(
                        extension = %outcome.extension,
                        task = %outcome.task,
                        "extension background task completed"
                    ),
                    Err(error) => tracing::warn!(
                        extension = %outcome.extension,
                        task = %outcome.task,
                        %error,
                        "extension background task failed"
                    ),
                }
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

/// The backup plan ticker: every tick, start scheduled backups for every plan
/// whose cron matches now.
struct BackupPlanTicker {
    service: Arc<BackupService>,
    interval: Duration,
}

impl BackupPlanTicker {
    async fn run(&self) {
        let mut tick = tokio::time::interval(self.interval);

        loop {
            tick.tick().await;

            match self.service.run_due_scheduled_backups().await {
                Ok(backups) if !backups.is_empty() => {
                    tracing::info!(count = backups.len(), "started scheduled backups");
                }
                Ok(_) => {}
                Err(error) => tracing::warn!(%error, "the backup plan ticker failed"),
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

/// The retention pruner: every tick, drop activity records and webhook
/// deliveries older than the configured retention.
struct RetentionPruner {
    audit: Arc<AuditService>,
    webhooks: Arc<WebhookService>,
    settings: Arc<dyn SettingsRepository>,
    interval: Duration,
}

impl RetentionPruner {
    async fn run(&self) {
        let mut tick = tokio::time::interval(self.interval);

        loop {
            tick.tick().await;

            if let Err(error) = self.prune_once().await {
                tracing::warn!(%error, "the retention pruner failed");
            }
        }
    }

    async fn prune_once(&self) -> Result<(), leaf_kernel::error::DomainError> {
        let settings = self.settings.load_panel_settings().await?;
        self.webhooks.set_timeout(Duration::from_secs(u64::from(
            settings.webhook_timeout_seconds(),
        )));
        let webhook_days = i64::from(settings.webhook_retention_days());
        self.webhooks.set_retention(webhook_days);
        let deliveries = self.webhooks.prune().await?;
        let activity_days = i64::from(settings.activity_retention_days());
        let cutoff =
            SystemClock.now() - jiff::SignedDuration::from_hours(24 * activity_days.max(1));
        let records = self.audit.prune_activity(cutoff).await?;

        if deliveries > 0 || records > 0 {
            tracing::info!(
                deliveries,
                records,
                "pruned webhook deliveries and activity records"
            );
        }
        Ok(())
    }
}
/// The node heartbeat: every tick, probe each node's agent and record the
/// answer through the node service, which keeps maintenance and updates
/// resource readings.
struct Heartbeat {
    service: Arc<NodeService>,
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
    async fn beat(&self) -> Result<(), leaf_kernel::error::DomainError> {
        self.service.heartbeat_all().await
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

/// Signs node grants with the panel's Ed25519 grant key.
struct WorkerGrantSigner {
    key: pki::GrantSigningKey,
}

#[async_trait::async_trait]
impl NodeGrantSigner for WorkerGrantSigner {
    async fn sign_grant(
        &self,
        claims: &leaf_kernel::grants::GrantClaims,
    ) -> Result<String, DomainError> {
        self.key
            .sign(claims)
            .map_err(|error| DomainError::unavailable(error.to_string()))
    }
}

/// Verifies a node's published post-quantum public key for tunnel opens.
struct WorkerNodeKeys {
    nodes: Arc<dyn domain_nodes::NodeRepository>,
    authority: Arc<dyn NodeCertificateAuthority>,
    clock: Arc<dyn Clock>,
}

#[async_trait::async_trait]
impl app_servers::NodePqKeySource for WorkerNodeKeys {
    async fn public_key(&self, node: NodeId) -> Result<NodePqPublicKey, DomainError> {
        let node = self
            .nodes
            .find_by_id(node)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;
        let object = node.pq_key_object().ok_or_else(|| {
            DomainError::unavailable("the node has no published post-quantum public key")
        })?;
        let bytes = self
            .authority
            .verify_pq_public_key(object, &node.id().to_string(), self.clock.now())
            .await?;
        NodePqPublicKey::from_bytes(bytes)
    }
}

/// Opens the node event channel for a transfer's callbacks.
struct WorkerTransferEvents {
    channel: Arc<AgentEventChannel>,
}

#[async_trait::async_trait]
impl TransferEventChannel for WorkerTransferEvents {
    async fn ensure(&self, node: NodeId, key: &NodePqPublicKey) -> Result<(), DomainError> {
        let public = agent_client::NodePublicKey::from_bytes(key.as_bytes())
            .map_err(|error| DomainError::validation("pq_public_key", error.to_string()))?;
        self.channel.ensure(node, &public).await
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use domain_audit::{ActivityDraft, ActivityQuery, ActivityScope, AuditEvent, AuditSubject};
    use domain_operations::fakes::InMemoryWebhookRepository;
    use domain_operations::{WebhookDelivery, WebhookDeliveryId, WebhookId, WebhookRepository};
    use domain_settings::fakes::InMemorySettingsRepository;
    use domain_settings::{PanelSettings, PanelSettingsUpdate};
    use leaf_kernel::clock::FixedClock;
    use leaf_kernel::id::ServerId;

    #[tokio::test]
    async fn retention_pruner_keeps_audit_entries_and_prunes_deliveries() {
        let now = "2026-12-17T12:00:00Z".parse().expect("instant");
        let clock: Arc<dyn Clock> = Arc::new(FixedClock::new(now));
        let settings = Arc::new(InMemorySettingsRepository::default());
        let updated = PanelSettings::default()
            .apply(&PanelSettingsUpdate {
                activity_retention_days: Some(30),
                webhook_retention_days: Some(7),
                ..PanelSettingsUpdate::default()
            })
            .expect("valid settings");
        settings.save_panel_settings(&updated).await.expect("saved");

        let contract = domain_audit::fakes::in_memory_contract();
        let old_draft = ActivityDraft::new(
            AuditEvent::ServerPowerStart,
            None,
            "2026-11-01T12:00:00Z".parse().expect("instant"),
        )
        .with_server(ServerId::new())
        .with_subject(AuditSubject::server(ServerId::new(), None));
        contract
            .sink
            .append_activity(&old_draft)
            .await
            .expect("appended");
        let new_draft = ActivityDraft::new(
            AuditEvent::ServerPowerStop,
            None,
            "2026-12-16T12:00:00Z".parse().expect("instant"),
        )
        .with_server(ServerId::new())
        .with_subject(AuditSubject::server(ServerId::new(), None));
        contract
            .sink
            .append_activity(&new_draft)
            .await
            .expect("appended");

        let webhook_repo = Arc::new(InMemoryWebhookRepository::default());
        let webhook_id = WebhookId::new();
        let delivery = |attempted_at: &str| WebhookDelivery {
            id: WebhookDeliveryId::new(),
            webhook_id,
            event: "server:power.start".to_owned(),
            endpoint_host: "example.com".to_owned(),
            payload: serde_json::json!({}),
            success: true,
            status: Some(204),
            error: None,
            attempted_at: attempted_at.parse().expect("instant"),
        };
        webhook_repo
            .record_delivery(&delivery("2026-12-01T12:00:00Z"))
            .await
            .expect("recorded");
        webhook_repo
            .record_delivery(&delivery("2026-12-16T12:00:00Z"))
            .await
            .expect("recorded");

        let audit = Arc::new(AuditService::new(
            contract.repository.clone(),
            contract.sink.clone(),
            contract.unit_of_work.clone(),
            Arc::new(domain_organizations::fakes::InMemoryOrganizationRepository::default()),
            clock.clone(),
        ));
        let webhooks = Arc::new(WebhookService::new(
            webhook_repo.clone(),
            clock,
            Arc::new(app_operations::DisabledDispatcher),
        ));
        let pruner = RetentionPruner {
            audit,
            webhooks: webhooks.clone(),
            settings,
            interval: Duration::from_secs(3600),
        };

        pruner.prune_once().await.expect("pruned");

        assert_eq!(webhooks.retention_days(), 7);
        let records = contract
            .repository
            .query_activity(&ActivityQuery::default(), &ActivityScope::Global)
            .await
            .expect("listed");
        assert_eq!(records.entries().len(), 2);
        assert!(
            records
                .entries()
                .iter()
                .any(|entry| entry.event() == AuditEvent::ServerPowerStop)
        );
        let deliveries = webhook_repo
            .list_deliveries(webhook_id)
            .await
            .expect("listed");
        assert_eq!(deliveries.len(), 1);
        assert_eq!(
            deliveries[0].attempted_at.to_string(),
            "2026-12-16T12:00:00Z"
        );
    }

    #[test]
    fn the_scheduler_heartbeat_writes_a_parseable_timestamp() {
        let root = std::env::temp_dir().join(format!("leaf-heartbeat-{}", std::process::id()));
        let path = root.join("scheduler.last-run");

        write_scheduler_heartbeat(&path, "2026-12-18T12:00:00Z").expect("heartbeat written");

        let contents = std::fs::read_to_string(&path).expect("heartbeat readable");
        assert_eq!(contents, "2026-12-18T12:00:00Z");
        assert!(
            contents.parse::<jiff::Timestamp>().is_ok(),
            "the health probe can parse the heartbeat"
        );
        std::fs::remove_dir_all(&root).expect("cleanup");
    }

    async fn failing_webhook_server() -> (
        String,
        Arc<std::sync::Mutex<Vec<String>>>,
        tokio::task::JoinHandle<()>,
    ) {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("binds");
        let address = listener.local_addr().expect("address");
        let bodies = Arc::new(std::sync::Mutex::new(Vec::new()));
        let captured = Arc::clone(&bodies);
        let server = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let captured = Arc::clone(&captured);
                tokio::spawn(async move {
                    let mut buffer = Vec::new();
                    let mut chunk = [0u8; 1024];
                    while let Ok(read) = socket.read(&mut chunk).await {
                        if read == 0 {
                            break;
                        }
                        buffer.extend_from_slice(&chunk[..read]);
                        let Some(position) =
                            buffer.windows(4).position(|window| window == b"\r\n\r\n")
                        else {
                            continue;
                        };
                        let headers = String::from_utf8_lossy(&buffer[..position]).to_lowercase();
                        let length = headers
                            .lines()
                            .find_map(|line| line.strip_prefix("content-length:"))
                            .and_then(|value| value.trim().parse::<usize>().ok())
                            .unwrap_or(0);
                        if buffer.len() >= position + 4 + length {
                            let body = String::from_utf8_lossy(
                                &buffer[position + 4..position + 4 + length],
                            )
                            .into_owned();
                            captured.lock().expect("lock").push(body);
                            break;
                        }
                    }
                    let _ = socket
                        .write_all(
                            b"HTTP/1.1 500 Internal Server Error\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
                        )
                        .await;
                });
            }
        });
        (format!("http://{address}/hook"), bodies, server)
    }

    #[tokio::test]
    async fn worker_delivers_extension_webhook_with_its_template_and_retry_limit() {
        use domain_audit::EventScope;
        use domain_extensions::{ResolvedExtensionPoints, WebhookTypeDefinition};
        use domain_operations::NewWebhook;

        let registry = Arc::new(ExtensionPointRegistry::new());
        registry
            .register(
                "audit",
                ResolvedExtensionPoints {
                    webhook_types: vec![WebhookTypeDefinition {
                        name: "slack".into(),
                        payload_template: Some(r#"{"text":"{{event}}"}"#.into()),
                        max_retries: 1,
                    }],
                    ..ResolvedExtensionPoints::default()
                },
            )
            .expect("extension points register");
        let (endpoint, bodies, server) = failing_webhook_server().await;
        let repository = Arc::new(InMemoryWebhookRepository::default());
        let clock: Arc<dyn Clock> = Arc::new(FixedClock::new(
            "2026-12-17T12:00:00Z".parse().expect("instant"),
        ));
        let dispatcher =
            Arc::new(HttpWebhookDispatcher::new(Duration::from_millis(200)).expect("dispatcher"));
        let service = build_webhook_service(repository, clock, dispatcher, 30, registry);
        let webhook = service
            .create(NewWebhook {
                name: "extension hook".to_owned(),
                description: None,
                endpoint,
                events: vec!["server:power.start".to_owned()],
                webhook_type: "slack".to_owned(),
                payload_template: None,
                headers: std::collections::BTreeMap::new(),
                secret: "s3cret".to_owned(),
                scope: EventScope::Global,
                server_id: None,
            })
            .await
            .expect("extension webhook type is selectable");

        let delivered = service
            .dispatch("server:power.start", None, serde_json::json!({"x": 1}))
            .await
            .expect("dispatched");

        assert_eq!(delivered, 1);
        let deliveries = service.deliveries(webhook.id()).await.expect("deliveries");
        assert_eq!(
            deliveries.len(),
            2,
            "one attempt plus the extension's retry limit"
        );
        assert!(deliveries.iter().all(|delivery| !delivery.success));
        let bodies = bodies.lock().expect("lock");
        assert_eq!(bodies.len(), 2);
        assert!(
            bodies
                .iter()
                .all(|body| body.contains(r#""text":"server:power.start""#)),
            "{bodies:?}"
        );
        server.abort();
    }
}
