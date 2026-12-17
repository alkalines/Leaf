//! A router harness: services over fakes, a session cookie, and request helpers.
//!
//! Every HTTP crate's tests assemble the same shape, so the shape lives here
//! once. A test builds a [`Harness`], registers the accounts it needs, and then
//! drives requests through the router with [`Harness::send`].

use std::sync::Arc;

use app_access::{ClientFeatures, RoleService, SubuserService};
use app_auth::{AuthService, PasswordHasher, SecurityService, TotpProvider};
use app_backups::BackupService;
use app_clustering::ClusteringService;
use app_dns::{DnsService, LocalDnsBackend, ReverseCipher};
use app_firewall::FirewallService;
use app_media::MediaService;
use app_networking::NetworkingService;
use app_nodes::NodeService;
use app_operations::OperationsService;
use app_platform::{PanelPorts, PanelService, PlatformService, ToolsService};
use app_servers::ServerService;
use app_storage::StorageService;
use domain_access::fakes::{
    InMemoryAccessEvents, InMemoryRoleRepository, InMemorySubuserRepository, RecordingSftpRevoker,
};
use domain_backups::fakes::{
    InMemoryBackupPlanRepository, InMemoryBackupRepository, InMemoryBackupServerRepository,
};
use domain_firewall::fakes::{InMemoryFirewallPlanRepository, InMemoryServerFirewallRepository};
use domain_media::fakes::{
    InMemoryDistributionRepository, InMemoryIsoRepository, InMemoryMediaGroupRepository,
    InMemoryTemplateRepository,
};
use domain_networking::fakes::{
    InMemoryDnsServerRepository, InMemoryDnsZoneRepository, InMemoryDomainForwardingRepository,
    InMemoryIpPoolRepository, InMemoryIpv6SubnetRepository, InMemoryNetworkOperationsRepository,
    InMemorySecurityGroupRepository, InMemoryVpcRepository,
};
use domain_nodes::fakes::{FakeNodeGateway, InMemoryNodeRepository};
use domain_operations::fakes::{
    InMemoryAuditLogRepository, InMemoryMonitoringRepository, InMemoryTaskRepository,
};
use domain_platform::ports::{
    InMemoryAclRepository, InMemoryApiCredentialRepository, InMemoryBaremetalRepository,
    InMemoryEmailTemplateRepository, InMemoryHighAvailabilityRepository, InMemoryHookRepository,
    InMemoryImportSourceRepository, InMemoryLoadBalancerRepository, InMemoryNodeGroupRepository,
    InMemoryNoticeRepository, InMemoryPanelSettingsRepository, InMemoryPassthroughDeviceRepository,
    InMemoryRecipeRepository, InMemoryServerGroupRepository, InMemoryUserPlanRepository,
    InMemoryVpsPlanRepository,
};
use domain_servers::fakes::{FakeJobQueue, InMemoryServerRepository};
use domain_storage::fakes::{
    InMemoryDiskRepository, InMemoryPoolRepository, InMemoryStorageServerRepository,
    InMemoryVolumeRepository,
};
use domain_users::PasswordHash;
use domain_users::code::InMemoryLoginCodeRepository;
use domain_users::fakes::InMemoryUserRepository;
use domain_users::security::{InMemoryDirectoryAuthenticator, InMemorySecuritySettingsRepository};
use domain_users::session::InMemoryUserSessionRepository;
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::fakes::{FixedClock, RecordingMailer, ReverseCipher as FakeCipher};
use tower_sessions::MemoryStore;

use crate::AppState;

/// A hasher that stores the password verbatim.
///
/// The real one is Argon2, which costs milliseconds per call and would only make
/// a test's assertions opaque: the router's job is status codes, not hashing.
pub struct PlainHasher;

impl PasswordHasher for PlainHasher {
    fn hash(&self, password: &str) -> Result<PasswordHash, DomainError> {
        PasswordHash::from_encoded(format!("plain:{password}"))
    }

    fn verify(&self, password: &str, hash: &PasswordHash) -> bool {
        hash.as_str() == format!("plain:{password}")
    }
}

/// A TOTP provider whose code is `<secret>:<step>`, so time is visible.
pub struct CountingTotp;

impl TotpProvider for CountingTotp {
    fn generate_secret(&self) -> Result<String, DomainError> {
        Ok("SECRET".to_owned())
    }

    fn code_at(&self, secret: &str, unix_seconds: u64) -> Result<String, DomainError> {
        Ok(format!("{secret}:{}", unix_seconds / 30))
    }

    fn verify_at(&self, secret: &str, code: &str, unix_seconds: u64) -> bool {
        self.code_at(secret, unix_seconds)
            .is_ok_and(|expected| expected == code)
    }

    fn otpauth_uri(&self, secret: &str, account: &str) -> Result<String, DomainError> {
        Ok(format!("otpauth://totp/Leaf:{account}?secret={secret}"))
    }
}

/// The instant every test starts at.
pub const NOW: &str = "2026-12-15T10:00:00Z";

/// Services over fakes, plus the pieces a test needs to assert against.
pub struct Harness {
    /// The state every router is built over.
    pub state: AppState,
    /// The accounts, so a test can assert what the API stored.
    pub users: Arc<InMemoryUserRepository>,
    /// The nodes.
    pub nodes: Arc<InMemoryNodeRepository>,
    /// The servers.
    pub servers: Arc<InMemoryServerRepository>,
    /// The jobs the services enqueued.
    pub jobs: Arc<FakeJobQueue>,
    /// The node the fake gateway answers for, once a test registers one.
    pub gateway: Arc<FakeNodeGateway>,
    /// The roles and their assignments.
    pub roles: Arc<InMemoryRoleRepository>,
    /// The subuser assignments.
    pub subusers: Arc<InMemorySubuserRepository>,
    /// The SFTP revocations the subuser service asked for.
    pub revoker: Arc<RecordingSftpRevoker>,
    /// The access events the subuser service recorded.
    pub access_events: Arc<InMemoryAccessEvents>,
    /// The mail the services sent.
    pub mailer: Arc<RecordingMailer>,
    /// The one-time codes issued.
    pub codes: Arc<InMemoryLoginCodeRepository>,
    /// The device sessions recorded.
    pub user_sessions: Arc<InMemoryUserSessionRepository>,
    /// The session store, shared with the middleware.
    pub store: MemoryStore,
    /// The update source behind the panel service.
    pub updates: Arc<domain_platform::host_ports::FakeUpdateSource>,
    /// The panel host fake behind the panel service.
    pub host: Arc<domain_platform::host_ports::FakePanelHost>,
    /// The ISO library.
    pub isos: Arc<InMemoryIsoRepository>,
    /// The database maintenance fake behind the panel service.
    pub database: Arc<domain_platform::host_ports::FakeDatabaseMaintenance>,
    pub clock: Arc<dyn Clock>,
    /// The fixed clock behind `clock`, so a test can advance time.
    pub fixed_clock: Arc<FixedClock>,
    /// The directory authenticator behind the security service.
    pub directory: Arc<InMemoryDirectoryAuthenticator>,
}

impl Harness {
    /// Assemble every service over fresh fakes.
    ///
    /// The gateway answers for a node id the caller supplies, because a fake
    /// gateway only knows one node and the node is registered later.
    ///
    /// # Panics
    ///
    /// Panics only if [`NOW`] is not a valid instant, which would be a bug in
    /// this module rather than in a test.
    #[expect(
        clippy::too_many_lines,
        reason = "the harness assembles every service over its fakes in one place"
    )]
    #[must_use]
    pub fn new(known_node: leaf_kernel::id::NodeId) -> Self {
        let users = Arc::new(InMemoryUserRepository::default());
        let nodes = Arc::new(InMemoryNodeRepository::default());
        let servers = Arc::new(InMemoryServerRepository::default());
        let jobs = Arc::new(FakeJobQueue::default());
        let gateway = Arc::new(FakeNodeGateway::answering_for(known_node));
        let fixed_clock = Arc::new(FixedClock::new(NOW.parse().expect("a valid instant")));
        let clock: Arc<dyn Clock> = fixed_clock.clone();
        let roles = Arc::new(InMemoryRoleRepository::default());
        let subusers = Arc::new(InMemorySubuserRepository::default());
        let revoker = Arc::new(RecordingSftpRevoker::default());
        let access_events = Arc::new(InMemoryAccessEvents::default());

        let auth = Arc::new(AuthService::new(
            users.clone(),
            Arc::new(PlainHasher),
            Arc::new(CountingTotp),
            Arc::clone(&clock),
        ));
        let node_service = Arc::new(NodeService::new(
            nodes.clone(),
            servers.clone(),
            gateway.clone(),
            Arc::clone(&clock),
        ));
        let audit_logs = Arc::new(InMemoryAuditLogRepository::default());
        let server_service = Arc::new(ServerService::new(
            servers.clone(),
            nodes.clone(),
            jobs.clone(),
            gateway.clone(),
            Arc::new(domain_servers::fakes::InMemoryConsoleSessionRepository::default()),
            Arc::new(ReverseCipher),
            Arc::new(domain_servers::addresses::FakeAddressAllocator::new()),
            Arc::new(InMemoryVpsPlanRepository::default()),
            Arc::new(InMemoryVolumeRepository::default()),
            Arc::new(InMemoryVpcRepository::default()),
            audit_logs.clone(),
            Arc::new(InMemoryPassthroughDeviceRepository::default()),
        ));
        let role_service = Arc::new(RoleService::new(roles.clone(), users.clone()));
        let subuser_service = Arc::new(SubuserService::new(
            subusers.clone(),
            users.clone(),
            servers.clone(),
            Arc::new(PlainHasher),
            revoker.clone(),
            access_events.clone(),
        ));

        let templates = Arc::new(InMemoryTemplateRepository::default());
        let isos = Arc::new(InMemoryIsoRepository::default());
        let media = Arc::new(MediaService::new(
            templates.clone(),
            isos.clone(),
            Arc::new(InMemoryMediaGroupRepository::default()),
            Arc::new(InMemoryDistributionRepository::default()),
            gateway.clone(),
            nodes.clone(),
            Arc::new(InMemoryTaskRepository::default()),
        ));
        let storage = Arc::new(StorageService::new(
            Arc::new(InMemoryPoolRepository::default()),
            Arc::new(InMemoryStorageServerRepository::default()),
            Arc::new(InMemoryVolumeRepository::default()),
            Arc::new(InMemoryDiskRepository::default()),
            gateway.clone(),
            servers.clone(),
        ));
        let ip_pools = Arc::new(InMemoryIpPoolRepository::default());
        let networking = Arc::new(NetworkingService::new(
            ip_pools.clone(),
            Arc::new(InMemoryIpv6SubnetRepository::default()),
            Arc::new(InMemoryVpcRepository::default()),
            Arc::new(InMemorySecurityGroupRepository::default()),
            Arc::new(InMemoryNetworkOperationsRepository::default()),
            servers.clone(),
            gateway.clone(),
            audit_logs.clone(),
            Arc::new(InMemoryVpsPlanRepository::default()),
        ));
        let firewall = Arc::new(FirewallService::new(
            Arc::new(InMemoryFirewallPlanRepository::default()),
            Arc::new(InMemoryServerFirewallRepository::default()),
            servers.clone(),
            gateway.clone(),
        ));
        let backups = Arc::new(BackupService::new(
            Arc::new(InMemoryBackupServerRepository::default()),
            Arc::new(InMemoryBackupPlanRepository::default()),
            Arc::new(InMemoryBackupRepository::default()),
            servers.clone(),
            jobs.clone(),
            Arc::new(InMemoryTaskRepository::default()),
        ));
        let operations = Arc::new(OperationsService::new(
            Arc::new(InMemoryTaskRepository::default()),
            audit_logs.clone(),
            Arc::new(InMemoryMonitoringRepository::default()),
            servers.clone(),
        ));
        let clustering = Arc::new(ClusteringService::new(
            Arc::new(InMemoryNodeGroupRepository::default()),
            Arc::new(InMemoryServerGroupRepository::default()),
            Arc::new(InMemoryHighAvailabilityRepository::default()),
            servers.clone(),
            gateway.clone(),
        ));
        let panel_settings = Arc::new(InMemoryPanelSettingsRepository::default());
        let email_templates = Arc::new(InMemoryEmailTemplateRepository::default());
        let platform = Arc::new(PlatformService::new(
            Arc::new(InMemoryVpsPlanRepository::default()),
            Arc::new(InMemoryUserPlanRepository::default()),
            Arc::new(InMemoryAclRepository::default()),
            Arc::new(InMemoryApiCredentialRepository::default()),
            Arc::new(InMemoryNodeGroupRepository::default()),
            Arc::new(InMemoryImportSourceRepository::default()),
            Arc::new(InMemoryBaremetalRepository::default()),
            Arc::new(InMemoryLoadBalancerRepository::default()),
            Arc::new(InMemoryPassthroughDeviceRepository::default()),
            Arc::new(InMemoryNoticeRepository::default()),
            email_templates.clone(),
            Arc::new(InMemoryRecipeRepository::default()),
            panel_settings.clone(),
            Arc::new(InMemoryHookRepository::default()),
            Arc::new(InMemoryHighAvailabilityRepository::default()),
            servers.clone(),
            gateway.clone(),
        ));
        let dns = Arc::new(DnsService::new(
            Arc::new(InMemoryDnsServerRepository::default()),
            Arc::new(InMemoryDnsZoneRepository::default()),
            Arc::new(InMemoryDomainForwardingRepository::default()),
            Arc::new(domain_platform::ports::InMemoryDnsPlanRepository::default()),
            ip_pools.clone(),
            servers.clone(),
            Arc::new(LocalDnsBackend::default()),
            Arc::new(ReverseCipher),
        ));
        let codes = Arc::new(InMemoryLoginCodeRepository::default());
        let user_sessions = Arc::new(InMemoryUserSessionRepository::default());
        let security_settings = Arc::new(InMemorySecuritySettingsRepository::default());
        let mailer = Arc::new(RecordingMailer::default());
        let directory = Arc::new(InMemoryDirectoryAuthenticator::default());
        let security = Arc::new(SecurityService::new(
            auth.clone(),
            users.clone(),
            codes.clone(),
            user_sessions.clone(),
            security_settings,
            directory.clone(),
            mailer.clone(),
            Arc::new(FakeCipher),
            Arc::new(PlainHasher),
            Arc::clone(&clock),
        ));
        let tools = Arc::new(ToolsService::new(
            Arc::new(domain_platform::tools_ports::InMemoryContainerStore::default()),
            Arc::new(domain_platform::tools_ports::InMemoryFileStore::default()),
            Arc::new(domain_platform::tools_ports::InMemorySftpCredentialStore::default()),
            Arc::new(domain_platform::tools_ports::InMemoryApplicationStore::default()),
            Arc::new(domain_platform::tools_ports::InMemoryVirtAiStore::default()),
            servers.clone(),
            Arc::new(FakeCipher),
            Arc::clone(&clock),
            gateway.clone(),
            Arc::new(InMemoryTaskRepository::default()),
            jobs.clone(),
        ));
        let updates = Arc::new(domain_platform::host_ports::FakeUpdateSource::default());
        let database = Arc::new(domain_platform::host_ports::FakeDatabaseMaintenance::default());
        let host = Arc::new(domain_platform::host_ports::FakePanelHost::default());
        let panel = Arc::new(PanelService::new(PanelPorts {
            host: host.clone(),
            updates: updates.clone(),
            certificates: Arc::new(domain_platform::host_ports::FakeCertificateIssuer),
            database: database.clone(),
            cipher: Arc::new(FakeCipher),
            clock: Arc::clone(&clock),
            mailer: mailer.clone(),
            users: users.clone(),
            nodes: nodes.clone(),
            templates,
            isos: isos.clone(),
            ip_pools,
            logs: audit_logs,
            settings: panel_settings,
            email_templates,
            servers: servers.clone(),
            update_key: "test-update-key".to_owned(),
        }));

        Self {
            state: AppState {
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
                cipher: Arc::new(FakeCipher),
                features: ClientFeatures::default(),
                stats_interval: std::time::Duration::from_millis(1),
            },
            users,
            nodes,
            servers,
            jobs,
            gateway,
            roles,
            subusers,
            revoker,
            access_events,
            mailer,
            codes,
            user_sessions,
            store: MemoryStore::default(),
            clock,
            fixed_clock,
            directory,
            updates,
            database,
            host,
            isos,
        }
    }
}
