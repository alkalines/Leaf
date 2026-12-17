//! Composition root for the HTTP panel: config, services, adapters and axum.
//!
//! `leaf-api openapi` prints the `OpenAPI` document on stdout, which is what
//! `just gen-api` feeds to the frontend generator. `pki init` and `pki
//! issue-node` create the development certificates, so an operator never
//! hand-edits a key.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use agent_client::{AgentPool, NodeAddress, NodeLookup, PkiMaterial};
use anyhow::{Context, bail};
use app_access::{ClientFeatures, RoleService, SubuserService};
use app_auth::{AuthService, PasswordHasher, SecurityService};
use app_backups::BackupService;
use app_clustering::ClusteringService;
use app_dns::DnsService;
use app_firewall::FirewallService;
use app_media::MediaService;
use app_networking::NetworkingService;
use app_nodes::NodeService;
use app_operations::OperationsService;
use app_platform::{PanelPorts, PanelService, PlatformService, ToolsService};
use app_servers::ServerService;
use app_storage::StorageService;
use axum::Router;
use axum::http::{HeaderValue, Method, header};
use crypto::{AeadCipher, Argon2Hasher, TotpCode};
use domain_access::{AccessEvent, AccessEvents};
use jobs::ApalisJobQueue;
use leaf_config::ApiConfig;
use leaf_kernel::cipher::SecretCipher;
use leaf_kernel::clock::Clock;
use leaf_kernel::clock::SystemClock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use leaf_kernel::mail::Mailer;
use panel_adapters::{
    AcmeChallenges, CertificateService, HttpUpdateSource, LdapDirectoryAuthenticator,
    PgDatabaseMaintenance, SmtpMailer, SystemPanelHost,
};
use persistence::{
    PgAclRepository, PgApiCredentialRepository, PgAuditLogRepository, PgBackupPlanRepository,
    PgBackupRepository, PgBackupServerRepository, PgBaremetalRepository,
    PgConsoleSessionRepository, PgContainerRepository, PgDiskRepository, PgDistributionRepository,
    PgDnsServerRepository, PgDnsZoneRepository, PgDomainForwardingRepository,
    PgEmailTemplateRepository, PgFileRepository, PgFirewallPlanRepository,
    PgHighAvailabilityRepository, PgHookRepository, PgImportSourceRepository,
    PgInstalledApplicationRepository, PgIpPoolRepository, PgIpv6SubnetRepository, PgIsoRepository,
    PgLoadBalancerRepository, PgLoginCodeRepository, PgMediaGroupRepository,
    PgMonitoringRepository, PgNetworkOperationsRepository, PgNodeGroupRepository, PgNodeRepository,
    PgNoticeRepository, PgPanelSettingsRepository, PgPassthroughDeviceRepository, PgPoolRepository,
    PgRecipeRepository, PgRoleRepository, PgSecurityGroupRepository, PgSecuritySettingsRepository,
    PgServerFirewallRepository, PgServerGroupRepository, PgServerRepository,
    PgSftpCredentialRepository, PgStorageServerRepository, PgSubuserRepository, PgTaskRepository,
    PgTemplateRepository, PgUserPlanRepository, PgUserRepository, PgUserSessionRepository,
    PgVirtAiStore, PgVolumeRepository, PgVpcRepository, PgVpsPlanRepository,
};
use pki::CertificateAuthority;
use sea_orm::Database;
use tower_governor::GovernorLayer;
use tower_governor::governor::GovernorConfigBuilder;
use tower_http::compression::CompressionLayer;
use tower_http::cors::CorsLayer;
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;
use tower_sessions::{MemoryStore, SessionManagerLayer};

mod sftp;
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    leaf_telemetry::init();

    match std::env::args().nth(1).as_deref() {
        Some("openapi") => print_openapi(),
        Some("pki") => pki_command(),
        Some(other) => bail!("unknown command `{other}`; expected `openapi`, `pki` or nothing"),
        None => serve().await,
    }
}

fn print_openapi() -> anyhow::Result<()> {
    println!(
        "{}",
        document()
            .to_pretty_json()
            .context("serializing the OpenAPI document")?
    );
    Ok(())
}

/// The whole document: one section per resource crate.
#[must_use]
pub fn document() -> utoipa::openapi::OpenApi {
    let mut document = utoipa::openapi::OpenApiBuilder::new()
        .info(utoipa::openapi::Info::new(
            "Leaf",
            env!("CARGO_PKG_VERSION"),
        ))
        .build();

    document.merge(http_sessions::document());
    document.merge(http_users::document());
    document.merge(http_nodes::document());
    document.merge(http_servers::document());
    document.merge(http_access::document());
    document.merge(http_media::document());
    document.merge(http_storage::document());
    document.merge(http_networking::document());
    document.merge(http_firewall::document());
    document.merge(http_backups::document());
    document.merge(http_operations::document());
    document.merge(http_platform::document());

    document
}

/// `leaf-api pki init|issue-node <name>`.
fn pki_command() -> anyhow::Result<()> {
    let config = ApiConfig::load().context("loading the API config")?;

    match std::env::args().nth(2).as_deref() {
        Some("init") => {
            let ca = CertificateAuthority::init(&config.pki_dir)
                .with_context(|| format!("creating the CA in {}", config.pki_dir))?;
            ca.issue_panel_client_cert("panel")
                .context("issuing the panel client certificate")?;

            println!("certificate authority ready in {}", config.pki_dir);
            Ok(())
        }
        Some("issue-node") => {
            let name = std::env::args()
                .nth(3)
                .context("`pki issue-node` needs the node's name")?;
            let ca = CertificateAuthority::load(&config.pki_dir)
                .with_context(|| format!("loading the CA from {}", config.pki_dir))?;
            let issued = ca
                .issue_node_cert(&name)
                .with_context(|| format!("issuing the certificate for `{name}`"))?;

            println!("{}", issued.cert_path.display());
            Ok(())
        }
        _ => bail!("expected `pki init` or `pki issue-node <name>`"),
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "the composition root wires every repository and service in one place"
)]
async fn serve() -> anyhow::Result<()> {
    let config = ApiConfig::load().context("loading the API config")?;
    let connection = Database::connect(&config.database_url)
        .await
        .context("connecting to the database")?;

    let users = Arc::new(PgUserRepository::new(connection.clone()));
    let nodes = Arc::new(PgNodeRepository::new(connection.clone()));
    let servers = Arc::new(PgServerRepository::new(connection.clone()));
    let roles = Arc::new(PgRoleRepository::new(connection.clone()));
    let subusers = Arc::new(PgSubuserRepository::new(connection.clone()));

    let material = PkiMaterial::load(std::path::Path::new(&config.pki_dir))
        .context("loading the panel's certificate material")?;
    let lookup = node_lookup(Arc::clone(&nodes));
    let gateway = Arc::new(AgentPool::new(material, lookup));

    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let hasher: Arc<dyn PasswordHasher> = Arc::new(Argon2Hasher);
    let auth = Arc::new(AuthService::new(
        users.clone(),
        hasher.clone(),
        Arc::new(TotpCode::default()),
        Arc::clone(&clock),
    ));
    let node_service = Arc::new(NodeService::new(
        nodes.clone(),
        servers.clone(),
        gateway.clone(),
        Arc::clone(&clock),
    ));

    let pool = sea_orm::sqlx::postgres::PgPoolOptions::new()
        .max_connections(2)
        .connect(&config.database_url)
        .await
        .context("opening the job pool")?;
    let queue = Arc::new(ApalisJobQueue::new(pool).await?);

    let cipher: Arc<dyn SecretCipher> =
        Arc::new(AeadCipher::new(&config.secret_key).context("building the secret cipher")?);
    let panel_settings = Arc::new(PgPanelSettingsRepository::new(connection.clone()));
    let mailer: Arc<dyn Mailer> = Arc::new(SmtpMailer::new(panel_settings.clone(), cipher.clone()));

    let audit_logs = Arc::new(PgAuditLogRepository::new(connection.clone()));
    let networking = Arc::new(NetworkingService::new(
        Arc::new(PgIpPoolRepository::new(connection.clone())),
        Arc::new(PgIpv6SubnetRepository::new(connection.clone())),
        Arc::new(PgVpcRepository::new(connection.clone())),
        Arc::new(PgSecurityGroupRepository::new(connection.clone())),
        Arc::new(PgNetworkOperationsRepository::new(connection.clone())),
        servers.clone(),
        gateway.clone(),
        audit_logs.clone(),
        Arc::new(PgVpsPlanRepository::new(connection.clone())),
    ));
    let server_service = Arc::new(ServerService::new(
        servers.clone(),
        nodes.clone(),
        queue.clone(),
        gateway.clone(),
        Arc::new(PgConsoleSessionRepository::new(connection.clone())),
        cipher.clone(),
        networking.clone(),
        Arc::new(PgVpsPlanRepository::new(connection.clone())),
        Arc::new(PgVolumeRepository::new(connection.clone())),
        Arc::new(PgVpcRepository::new(connection.clone())),
        audit_logs.clone(),
        Arc::new(PgPassthroughDeviceRepository::new(connection.clone())),
    ));
    let sftp_credentials = Arc::new(PgSftpCredentialRepository::new(connection.clone()));
    let sftp_sessions = Arc::new(sftp::SftpSessions::new(sftp_credentials.clone()));
    let role_service = Arc::new(RoleService::new(roles, users.clone()));
    let subuser_service = Arc::new(SubuserService::new(
        subusers,
        users.clone(),
        servers.clone(),
        hasher.clone(),
        sftp_sessions.clone(),
        Arc::new(TracingAccessEvents),
    ));
    let security = Arc::new(SecurityService::new(
        auth.clone(),
        users.clone(),
        Arc::new(PgLoginCodeRepository::new(connection.clone())),
        Arc::new(PgUserSessionRepository::new(connection.clone())),
        Arc::new(PgSecuritySettingsRepository::new(connection.clone())),
        Arc::new(LdapDirectoryAuthenticator::new(cipher.clone())),
        mailer.clone(),
        cipher.clone(),
        hasher,
        Arc::clone(&clock),
    ));
    let tools = Arc::new(ToolsService::new(
        Arc::new(PgContainerRepository::new(connection.clone())),
        Arc::new(PgFileRepository::new(connection.clone())),
        sftp_credentials.clone(),
        Arc::new(PgInstalledApplicationRepository::new(connection.clone())),
        Arc::new(PgVirtAiStore::new(connection.clone())),
        servers.clone(),
        cipher.clone(),
        Arc::clone(&clock),
        gateway.clone(),
        Arc::new(PgTaskRepository::new(connection.clone())),
        queue.clone(),
    ));

    if let Ok(bind) = std::env::var("SFTP_BIND") {
        let tools = Arc::clone(&tools);
        let sessions = Arc::clone(&sftp_sessions);
        tokio::spawn(async move {
            if let Err(error) = sftp::serve(&bind, tools, sessions).await {
                tracing::error!(%error, "the SFTP server stopped");
            }
        });
    }
    let acme_challenges = Arc::new(AcmeChallenges::default());
    let panel = Arc::new(PanelService::new(PanelPorts {
        host: Arc::new(SystemPanelHost::new(
            env!("CARGO_PKG_VERSION"),
            vec![
                "leaf-api".to_owned(),
                "leaf-worker".to_owned(),
                "leaf-agent".to_owned(),
            ],
        )),
        updates: Arc::new(HttpUpdateSource::new(config.update_url.clone())),
        certificates: Arc::new(CertificateService::new(
            acme_challenges.clone(),
            std::env::var("LEAF_ACME_STAGING").is_ok(),
        )),
        database: Arc::new(PgDatabaseMaintenance::new(
            config.database_url.clone(),
            connection.clone(),
        )),
        cipher: cipher.clone(),
        clock: Arc::clone(&clock),
        mailer,
        users: users.clone(),
        nodes: Arc::new(PgNodeRepository::new(connection.clone())),
        templates: Arc::new(PgTemplateRepository::new(connection.clone())),
        isos: Arc::new(PgIsoRepository::new(connection.clone())),
        ip_pools: Arc::new(PgIpPoolRepository::new(connection.clone())),
        logs: Arc::new(PgAuditLogRepository::new(connection.clone())),
        settings: panel_settings.clone(),
        email_templates: Arc::new(PgEmailTemplateRepository::new(connection.clone())),
        servers: servers.clone(),
        update_key: config.update_key.clone(),
    }));

    let media = Arc::new(MediaService::new(
        Arc::new(PgTemplateRepository::new(connection.clone())),
        Arc::new(PgIsoRepository::new(connection.clone())),
        Arc::new(PgMediaGroupRepository::new(connection.clone())),
        Arc::new(PgDistributionRepository::new(connection.clone())),
        gateway.clone(),
        nodes.clone(),
        Arc::new(PgTaskRepository::new(connection.clone())),
    ));
    let storage = Arc::new(StorageService::new(
        Arc::new(PgPoolRepository::new(connection.clone())),
        Arc::new(PgStorageServerRepository::new(connection.clone())),
        Arc::new(PgVolumeRepository::new(connection.clone())),
        Arc::new(PgDiskRepository::new(connection.clone())),
        gateway.clone(),
        servers.clone(),
    ));
    let firewall = Arc::new(FirewallService::new(
        Arc::new(PgFirewallPlanRepository::new(connection.clone())),
        Arc::new(PgServerFirewallRepository::new(connection.clone())),
        servers.clone(),
        gateway.clone(),
    ));
    let backups = Arc::new(BackupService::new(
        Arc::new(PgBackupServerRepository::new(connection.clone())),
        Arc::new(PgBackupPlanRepository::new(connection.clone())),
        Arc::new(PgBackupRepository::new(connection.clone())),
        servers.clone(),
        queue.clone(),
        Arc::new(PgTaskRepository::new(connection.clone())),
    ));
    let operations = Arc::new(OperationsService::new(
        Arc::new(PgTaskRepository::new(connection.clone())),
        audit_logs.clone(),
        Arc::new(PgMonitoringRepository::new(connection.clone())),
        servers.clone(),
    ));
    let clustering = Arc::new(ClusteringService::new(
        Arc::new(PgNodeGroupRepository::new(connection.clone())),
        Arc::new(PgServerGroupRepository::new(connection.clone())),
        Arc::new(PgHighAvailabilityRepository::new(connection.clone())),
        servers.clone(),
        gateway.clone(),
    ));
    let platform = Arc::new(PlatformService::new(
        Arc::new(PgVpsPlanRepository::new(connection.clone())),
        Arc::new(PgUserPlanRepository::new(connection.clone())),
        Arc::new(PgAclRepository::new(connection.clone())),
        Arc::new(PgApiCredentialRepository::new(connection.clone())),
        Arc::new(PgNodeGroupRepository::new(connection.clone())),
        Arc::new(PgImportSourceRepository::new(connection.clone())),
        Arc::new(PgBaremetalRepository::new(connection.clone())),
        Arc::new(PgLoadBalancerRepository::new(connection.clone())),
        Arc::new(PgPassthroughDeviceRepository::new(connection.clone())),
        Arc::new(PgNoticeRepository::new(connection.clone())),
        Arc::new(PgEmailTemplateRepository::new(connection.clone())),
        Arc::new(PgRecipeRepository::new(connection.clone())),
        panel_settings,
        Arc::new(PgHookRepository::new(connection.clone())),
        Arc::new(PgHighAvailabilityRepository::new(connection.clone())),
        servers.clone(),
        gateway.clone(),
    ));
    let dns = Arc::new(DnsService::new(
        Arc::new(PgDnsServerRepository::new(connection.clone())),
        Arc::new(PgDnsZoneRepository::new(connection.clone())),
        Arc::new(PgDomainForwardingRepository::new(connection.clone())),
        Arc::new(persistence::PgDnsPlanRepository::new(connection.clone())),
        Arc::new(PgIpPoolRepository::new(connection.clone())),
        servers.clone(),
        app_dns::select_backend(std::env::var("LEAF_DNS_BACKEND").ok().as_deref()),
        cipher.clone(),
    ));

    let state = http_core::AppState {
        auth,
        security,
        tools,
        panel,
        nodes: node_service,
        servers: server_service,
        roles: role_service,
        subusers: subuser_service,
        media,
        storage,
        networking,
        firewall,
        backups,
        operations,
        clustering,
        platform,
        dns,
        cipher: cipher.clone(),
        features: ClientFeatures::default(),
        stats_interval: Duration::from_millis(config.stats_interval_ms),
    };

    let router = app(state, &config, acme_challenges);
    let address: SocketAddr = config.bind.parse().context("parsing the bind address")?;

    tracing::info!(bind = %config.bind, "leaf-api serving");

    let listener = tokio::net::TcpListener::bind(address)
        .await
        .context("binding the HTTP listener")?;
    // `SmartIpKeyExtractor` keys the login limit by the client's address, which
    // it reads from `ConnectInfo`. Without this the governor cannot extract a
    // key and answers every login with `500`.
    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
    .context("serving the panel")?;

    Ok(())
}

/// The panel's router: resource crates, sessions, and the layers around them.
fn app(
    state: http_core::AppState,
    config: &ApiConfig,
    acme_challenges: Arc<AcmeChallenges>,
) -> Router {
    let origins: Vec<HeaderValue> = config
        .cors_origins
        .iter()
        .filter_map(|origin| origin.parse().ok())
        .collect();

    // Login is the one unauthenticated endpoint worth abusing, so it alone gets
    // the rate limit; every other route is already behind a session.
    let governor = GovernorConfigBuilder::default()
        .per_second(1)
        .burst_size(20)
        .finish()
        .expect("a valid governor configuration");

    let sessions = Router::new()
        .route(
            "/sessions/current",
            axum::routing::get(http_sessions::current).delete(http_sessions::logout),
        )
        .with_state(state.clone());

    // Every resource crate mounts its own full path under `/api/v1`, so the
    // composition root only merges them. `nest` would build a separate service,
    // and the session layer applied outside it never reaches the handlers: the
    // `Session` extractor then answers `500` on every route that needs one.
    let resources = Router::new()
        .merge(http_sessions::login_router())
        .layer(GovernorLayer::new(governor))
        .merge(sessions)
        .merge(http_sessions::security::router())
        .merge(http_users::router())
        .merge(http_access::router())
        .merge(http_nodes::router())
        .merge(http_servers::router())
        .merge(http_media::router())
        .merge(http_storage::router())
        .merge(http_networking::router())
        .merge(http_firewall::router())
        .merge(http_backups::router())
        .merge(http_operations::router())
        .merge(http_platform::router())
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            http_core::maintenance_guard,
        ))
        .layer(SessionManagerLayer::new(MemoryStore::default()));

    Router::new()
        .route(
            "/.well-known/acme-challenge/{token}",
            axum::routing::get(
                move |axum::extract::Path(token): axum::extract::Path<String>| {
                    let challenges = acme_challenges.clone();
                    async move {
                        axum::response::Response::builder()
                            .status(if challenges.get(&token).is_some() {
                                axum::http::StatusCode::OK
                            } else {
                                axum::http::StatusCode::NOT_FOUND
                            })
                            .body(axum::body::Body::from(
                                challenges.get(&token).unwrap_or_default(),
                            ))
                            .unwrap_or_default()
                    }
                },
            ),
        )
        .merge(http_core::health_router())
        .merge(resources)
        .merge(openapi_router())
        .layer(
            CorsLayer::new()
                .allow_origin(origins)
                .allow_methods([
                    Method::GET,
                    Method::POST,
                    Method::PATCH,
                    Method::PUT,
                    Method::DELETE,
                ])
                .allow_credentials(true)
                .allow_headers([header::CONTENT_TYPE]),
        )
        .layer(TraceLayer::new_for_http())
        .layer(CompressionLayer::new())
        .layer(TimeoutLayer::with_status_code(
            axum::http::StatusCode::REQUEST_TIMEOUT,
            Duration::from_secs(30),
        ))
        .with_state(state)
}

fn openapi_router() -> Router<http_core::AppState> {
    Router::new().route(
        "/api/v1/openapi.json",
        axum::routing::get(|| async { axum::Json(document()) }),
    )
}

/// Resolve a node id to the address its agent listens on.
///
/// The lookup reads the node record on every dial, so a node whose address an
/// administrator changed is reached at the new one as soon as its channel is
/// rebuilt.
fn node_lookup(nodes: Arc<PgNodeRepository>) -> Arc<dyn Fn(NodeId) -> NodeLookup + Send + Sync> {
    Arc::new(move |id| {
        let repository = Arc::clone(&nodes);

        Box::pin(async move {
            let node = domain_nodes::NodeRepository::find_by_id(repository.as_ref(), id).await?;

            Ok(node.map(|node| NodeAddress {
                host: node.hostname().to_owned(),
                port: node.port(),
                server_name: node.name().to_owned(),
            }))
        })
    })
}

/// Records access changes to the tracing log until the activity log adapter
/// Records access changes to the tracing log until the activity log adapter
/// owns the `AccessEvents` port.
struct TracingAccessEvents;

#[async_trait::async_trait]
impl AccessEvents for TracingAccessEvents {
    async fn record(&self, event: &AccessEvent) -> Result<(), DomainError> {
        tracing::info!(
            event = %event.event,
            actor_id = %event.actor_id,
            subject_user_id = %event.subject_user_id,
            server_id = %event.server_id,
            permissions = ?event.permissions,
            previous_permissions = ?event.previous_permissions,
            "access event recorded"
        );
        Ok(())
    }
}
