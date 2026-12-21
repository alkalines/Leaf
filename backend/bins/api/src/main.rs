//! Composition root for the HTTP panel: config, services, adapters and axum.
//!
//! `leaf-api openapi` prints the `OpenAPI` document on stdout, which is what
//! `just gen-api` feeds to the frontend generator. `pki init` and `pki
//! issue-node` create the development certificates, so an operator never
//! hand-edits a key.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use agent_client::{
    AgentEventChannel, AgentPool, AgentSessionControl, AgentTunnelTransport, NodeAddress,
    NodeLookup, PanelNodeEventHandler, PkiMaterial, SessionValidateHandler,
};
use anyhow::{Context, bail};
use app_access::{AccessService, ClientFeatures, SubuserService};
use app_api_keys::ApiKeyService;
use app_audit::ActivityIngestionService;
use app_auth::{AuthPorts, AuthService, RegisterInput};
use app_backups::BackupService;
use app_clustering::ClusteringService;
use app_databases::DatabaseService;
use app_dns::DnsService;
use app_eggs::{EggCatalogService, EggService, JsonEggDocumentImporter};
use app_extensions::ExtensionService;
use app_firewall::FirewallService;
use app_media::MediaService;
use app_mounts::MountService;
use app_networking::NetworkingService;
use app_nodes::NodeService;
use app_notifications::{NotificationService, PanelNotificationSettings};
use app_operations::OperationsService;
use app_ops::{HealthPorts, HealthService, LogPorts, LogService};
use app_organizations::OrganizationService;
use app_platform::{PanelPorts, PanelService, PlatformService, ToolsService};
use app_servers::transfer_relay::{PanelTransferRelay, TransferEventChannel};
use app_servers::{NodePqKeySource, ScheduleService, ServerService, StartupService};
use app_settings::{SettingsEnvironment, SettingsService};
use app_sso::{SsoPorts, SsoService};
use app_storage::StorageService;
use app_tunnel::{OpenRateLimit, TunnelConfig, TunnelKind as AppTunnelKind, TunnelSessionManager};
use axum::Router;
use axum::http::{HeaderValue, Method, header};
use axum::response::IntoResponse;
use crypto::{AeadCipher, Argon2Hasher, TotpCode};
use domain_access::{AccessEvent, AccessEvents};
use domain_audit::{AuditRepository, AuditSink, AuditUnitOfWork};
use domain_nodes::{NodeCertificateAuthority, NodeGrantSigner, NodePqPublicKey};
use domain_notifications::Notifier;
use domain_ops::HealthConfig;
use domain_users::{ProfilePreferences, User};
use jobs::ApalisJobQueue;
use leaf_config::ApiConfig;
use leaf_kernel::archive::BackupArchiveStore;
use leaf_kernel::cipher::SecretCipher;
use leaf_kernel::clock::Clock;
use leaf_kernel::clock::SystemClock;
use leaf_kernel::error::DomainError;
use leaf_kernel::grants::{GrantClaims, GrantInstance};
use leaf_kernel::id::{NodeId, RoleId, UserId};
use node_protocol::session_auth::{SessionValidatePayload, SessionValidateResultPayload};
use panel_adapters::{
    AcmeChallenges, CertificateService, FilePanelLogStore, HttpEggCatalogSource,
    HttpEggUpdateSource, HttpLogUploader, HttpUpdateSource, LdapDirectoryAuthenticator,
    LocalArchiveStore, NodePki, PgDatabaseMaintenance, SmtpMailer, SqlxDatabaseHost,
    SystemHealthProbe, SystemPanelHost,
};
use persistence::{
    DeviceSessionIssuer, PgActiveOrganizationStore, PgApiKeyRepository, PgAuditRepository,
    PgAuditSink, PgAuditUnitOfWork, PgAuthSettingsRepository, PgBackupHostRepository,
    PgBackupPlanRepository, PgBackupRepository, PgBackupServerRepository,
    PgBackupSettingsRepository, PgBaremetalRepository, PgChallengeStore,
    PgConsoleSessionRepository, PgContainerRepository, PgDatabaseHostRepository, PgDiskRepository,
    PgDnsPlanRepository, PgDnsServerRepository, PgDnsZoneRepository, PgDomainForwardingRepository,
    PgEggCatalogCache, PgEggRepository, PgEggUsage, PgEggVariableRepository, PgEmailChangeLog,
    PgEmailChangeRepository, PgEmailTemplateRepository, PgFirewallPlanRepository,
    PgHighAvailabilityRepository, PgHookRepository, PgIdentityProviderRepository,
    PgImportSourceRepository, PgInstalledApplicationRepository, PgIpPoolRepository,
    PgIpv6SubnetRepository, PgIsoRepository, PgLinkedIdentityRepository, PgLoadBalancerRepository,
    PgMediaGroupRepository, PgMonitoringRepository, PgMountRepository,
    PgNetworkOperationsRepository, PgNodeGroupRepository, PgNodeRepository, PgNoticeRepository,
    PgNotificationPreferenceRepository, PgOrganizationRepository, PgPanelSettingsRepository,
    PgPasskeyRepository, PgPassthroughDeviceRepository, PgPendingUploadRepository,
    PgPoolRepository, PgRecipeRepository, PgRestoreRepository, PgRoleRepository,
    PgScheduleRepository, PgSecurityGroupRepository, PgServerDatabaseRepository,
    PgServerFirewallRepository, PgServerGroupRepository, PgServerRepository, PgSessionRepository,
    PgSettingsRepository, PgSftpCredentialRepository, PgStorageServerRepository,
    PgSubuserRepository, PgTaskRepository, PgTemplateRepository, PgTokenRepository,
    PgTransferBatchRepository, PgUserPlanRepository, PgUserRepository, PgVirtAiStore,
    PgVolumeRepository, PgVpcRepository, PgVpsPlanRepository,
};
use pki::CertificateAuthority;
use plugin_host::{ExtensionHostAdapter, HostConfig};
use sea_orm::{Database, DatabaseConnection};
use semver::Version;
use tower_governor::governor::GovernorConfigBuilder;
use tower_governor::{GovernorError, GovernorLayer};
use tower_http::compression::CompressionLayer;
use tower_http::cors::CorsLayer;
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;
use tower_sessions::{Expiry, SessionManagerLayer, SessionStore};
use tower_sessions_sqlx_store::PostgresStore;

mod installer;
mod sftp;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let command = std::env::args().nth(1);
    if command.is_some() {
        leaf_telemetry::init();
    }

    match command.as_deref() {
        Some("openapi") => print_openapi(),
        Some("pki") => pki_command(),
        Some("user") => user_command().await,
        Some(other) => {
            bail!("unknown command `{other}`; expected `openapi`, `pki`, `user` or nothing")
        }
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

    document.merge(http_core::document());
    document.merge(http_sessions::document());
    document.merge(http_users::document());
    document.merge(http_nodes::document());
    document.merge(http_servers::document());
    document.merge(http_access::document());
    document.merge(http_settings::document());
    document.merge(http_organizations::document());
    document.merge(http_api_keys::document());
    document.merge(http_sso::document());
    document.merge(http_media::document());
    document.merge(http_storage::document());
    document.merge(http_networking::document());
    document.merge(http_firewall::document());
    document.merge(http_backups::document());
    document.merge(http_mounts::document());
    document.merge(http_databases::document());
    document.merge(http_operations::document());
    document.merge(http_eggs::document());
    document.merge(http_platform::document());
    document.merge(http_notifications::document());
    document.merge(http_installer::document());
    document.merge(http_ops::document());
    document.merge(http_extensions::document());
    document.merge(http_audit::document());
    document.merge(http_remote::document());
    document.merge(service_document());
    document
}

/// The `OpenAPI` paths owned by the composition root itself.
#[must_use]
pub fn service_document() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(paths(acme_challenge, openapi_document))]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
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

/// What an operator asked the `user` subcommand to do.
#[derive(Debug, PartialEq, Eq)]
enum UserCommand {
    Create {
        email: String,
        password: String,
        username: Option<String>,
        display_name: Option<String>,
        admin: bool,
    },
    Edit {
        identifier: String,
        email: Option<String>,
        username: Option<String>,
        display_name: Option<String>,
        password: Option<String>,
        admin: Option<bool>,
    },
    Delete {
        identifier: String,
    },
    Admin {
        identifier: String,
    },
}

/// Parse `leaf-api user <create|edit|delete|admin> ...`.
fn parse_user_command(args: &[String]) -> anyhow::Result<UserCommand> {
    match args.first().map(String::as_str) {
        Some("create") => parse_create_user(&args[1..]),
        Some("edit") => parse_edit_user(&args[1..]),
        Some("delete") => {
            parse_identifier_command(args, |identifier| UserCommand::Delete { identifier })
        }
        Some("admin") => {
            parse_identifier_command(args, |identifier| UserCommand::Admin { identifier })
        }
        _ => bail!(
            "expected `user create <email> <password> [--username <name>] [--display-name <name>] [--admin]`, \
             `user edit <identifier> [--email <email>] [--username <name>] [--display-name <name>] \
             [--password <password>] [--admin|--no-admin]`, `user delete <identifier>`, or \
             `user admin <identifier>`"
        ),
    }
}

fn parse_create_user(args: &[String]) -> anyhow::Result<UserCommand> {
    let (email, password) = match args {
        [email, password, ..] => (email.clone(), password.clone()),
        _ => bail!("`user create` needs an email and a password"),
    };
    let mut username = None;
    let mut display_name = None;
    let mut admin = false;
    let mut index = 2;
    while index < args.len() {
        match args[index].as_str() {
            "--username" => username = Some(flag_value(args, &mut index, "--username")?),
            "--display-name" => {
                display_name = Some(flag_value(args, &mut index, "--display-name")?);
            }
            "--admin" => admin = true,
            other => bail!("unknown option `{other}` for `user create`"),
        }
        index += 1;
    }

    Ok(UserCommand::Create {
        email,
        password,
        username,
        display_name,
        admin,
    })
}

fn parse_edit_user(args: &[String]) -> anyhow::Result<UserCommand> {
    let Some(identifier) = args.first().cloned() else {
        bail!("`user edit` needs an email, username, or id");
    };
    let mut email = None;
    let mut username = None;
    let mut display_name = None;
    let mut password = None;
    let mut admin = None;
    let mut index = 1;
    while index < args.len() {
        match args[index].as_str() {
            "--email" => email = Some(flag_value(args, &mut index, "--email")?),
            "--username" => username = Some(flag_value(args, &mut index, "--username")?),
            "--display-name" => {
                display_name = Some(flag_value(args, &mut index, "--display-name")?);
            }
            "--password" => password = Some(flag_value(args, &mut index, "--password")?),
            "--admin" => {
                if admin.is_some() {
                    bail!("`--admin` and `--no-admin` cannot be combined");
                }
                admin = Some(true);
            }
            "--no-admin" => {
                if admin.is_some() {
                    bail!("`--admin` and `--no-admin` cannot be combined");
                }
                admin = Some(false);
            }
            other => bail!("unknown option `{other}` for `user edit`"),
        }
        index += 1;
    }

    if email.is_none()
        && username.is_none()
        && display_name.is_none()
        && password.is_none()
        && admin.is_none()
    {
        bail!("`user edit` needs at least one change");
    }

    Ok(UserCommand::Edit {
        identifier,
        email,
        username,
        display_name,
        password,
        admin,
    })
}

fn parse_identifier_command(
    args: &[String],
    build: impl FnOnce(String) -> UserCommand,
) -> anyhow::Result<UserCommand> {
    match args {
        [_, identifier] => Ok(build(identifier.clone())),
        _ => bail!("expected exactly one email, username, or id"),
    }
}

fn flag_value(args: &[String], index: &mut usize, flag: &str) -> anyhow::Result<String> {
    *index += 1;
    args.get(*index)
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("`{flag}` needs a value"))
}

/// `leaf-api user ...`: create, edit, delete, and grant Root Admin.
#[expect(
    clippy::too_many_lines,
    reason = "one CLI command dispatcher handles all user subcommands in one place"
)]
async fn user_command() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(2).collect();
    let command = parse_user_command(&args)?;
    let config = ApiConfig::load().context("loading the API config")?;
    let connection = Database::connect(&config.database_url)
        .await
        .context("connecting to the database")?;
    let repositories = Repositories::new(&connection, &config.default_language);
    let audit_sink: Arc<dyn AuditSink> = Arc::new(PgAuditSink::new(connection.clone()));
    let panel_settings = Arc::new(PgPanelSettingsRepository::new(connection.clone()));
    let cipher: Arc<dyn SecretCipher> =
        Arc::new(AeadCipher::new(&config.secret_key).context("building the secret cipher")?);
    let mail_overrides =
        SettingsEnvironment::from_process(config.demo_mode, config.settings_read_only)
            .mail_overrides();
    let email_templates: Arc<dyn domain_platform::EmailTemplateRepository> =
        Arc::new(PgEmailTemplateRepository::new(connection.clone()));
    let auth_mailer: Arc<dyn app_auth::Mailer> = Arc::new(
        leaf_mailer::SmtpMailer::new(config.mail.clone(), panel_settings, cipher.clone())
            .with_overrides(mail_overrides)
            .with_templates(email_templates),
    );
    let auth = build_auth_service(
        &connection,
        repositories.users.clone(),
        None,
        audit_sink.clone(),
        auth_mailer,
        cipher,
    );
    let access = AccessService::new(
        repositories.roles.clone(),
        repositories.users.clone(),
        audit_sink,
    );

    match command {
        UserCommand::Create {
            email,
            password,
            username,
            display_name,
            admin,
        } => {
            let user = auth
                .register_account(RegisterInput {
                    email,
                    username,
                    password,
                    display_name,
                    captcha_response: None,
                })
                .await
                .context("creating the user")?;
            if admin || user.is_admin() {
                grant_root_admin(&access, user.id()).await?;
            }
            println!("created {} ({})", user.email().as_str(), user.id());
        }
        UserCommand::Edit {
            identifier,
            email,
            username,
            display_name,
            password,
            admin,
        } => {
            let target = resolve_user(&auth, &identifier).await?;
            if let Some(email) = email {
                auth.change_email_as_admin(
                    domain_audit::AuditContext::user(target.id()),
                    target.id(),
                    &email,
                )
                .await
                .context("changing the email")?;
            }
            if let Some(username) = username {
                auth.change_username_as_admin(
                    domain_audit::AuditContext::user(target.id()),
                    target.id(),
                    &username,
                )
                .await
                .context("changing the username")?;
            }
            if let Some(display_name) = display_name {
                let current = auth
                    .find_user(target.id())
                    .await
                    .context("loading the user")?;
                let profile = current.profile();
                let preferences = ProfilePreferences::with_extras(
                    Some(display_name),
                    profile.language().map(ToOwned::to_owned),
                    profile.timezone().map(ToOwned::to_owned),
                    profile.appearance(),
                    profile.avatar().map(ToOwned::to_owned),
                    profile.customization().cloned(),
                )
                .context("validating the display name")?;
                auth.update_profile(domain_audit::AuditContext::user(target.id()), preferences)
                    .await
                    .context("updating the display name")?;
            }
            if let Some(password) = password {
                auth.set_password_as_admin(
                    domain_audit::AuditContext::user(target.id()),
                    target.id(),
                    &password,
                )
                .await
                .context("setting the password")?;
            }
            if let Some(admin) = admin {
                set_root_admin(&access, target.id(), admin).await?;
            }
            let updated = auth
                .find_user(target.id())
                .await
                .context("loading the updated user")?;
            println!("updated {} ({})", updated.email().as_str(), updated.id());
        }
        UserCommand::Delete { identifier } => {
            let target = resolve_user(&auth, &identifier).await?;
            let owned = domain_servers::ServerRepository::list_by_owner(
                repositories.servers.as_ref(),
                target.id(),
            )
            .await
            .context("checking the user's servers")?;
            if !owned.is_empty() {
                bail!(
                    "{} still owns {} server(s)",
                    target.email().as_str(),
                    owned.len()
                );
            }
            access
                .ensure_root_admin(RoleId::new())
                .await
                .context("seeding the Root Admin role")?;
            if access
                .is_root_admin(target.id())
                .await
                .context("reading the user's roles")?
                && access
                    .root_admin_count()
                    .await
                    .context("counting Root Admins")?
                    <= 1
            {
                bail!("the last Root Admin cannot be deleted");
            }
            auth.delete_user(domain_audit::AuditContext::user(target.id()), target.id())
                .await
                .context("deleting the user")?;
            println!("deleted {} ({})", target.email().as_str(), target.id());
        }
        UserCommand::Admin { identifier } => {
            let target = resolve_user(&auth, &identifier).await?;
            grant_root_admin(&access, target.id()).await?;
            println!(
                "granted Root Admin to {} ({})",
                target.email().as_str(),
                target.id()
            );
        }
    }

    Ok(())
}

async fn resolve_user(auth: &AuthService, identifier: &str) -> anyhow::Result<User> {
    if let Ok(id) = identifier.parse::<UserId>() {
        return auth.find_user(id).await.context("looking up the user");
    }

    auth.find_by_identifier(identifier)
        .await
        .context("looking up the user")?
        .ok_or_else(|| anyhow::anyhow!("no user matches `{identifier}`"))
}

async fn grant_root_admin(access: &AccessService, user_id: UserId) -> anyhow::Result<()> {
    let root = access
        .ensure_root_admin(RoleId::new())
        .await
        .context("seeding the Root Admin role")?;
    access
        .assign_root_admin(
            domain_audit::AuditContext::user(user_id),
            user_id,
            root.id(),
        )
        .await
        .context("granting Root Admin")
}

async fn set_root_admin(
    access: &AccessService,
    user_id: UserId,
    admin: bool,
) -> anyhow::Result<()> {
    if admin {
        return grant_root_admin(access, user_id).await;
    }

    let root = access
        .ensure_root_admin(RoleId::new())
        .await
        .context("seeding the Root Admin role")?;
    access
        .unassign_role(
            domain_audit::AuditContext::user(user_id),
            user_id,
            root.id(),
        )
        .await
        .context("revoking Root Admin")
}

async fn serve() -> anyhow::Result<()> {
    let config = ApiConfig::load().context("loading the API config")?;
    leaf_telemetry::init_writing(&config.log_dir, "panel.log")
        .context("initialising the panel log file")?;
    let connection = Database::connect(&config.database_url)
        .await
        .context("connecting to the database")?;

    let repositories = Repositories::new(&connection, &config.default_language);
    let material = PkiMaterial::load(std::path::Path::new(&config.pki_dir))
        .context("loading the panel's certificate material")?;
    let lookup = node_lookup(Arc::clone(&repositories.nodes));
    let gateway = Arc::new(AgentPool::new(material, lookup));

    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let pool = sea_orm::sqlx::postgres::PgPoolOptions::new()
        .max_connections(2)
        .connect(&config.database_url)
        .await
        .context("opening the job pool")?;
    let queue = Arc::new(ApalisJobQueue::new(pool).await?);

    let acme_challenges = Arc::new(AcmeChallenges::default());
    let state = build_state(
        &config,
        &connection,
        repositories,
        gateway,
        queue,
        clock,
        acme_challenges.clone(),
    )
    .await?;

    let store = PostgresStore::new(pool_for_sessions(&config.database_url).await?);
    store
        .migrate()
        .await
        .context("installing the session store schema")?;
    let router = app(state, &config, store, acme_challenges);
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

/// The Postgres-backed repositories the services share.
struct Repositories {
    users: Arc<PgUserRepository>,
    nodes: Arc<PgNodeRepository>,
    servers: Arc<PgServerRepository>,
    roles: Arc<PgRoleRepository>,
    sessions: Arc<PgSessionRepository>,
    organizations: Arc<PgOrganizationRepository>,
    api_keys: Arc<PgApiKeyRepository>,
    settings: Arc<PgSettingsRepository>,
}

impl Repositories {
    fn new(connection: &DatabaseConnection, default_language: &str) -> Self {
        Self {
            users: Arc::new(PgUserRepository::new(connection.clone())),
            nodes: Arc::new(PgNodeRepository::new(connection.clone())),
            servers: Arc::new(PgServerRepository::new(connection.clone())),
            roles: Arc::new(PgRoleRepository::new(connection.clone())),
            sessions: Arc::new(PgSessionRepository::new(connection.clone())),
            organizations: Arc::new(PgOrganizationRepository::new(connection.clone())),
            api_keys: Arc::new(PgApiKeyRepository::new(connection.clone())),
            settings: Arc::new(
                PgSettingsRepository::new(connection.clone())
                    .with_default_language(default_language),
            ),
        }
    }
}

/// Assemble every service over the repositories and the running config.
#[expect(
    clippy::too_many_lines,
    reason = "the composition root wires every repository and service in one place"
)]
async fn build_state(
    config: &ApiConfig,
    connection: &DatabaseConnection,
    repositories: Repositories,
    gateway: Arc<AgentPool>,
    queue: Arc<ApalisJobQueue>,
    clock: Arc<dyn Clock>,
    acme_challenges: Arc<AcmeChallenges>,
) -> anyhow::Result<http_core::AppState> {
    let Repositories {
        users,
        nodes,
        servers,
        roles,
        sessions,
        organizations,
        api_keys,
        settings,
    } = repositories;
    let settings_document: Arc<dyn domain_settings::SettingsRepository> = settings.clone();
    let email_templates: Arc<dyn domain_platform::EmailTemplateRepository> =
        Arc::new(PgEmailTemplateRepository::new(connection.clone()));

    let cipher: Arc<dyn SecretCipher> =
        Arc::new(AeadCipher::new(&config.secret_key).context("building the secret cipher")?);
    let archive_store: Arc<dyn BackupArchiveStore> = Arc::new(LocalArchiveStore::new(
        std::path::Path::new(&config.data_dir).join("backups"),
    ));
    let settings_environment =
        SettingsEnvironment::from_process(config.demo_mode, config.settings_read_only);
    let mail_overrides = settings_environment.mail_overrides();
    let panel_settings = Arc::new(PgPanelSettingsRepository::new(connection.clone()));
    let panel_mailer: Arc<dyn leaf_kernel::mail::Mailer> = Arc::new(
        SmtpMailer::new(panel_settings.clone(), cipher.clone())
            .with_overrides(mail_overrides.clone()),
    );
    let notifications = Arc::new(NotificationService::new(
        users.clone(),
        Arc::new(PgNotificationPreferenceRepository::new(connection.clone())),
        Arc::new(
            PanelNotificationSettings::new(settings.clone(), panel_settings.clone())
                .with_overrides(settings_environment.overrides().clone()),
        ),
        panel_mailer.clone(),
        email_templates.clone(),
    ));
    let extensions = Arc::new(domain_extensions::ExtensionPointRegistry::new());
    let settings_service = Arc::new(
        SettingsService::with_environment(settings, settings_environment)
            .with_extension_points(Arc::clone(&extensions)),
    );
    let effective_panel_settings = settings_service
        .refresh_panel_settings()
        .await
        .context("loading panel settings")?;
    let extension_host = build_extension_host(
        config,
        effective_panel_settings.extension_safe_mode(),
        effective_panel_settings.extension_development_mode(),
        effective_panel_settings.extension_import_size_limit_bytes(),
        Arc::clone(&extensions),
    )?;
    let extension_host_port: Arc<dyn domain_extensions::ExtensionHostPort> = extension_host.clone();
    let extension_compatibility: Arc<dyn domain_extensions::ExtensionCompatibility> =
        extension_host.clone();
    let extension_service = Arc::new(ExtensionService::new(extension_host_port));
    let webhook_service = Arc::new(
        app_operations::WebhookService::new(
            Arc::new(persistence::PgWebhookRepository::new(connection.clone())),
            Arc::clone(&clock),
            Arc::new(
                app_operations::HttpWebhookDispatcher::new(std::time::Duration::from_secs(
                    u64::from(effective_panel_settings.webhook_timeout_seconds()),
                ))
                .context("building the webhook dispatcher")?,
            ),
        )
        .with_extension_points(Arc::clone(&extensions)),
    );
    webhook_service.set_retention(i64::from(effective_panel_settings.webhook_retention_days()));
    let audit_repository: Arc<dyn AuditRepository> =
        Arc::new(PgAuditRepository::new(connection.clone()));
    let base_sink: Arc<dyn AuditSink> = Arc::new(PgAuditSink::new(connection.clone()));
    let audit_unit: Arc<dyn AuditUnitOfWork> = Arc::new(PgAuditUnitOfWork::new(connection.clone()));
    let audit_sink: Arc<dyn AuditSink> = Arc::new(app_operations::WebhookAuditSink::new(
        base_sink,
        Arc::clone(&webhook_service),
    ));
    let audit = Arc::new(app_audit::AuditService::new(
        audit_repository,
        audit_sink.clone(),
        audit_unit,
        organizations.clone(),
        Arc::clone(&clock),
    ));
    let audited_tasks = || -> Arc<dyn domain_operations::TaskRepository> {
        Arc::new(app_operations::AuditedTaskRepository::new(
            Arc::new(PgTaskRepository::new(connection.clone())),
            audit_sink.clone(),
            Arc::clone(&clock),
        ))
    };
    let auth_mailer: Arc<dyn app_auth::Mailer> = Arc::new(
        leaf_mailer::SmtpMailer::new(config.mail.clone(), panel_settings.clone(), cipher.clone())
            .with_overrides(mail_overrides.clone())
            .with_templates(email_templates.clone()),
    );
    let auth = build_auth_service(
        connection,
        users.clone(),
        Some(notifications.clone()),
        audit_sink.clone(),
        auth_mailer,
        cipher.clone(),
    );
    let session_policy = leaf_kernel::policy::SessionPolicy {
        inactivity_seconds: config.session_inactivity_seconds,
        remember_me_seconds: config.session_remember_me_seconds,
    };
    let session_service = Arc::new(app_auth::SessionService::new(
        sessions.clone(),
        Arc::clone(&clock),
        session_policy,
        audit_sink.clone(),
    ));
    let access = Arc::new(AccessService::new(
        roles.clone(),
        users.clone(),
        audit_sink.clone(),
    ));
    let authority = CertificateAuthority::load(&config.pki_dir)
        .with_context(|| format!("loading the certificate authority from {}", config.pki_dir))?;
    let node_authority: Arc<dyn NodeCertificateAuthority> = Arc::new(NodePki::new(authority));
    let node_service = Arc::new(NodeService::new(
        nodes.clone(),
        servers.clone(),
        gateway.clone(),
        Arc::clone(&clock),
        app_nodes::NodeDeploymentPorts {
            authority: Arc::clone(&node_authority),
            cipher: cipher.clone(),
            panel_url: config.mail.public_url.clone(),
        },
        audit_sink.clone(),
    ));

    let networking = Arc::new(
        NetworkingService::new(
            Arc::new(PgIpPoolRepository::new(connection.clone())),
            Arc::new(PgIpv6SubnetRepository::new(connection.clone())),
            Arc::new(PgVpcRepository::new(connection.clone())),
            Arc::new(PgSecurityGroupRepository::new(connection.clone())),
            Arc::new(PgNetworkOperationsRepository::new(connection.clone())),
            servers.clone(),
            gateway.clone(),
            Arc::new(PgVpsPlanRepository::new(connection.clone())),
            Arc::new(PgNodeGroupRepository::new(connection.clone())),
            audit_sink.clone(),
        )
        .with_template_mailer(notifications.clone()),
    );
    let transfer_repo: Arc<dyn domain_servers::TransferRepository> =
        Arc::new(persistence::PgTransferRepository::new(connection.clone()));
    let batch_repo: Arc<dyn domain_servers::TransferBatchRepository> =
        Arc::new(PgTransferBatchRepository::new(connection.clone()));
    let egg_repo = Arc::new(PgEggRepository::new(connection.clone()));
    let egg_variables = Arc::new(PgEggVariableRepository::new(connection.clone()));
    let eggs = Arc::new(EggService::new(
        egg_repo.clone(),
        egg_variables.clone(),
        Arc::new(PgEggUsage::new(connection.clone())),
        Arc::new(HttpEggUpdateSource::new()),
    ));
    let egg_catalog = Arc::new(EggCatalogService::new(
        eggs.clone(),
        Arc::new(HttpEggCatalogSource::new(
            std::env::var("LEAF_EGG_CATALOG_URL").ok(),
        )),
        Arc::new(PgEggCatalogCache::new(connection.clone())),
        Arc::new(JsonEggDocumentImporter),
    ));
    let installer_service = Arc::new(installer::build_installer(
        config,
        auth.clone(),
        access.clone(),
        egg_catalog.clone(),
    ));
    let databases = Arc::new(
        DatabaseService::new(
            Arc::new(PgDatabaseHostRepository::new(connection.clone())),
            Arc::new(PgServerDatabaseRepository::new(connection.clone())),
            Arc::new(SqlxDatabaseHost::new()),
            servers.clone(),
            cipher.clone(),
            audit_sink.clone(),
        )
        .with_archive_store(archive_store.clone()),
    );
    let server_service = Arc::new(
        ServerService::new(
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
            Arc::new(PgPassthroughDeviceRepository::new(connection.clone())),
            audit_sink.clone(),
            Arc::new(PgBackupRepository::new(connection.clone())),
            Arc::new(PgRestoreRepository::new(connection.clone())),
            databases.clone(),
            audited_tasks(),
        )
        .with_clock(Arc::clone(&clock))
        .with_template_mailer(notifications.clone()),
    );
    let grant_key = pki::GrantSigningKey::load_or_init(&config.pki_dir)
        .context("loading the panel grant signing key")?;
    let grant_public = grant_key.public_key();
    let grant_signer: Arc<dyn NodeGrantSigner> = Arc::new(PkiGrantSigner { key: grant_key });
    let mut origins = config.cors_origins.clone();
    if !config.mail.public_url.trim().is_empty() {
        origins.push(config.mail.public_url.clone());
    }
    let tunnel_config = TunnelConfig::new(
        origins,
        60,
        3_600,
        600,
        OpenRateLimit::new(30, 60).context("building the tunnel open rate limit")?,
    )
    .context("building the tunnel policy")?;
    let tunnel_transport: Arc<dyn app_tunnel::TunnelTransport> =
        Arc::new(AgentTunnelTransport::new(gateway.clone()));
    let validation_manager: Arc<std::sync::OnceLock<Arc<TunnelSessionManager>>> =
        Arc::new(std::sync::OnceLock::new());
    let validate_handler = Arc::new(PanelSessionValidator {
        manager: Arc::clone(&validation_manager),
    });
    let session_control = Arc::new(AgentSessionControl::new(gateway.clone(), validate_handler));
    let tunnel_manager = Arc::new(
        TunnelSessionManager::new(
            Arc::clone(&tunnel_transport),
            Arc::clone(&grant_signer),
            Arc::clone(&clock),
            tunnel_config,
        )
        .context("building the tunnel session manager")?
        .with_revocation_notifier(session_control.clone()),
    );
    let _ = validation_manager.set(Arc::clone(&tunnel_manager));
    let node_keys: Arc<dyn app_servers::NodePqKeySource> = Arc::new(NodeTunnelKeys {
        nodes: nodes.clone() as Arc<dyn domain_nodes::NodeRepository>,
        authority: Arc::clone(&node_authority),
        clock: Arc::clone(&clock),
    });
    let node_events_slot: Arc<std::sync::OnceLock<Arc<app_servers::transfer::TransferService>>> =
        Arc::new(std::sync::OnceLock::new());
    let activity_ingestion = Arc::new(ActivityIngestionService::new(
        audit_sink.clone(),
        servers.clone(),
        Arc::clone(&clock),
    ));
    let event_channel = Arc::new(AgentEventChannel::new(
        gateway.clone(),
        Arc::new(PanelNodeEventHandler::new(
            activity_ingestion,
            server_service.reports(),
            Arc::clone(&node_events_slot),
        )),
    ));
    let transfer_relay = Arc::new(
        PanelTransferRelay::new(
            Arc::clone(&tunnel_transport),
            Arc::clone(&grant_signer),
            Arc::clone(&node_keys),
            Arc::clone(&clock),
            config.signed_url_ttl_seconds,
        )
        .context("building the transfer relay")?
        .with_event_channel(Arc::new(PanelTransferEvents {
            channel: Arc::clone(&event_channel),
        })),
    );
    let transfer_service = Arc::new(app_servers::transfer::TransferService::new(
        servers.clone(),
        nodes.clone(),
        transfer_repo.clone(),
        batch_repo.clone(),
        gateway.clone(),
        audit_sink.clone(),
        Arc::new(PgBackupRepository::new(connection.clone())),
        Arc::clone(&clock),
        queue.clone(),
        transfer_relay,
    ));
    let _ = node_events_slot.set(Arc::clone(&transfer_service));
    tokio::spawn({
        let nodes = nodes.clone();
        let node_keys = Arc::clone(&node_keys);
        let event_channel = Arc::clone(&event_channel);
        async move { node_event_loop(nodes, node_keys, event_channel).await }
    });
    let file_tunnels = Arc::new(
        http_core::FileTunnelService::new(
            Arc::clone(&tunnel_transport),
            Arc::clone(&grant_signer),
            grant_public,
            Arc::clone(&node_keys),
            Arc::clone(&clock),
            config.signed_url_ttl_seconds,
        )
        .context("building the file tunnel service")?,
    );
    server_service.install_tunnel(tunnel_manager, Arc::clone(&node_keys));
    server_service.install_session_control(Arc::new(PanelSessionControl {
        control: session_control,
    }));
    let sftp_credentials = Arc::new(PgSftpCredentialRepository::new(connection.clone()));
    let sftp_sessions = Arc::new(sftp::SftpSessions::new(sftp_credentials.clone()));
    let rate_limiter = Arc::new(app_access::RateLimiter::new(
        app_access::RateLimitPolicies::default(),
        Arc::clone(&clock),
    ));
    let subuser_service = Arc::new(
        SubuserService::new(
            Arc::new(PgSubuserRepository::new(connection.clone())),
            users.clone(),
            servers.clone(),
            Arc::new(Argon2Hasher),
            sftp_sessions.clone(),
            Arc::new(TracingAccessEvents),
            rate_limiter.clone(),
            audit_sink.clone(),
        )
        .with_extension_points(Arc::clone(&extensions))
        .with_clock(Arc::clone(&clock))
        .with_notifier(notifications.clone()),
    );
    let tools = Arc::new(ToolsService::new(
        Arc::new(PgContainerRepository::new(connection.clone())),
        sftp_credentials,
        Arc::new(PgInstalledApplicationRepository::new(connection.clone())),
        Arc::new(PgVirtAiStore::new(connection.clone())),
        servers.clone(),
        cipher.clone(),
        Arc::clone(&clock),
        gateway.clone(),
        audited_tasks(),
        queue.clone(),
        audit_sink.clone(),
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

    let panel = Arc::new(PanelService::new(PanelPorts {
        host: Arc::new(
            SystemPanelHost::new(
                env!("CARGO_PKG_VERSION"),
                vec![
                    "leaf-api".to_owned(),
                    "leaf-worker".to_owned(),
                    "leaf-agent".to_owned(),
                ],
            )
            .with_extension_compatibility(extension_compatibility),
        ),
        updates: Arc::new(HttpUpdateSource::new(config.update_url.clone())),
        certificates: Arc::new(CertificateService::new(
            acme_challenges.clone(),
            std::env::var("LEAF_ACME_STAGING").is_ok(),
        )),
        database: Arc::new(PgDatabaseMaintenance::new(
            config.database_url.clone(),
            connection.clone(),
        )),
        archives: archive_store.clone(),
        cipher: cipher.clone(),
        clock: Arc::clone(&clock),
        mailer: panel_mailer.clone(),
        users: users.clone(),
        nodes: nodes.clone(),
        templates: Arc::new(PgTemplateRepository::new(connection.clone())),
        isos: Arc::new(PgIsoRepository::new(connection.clone())),
        ip_pools: Arc::new(PgIpPoolRepository::new(connection.clone())),
        audit: audit_sink.clone(),
        settings: panel_settings.clone(),
        email_templates: email_templates.clone(),
        servers: servers.clone(),
        update_key: config.update_key.clone(),
        mail_overrides: mail_overrides.clone(),
    }));
    let media = Arc::new(MediaService::new(
        Arc::new(PgTemplateRepository::new(connection.clone())),
        Arc::new(PgIsoRepository::new(connection.clone())),
        Arc::new(PgMediaGroupRepository::new(connection.clone())),
        gateway.clone(),
        nodes.clone(),
        audited_tasks(),
    ));
    let storage = Arc::new(StorageService::new(
        Arc::new(PgPoolRepository::new(connection.clone())),
        Arc::new(PgStorageServerRepository::new(connection.clone())),
        Arc::new(PgVolumeRepository::new(connection.clone())),
        Arc::new(PgDiskRepository::new(connection.clone())),
        gateway.clone(),
        servers.clone(),
        audited_tasks(),
    ));
    let firewall = Arc::new(
        FirewallService::new(
            Arc::new(PgFirewallPlanRepository::new(connection.clone())),
            Arc::new(PgServerFirewallRepository::new(connection.clone())),
            servers.clone(),
            gateway.clone(),
        )
        .with_addresses(networking.clone()),
    );
    let transfer_signer = Arc::new(leaf_kernel::transfer::TransferSigner::new(
        config.signed_url_secret.clone().into_bytes(),
        Arc::clone(&clock),
        config.signed_url_ttl_seconds,
    ));
    let backup_tunnel = app_backups::NodeBackupTunnel::new(
        Arc::clone(&tunnel_transport),
        Arc::clone(&grant_signer),
        Arc::new(BackupNodeKeys {
            keys: Arc::clone(&node_keys),
        }),
        Arc::clone(&clock),
        config.signed_url_ttl_seconds,
    )
    .context("building the backup tunnel")?;
    let backups = Arc::new(
        BackupService::new(
            Arc::new(PgBackupServerRepository::new(connection.clone())),
            Arc::new(PgBackupPlanRepository::new(connection.clone())),
            Arc::new(PgBackupRepository::new(connection.clone())),
            Arc::new(PgRestoreRepository::new(connection.clone())),
            servers.clone(),
            queue.clone(),
            audited_tasks(),
            audit_sink.clone(),
            Arc::new(PgBackupHostRepository::new(connection.clone())),
            Arc::new(PgBackupSettingsRepository::new(connection.clone())),
            gateway.clone(),
            cipher.clone(),
            transfer_signer.clone(),
            Arc::clone(&clock),
            Arc::new(PgPendingUploadRepository::new(connection.clone())),
        )
        .with_backup_storage_access(Arc::new(panel_adapters::S3BackupTransport))
        .with_backup_tunnel(Arc::new(backup_tunnel))
        .with_notifier(notifications.clone())
        .with_extension_points(Arc::clone(&extensions))
        .with_host_resolver(Arc::new(panel_adapters::SystemHostResolver))
        .with_panel_settings(settings_document.clone()),
    );
    let task_types =
        app_servers::TaskTypeRegistry::builtin().with_extension_points(Arc::clone(&extensions));
    let schedules = Arc::new(
        ScheduleService::new(
            Arc::new(PgScheduleRepository::new(connection.clone())),
            servers.clone(),
            queue.clone(),
            audit_sink.clone(),
            Arc::clone(&clock),
        )
        .with_task_limit(config.schedule_task_limit)
        .with_task_types(task_types),
    );
    let operations = Arc::new(
        OperationsService::new(
            audited_tasks(),
            Arc::new(PgMonitoringRepository::new(connection.clone())),
            servers.clone(),
            audit_sink.clone(),
        )
        .with_template_mailer(notifications.clone()),
    );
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
        Arc::new(persistence::PgApiCredentialRepository::new(
            connection.clone(),
        )),
        Arc::new(PgNodeGroupRepository::new(connection.clone())),
        Arc::new(PgImportSourceRepository::new(connection.clone())),
        Arc::new(PgBaremetalRepository::new(connection.clone())),
        Arc::new(PgLoadBalancerRepository::new(connection.clone())),
        Arc::new(PgPassthroughDeviceRepository::new(connection.clone())),
        Arc::new(PgNoticeRepository::new(connection.clone())),
        email_templates.clone(),
        Arc::new(PgRecipeRepository::new(connection.clone())),
        panel_settings.clone(),
        Arc::new(PgHookRepository::new(connection.clone())),
        Arc::new(PgHighAvailabilityRepository::new(connection.clone())),
        servers.clone(),
        gateway.clone(),
        audit_sink.clone(),
    ));
    platform
        .ensure_email_templates()
        .await
        .context("seeding email templates")?;
    let dns = Arc::new(DnsService::new(
        Arc::new(PgDnsServerRepository::new(connection.clone())),
        Arc::new(PgDnsZoneRepository::new(connection.clone())),
        Arc::new(PgDomainForwardingRepository::new(connection.clone())),
        Arc::new(PgDnsPlanRepository::new(connection.clone())),
        Arc::new(PgIpPoolRepository::new(connection.clone())),
        servers.clone(),
        app_dns::select_backend(std::env::var("LEAF_DNS_BACKEND").ok().as_deref()),
        cipher.clone(),
    ));
    let organization_service = Arc::new(OrganizationService::new(
        organizations.clone(),
        users.clone(),
        Arc::clone(&clock),
        Arc::new(PgOrganizationResources {
            servers: servers.clone(),
        }),
        Arc::new(PgActiveOrganizationStore::new(connection.clone())),
        audit_sink.clone(),
    ));
    let api_key_service = Arc::new(ApiKeyService::new(
        api_keys,
        users.clone(),
        roles.clone(),
        organizations.clone(),
        Arc::clone(&clock),
        Arc::new(app_api_keys::Sha256SecretHasher),
        audit_sink.clone(),
    ));
    let sso = build_sso(
        config,
        connection,
        users.clone(),
        organizations,
        sessions,
        Arc::clone(&clock),
        Arc::clone(&extensions),
    )?;

    // The installation's two-factor requirement and the Root Admin seed.
    let two_factor_requirement: leaf_kernel::policy::TwoFactorRequirement = config
        .two_factor_requirement
        .parse()
        .context("two_factor_requirement")?;
    let _ = access
        .ensure_root_admin(leaf_kernel::id::RoleId::new())
        .await
        .context("seeding the Root Admin role")?;

    let mounts = Arc::new(MountService::new(Arc::new(PgMountRepository::new(
        connection.clone(),
    ))));
    let configuration = Arc::new(
        app_servers::ConfigurationService::new(
            server_service.clone(),
            egg_repo.clone(),
            egg_variables.clone(),
            mounts.clone(),
        )
        .with_extension_points(&extensions)
        .context("applying extension egg features")?,
    );
    let startup_service = Arc::new(StartupService::new(
        server_service.clone(),
        egg_repo.clone(),
        egg_variables.clone(),
        audit_sink.clone(),
        configuration.clone(),
    ));
    let health = Arc::new(HealthService::new(HealthPorts {
        probe: Arc::new(SystemHealthProbe::new(
            connection.clone(),
            &config.data_dir,
            &config.pki_dir,
            &config.installer_marker_path,
        )),
        nodes: nodes.clone(),
        gateway: gateway.clone(),
        roles: roles.clone(),
        clock: Arc::clone(&clock),
        config: HealthConfig {
            environment: config.environment.clone(),
            debug: config.debug,
            encryption_key_present: !config.secret_key.trim().is_empty(),
            panel_version: env!("CARGO_PKG_VERSION").to_owned(),
            minimum_node_version: config.minimum_node_version.clone(),
            minimum_runtime_version: config.minimum_runtime_version.clone(),
            required_extensions: config.required_extensions.clone(),
            scheduler_window_seconds: config.scheduler_window_seconds,
            disk_free_percent_threshold: config.disk_free_percent_threshold,
        },
    }));
    let logs = Arc::new(LogService::new(LogPorts {
        store: Arc::new(FilePanelLogStore::new(&config.log_dir)),
        uploader: Arc::new(HttpLogUploader::new(config.support_upload_url.clone())),
    }));
    let state = http_core::AppState {
        auth,
        session_service,
        logs,
        tools,
        panel,
        notifications: notifications.clone(),
        nodes: node_service,
        servers: server_service,
        startup: startup_service,
        configuration,
        subusers: subuser_service,
        media,
        storage,
        networking,
        firewall,
        backups,
        schedules,
        databases,
        operations,
        editable_descriptions: config.editable_descriptions,
        audit,
        activity_hide_admin: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        webhooks: webhook_service,
        mounts,
        transfers: transfer_service,
        transfer_repo,
        eggs,
        egg_catalog,
        clustering,
        platform,
        dns,
        cipher,
        features: ClientFeatures::default(),
        rate_limiter,
        file_tunnels,
        access,
        organizations: organization_service,
        settings: settings_service,
        sso,
        stats_interval: Duration::from_millis(config.stats_interval_ms),
        two_factor_requirement,
        api_keys: Some(api_key_service),
        installer: installer_service,
        clock,
        health,
        health_secret: config.health_secret.clone(),
        extensions,
        extension_service,
    };
    state
        .apply_panel_settings(&effective_panel_settings)
        .context("applying panel settings")?;
    Ok(state)
}

#[cfg(test)]
/// Build the extension host from the configured data directory and register
/// enabled extensions' contributions in `registry`.
fn build_extension_service(
    config: &ApiConfig,
    safe_mode: bool,
    development_mode: bool,
    import_size_limit_bytes: u64,
    registry: Arc<domain_extensions::ExtensionPointRegistry>,
) -> anyhow::Result<Arc<ExtensionService>> {
    let host = build_extension_host(
        config,
        safe_mode,
        development_mode,
        import_size_limit_bytes,
        registry,
    )?;
    let host_port: Arc<dyn domain_extensions::ExtensionHostPort> = host;
    Ok(Arc::new(ExtensionService::new(host_port)))
}

/// Open the extension host from the configured data directory and register
/// enabled extensions' contributions in `registry`.
fn build_extension_host(
    config: &ApiConfig,
    safe_mode: bool,
    development_mode: bool,
    import_size_limit_bytes: u64,
    registry: Arc<domain_extensions::ExtensionPointRegistry>,
) -> anyhow::Result<Arc<ExtensionHostAdapter>> {
    let extensions_dir = std::path::Path::new(&config.data_dir).join("extensions");
    let panel_version =
        Version::parse(env!("CARGO_PKG_VERSION")).context("parsing the panel version")?;
    let mut host_config = HostConfig::new(extensions_dir)
        .with_versions(panel_version, Version::new(1, 0, 0))
        .with_safe_mode(safe_mode)
        .with_development_mode(development_mode);
    host_config.limits.max_archive_bytes = import_size_limit_bytes;
    let host =
        ExtensionHostAdapter::open(host_config, registry).context("opening the extension host")?;
    Ok(Arc::new(host))
}

/// Assemble the SSO service over its Postgres-backed adapters.
fn build_sso(
    config: &ApiConfig,
    connection: &DatabaseConnection,
    users: Arc<PgUserRepository>,
    organizations: Arc<PgOrganizationRepository>,
    sessions: Arc<PgSessionRepository>,
    clock: Arc<dyn Clock>,
    extensions: Arc<domain_extensions::ExtensionPointRegistry>,
) -> anyhow::Result<Arc<SsoService>> {
    let webauthn = app_sso::WebauthnRsEngine::new("localhost", "http://localhost:5173")
        .context("building the WebAuthn engine")?;
    Ok(Arc::new(
        SsoService::new(SsoPorts {
            users,
            organizations,
            providers: Arc::new(PgIdentityProviderRepository::new(connection.clone())),
            identities: Arc::new(PgLinkedIdentityRepository::new(connection.clone())),
            passkeys: Arc::new(PgPasskeyRepository::new(connection.clone())),
            email_changes: Arc::new(PgEmailChangeRepository::new(connection.clone())),
            oidc: Arc::new(
                app_sso::OpenidConnectClient::new().context("building the OIDC client")?,
            ),
            oauth: Arc::new(
                app_sso::Oauth2SocialClient::new().context("building the OAuth client")?,
            ),
            sessions: Arc::new(DeviceSessionIssuer::new(sessions, Arc::clone(&clock))),
            handoff: Arc::new(app_sso::HmacHandoffSigner::new(
                Arc::new(app_sso::StaticSecretKey::new(
                    config.handoff_secret.clone().into_bytes(),
                )),
                Arc::clone(&clock),
            )),
            clock,
            web: Arc::new(webauthn),
            challenges: Arc::new(PgChallengeStore::new(connection.clone())),
        })
        .with_extension_points(extensions),
    ))
}

/// Assemble the auth service over the Postgres-backed adapters.
fn build_auth_service(
    connection: &DatabaseConnection,
    users: Arc<PgUserRepository>,
    notifier: Option<Arc<dyn Notifier>>,
    audit: Arc<dyn AuditSink>,
    mailer: Arc<dyn app_auth::Mailer>,
    cipher: Arc<dyn SecretCipher>,
) -> Arc<AuthService> {
    let mut service = AuthService::new(AuthPorts {
        users,
        tokens: Arc::new(PgTokenRepository::new(connection.clone())),
        sessions: Arc::new(PgSessionRepository::new(connection.clone())),
        email_changes: Arc::new(PgEmailChangeLog::new(connection.clone())),
        hasher: Arc::new(Argon2Hasher),
        totp: Arc::new(TotpCode::default()),
        secrets: Arc::new(crypto::SecureSecrets),
        mailer,
        captcha: Arc::new(app_auth::NoCaptcha),
        directory: Arc::new(LdapDirectoryAuthenticator::new(cipher.clone())),
        settings: Arc::new(PgAuthSettingsRepository::new(connection.clone())),
        cipher,
        clock: Arc::new(SystemClock),
        audit,
    });
    if let Some(notifier) = notifier {
        service = service.with_notifier(notifier);
    }
    Arc::new(service)
}

/// Open the sqlx pool the session store reads through.
async fn pool_for_sessions(database_url: &str) -> anyhow::Result<sea_orm::sqlx::postgres::PgPool> {
    sea_orm::sqlx::postgres::PgPoolOptions::new()
        .max_connections(2)
        .connect(database_url)
        .await
        .context("opening the session store pool")
}

/// The panel's router: resource crates, sessions, and the layers around them.
fn app(
    state: http_core::AppState,
    config: &ApiConfig,
    store: PostgresStore,
    acme_challenges: Arc<AcmeChallenges>,
) -> Router {
    let origins: Vec<HeaderValue> = config
        .cors_origins
        .iter()
        .filter_map(|origin| origin.parse().ok())
        .collect();

    // Login is the one unauthenticated endpoint worth abusing, so it alone gets
    // the rate limit; every other route is already behind a session.
    // Every resource crate mounts its own full path under `/api/v1`, so the
    // composition root only merges them. `nest` would build a separate service,
    // and the session layer applied outside it never reaches the handlers: the
    // `Session` extractor then answers `500` on every route that needs one.
    let resources = Router::new()
        .merge(rate_limit_login(http_sessions::login_router()))
        .merge(http_sessions::router_without_login())
        .merge(http_users::router())
        .merge(http_nodes::router())
        .merge(http_remote::router())
        .merge(http_servers::router())
        .merge(http_access::router())
        .merge(http_settings::router())
        .merge(http_organizations::router())
        .merge(http_api_keys::router())
        .merge(http_sso::router())
        .merge(http_media::router())
        .merge(http_storage::router())
        .merge(http_networking::router())
        .merge(http_firewall::router())
        .merge(http_backups::router())
        .merge(http_databases::router())
        .merge(http_operations::router())
        .merge(http_audit::router())
        .merge(http_platform::router())
        .merge(http_eggs::router())
        .merge(http_ops::router())
        .merge(http_mounts::router())
        .merge(http_notifications::router())
        .merge(http_installer::router())
        .merge(http_extensions::router())
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            http_core::maintenance_guard,
        ))
        .layer(session_layer(
            store,
            config.session_cookie_secure,
            config.session_remember_me_seconds,
        ));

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
        .merge(http_ops::health_router())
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

/// Build the session layer with the panel's persistent cookie policy.
fn session_layer<Store: SessionStore>(
    store: Store,
    secure: bool,
    remember_me_seconds: i64,
) -> SessionManagerLayer<Store> {
    SessionManagerLayer::new(store)
        .with_secure(secure)
        .with_expiry(Expiry::OnInactivity(
            tower_sessions::cookie::time::Duration::seconds(remember_me_seconds),
        ))
}

fn openapi_router() -> Router<http_core::AppState> {
    Router::new().route("/api/v1/openapi.json", axum::routing::get(openapi_document))
}

/// `GET /api/v1/openapi.json`: the published `OpenAPI` document.
#[utoipa::path(
    get,
    path = "/api/v1/openapi.json",
    operation_id = "getOpenApiDocument",
    responses((status = 200, description = "The OpenAPI document"))
)]
pub async fn openapi_document() -> axum::Json<utoipa::openapi::OpenApi> {
    axum::Json(document())
}

/// `GET /.well-known/acme-challenge/{token}`: an ACME HTTP-01 challenge.
///
/// # Errors
///
/// Returns `404` when the token is unknown.
#[utoipa::path(
    get,
    path = "/.well-known/acme-challenge/{token}",
    operation_id = "acmeChallenge",
    params(("token" = String, description = "The ACME challenge token")),
    responses((status = 200, description = "The challenge response"), (status = 404, description = "not found"))
)]
pub fn acme_challenge() {}

/// Apply the login rate limit to a router that contains only the login route.
fn rate_limit_login<S>(router: Router<S>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    let governor = GovernorConfigBuilder::default()
        .per_second(1)
        .burst_size(20)
        .finish()
        .expect("a valid governor configuration");
    router.layer(GovernorLayer::new(governor).error_handler(|error| {
        let headers = match &error {
            GovernorError::TooManyRequests { headers, .. } => headers.clone(),
            _ => None,
        };
        let mut response =
            http_core::ApiError::too_many_requests("Too many login attempts. Try again later.")
                .into_response();
        if let Some(headers) = headers {
            response.headers_mut().extend(headers);
        }
        response
    }))
}

/// Signs node grants with the panel's Ed25519 grant key.
struct PkiGrantSigner {
    key: pki::GrantSigningKey,
}

#[async_trait::async_trait]
impl NodeGrantSigner for PkiGrantSigner {
    async fn sign_grant(&self, claims: &GrantClaims) -> Result<String, DomainError> {
        self.key
            .sign(claims)
            .map_err(|error| DomainError::unavailable(error.to_string()))
    }
}

/// Verifies a node's published post-quantum public key for tunnel opens.
struct NodeTunnelKeys {
    nodes: Arc<dyn domain_nodes::NodeRepository>,
    authority: Arc<dyn NodeCertificateAuthority>,
    clock: Arc<dyn Clock>,
}

/// Resolves node tunnel keys for the backup tunnel adapter.
struct BackupNodeKeys {
    keys: Arc<dyn app_servers::NodePqKeySource>,
}

#[async_trait::async_trait]
impl app_backups::BackupNodeKeys for BackupNodeKeys {
    async fn public_key(&self, node: NodeId) -> Result<NodePqPublicKey, DomainError> {
        self.keys.public_key(node).await
    }
}

#[async_trait::async_trait]
impl app_servers::NodePqKeySource for NodeTunnelKeys {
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

/// Answers the node's direct-session validation requests from panel state.
struct PanelSessionValidator {
    manager: Arc<std::sync::OnceLock<Arc<TunnelSessionManager>>>,
}

#[async_trait::async_trait]
impl SessionValidateHandler for PanelSessionValidator {
    async fn validate(
        &self,
        request: SessionValidatePayload,
    ) -> Result<SessionValidateResultPayload, DomainError> {
        let request_id = request.request_id().to_owned();
        let result = if request.kind() != node_protocol::tunnel::TunnelKind::Vnc {
            SessionValidateResultPayload::new(
                request_id,
                false,
                Some("unsupported direct session kind"),
            )
        } else if let Some(manager) = self.manager.get() {
            let instance = request
                .instance()
                .and_then(|instance| GrantInstance::new(instance.kind(), instance.id()).ok());
            match manager.validate_direct_session(
                request.capability_id(),
                AppTunnelKind::Vnc,
                instance.as_ref(),
            ) {
                Ok(()) => SessionValidateResultPayload::new(request_id, true, None),
                Err(_) => SessionValidateResultPayload::new(
                    request_id,
                    false,
                    Some("the session capability is no longer valid"),
                ),
            }
        } else {
            SessionValidateResultPayload::new(
                request_id,
                false,
                Some("the tunnel manager is not ready"),
            )
        };
        result.map_err(|error| DomainError::validation("session", error.to_string()))
    }
}

/// Opens the node's direct-session control channel through the session control
/// adapter.
struct PanelSessionControl {
    control: Arc<AgentSessionControl>,
}

#[async_trait::async_trait]
impl app_servers::DirectSessionControl for PanelSessionControl {
    async fn ensure(&self, node: NodeId, public_key: &NodePqPublicKey) -> Result<(), DomainError> {
        let key = agent_client::NodePublicKey::from_bytes(public_key.as_bytes())
            .map_err(|error| DomainError::validation("pq_public_key", error.to_string()))?;
        self.control.ensure(node, &key).await
    }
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

/// Whether an organization still owns servers, for deletion refusal.
struct PgOrganizationResources {
    servers: Arc<PgServerRepository>,
}

#[async_trait::async_trait]
impl app_organizations::OrganizationResources for PgOrganizationResources {
    async fn owns_servers(
        &self,
        organization_id: leaf_kernel::id::OrganizationId,
    ) -> Result<bool, leaf_kernel::error::DomainError> {
        let owned = domain_servers::ServerRepository::list_by_organization(
            self.servers.as_ref(),
            organization_id,
        )
        .await?;
        Ok(!owned.is_empty())
    }
}

/// Keep the node event channel open for every node with a published PQ key.
async fn node_event_loop(
    nodes: Arc<PgNodeRepository>,
    node_keys: Arc<dyn NodePqKeySource>,
    channel: Arc<AgentEventChannel>,
) {
    let mut interval = tokio::time::interval(Duration::from_secs(10));
    loop {
        interval.tick().await;
        let Ok(node_list) = domain_nodes::NodeRepository::list(nodes.as_ref()).await else {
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

/// Opens the node event channel for a transfer's callbacks.
struct PanelTransferEvents {
    channel: Arc<AgentEventChannel>,
}

#[async_trait::async_trait]
impl TransferEventChannel for PanelTransferEvents {
    async fn ensure(&self, node: NodeId, key: &NodePqPublicKey) -> Result<(), DomainError> {
        let public = agent_client::NodePublicKey::from_bytes(key.as_bytes())
            .map_err(|error| DomainError::validation("pq_public_key", error.to_string()))?;
        self.channel.ensure(node, &public).await
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use axum::routing::get;
    use tower::ServiceExt;
    use tower_sessions::{MemoryStore, Session};

    async fn set_value(session: Session) {
        session.insert("key", "value").await.expect("inserts");
    }

    async fn cookie_header(secure: bool) -> String {
        let router = Router::new()
            .route("/", get(set_value))
            .layer(session_layer(
                MemoryStore::default(),
                secure,
                leaf_kernel::policy::SessionPolicy::default().remember_me_seconds,
            ));
        let response = router
            .oneshot(
                Request::builder()
                    .uri("/")
                    .body(Body::empty())
                    .expect("a valid request"),
            )
            .await
            .expect("the router answers");

        response
            .headers()
            .get("set-cookie")
            .expect("a session cookie")
            .to_str()
            .expect("an ascii cookie")
            .to_owned()
    }

    #[tokio::test]
    async fn the_session_cookie_is_persistent_and_honours_the_configured_secure_flag() {
        let insecure = cookie_header(false).await;
        assert!(insecure.contains("SameSite=Strict"), "{insecure}");
        assert!(insecure.contains("Max-Age=2592000"), "{insecure}");
        assert!(!insecure.contains("Secure"), "{insecure}");

        let secure = cookie_header(true).await;
        assert!(secure.contains("Secure"), "{secure}");
        assert!(secure.contains("Max-Age=2592000"), "{secure}");
    }

    #[test]
    fn parses_a_user_create_with_optional_fields() {
        let command = parse_user_command(&[
            "create".to_owned(),
            "alice@example.com".to_owned(),
            "secret".to_owned(),
            "--username".to_owned(),
            "alice".to_owned(),
            "--display-name".to_owned(),
            "Alice Smith".to_owned(),
            "--admin".to_owned(),
        ])
        .expect("parses");

        assert_eq!(
            command,
            UserCommand::Create {
                email: "alice@example.com".to_owned(),
                password: "secret".to_owned(),
                username: Some("alice".to_owned()),
                display_name: Some("Alice Smith".to_owned()),
                admin: true,
            }
        );
    }

    #[test]
    fn parses_a_user_edit_with_changes() {
        let command = parse_user_command(&[
            "edit".to_owned(),
            "alice".to_owned(),
            "--email".to_owned(),
            "alice@example.com".to_owned(),
            "--password".to_owned(),
            "new secret".to_owned(),
            "--no-admin".to_owned(),
        ])
        .expect("parses");

        assert_eq!(
            command,
            UserCommand::Edit {
                identifier: "alice".to_owned(),
                email: Some("alice@example.com".to_owned()),
                username: None,
                display_name: None,
                password: Some("new secret".to_owned()),
                admin: Some(false),
            }
        );
    }

    #[test]
    fn parses_user_delete_and_admin() {
        assert_eq!(
            parse_user_command(&["delete".to_owned(), "alice".to_owned()]).expect("parses"),
            UserCommand::Delete {
                identifier: "alice".to_owned()
            }
        );
        assert_eq!(
            parse_user_command(&["admin".to_owned(), "alice".to_owned()]).expect("parses"),
            UserCommand::Admin {
                identifier: "alice".to_owned()
            }
        );
    }

    #[test]
    fn refuses_malformed_user_commands() {
        assert!(parse_user_command(&["create".to_owned()]).is_err());
        assert!(parse_user_command(&["edit".to_owned(), "alice".to_owned()]).is_err());
        assert!(
            parse_user_command(&[
                "edit".to_owned(),
                "alice".to_owned(),
                "--admin".to_owned(),
                "--no-admin".to_owned(),
            ])
            .is_err()
        );
        assert!(
            parse_user_command(&[
                "create".to_owned(),
                "alice@example.com".to_owned(),
                "secret".to_owned(),
                "--unknown".to_owned(),
            ])
            .is_err()
        );
    }

    fn extension_archive(id: &str, version: &str) -> Vec<u8> {
        use std::io::Write as _;
        use zip::write::SimpleFileOptions;
        use zip::{CompressionMethod, ZipWriter};

        let manifest = serde_json::json!({
            "id": id,
            "name": "Audit",
            "author": "Leaf",
            "version": version,
            "description": "Audit extension",
            "category": "extension",
            "panel_version": ">=0.1.0",
            "api_version": "^1.0.0",
            "capabilities": {
                "permissions": true,
                "webhook_types": true,
                "task_types": true,
                "language_packs": true,
                "render_hooks": true,
                "captcha_providers": true,
                "oauth_providers": true,
                "avatar_providers": true,
                "backup_adapters": true,
                "egg_features": true
            },
            "extension_points": {
                "permissions": [
                    {"name": "audit view", "description": "Read audit", "scope": "role"}
                ],
                "webhook_types": [{"name": "slack", "max_retries": 2}],
                "task_types": [{"action": "audit_flush", "permission": "settings.rename"}],
                "language_packs": [{"locale": "es-ES", "path": "lang/es-ES.json"}],
                "render_hooks": [{"position": "footer_start", "content": "<p>hi</p>"}],
                "captcha_providers": [{"name": "turnstile", "label": "Turnstile"}],
                "oauth_providers": [{"name": "github", "label": "GitHub"}],
                "avatar_providers": [{"name": "boring-avatars", "label": "Boring Avatars"}],
                "backup_adapters": [{"name": "backblaze-b2", "label": "Backblaze B2"}],
                "egg_features": [{
                    "name": "custom_env",
                    "label": "Custom environment",
                    "environment": {"CUSTOM_FEATURE": "on"}
                }]
            }
        });
        let manifest_bytes = serde_json::to_vec_pretty(&manifest).expect("manifest JSON");
        let mut writer = ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (path, bytes) in [
            ("manifest.json", manifest_bytes.as_slice()),
            (
                "extension.wasm",
                br#"(module (func (export "_start")))"#.as_slice(),
            ),
            ("lang/es-ES.json", br#"{"hello":"Hola"}"#.as_slice()),
        ] {
            writer.start_file(path, options).expect("starts entry");
            writer.write_all(bytes).expect("writes entry");
        }
        writer.finish().expect("finishes archive").into_inner()
    }

    #[tokio::test]
    async fn the_api_builds_the_extension_host_and_registers_enabled_extensions() {
        let temp = tempfile::tempdir().expect("temp dir");
        let config = ApiConfig {
            data_dir: temp.path().display().to_string(),
            ..ApiConfig::default()
        };
        let registry = Arc::new(domain_extensions::ExtensionPointRegistry::new());
        let service =
            build_extension_service(&config, false, false, 1024 * 1024, Arc::clone(&registry))
                .expect("builds the extension host");

        let imported = service
            .import_archive(extension_archive("audit", "1.0.0"), None)
            .expect("imports");
        assert_eq!(imported.id, "audit");
        assert!(temp.path().join("extensions").join("audit").is_dir());

        let enabled = service.enable("audit").expect("enables");
        assert_eq!(enabled.status, domain_extensions::ExtensionStatus::Enabled);

        assert!(
            registry
                .permissions()
                .iter()
                .any(|p| p.name == "audit view")
        );
        assert!(registry.webhook_types().iter().any(|t| t.name == "slack"));
        assert!(
            registry
                .task_types()
                .iter()
                .any(|t| t.action == "audit_flush")
        );
        assert!(
            registry
                .language_packs()
                .iter()
                .any(|p| p.locale == "es-ES")
        );
        assert!(
            !registry.render_hooks().is_empty(),
            "render hooks registered"
        );
        assert!(
            registry
                .captcha_providers()
                .iter()
                .any(|p| p.name == "turnstile")
        );
        assert!(
            registry
                .oauth_providers()
                .iter()
                .any(|p| p.name == "github")
        );
        assert!(
            registry
                .avatar_providers()
                .iter()
                .any(|p| p.name == "boring-avatars")
        );
        assert!(
            registry
                .backup_adapters()
                .iter()
                .any(|a| a.name == "backblaze-b2")
        );
        assert!(
            registry
                .egg_features()
                .iter()
                .any(|f| f.name == "custom_env")
        );
    }

    #[tokio::test]
    async fn the_api_host_honours_safe_mode_and_reconfigures() {
        let temp = tempfile::tempdir().expect("temp dir");
        let config = ApiConfig {
            data_dir: temp.path().display().to_string(),
            ..ApiConfig::default()
        };
        let registry = Arc::new(domain_extensions::ExtensionPointRegistry::new());
        let service =
            build_extension_service(&config, true, false, 1024 * 1024, Arc::clone(&registry))
                .expect("builds the extension host");
        service
            .import_archive(extension_archive("audit", "1.0.0"), None)
            .expect("imports");
        assert!(matches!(
            service.enable("audit"),
            Err(DomainError::Conflict(_))
        ));

        service
            .apply_settings(false, false, 1024 * 1024)
            .expect("safe mode off");
        service.enable("audit").expect("enables");
        assert!(
            registry
                .permissions()
                .iter()
                .any(|p| p.name == "audit view")
        );

        service
            .apply_settings(true, false, 1024 * 1024)
            .expect("safe mode on");
        assert!(
            registry.permissions().is_empty(),
            "safe mode unloads points"
        );
    }

    #[tokio::test]
    async fn login_is_rate_limited_with_problem_json_and_other_routes_are_not() {
        use axum::extract::ConnectInfo;
        use axum::http::StatusCode;
        use axum::routing::{get, post};
        use std::net::SocketAddr;

        let login = Router::<()>::new().route(
            "/api/v1/sessions",
            post(|| async { StatusCode::UNAUTHORIZED }),
        );
        let app = rate_limit_login(login).merge(
            Router::<()>::new().route("/api/v1/sessions/current", get(|| async { StatusCode::OK })),
        );
        let addr = SocketAddr::from(([127, 0, 0, 1], 4000));
        let mut limited = None;
        for _ in 0..21 {
            let request = Request::builder()
                .method("POST")
                .uri("/api/v1/sessions")
                .extension(ConnectInfo(addr))
                .body(Body::empty())
                .expect("a valid request");
            let response = app
                .clone()
                .oneshot(request)
                .await
                .expect("the router answers");
            if response.status() == StatusCode::TOO_MANY_REQUESTS {
                limited = Some(response);
                break;
            }
        }
        let response = limited.expect("the login burst is rate limited");
        assert_eq!(
            response
                .headers()
                .get("content-type")
                .and_then(|value| value.to_str().ok()),
            Some("application/problem+json")
        );
        let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
            .await
            .expect("a readable body");
        let problem: serde_json::Value = serde_json::from_slice(&body).expect("a problem document");
        assert_eq!(problem["status"], 429);
        assert!(problem["type"].is_string());
        assert!(problem["title"].is_string());
        assert!(problem["detail"].is_string());

        for _ in 0..30 {
            let request = Request::builder()
                .uri("/api/v1/sessions/current")
                .extension(ConnectInfo(addr))
                .body(Body::empty())
                .expect("a valid request");
            let response = app
                .clone()
                .oneshot(request)
                .await
                .expect("the router answers");
            assert_eq!(response.status(), StatusCode::OK);
        }
    }

    fn collect_routes(source: &str, routes: &mut std::collections::BTreeSet<String>) {
        let mut rest = source;
        while let Some(index) = rest.find(".route(") {
            rest = &rest[index + ".route(".len()..];
            let trimmed = rest.trim_start();
            if let Some(quoted) = trimmed.strip_prefix('"')
                && let Some(end) = quoted.find('"')
            {
                routes.insert(quoted[..end].to_owned());
            }
        }
    }

    #[test]
    fn every_registered_route_is_in_the_openapi_document() {
        use std::collections::BTreeSet;
        use std::path::Path;

        let backend = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut stack = vec![backend.join("crates/http"), backend.join("bins/api/src")];
        let mut registered = BTreeSet::new();
        while let Some(path) = stack.pop() {
            if path.is_dir() {
                for entry in std::fs::read_dir(&path).expect("reads the source tree") {
                    let entry = entry.expect("a directory entry");
                    let child = entry.path();
                    if child.is_dir() {
                        if child.file_name().and_then(|name| name.to_str()) != Some("tests") {
                            stack.push(child);
                        }
                    } else if child.extension().and_then(|ext| ext.to_str()) == Some("rs") {
                        let source = std::fs::read_to_string(&child).expect("reads a source file");
                        let production = source.split("#[cfg(test)]").next().unwrap_or_default();
                        collect_routes(production, &mut registered);
                    }
                }
            }
        }

        let document: serde_json::Value =
            serde_json::from_str(&document().to_json().expect("serializes the document"))
                .expect("a JSON document");
        let documented: BTreeSet<String> = document["paths"]
            .as_object()
            .expect("the document has paths")
            .keys()
            .cloned()
            .collect();
        let missing: Vec<String> = registered.difference(&documented).cloned().collect();
        assert!(
            missing.is_empty(),
            "registered routes missing from OpenAPI: {missing:?}"
        );
    }
}
