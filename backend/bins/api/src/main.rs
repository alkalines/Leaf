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
use app_auth::{AuthService, PasswordHasher};
use app_nodes::NodeService;
use app_servers::ServerService;
use axum::Router;
use axum::http::{HeaderValue, Method, header};
use crypto::{Argon2Hasher, TotpCode};
use domain_access::{AccessEvent, AccessEvents, SftpRevoker};
use jobs::ApalisJobQueue;
use leaf_config::ApiConfig;
use leaf_kernel::clock::Clock;
use leaf_kernel::clock::SystemClock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};
use persistence::{
    PgNodeRepository, PgRoleRepository, PgServerRepository, PgSubuserRepository, PgUserRepository,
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

    let server_service = Arc::new(ServerService::new(servers.clone(), nodes, queue, gateway));
    let role_service = Arc::new(RoleService::new(roles, users.clone()));
    let subuser_service = Arc::new(SubuserService::new(
        subusers,
        users,
        servers,
        hasher,
        Arc::new(NoSftpSessions),
        Arc::new(TracingAccessEvents),
    ));

    let state = http_core::AppState {
        auth,
        nodes: node_service,
        servers: server_service,
        roles: role_service,
        subusers: subuser_service,
        features: ClientFeatures::default(),
        stats_interval: Duration::from_millis(config.stats_interval_ms),
    };

    let router = app(state, &config);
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
fn app(state: http_core::AppState, config: &ApiConfig) -> Router {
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
        .merge(http_users::router())
        .merge(http_access::router())
        .merge(http_nodes::router())
        .merge(http_servers::router())
        .layer(SessionManagerLayer::new(MemoryStore::default()));

    Router::new()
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

/// No SFTP transport exists yet, so there are no active transfer sessions to
/// revoke. The file/backup agent protocol replaces this adapter when it lands.
struct NoSftpSessions;

#[async_trait::async_trait]
impl SftpRevoker for NoSftpSessions {
    async fn revoke_sftp(&self, _server_id: ServerId, _user_id: UserId) -> Result<(), DomainError> {
        Ok(())
    }
}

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
