//! A router harness: services over fakes, a session cookie, and request helpers.
//!
//! Every HTTP crate's tests assemble the same shape, so the shape lives here
//! once. A test builds a [`Harness`], registers the accounts it needs, and then
//! drives requests through the router with [`Harness::send`].

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use async_trait::async_trait;

use app_access::{AccessService, ClientFeatures, SubuserService};
use app_auth::{
    AuthPorts, AuthService, CaptchaVerifier, EmailChangeLog, InMemoryEmailChangeLog, Mailer,
    PasswordHasher, SecretGenerator, TotpProvider,
};
use app_backups::BackupService;
use app_clustering::ClusteringService;
use app_databases::DatabaseService;
use app_dns::{DnsService, LocalDnsBackend};
use app_eggs::{EggCatalogService, EggService, JsonEggDocumentImporter};
use app_firewall::FirewallService;
use app_installer::{InstallerPorts, InstallerService};
use app_media::MediaService;
use app_networking::NetworkingService;
use app_nodes::NodeService;
use app_notifications::NotificationService;
use app_operations::OperationsService;
use app_ops::health::{HealthPorts, HealthService};
use app_ops::logs::{LogPorts, LogService};
use app_organizations::OrganizationService;
use app_platform::{PanelPorts, PanelService, PlatformService, ToolsService};
use app_servers::{ScheduleService, ServerService};
use app_settings::SettingsService;
use app_sso::fakes::{
    FakeOAuthClient, FakeOidcClient, FakeSessionIssuer, FakeWebauthnEngine, FixedSecretKey,
    InMemoryChallengeStore,
};
use app_sso::{HmacHandoffSigner, SsoPorts, SsoService};
use app_storage::StorageService;
use domain_access::fakes::{
    InMemoryAccessEvents, InMemoryRoleRepository, InMemorySubuserRepository, RecordingSftpRevoker,
};
use domain_access::{Permission, RoleRepository};
use domain_backups::fakes::{
    FakeHostResolver, InMemoryBackupHostRepository, InMemoryBackupPlanRepository,
    InMemoryBackupRepository, InMemoryBackupServerRepository, InMemoryBackupSettingsRepository,
    InMemoryPendingUploadRepository, InMemoryRestoreRepository, RecordingBackupStorageAccess,
};
use domain_databases::fakes::{
    FakeDatabaseHost, InMemoryDatabaseHostRepository, InMemoryServerDatabaseRepository,
};
use domain_eggs::fakes::{
    FakeEggCatalogSource, InMemoryEggCatalogCache, InMemoryEggRepository, InMemoryEggUpdateSource,
    InMemoryEggUsage, InMemoryEggVariableRepository,
};
use domain_extensions::ExtensionPointRegistry;
use domain_firewall::fakes::{InMemoryFirewallPlanRepository, InMemoryServerFirewallRepository};
use domain_installer::fakes::{
    FakeDatabaseProvisioner, FakeRequirementsProbe, InMemoryEggCatalog, InMemoryInstallationMarker,
    RecordingEnvironmentWriter,
};
use domain_media::fakes::{
    InMemoryIsoRepository, InMemoryMediaGroupRepository, InMemoryTemplateRepository,
};
use domain_networking::fakes::{
    InMemoryDnsServerRepository, InMemoryDnsZoneRepository, InMemoryDomainForwardingRepository,
    InMemoryIpPoolRepository, InMemoryIpv6SubnetRepository, InMemoryNetworkOperationsRepository,
    InMemorySecurityGroupRepository, InMemoryVpcRepository,
};
use domain_nodes::fakes::{
    FakeNodeCertificateAuthority, FakeNodeGateway, InMemoryNodeConfigRevisionRepository,
    InMemoryNodeRepository,
};
use domain_notifications::fakes::{
    InMemoryNotificationPreferenceRepository, InMemoryNotificationSettings,
};
use domain_operations::fakes::{InMemoryMonitoringRepository, InMemoryTaskRepository};
use domain_ops::HealthConfig;
use domain_ops::fakes::{FakeHealthProbe, FakePanelLogUploader, InMemoryPanelLogStore};
use domain_platform::ports::{
    InMemoryApiCredentialRepository, InMemoryBaremetalRepository, InMemoryEmailTemplateRepository,
    InMemoryHighAvailabilityRepository, InMemoryHookRepository, InMemoryImportSourceRepository,
    InMemoryLoadBalancerRepository, InMemoryNodeGroupRepository, InMemoryNoticeRepository,
    InMemoryPanelSettingsRepository, InMemoryPassthroughDeviceRepository, InMemoryRecipeRepository,
    InMemoryServerGroupRepository, InMemoryUserPlanRepository, InMemoryVpsPlanRepository,
};
use domain_servers::fakes::{FakeJobQueue, InMemoryScheduleRepository, InMemoryServerRepository};
use domain_sessions::fakes::InMemorySessionRepository;
use domain_storage::fakes::{
    InMemoryDiskRepository, InMemoryPoolRepository, InMemoryStorageServerRepository,
    InMemoryVolumeRepository,
};
use domain_users::PasswordHash;
use domain_users::fakes::{
    InMemoryAuthSettingsRepository, InMemoryDirectoryAuthenticator, InMemoryTokenRepository,
    InMemoryUserRepository,
};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::fakes::{FixedClock, InMemoryArchiveStore, ReverseCipher as FakeCipher};
use tower_sessions::MemoryStore;

use crate::AppState;

/// One recorded webhook attempt: endpoint, headers, and body.
type RecordedAttempt = (String, std::collections::BTreeMap<String, String>, Vec<u8>);

/// A webhook dispatcher that records every attempt and wakes waiting tests.
#[derive(Debug, Default)]
pub struct RecordingWebhookDispatcher {
    attempts: std::sync::Mutex<Vec<RecordedAttempt>>,
    notify: tokio::sync::Notify,
}

impl RecordingWebhookDispatcher {
    /// How many attempts have been sent.
    ///
    /// # Panics
    ///
    /// Panics only if the attempt log mutex is poisoned.
    #[must_use]
    pub fn attempts(&self) -> usize {
        self.attempts
            .lock()
            .expect("the attempt log is not poisoned")
            .len()
    }

    /// The endpoints attempted so far.
    ///
    /// # Panics
    ///
    /// Panics only if the attempt log mutex is poisoned.
    #[must_use]
    pub fn endpoints(&self) -> Vec<String> {
        self.attempts
            .lock()
            .expect("the attempt log is not poisoned")
            .iter()
            .map(|(endpoint, _, _)| endpoint.clone())
            .collect()
    }

    /// Wait until at least `count` attempts have been sent.
    pub async fn wait_for_attempts(&self, count: usize) {
        loop {
            let notified = self.notify.notified();
            if self.attempts() >= count {
                return;
            }
            notified.await;
        }
    }
}

#[async_trait::async_trait]
impl app_operations::WebhookDispatcher for RecordingWebhookDispatcher {
    async fn send(
        &self,
        endpoint: &str,
        headers: &std::collections::BTreeMap<String, String>,
        body: Vec<u8>,
    ) -> app_operations::SendOutcome {
        self.attempts
            .lock()
            .expect("the attempt log is not poisoned")
            .push((endpoint.to_owned(), headers.clone(), body));
        self.notify.notify_waiters();
        app_operations::SendOutcome {
            status: Some(204),
            success: true,
            error: None,
        }
    }
}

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
        code == format!("{secret}:{}", unix_seconds / 30)
    }

    fn otpauth_uri(&self, secret: &str, account: &str) -> Result<String, DomainError> {
        Ok(format!("otpauth://totp/leaf:{account}?secret={secret}"))
    }
}

/// A secret generator whose outputs are predictable per call.
pub struct CountingSecrets;

impl SecretGenerator for CountingSecrets {
    fn secret(&self) -> String {
        "secret-value".to_owned()
    }

    fn code(&self) -> String {
        "123456".to_owned()
    }

    fn recovery_code(&self) -> String {
        "RECOVERY".to_owned()
    }

    fn digest(&self, secret: &str) -> String {
        format!("digest:{secret}")
    }
}

/// A mailer that records what it was asked to send.
#[derive(Debug, Default)]
pub struct RecordingMailer {
    messages: std::sync::Mutex<Vec<(String, String)>>,
}

impl RecordingMailer {
    /// The `(to, token)` pairs recorded so far.
    ///
    /// # Panics
    ///
    /// Panics only if the mail log mutex was poisoned.
    #[must_use]
    pub fn messages(&self) -> Vec<(String, String)> {
        self.messages
            .lock()
            .expect("the mail log is not poisoned")
            .clone()
    }
}

#[async_trait]
impl Mailer for RecordingMailer {
    async fn send_password_reset(&self, to: &str, token: &str) -> Result<(), DomainError> {
        self.messages
            .lock()
            .expect("the mail log is not poisoned")
            .push((to.to_owned(), token.to_owned()));
        Ok(())
    }

    async fn send_email_verification(&self, to: &str, token: &str) -> Result<(), DomainError> {
        self.messages
            .lock()
            .expect("the mail log is not poisoned")
            .push((to.to_owned(), token.to_owned()));
        Ok(())
    }

    async fn send_two_factor_code(&self, to: &str, code: &str) -> Result<(), DomainError> {
        self.messages
            .lock()
            .expect("the mail log is not poisoned")
            .push((to.to_owned(), code.to_owned()));
        Ok(())
    }
}

/// The instant every test starts at.
pub const NOW: &str = "2026-12-15T10:00:00Z";

/// The SSO service over fakes for the test harness.
fn test_sso(
    users: Arc<InMemoryUserRepository>,
    organization_repo: Arc<domain_organizations::fakes::InMemoryOrganizationRepository>,
    clock: Arc<dyn Clock>,
    extensions: Arc<ExtensionPointRegistry>,
) -> SsoService {
    SsoService::new(SsoPorts {
        users,
        organizations: organization_repo,
        providers: Arc::new(domain_sso::fakes::InMemoryIdentityProviderRepository::default()),
        identities: Arc::new(domain_sso::fakes::InMemoryLinkedIdentityRepository::default()),
        passkeys: Arc::new(domain_sso::fakes::InMemoryPasskeyRepository::default()),
        email_changes: Arc::new(domain_sso::fakes::InMemoryEmailChangeRepository::default()),
        oidc: Arc::new(FakeOidcClient::default()),
        oauth: Arc::new(FakeOAuthClient::default()),
        sessions: Arc::new(FakeSessionIssuer::default()),
        handoff: Arc::new(HmacHandoffSigner::new(
            Arc::new(FixedSecretKey::new("test-handoff-secret")),
            Arc::clone(&clock),
        )),
        clock,
        web: Arc::new(FakeWebauthnEngine),
        challenges: Arc::new(InMemoryChallengeStore::default()),
    })
    .with_extension_points(extensions)
}

/// An `OrganizationResources` that never reports owned servers.
struct HarnessResources;

#[async_trait::async_trait]
impl app_organizations::OrganizationResources for HarnessResources {
    async fn owns_servers(
        &self,
        _organization_id: leaf_kernel::id::OrganizationId,
    ) -> Result<bool, DomainError> {
        Ok(false)
    }
}

struct TestGrantSigner {
    key: Arc<ed25519_dalek::SigningKey>,
}

#[async_trait]
impl domain_nodes::NodeGrantSigner for TestGrantSigner {
    async fn sign_grant(
        &self,
        claims: &leaf_kernel::grants::GrantClaims,
    ) -> Result<String, DomainError> {
        claims
            .sign(&self.key)
            .map_err(|error| DomainError::unavailable(error.to_string()))
    }
}

struct FixedNodePqKeys;

#[async_trait]
impl app_servers::NodePqKeySource for FixedNodePqKeys {
    async fn public_key(
        &self,
        _node: leaf_kernel::id::NodeId,
    ) -> Result<domain_nodes::NodePqPublicKey, DomainError> {
        domain_nodes::NodePqPublicKey::from_bytes(vec![1u8; 32])
    }
}

struct HarnessBackupTunnel {
    gateway: Arc<FakeNodeGateway>,
}

#[async_trait]
impl app_backups::BackupTunnel for HarnessBackupTunnel {
    async fn open_download(
        &self,
        request: app_backups::BackupTunnelRequest,
    ) -> Result<Box<dyn app_backups::BackupTunnelStream>, DomainError> {
        let bytes = domain_nodes::gateway::NodeResourceGateway::download_backup(
            self.gateway.as_ref(),
            request.node_id(),
            request.instance(),
            &request.backup_id().to_string(),
            request.store(),
        )
        .await?;
        Ok(Box::new(HarnessBackupStream {
            chunks: bytes
                .chunks(app_backups::BACKUP_FRAME_BYTES)
                .map(<[u8]>::to_vec)
                .collect(),
        }))
    }

    async fn open_upload(
        &self,
        _request: app_backups::BackupTunnelRequest,
    ) -> Result<Box<dyn app_backups::BackupTunnelStream>, DomainError> {
        Err(DomainError::unsupported("backup upload"))
    }
}

struct HarnessBackupStream {
    chunks: std::collections::VecDeque<Vec<u8>>,
}

#[async_trait]
impl app_backups::BackupTunnelStream for HarnessBackupStream {
    async fn recv_chunk(&mut self) -> Result<Option<Vec<u8>>, DomainError> {
        Ok(self.chunks.pop_front())
    }

    async fn send_chunk(&mut self, _chunk: Vec<u8>) -> Result<(), DomainError> {
        Err(DomainError::unsupported("backup upload"))
    }

    async fn finish_input(&mut self) -> Result<(), DomainError> {
        Err(DomainError::unsupported("backup upload"))
    }

    fn cancel(&self) {}
}
struct FakeFileTunnelTransport {
    gateway: Arc<FakeNodeGateway>,
    verifier: domain_nodes::grants::GrantVerifier,
    clock: Arc<dyn Clock>,
    replay: leaf_kernel::grants::GrantReplayGuard,
    upload_limit: Arc<AtomicU64>,
}

impl FakeFileTunnelTransport {
    fn new(
        gateway: Arc<FakeNodeGateway>,
        public_key: domain_nodes::grants::GrantPublicKey,
        clock: Arc<dyn Clock>,
        upload_limit: Arc<AtomicU64>,
    ) -> Self {
        Self {
            gateway,
            verifier: public_key.verifier().expect("a valid test grant key"),
            clock,
            replay: leaf_kernel::grants::GrantReplayGuard::new(),
            upload_limit,
        }
    }
}

#[async_trait]
impl app_tunnel::TunnelTransport for FakeFileTunnelTransport {
    async fn open(
        &self,
        request: app_tunnel::TunnelTransportRequest,
    ) -> Result<Arc<dyn app_tunnel::TunnelStream>, DomainError> {
        if request.kind() != app_tunnel::TunnelKind::File {
            return Err(DomainError::unsupported("file tunnel"));
        }
        let claims = self
            .verifier
            .verify(request.capability_token())
            .map_err(|_| DomainError::Forbidden)?;
        let action = claims.action().to_owned();
        if action != "file.download" && action != "file.upload" {
            return Err(DomainError::Forbidden);
        }
        let mut expected = leaf_kernel::grants::GrantRequest::new(
            domain_nodes::NODE_GRANT_AUDIENCE,
            request.node_id().to_string(),
            &action,
        )
        .map_err(|_| DomainError::Forbidden)?
        .with_instance(request.instance().clone());
        let resource = request.resource().ok_or(DomainError::Forbidden)?;
        expected = expected
            .with_resource(resource)
            .map_err(|_| DomainError::Forbidden)?;
        if let Some(size) = request.size() {
            expected = expected.with_size(size);
        }
        let claims = self
            .replay
            .authorize(
                &self.verifier,
                request.capability_token(),
                &expected,
                self.clock.now(),
            )
            .map_err(|_| DomainError::Forbidden)?;
        let cap = claims.max_size().ok_or(DomainError::Forbidden)?;
        let instance = domain_nodes::gateway::InstanceRef::parse(
            request.instance().kind(),
            request.instance().id(),
        )
        .map_err(|_| DomainError::Forbidden)?;
        if action == "file.download" {
            let content = domain_nodes::gateway::NodeResourceGateway::read_file(
                self.gateway.as_ref(),
                request.node_id(),
                &instance,
                resource,
                cap,
            )
            .await?;
            return Ok(Arc::new(FakeFileTunnelStream::download(&content.content)));
        }
        let limit = self.upload_limit.load(Ordering::SeqCst).min(cap);
        Ok(Arc::new(FakeFileTunnelStream::upload(
            Arc::clone(&self.gateway),
            request.node_id(),
            instance,
            resource.to_owned(),
            limit,
        )))
    }
}

enum FakeStreamState {
    Download {
        chunks: std::collections::VecDeque<Vec<u8>>,
        sequence: u64,
    },
    Upload {
        gateway: Arc<FakeNodeGateway>,
        node: leaf_kernel::id::NodeId,
        instance: domain_nodes::gateway::InstanceRef,
        path: String,
        limit: u64,
        content: Vec<u8>,
        too_large: bool,
        output: Option<Vec<u8>>,
    },
}

struct FakeFileTunnelStream {
    state: std::sync::Mutex<FakeStreamState>,
    cancelled: std::sync::atomic::AtomicBool,
}

impl FakeFileTunnelStream {
    fn download(content: &[u8]) -> Self {
        let chunks = content
            .chunks(crate::file_tunnel::FILE_FRAME_BYTES)
            .map(<[u8]>::to_vec)
            .collect();
        Self {
            state: std::sync::Mutex::new(FakeStreamState::Download {
                chunks,
                sequence: 0,
            }),
            cancelled: std::sync::atomic::AtomicBool::new(false),
        }
    }

    fn upload(
        gateway: Arc<FakeNodeGateway>,
        node: leaf_kernel::id::NodeId,
        instance: domain_nodes::gateway::InstanceRef,
        path: String,
        limit: u64,
    ) -> Self {
        Self {
            state: std::sync::Mutex::new(FakeStreamState::Upload {
                gateway,
                node,
                instance,
                path,
                limit,
                content: Vec::new(),
                too_large: false,
                output: None,
            }),
            cancelled: std::sync::atomic::AtomicBool::new(false),
        }
    }
}

fn fake_upload_success(entry: &domain_nodes::gateway::FileEntry) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "ok": true,
        "entry": {
            "path": entry.path,
            "name": entry.name,
            "kind": entry.kind,
            "size_bytes": entry.size_bytes,
            "permissions": entry.permissions,
            "modified_at_unix_ms": entry.modified_at_unix_ms,
            "editable": entry.editable,
        }
    }))
    .unwrap_or_default()
}

fn fake_upload_failure(code: &str, message: impl Into<String>) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "ok": false,
        "code": code,
        "message": message.into(),
    }))
    .unwrap_or_default()
}

#[async_trait]
impl app_tunnel::TunnelStream for FakeFileTunnelStream {
    #[expect(
        clippy::too_many_lines,
        reason = "the fake node relays upload chunks, commits, and answers status in one test seam"
    )]
    async fn send_frame(&self, frame: app_tunnel::TunnelFrame) -> Result<(), DomainError> {
        if self.cancelled.load(Ordering::SeqCst) {
            return Err(DomainError::unavailable("the tunnel stream is cancelled"));
        }
        if !frame.end() {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let FakeStreamState::Upload {
                content,
                limit,
                too_large,
                ..
            } = &mut *state
            {
                if *too_large {
                    return Ok(());
                }
                let len = content.len().saturating_add(frame.data().len());
                if u64::try_from(len).unwrap_or(u64::MAX) > *limit {
                    *too_large = true;
                    content.clear();
                } else {
                    content.extend_from_slice(frame.data());
                }
                return Ok(());
            }
            return Err(DomainError::unsupported("download input"));
        }
        let pending = {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            match &mut *state {
                FakeStreamState::Upload {
                    gateway,
                    node,
                    instance,
                    path,
                    limit,
                    content,
                    too_large,
                    output,
                } => {
                    if *too_large {
                        *output = Some(fake_upload_failure(
                            "too_large",
                            format!("the upload exceeds the {limit} byte limit"),
                        ));
                        None
                    } else {
                        Some((
                            Arc::clone(gateway),
                            *node,
                            instance.clone(),
                            path.clone(),
                            std::mem::take(content),
                        ))
                    }
                }
                FakeStreamState::Download { .. } => {
                    return Err(DomainError::unsupported("download end"));
                }
            }
        };
        if let Some((gateway, node, instance, path, content)) = pending {
            let result = domain_nodes::gateway::NodeResourceGateway::write_file(
                gateway.as_ref(),
                node,
                &instance,
                &path,
                &content,
            )
            .await;
            let output = match result {
                Ok(entry) => fake_upload_success(&entry),
                Err(DomainError::Conflict(message)) => fake_upload_failure("conflict", message),
                Err(DomainError::Validation { field, reason }) => {
                    let code = if field == "path" {
                        "invalid_path"
                    } else {
                        "too_large"
                    };
                    fake_upload_failure(code, reason)
                }
                Err(DomainError::NotFound { .. }) => {
                    fake_upload_failure("file_not_found", "file not found")
                }
                Err(DomainError::Forbidden) => fake_upload_failure("file_forbidden", "forbidden"),
                Err(error) => fake_upload_failure("file_error", error.to_string()),
            };
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let FakeStreamState::Upload { output: slot, .. } = &mut *state {
                *slot = Some(output);
            }
        }
        Ok(())
    }

    async fn recv(&self) -> Result<Option<app_tunnel::TunnelFrame>, DomainError> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match &mut *state {
            FakeStreamState::Download { chunks, sequence } => {
                let Some(chunk) = chunks.pop_front() else {
                    return Ok(None);
                };
                let current = *sequence;
                *sequence += 1;
                Ok(Some(app_tunnel::TunnelFrame::new(current, chunk, false)))
            }
            FakeStreamState::Upload { output, .. } => Ok(output
                .take()
                .map(|data| app_tunnel::TunnelFrame::new(0, data, true))),
        }
    }

    async fn close(&self) -> Result<(), DomainError> {
        self.cancelled.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }
}

/// Services over fakes, plus the pieces a test needs to assert against.
pub struct Harness {
    /// The state every router is built over.
    pub state: AppState,
    /// The tasks every service records.
    pub tasks: Arc<InMemoryTaskRepository>,
    /// The accounts, so a test can assert what the API stored.
    pub users: Arc<InMemoryUserRepository>,
    /// The roles.
    pub roles: Arc<InMemoryRoleRepository>,
    /// The health probe fake behind the health service.
    pub health_probe: Arc<FakeHealthProbe>,
    /// The device sessions.
    pub sessions: Arc<InMemorySessionRepository>,
    /// The nodes.
    pub nodes: Arc<InMemoryNodeRepository>,
    /// The desired node configuration revisions.
    pub config_revisions: Arc<InMemoryNodeConfigRevisionRepository>,
    /// The servers.
    pub servers: Arc<InMemoryServerRepository>,
    /// The jobs the services enqueued.
    pub jobs: Arc<FakeJobQueue>,
    /// The database hosts.
    pub database_hosts: Arc<InMemoryDatabaseHostRepository>,
    /// The server databases.
    pub server_databases: Arc<InMemoryServerDatabaseRepository>,
    /// The fake remote database host.
    pub database_port: Arc<FakeDatabaseHost>,
    /// The backup archive store behind the services.
    pub archives: Arc<InMemoryArchiveStore>,
    /// The node the fake gateway answers for, once a test registers one.
    pub gateway: Arc<FakeNodeGateway>,
    /// The session store, shared with the middleware.
    pub store: MemoryStore,
    /// The clock every service reads.
    pub clock: Arc<dyn Clock>,
    /// The fixed clock behind [`Harness::clock`], for tests that advance time.
    pub fixed_clock: Arc<FixedClock>,
    /// The ISO library.
    pub isos: Arc<InMemoryIsoRepository>,
    /// The subuser assignments.
    pub subusers: Arc<InMemorySubuserRepository>,
    /// The SFTP revocations the subuser service asked for.
    pub revoker: Arc<RecordingSftpRevoker>,
    /// The access events the subuser service recorded.
    pub access_events: Arc<InMemoryAccessEvents>,
    /// The directory authenticator behind the auth service.
    pub directory: Arc<InMemoryDirectoryAuthenticator>,
    /// The update source behind the panel service.
    pub updates: Arc<domain_platform::host_ports::FakeUpdateSource>,
    /// The panel host fake behind the panel service.
    pub host: Arc<domain_platform::host_ports::FakePanelHost>,
    /// The database maintenance fake behind the panel service.
    pub database: Arc<domain_platform::host_ports::FakeDatabaseMaintenance>,
    /// The kernel mailer's log behind the panel service.
    pub mailer: Arc<leaf_kernel::fakes::RecordingMailer>,
    /// The auth mailer's log.
    pub mail: Arc<RecordingMailer>,
    /// The eggs.
    pub eggs: Arc<InMemoryEggRepository>,
    /// The egg variables.
    pub egg_variables: Arc<InMemoryEggVariableRepository>,
    /// The egg server-usage counts.
    pub egg_usage: Arc<InMemoryEggUsage>,
    /// The egg update source fake.
    pub egg_updates: Arc<InMemoryEggUpdateSource>,
    /// Notification delivery and per-server preferences.
    pub notifications: Arc<NotificationService>,
    /// The stored per-server notification preferences.
    pub notification_preferences: Arc<InMemoryNotificationPreferenceRepository>,
    /// The installation mail notification settings.
    pub notification_settings: Arc<InMemoryNotificationSettings>,
    /// The installer's installation marker.
    pub installer_marker: Arc<InMemoryInstallationMarker>,
    /// The installer's requirement checks.
    pub installer_requirements: Arc<FakeRequirementsProbe>,
    /// The installer's database provisioner.
    pub installer_database: Arc<FakeDatabaseProvisioner>,
    /// The installer's environment writer.
    pub installer_environment: Arc<RecordingEnvironmentWriter>,
    /// The installer's egg catalog.
    pub installer_eggs: Arc<InMemoryEggCatalog>,
    /// The egg catalog source.
    pub catalog_source: Arc<FakeEggCatalogSource>,
    /// The egg catalog cache.
    pub catalog_cache: Arc<InMemoryEggCatalogCache>,
    /// The backup records the service stores.
    pub backup_records: Arc<InMemoryBackupRepository>,
    /// The audit contract the services append to.
    pub audit: domain_audit::AuditContract,
    /// The S3 multipart transport fake behind the backup service.
    pub archive_transport: Arc<RecordingBackupStorageAccess>,
    /// The backup hosts the service stores.
    pub backup_hosts: Arc<InMemoryBackupHostRepository>,
    /// The backup settings the service reads.
    pub backup_settings: Arc<InMemoryBackupSettingsRepository>,
    pub mounts: Arc<domain_mounts::fakes::InMemoryMountRepository>,
    /// The restore lifecycle records the service stores.
    pub restores: Arc<InMemoryRestoreRepository>,
    /// The transfer batches the service stores.
    pub transfer_batches: Arc<domain_servers::fakes::InMemoryTransferBatchRepository>,
    /// The panel log files behind the log service.
    pub panel_logs: Arc<InMemoryPanelLogStore>,
    /// The support endpoint fake behind the log service.
    pub log_uploader: Arc<FakePanelLogUploader>,
    /// The webhook dispatcher behind the service.
    pub webhook_dispatcher: Arc<RecordingWebhookDispatcher>,
    grant_key: Arc<ed25519_dalek::SigningKey>,
    file_upload_limit: Arc<AtomicU64>,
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
        let roles = Arc::new(InMemoryRoleRepository::default());
        let sessions = Arc::new(InMemorySessionRepository::default());
        let nodes = Arc::new(InMemoryNodeRepository::default());
        let config_revisions = Arc::new(InMemoryNodeConfigRevisionRepository::default());
        let servers = Arc::new(InMemoryServerRepository::default());
        let jobs = Arc::new(FakeJobQueue::default());
        let tasks = Arc::new(InMemoryTaskRepository::default());
        let gateway = Arc::new(FakeNodeGateway::answering_for(known_node));
        let fixed_clock = Arc::new(FixedClock::new(NOW.parse().expect("a valid instant")));
        let clock: Arc<dyn Clock> = fixed_clock.clone();
        let transfer_signer = Arc::new(leaf_kernel::transfer::TransferSigner::new(
            b"test-transfer-secret".to_vec(),
            Arc::clone(&clock),
            900,
        ));
        let grant_key = Arc::new(ed25519_dalek::SigningKey::from_bytes(&[7; 32]));
        let grant_public =
            domain_nodes::grants::GrantPublicKey::from_bytes(grant_key.verifying_key().to_bytes());
        let file_upload_limit = Arc::new(AtomicU64::new(1024 * 1024));
        let file_transport = Arc::new(FakeFileTunnelTransport::new(
            Arc::clone(&gateway),
            grant_public,
            Arc::clone(&clock),
            Arc::clone(&file_upload_limit),
        ));
        let file_tunnels = Arc::new(
            crate::file_tunnel::FileTunnelService::new(
                file_transport,
                Arc::new(TestGrantSigner {
                    key: Arc::clone(&grant_key),
                }),
                grant_public,
                Arc::new(FixedNodePqKeys),
                Arc::clone(&clock),
                900,
            )
            .expect("a valid file tunnel service"),
        );
        let extensions = Arc::new(ExtensionPointRegistry::new());
        let mail = Arc::new(RecordingMailer::default());
        let mailer = Arc::new(leaf_kernel::fakes::RecordingMailer::default());
        let email_templates = Arc::new(InMemoryEmailTemplateRepository::default());
        let notification_preferences =
            Arc::new(InMemoryNotificationPreferenceRepository::default());
        let notification_settings = Arc::new(InMemoryNotificationSettings::default());
        let notifications = Arc::new(NotificationService::new(
            users.clone(),
            notification_preferences.clone(),
            notification_settings.clone(),
            mailer.clone(),
            email_templates.clone(),
        ));
        let email_changes: Arc<dyn EmailChangeLog> = Arc::new(InMemoryEmailChangeLog::default());
        let tokens = Arc::new(InMemoryTokenRepository::default());
        let captcha: Arc<dyn CaptchaVerifier> = Arc::new(app_auth::NoCaptcha);
        let directory = Arc::new(InMemoryDirectoryAuthenticator::default());
        let auth_settings = Arc::new(InMemoryAuthSettingsRepository::default());
        let subusers = Arc::new(InMemorySubuserRepository::default());
        let revoker = Arc::new(RecordingSftpRevoker::default());
        let access_events = Arc::new(InMemoryAccessEvents::default());

        let audit_contract = domain_audit::fakes::in_memory_contract();
        let webhook_dispatcher = Arc::new(RecordingWebhookDispatcher::default());
        let webhook_service = Arc::new(
            app_operations::WebhookService::new(
                Arc::new(domain_operations::fakes::InMemoryWebhookRepository::default()),
                Arc::clone(&clock),
                webhook_dispatcher.clone(),
            )
            .with_extension_points(Arc::clone(&extensions)),
        );
        let audit_sink: Arc<dyn domain_audit::AuditSink> =
            Arc::new(app_operations::WebhookAuditSink::new(
                audit_contract.sink.clone(),
                Arc::clone(&webhook_service),
            ));
        let auth = Arc::new(
            AuthService::new(AuthPorts {
                users: users.clone(),
                tokens,
                sessions: sessions.clone(),
                email_changes,
                hasher: Arc::new(PlainHasher),
                totp: Arc::new(CountingTotp),
                secrets: Arc::new(CountingSecrets),
                mailer: mail.clone(),
                captcha,
                directory: directory.clone(),
                settings: auth_settings,
                cipher: Arc::new(FakeCipher),
                clock: Arc::clone(&clock),
                audit: audit_sink.clone(),
            })
            .with_notifier(notifications.clone()),
        );
        let access = Arc::new(AccessService::new(
            roles.clone(),
            users.clone(),
            audit_sink.clone(),
        ));
        let session_service = Arc::new(app_auth::SessionService::new(
            sessions.clone(),
            Arc::clone(&clock),
            leaf_kernel::policy::SessionPolicy::default(),
            audit_sink.clone(),
        ));
        let node_service = Arc::new(
            NodeService::new(
                nodes.clone(),
                servers.clone(),
                gateway.clone(),
                Arc::clone(&clock),
                app_nodes::NodeDeploymentPorts {
                    authority: Arc::new(FakeNodeCertificateAuthority::new()),
                    cipher: Arc::new(FakeCipher),
                    panel_url: "https://panel.example.com".to_owned(),
                },
                audit_sink.clone(),
            )
            .with_config_revisions(config_revisions.clone()),
        );
        let transfer_repo: Arc<dyn domain_servers::TransferRepository> =
            Arc::new(domain_servers::fakes::InMemoryTransferRepository::default());
        let transfer_batches =
            Arc::new(domain_servers::fakes::InMemoryTransferBatchRepository::default());
        let backup_records = Arc::new(InMemoryBackupRepository::default());
        let transfer_service = Arc::new(app_servers::transfer::TransferService::new(
            servers.clone(),
            nodes.clone(),
            transfer_repo.clone(),
            transfer_batches.clone(),
            gateway.clone(),
            audit_sink.clone(),
            backup_records.clone(),
            Arc::clone(&clock),
            jobs.clone(),
            Arc::new(app_servers::transfer_relay::NoopTransferRelay),
        ));
        let restores = Arc::new(InMemoryRestoreRepository::default());
        let database_hosts = Arc::new(InMemoryDatabaseHostRepository::default());
        let server_databases = Arc::new(InMemoryServerDatabaseRepository::default());
        let database_port = Arc::new(FakeDatabaseHost::default());
        let archives = Arc::new(InMemoryArchiveStore::default());
        let databases = Arc::new(
            DatabaseService::new(
                database_hosts.clone(),
                server_databases.clone(),
                database_port.clone(),
                servers.clone(),
                Arc::new(FakeCipher),
                audit_sink.clone(),
            )
            .with_archive_store(archives.clone()),
        );
        let server_service = Arc::new(
            ServerService::new(
                servers.clone(),
                nodes.clone(),
                jobs.clone(),
                gateway.clone(),
                Arc::new(domain_servers::fakes::InMemoryConsoleSessionRepository::default()),
                Arc::new(FakeCipher),
                Arc::new(domain_servers::addresses::FakeAddressAllocator::new()),
                Arc::new(InMemoryVpsPlanRepository::default()),
                Arc::new(InMemoryVolumeRepository::default()),
                Arc::new(InMemoryVpcRepository::default()),
                Arc::new(InMemoryPassthroughDeviceRepository::default()),
                audit_sink.clone(),
                backup_records.clone(),
                restores.clone(),
                databases.clone(),
                tasks.clone(),
            )
            .with_clock(Arc::clone(&clock))
            .with_template_mailer(notifications.clone()),
        );
        let rate_limiter = Arc::new(app_access::RateLimiter::new(
            app_access::RateLimitPolicies::default(),
            Arc::clone(&clock),
        ));
        let subuser_service = Arc::new(
            SubuserService::new(
                subusers.clone(),
                users.clone(),
                servers.clone(),
                Arc::new(PlainHasher),
                revoker.clone(),
                access_events.clone(),
                rate_limiter.clone(),
                audit_sink.clone(),
            )
            .with_clock(Arc::clone(&clock))
            .with_extension_points(Arc::clone(&extensions))
            .with_notifier(notifications.clone()),
        );
        let templates = Arc::new(InMemoryTemplateRepository::default());
        let isos = Arc::new(InMemoryIsoRepository::default());
        let media = Arc::new(MediaService::new(
            templates.clone(),
            isos.clone(),
            Arc::new(InMemoryMediaGroupRepository::default()),
            gateway.clone(),
            nodes.clone(),
            tasks.clone(),
        ));
        let storage = Arc::new(StorageService::new(
            Arc::new(InMemoryPoolRepository::default()),
            Arc::new(InMemoryStorageServerRepository::default()),
            Arc::new(InMemoryVolumeRepository::default()),
            Arc::new(InMemoryDiskRepository::default()),
            gateway.clone(),
            servers.clone(),
            tasks.clone(),
        ));
        let ip_pools = Arc::new(InMemoryIpPoolRepository::default());
        let networking = Arc::new(
            NetworkingService::new(
                ip_pools.clone(),
                Arc::new(InMemoryIpv6SubnetRepository::default()),
                Arc::new(InMemoryVpcRepository::default()),
                Arc::new(InMemorySecurityGroupRepository::default()),
                Arc::new(InMemoryNetworkOperationsRepository::default()),
                servers.clone(),
                gateway.clone(),
                Arc::new(InMemoryVpsPlanRepository::default()),
                Arc::new(InMemoryNodeGroupRepository::default()),
                audit_sink.clone(),
            )
            .with_template_mailer(notifications.clone()),
        );
        let firewall = Arc::new(
            FirewallService::new(
                Arc::new(InMemoryFirewallPlanRepository::default()),
                Arc::new(InMemoryServerFirewallRepository::default()),
                servers.clone(),
                gateway.clone(),
            )
            .with_addresses(networking.clone()),
        );
        let backup_hosts = Arc::new(InMemoryBackupHostRepository::default());
        let backup_settings = Arc::new(InMemoryBackupSettingsRepository::default());
        let settings_repository =
            Arc::new(domain_settings::fakes::InMemorySettingsRepository::default());
        let archive_transport = Arc::new(RecordingBackupStorageAccess::default());
        let backups = Arc::new(
            BackupService::new(
                Arc::new(InMemoryBackupServerRepository::default()),
                Arc::new(InMemoryBackupPlanRepository::default()),
                backup_records.clone(),
                restores.clone(),
                servers.clone(),
                jobs.clone(),
                tasks.clone(),
                audit_sink.clone(),
                backup_hosts.clone(),
                backup_settings.clone(),
                gateway.clone(),
                Arc::new(FakeCipher),
                transfer_signer.clone(),
                Arc::clone(&clock),
                Arc::new(InMemoryPendingUploadRepository::default()),
            )
            .with_backup_storage_access(archive_transport.clone())
            .with_backup_tunnel(Arc::new(HarnessBackupTunnel {
                gateway: gateway.clone(),
            }))
            .with_notifier(notifications.clone())
            .with_extension_points(Arc::clone(&extensions))
            .with_host_resolver(Arc::new(FakeHostResolver::default()))
            .with_panel_settings(settings_repository.clone()),
        );
        let task_types =
            app_servers::TaskTypeRegistry::builtin().with_extension_points(Arc::clone(&extensions));
        let schedules = Arc::new(
            ScheduleService::new(
                Arc::new(InMemoryScheduleRepository::default()),
                servers.clone(),
                jobs.clone(),
                audit_sink.clone(),
                Arc::clone(&clock),
            )
            .with_task_types(task_types),
        );
        let operations = Arc::new(
            OperationsService::new(
                tasks.clone(),
                Arc::new(InMemoryMonitoringRepository::default()),
                servers.clone(),
                audit_sink.clone(),
            )
            .with_template_mailer(notifications.clone()),
        );
        let clustering = Arc::new(ClusteringService::new(
            Arc::new(InMemoryNodeGroupRepository::default()),
            Arc::new(InMemoryServerGroupRepository::default()),
            Arc::new(InMemoryHighAvailabilityRepository::default()),
            servers.clone(),
            gateway.clone(),
        ));
        let panel_settings = Arc::new(InMemoryPanelSettingsRepository::default());
        let platform = Arc::new(PlatformService::new(
            Arc::new(InMemoryVpsPlanRepository::default()),
            Arc::new(InMemoryUserPlanRepository::default()),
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
            audit_sink.clone(),
        ));
        let dns = Arc::new(DnsService::new(
            Arc::new(InMemoryDnsServerRepository::default()),
            Arc::new(InMemoryDnsZoneRepository::default()),
            Arc::new(InMemoryDomainForwardingRepository::default()),
            Arc::new(domain_platform::ports::InMemoryDnsPlanRepository::default()),
            ip_pools.clone(),
            servers.clone(),
            Arc::new(LocalDnsBackend::default()),
            Arc::new(FakeCipher),
        ));
        let tools = Arc::new(ToolsService::new(
            Arc::new(domain_platform::tools_ports::InMemoryContainerStore::default()),
            Arc::new(domain_platform::tools_ports::InMemorySftpCredentialStore::default()),
            Arc::new(domain_platform::tools_ports::InMemoryApplicationStore::default()),
            Arc::new(domain_platform::tools_ports::InMemoryVirtAiStore::default()),
            servers.clone(),
            Arc::new(FakeCipher),
            Arc::clone(&clock),
            gateway.clone(),
            tasks.clone(),
            jobs.clone(),
            audit_sink.clone(),
        ));
        let updates = Arc::new(domain_platform::host_ports::FakeUpdateSource::default());
        let database = Arc::new(domain_platform::host_ports::FakeDatabaseMaintenance::default());
        let host = Arc::new(domain_platform::host_ports::FakePanelHost::default());
        let panel = Arc::new(PanelService::new(PanelPorts {
            host: host.clone(),
            updates: updates.clone(),
            certificates: Arc::new(domain_platform::host_ports::FakeCertificateIssuer),
            database: database.clone(),
            archives: archives.clone(),
            cipher: Arc::new(FakeCipher),
            clock: Arc::clone(&clock),
            mailer: mailer.clone(),
            users: users.clone(),
            nodes: nodes.clone(),
            templates,
            isos: isos.clone(),
            ip_pools,
            audit: audit_sink.clone(),
            settings: panel_settings,
            email_templates,
            servers: servers.clone(),
            update_key: "test-update-key".to_owned(),
            mail_overrides: std::collections::BTreeMap::new(),
        }));
        let organization_repo =
            Arc::new(domain_organizations::fakes::InMemoryOrganizationRepository::default());
        let organizations = Arc::new(OrganizationService::new(
            organization_repo.clone(),
            users.clone(),
            Arc::clone(&clock),
            Arc::new(HarnessResources),
            Arc::new(app_organizations::InMemoryActiveOrganizationStore::default()),
            audit_sink.clone(),
        ));
        let audit_service = Arc::new(app_audit::AuditService::new(
            audit_contract.repository.clone(),
            audit_sink.clone(),
            audit_contract.unit_of_work.clone(),
            organization_repo.clone(),
            Arc::clone(&clock),
        ));
        let settings = Arc::new(
            SettingsService::new(settings_repository.clone())
                .with_extension_points(Arc::clone(&extensions)),
        );
        let sso = Arc::new(test_sso(
            users.clone(),
            organization_repo.clone(),
            Arc::clone(&clock),
            Arc::clone(&extensions),
        ));

        let api_keys = Arc::new(app_api_keys::ApiKeyService::new(
            Arc::new(domain_api_keys::fakes::InMemoryApiKeyRepository::default()),
            users.clone(),
            roles.clone(),
            organization_repo,
            Arc::clone(&clock),
            Arc::new(app_api_keys::Sha256SecretHasher),
            audit_sink.clone(),
        ));

        let egg_repo = Arc::new(InMemoryEggRepository::default());
        let egg_variables = Arc::new(InMemoryEggVariableRepository::default());
        let egg_usage = Arc::new(InMemoryEggUsage::default());
        let egg_updates = Arc::new(InMemoryEggUpdateSource::default());
        let egg_service = Arc::new(EggService::new(
            egg_repo.clone(),
            egg_variables.clone(),
            egg_usage.clone(),
            egg_updates.clone(),
        ));
        let catalog_source = Arc::new(FakeEggCatalogSource::default());
        let catalog_cache = Arc::new(InMemoryEggCatalogCache::default());
        let egg_catalog = Arc::new(EggCatalogService::new(
            egg_service.clone(),
            catalog_source.clone(),
            catalog_cache.clone(),
            Arc::new(JsonEggDocumentImporter),
        ));

        let mount_repo = Arc::new(domain_mounts::fakes::InMemoryMountRepository::default());
        let mounts = Arc::new(app_mounts::MountService::new(mount_repo.clone()));
        let configuration = Arc::new(
            app_servers::ConfigurationService::new(
                server_service.clone(),
                egg_repo.clone(),
                egg_variables.clone(),
                mounts.clone(),
            )
            .with_extension_points(&extensions)
            .expect("extension egg features register"),
        );
        let startup_service = Arc::new(app_servers::StartupService::new(
            server_service.clone(),
            egg_repo.clone(),
            egg_variables.clone(),
            audit_sink.clone(),
            configuration.clone(),
        ));
        let installer_marker = Arc::new(InMemoryInstallationMarker::default());
        let installer_requirements = Arc::new(FakeRequirementsProbe::default());
        let installer_database = Arc::new(FakeDatabaseProvisioner::default());
        let installer_environment = Arc::new(RecordingEnvironmentWriter::default());
        let installer_eggs = Arc::new(InMemoryEggCatalog::default());
        let installer = Arc::new(InstallerService::new(
            InstallerPorts {
                marker: installer_marker.clone(),
                requirements: installer_requirements.clone(),
                database: installer_database.clone(),
                environment: installer_environment.clone(),
                eggs: installer_eggs.clone(),
                auth: auth.clone(),
                access: access.clone(),
            },
            false,
        ));
        let health_probe = Arc::new(FakeHealthProbe::healthy(fixed_clock.now()));
        let health = Arc::new(HealthService::new(HealthPorts {
            probe: health_probe.clone(),
            nodes: nodes.clone(),
            gateway: gateway.clone(),
            roles: roles.clone(),
            clock: clock.clone(),
            config: HealthConfig {
                environment: "production".to_owned(),
                debug: false,
                encryption_key_present: true,
                panel_version: "0.1.0".to_owned(),
                minimum_node_version: "1.0.0".to_owned(),
                minimum_runtime_version: "1.0.0".to_owned(),
                required_extensions: vec!["postgres".to_owned()],
                scheduler_window_seconds: 300,
                disk_free_percent_threshold: 5,
            },
        }));
        let panel_logs = Arc::new(InMemoryPanelLogStore::default());
        let log_uploader = Arc::new(FakePanelLogUploader::default());
        let logs = Arc::new(LogService::new(LogPorts {
            store: panel_logs.clone(),
            uploader: log_uploader.clone(),
        }));
        Self {
            state: AppState {
                auth,
                session_service,
                health,
                logs,
                health_secret: None,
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
                mounts,
                firewall,
                backups,
                schedules,
                databases,
                operations,
                audit: audit_service,
                activity_hide_admin: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                webhooks: webhook_service,
                clustering,
                platform,
                dns,
                cipher: Arc::new(FakeCipher),
                features: ClientFeatures::default(),
                editable_descriptions: true,
                transfers: transfer_service,
                transfer_repo,
                eggs: egg_service,
                egg_catalog,
                rate_limiter,
                file_tunnels: Arc::clone(&file_tunnels),
                access,
                organizations,
                settings,
                sso,
                stats_interval: std::time::Duration::from_millis(1),
                two_factor_requirement: leaf_kernel::policy::TwoFactorRequirement::None,
                api_keys: Some(api_keys),
                clock: clock.clone(),
                installer,
                extensions,
                extension_service: Arc::new(app_extensions::ExtensionService::new(Arc::new(
                    StubExtensionHost,
                ))),
            },
            users,
            roles,
            sessions,
            health_probe,
            nodes,
            config_revisions,
            servers,
            jobs,
            gateway,
            tasks,
            isos,
            database_hosts,
            server_databases,
            database_port,
            subusers,
            revoker,
            access_events,
            directory,
            updates,
            host,
            database,
            archives,
            eggs: egg_repo,
            egg_variables,
            egg_usage,
            catalog_source,
            catalog_cache,
            egg_updates,
            mailer,
            mail,
            notifications,
            notification_preferences,
            notification_settings,
            installer_marker,
            installer_requirements,
            installer_database,
            installer_environment,
            installer_eggs,
            store: MemoryStore::default(),
            clock,
            fixed_clock,
            transfer_batches,
            audit: audit_contract,
            archive_transport,
            backup_hosts,
            backup_settings,
            mounts: mount_repo,
            restores,
            backup_records,
            panel_logs,
            log_uploader,
            webhook_dispatcher,
            grant_key,
            file_upload_limit,
        }
    }

    /// Sign grant claims with the harness's test Ed25519 key.
    ///
    /// # Panics
    ///
    /// Panics only when the test claims cannot be serialized.
    #[must_use]
    pub fn sign_grant(&self, claims: &leaf_kernel::grants::GrantClaims) -> String {
        claims
            .sign(&self.grant_key)
            .expect("the test grant key signs")
    }

    /// Set the fake node's file upload limit in bytes.
    pub fn set_file_upload_limit(&self, bytes: u64) {
        self.file_upload_limit.store(bytes, Ordering::SeqCst);
    }

    /// Grant a user the Root Admin role, as the first-account seed would.
    ///
    /// # Panics
    ///
    /// Panics if the fake role store refuses the assignment.
    pub async fn grant_root_admin(&self, user_id: leaf_kernel::id::UserId) {
        let role = domain_access::Role::root_admin(leaf_kernel::id::RoleId::new());
        let _ = self.roles.create(&role).await;
        self.roles
            .assign(user_id, role.id())
            .await
            .expect("assigns");
    }

    /// Grant a user a permission through a dedicated role.
    ///
    /// # Panics
    ///
    /// Panics if the role name is rejected or the fake store refuses the
    /// assignment.
    pub async fn grant(&self, user_id: leaf_kernel::id::UserId, permission: Permission) {
        let role = domain_access::Role::new(
            leaf_kernel::id::RoleId::new(),
            format!("grant-{}", permission.as_str()),
            std::collections::BTreeSet::from([permission]),
            None,
        )
        .expect("valid role");
        let _ = self.roles.create(&role).await;
        self.roles
            .assign(user_id, role.id())
            .await
            .expect("assigns");
    }

    /// Issue an API key for `user_id` holding `permissions`, returning the key
    /// id and its plaintext secret.
    ///
    /// # Panics
    ///
    /// Panics if the key service refuses the request.
    pub async fn issue_api_key(
        &self,
        user_id: leaf_kernel::id::UserId,
        permissions: &[Permission],
    ) -> (leaf_kernel::id::ApiKeyId, String) {
        let (key, secret) = self
            .state
            .api_keys
            .as_ref()
            .expect("api keys enabled")
            .create(
                user_id,
                domain_api_keys::KeyOwner::User(user_id),
                "automation",
                permissions.iter().copied().collect(),
                None,
                Vec::new(),
            )
            .await
            .expect("key created");
        (key.id(), secret)
    }

    /// The access token recorded on the activity event named `event`.
    ///
    /// # Panics
    ///
    /// Panics when no such event was recorded.
    pub async fn activity_access_token(&self, event: &str) -> Option<leaf_kernel::id::ApiKeyId> {
        let event: domain_audit::AuditEvent = event.parse().expect("known event");
        let page = domain_audit::AuditRepository::query(
            self.audit.repository.as_ref(),
            &domain_audit::AuditQuery {
                event: Some(event),
                ..domain_audit::AuditQuery::default()
            },
            &domain_audit::AuditScope::Global {
                allowed_nodes: None,
            },
        )
        .await
        .expect("lists audit entries");
        page.entries()
            .first()
            .expect("audit entry recorded")
            .actor()
            .token_id()
    }
}

/// An extension host with no installed extensions, for router tests that do
/// not exercise extension management.
struct StubExtensionHost;

#[async_trait::async_trait]
impl domain_extensions::ExtensionHostPort for StubExtensionHost {
    fn list(
        &self,
        _category: Option<domain_extensions::ExtensionCategory>,
    ) -> Result<Vec<domain_extensions::ExtensionSummary>, DomainError> {
        Ok(Vec::new())
    }

    fn get(&self, _id: &str) -> Result<domain_extensions::ExtensionSummary, DomainError> {
        Err(DomainError::not_found("extension"))
    }

    fn import_archive(
        &self,
        _archive: Vec<u8>,
        _checksum: Option<String>,
    ) -> Result<domain_extensions::ExtensionSummary, DomainError> {
        Err(DomainError::not_found("extension"))
    }

    async fn install_from_url(
        &self,
        _url: &str,
        _checksum: Option<String>,
    ) -> Result<domain_extensions::ExtensionSummary, DomainError> {
        Err(DomainError::unavailable("extension host"))
    }

    fn enable(&self, _id: &str) -> Result<domain_extensions::ExtensionSummary, DomainError> {
        Err(DomainError::not_found("extension"))
    }

    fn disable(&self, _id: &str) -> Result<domain_extensions::ExtensionSummary, DomainError> {
        Err(DomainError::not_found("extension"))
    }

    fn update(
        &self,
        _id: &str,
        _archive: Vec<u8>,
        _checksum: Option<String>,
    ) -> Result<domain_extensions::ExtensionSummary, DomainError> {
        Err(DomainError::not_found("extension"))
    }

    async fn check_updates(&self) -> Result<Vec<domain_extensions::ExtensionSummary>, DomainError> {
        Ok(Vec::new())
    }

    async fn check_update(
        &self,
        _id: &str,
    ) -> Result<domain_extensions::ExtensionSummary, DomainError> {
        Err(DomainError::not_found("extension"))
    }

    async fn update_from_source(
        &self,
        _id: &str,
    ) -> Result<domain_extensions::ExtensionSummary, DomainError> {
        Err(DomainError::not_found("extension"))
    }

    fn uninstall(&self, _id: &str) -> Result<(), DomainError> {
        Err(DomainError::not_found("extension"))
    }

    fn reorder(&self, _ids: &[String]) -> Result<(), DomainError> {
        Ok(())
    }

    fn settings_form(
        &self,
        _id: &str,
    ) -> Result<domain_extensions::ExtensionSettingsForm, DomainError> {
        Err(DomainError::not_found("extension"))
    }

    fn save_settings(
        &self,
        _id: &str,
        _values: std::collections::BTreeMap<String, String>,
    ) -> Result<domain_extensions::ExtensionSettingsForm, DomainError> {
        Err(DomainError::not_found("extension"))
    }

    async fn browse_hub(
        &self,
        _config: &domain_extensions::ExtensionHubConfig,
        _query: &domain_extensions::HubQuery,
    ) -> Result<Vec<domain_extensions::HubExtension>, DomainError> {
        Err(DomainError::unavailable("extension hub"))
    }

    async fn install_from_hub(
        &self,
        _config: &domain_extensions::ExtensionHubConfig,
        _id: &str,
    ) -> Result<domain_extensions::ExtensionSummary, DomainError> {
        Err(DomainError::not_found("extension"))
    }

    async fn update_from_hub(
        &self,
        _config: &domain_extensions::ExtensionHubConfig,
        _id: &str,
    ) -> Result<domain_extensions::ExtensionSummary, DomainError> {
        Err(DomainError::not_found("extension"))
    }

    fn apply_settings(
        &self,
        _safe_mode: bool,
        _development_mode: bool,
        _import_size_limit_bytes: u64,
    ) -> Result<(), DomainError> {
        Ok(())
    }
}
