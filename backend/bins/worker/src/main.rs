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
use app_servers::ProvisioningService;
use domain_nodes::{NodeGateway, NodeRepository};
use domain_servers::ServerRepository;
use domain_servers::job::Job;
use leaf_config::WorkerConfig;
use leaf_kernel::clock::Clock;
use leaf_kernel::clock::SystemClock;
use leaf_kernel::id::NodeId;
use persistence::{PgNodeRepository, PgServerRepository};
use sea_orm::Database;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    leaf_telemetry::init();

    let config = WorkerConfig::load().context("loading the worker config")?;
    let connection = Database::connect(&config.database_url)
        .await
        .context("connecting to the database")?;

    let nodes = Arc::new(PgNodeRepository::new(connection.clone()));
    let servers: Arc<dyn ServerRepository> = Arc::new(PgServerRepository::new(connection.clone()));

    let material = PkiMaterial::load(std::path::Path::new(&config.pki_dir))
        .context("loading the panel's certificate material")?;
    let lookup = node_lookup(Arc::clone(&nodes));
    let gateway: Arc<dyn NodeGateway> = Arc::new(AgentPool::new(material, lookup));

    let node_repository: Arc<dyn domain_nodes::NodeRepository> = nodes.clone();
    let backups: Arc<dyn domain_backups::BackupRepository> =
        Arc::new(persistence::PgBackupRepository::new(connection.clone()));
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
        cipher,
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
    let provisioning = Arc::new(
        ProvisioningService::new(
            Arc::clone(&servers),
            node_repository,
            Arc::clone(&gateway),
            backups,
            logs,
            Arc::new(persistence::PgTaskRepository::new(connection.clone())),
            Arc::new(persistence::PgInstalledApplicationRepository::new(
                connection.clone(),
            )),
            Arc::new(SystemClock),
        )
        .with_notifier(notifications),
    );
    provisioning
        .recover_interrupted_installs()
        .await
        .context("recovering interrupted installs")?;

    let pool = sea_orm::sqlx::postgres::PgPoolOptions::new()
        .max_connections(4)
        .connect(&config.database_url)
        .await
        .context("opening the job pool")?;
    apalis_setup(&pool).await?;

    let heartbeat = Arc::new(Heartbeat {
        nodes: Arc::clone(&nodes),
        gateway: Arc::clone(&gateway),
        clock: Arc::new(SystemClock),
        interval: Duration::from_secs(config.heartbeat_seconds),
    });
    tokio::spawn({
        let heartbeat = Arc::clone(&heartbeat);

        async move { heartbeat.run().await }
    });

    tracing::info!(
        heartbeat_seconds = config.heartbeat_seconds,
        job_poll_interval_ms = config.job_poll_interval_ms,
        "leaf-worker serving"
    );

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
            .heartbeat_interval(Duration::from_millis(config.job_poll_interval_ms)),
    );
    let worker = WorkerBuilder::new("leaf-worker")
        .backend(storage)
        .data(Arc::clone(&provisioning))
        .build(handle);

    worker.run().await.context("running the worker")?;

    Ok(())
}

/// Install apalis' own schema, which owns its job table and functions.
async fn apalis_setup(pool: &apalis_postgres::PgPool) -> anyhow::Result<()> {
    apalis_postgres::PostgresStorage::<()>::setup(pool)
        .await
        .context("installing the apalis schema")
}

/// One job, as apalis calls it.
async fn handle(
    job: Job,
    provisioning: apalis::prelude::Data<Arc<ProvisioningService>>,
) -> Result<(), apalis::prelude::BoxDynError> {
    provisioning
        .run(job)
        .await
        .map_err(|error| format!("the job failed: {error}").into())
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
