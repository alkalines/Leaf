//! A router harness: services over fakes, a session cookie, and request helpers.
//!
//! Every HTTP crate's tests assemble the same shape, so the shape lives here
//! once. A test builds a [`Harness`], registers the accounts it needs, and then
//! drives requests through the router with [`Harness::send`].

use std::sync::Arc;

use app_access::AccessService;
use app_auth::{
    AuthPorts, AuthService, CaptchaVerifier, EmailChangeLog, InMemoryEmailChangeLog, Mailer,
    PasswordHasher, SecretGenerator, TotpProvider,
};
use app_nodes::NodeService;
use app_organizations::OrganizationService;
use app_servers::ServerService;
use app_settings::SettingsService;
use app_sso::fakes::{
    FakeOAuthClient, FakeOidcClient, FakeSessionIssuer, FakeWebauthnEngine, FixedSecretKey,
    InMemoryChallengeStore,
};
use app_sso::{HmacHandoffSigner, SsoPorts, SsoService};
use domain_access::fakes::InMemoryRoleRepository;
use domain_access::{Permission, RoleRepository};
use domain_nodes::fakes::{FakeNodeGateway, InMemoryNodeRepository};
use domain_servers::fakes::{FakeJobQueue, InMemoryServerRepository};
use domain_sessions::fakes::InMemorySessionRepository;
use domain_users::PasswordHash;
use domain_users::fakes::{InMemoryTokenRepository, InMemoryUserRepository};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::fakes::FixedClock;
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

impl Mailer for RecordingMailer {
    fn send_password_reset(&self, to: &str, token: &str) -> Result<(), DomainError> {
        self.messages
            .lock()
            .expect("the mail log is not poisoned")
            .push((to.to_owned(), token.to_owned()));
        Ok(())
    }

    fn send_email_verification(&self, to: &str, token: &str) -> Result<(), DomainError> {
        self.messages
            .lock()
            .expect("the mail log is not poisoned")
            .push((to.to_owned(), token.to_owned()));
        Ok(())
    }

    fn send_two_factor_code(&self, to: &str, code: &str) -> Result<(), DomainError> {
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

/// Services over fakes, plus the pieces a test needs to assert against.
pub struct Harness {
    /// The state every router is built over.
    pub state: AppState,
    /// The accounts, so a test can assert what the API stored.
    pub users: Arc<InMemoryUserRepository>,
    /// The roles.
    pub roles: Arc<InMemoryRoleRepository>,
    /// The device sessions.
    pub sessions: Arc<InMemorySessionRepository>,
    /// The nodes.
    pub nodes: Arc<InMemoryNodeRepository>,
    /// The servers.
    pub servers: Arc<InMemoryServerRepository>,
    /// The jobs the services enqueued.
    pub jobs: Arc<FakeJobQueue>,
    /// The node the fake gateway answers for, once a test registers one.
    pub gateway: Arc<FakeNodeGateway>,
    /// The session store, shared with the middleware.
    pub store: MemoryStore,
    /// The clock every service reads.
    pub clock: Arc<dyn Clock>,
    /// The fixed clock behind [`Harness::clock`], for tests that advance time.
    pub fixed_clock: Arc<FixedClock>,
    /// The mailer's log.
    pub mail: Arc<RecordingMailer>,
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
    #[must_use]
    pub fn new(known_node: leaf_kernel::id::NodeId) -> Self {
        let users = Arc::new(InMemoryUserRepository::default());
        let roles = Arc::new(InMemoryRoleRepository::default());
        let sessions = Arc::new(InMemorySessionRepository::default());
        let nodes = Arc::new(InMemoryNodeRepository::default());
        let servers = Arc::new(InMemoryServerRepository::default());
        let jobs = Arc::new(FakeJobQueue::default());
        let gateway = Arc::new(FakeNodeGateway::answering_for(known_node));
        let fixed_clock = Arc::new(FixedClock::new(NOW.parse().expect("a valid instant")));
        let clock: Arc<dyn Clock> = fixed_clock.clone();
        let mail = Arc::new(RecordingMailer::default());
        let email_changes: Arc<dyn EmailChangeLog> = Arc::new(InMemoryEmailChangeLog::default());
        let tokens = Arc::new(InMemoryTokenRepository::default());
        let captcha: Arc<dyn CaptchaVerifier> = Arc::new(app_auth::NoCaptcha);

        let auth = Arc::new(AuthService::new(AuthPorts {
            users: users.clone(),
            tokens,
            sessions: sessions.clone(),
            email_changes,
            hasher: Arc::new(PlainHasher),
            totp: Arc::new(CountingTotp),
            secrets: Arc::new(CountingSecrets),
            mailer: mail.clone(),
            captcha,
            clock: Arc::clone(&clock),
        }));
        let access = Arc::new(AccessService::new(roles.clone(), users.clone()));
        let session_service = Arc::new(app_auth::SessionService::new(
            sessions.clone(),
            Arc::clone(&clock),
            leaf_kernel::policy::SessionPolicy::default(),
        ));
        let node_service = Arc::new(NodeService::new(
            nodes.clone(),
            servers.clone(),
            gateway.clone(),
            Arc::clone(&clock),
        ));
        let server_service = Arc::new(ServerService::new(
            servers.clone(),
            nodes.clone(),
            jobs.clone(),
            gateway.clone(),
        ));
        let organization_repo =
            Arc::new(domain_organizations::fakes::InMemoryOrganizationRepository::default());
        let organizations = Arc::new(OrganizationService::new(
            organization_repo.clone(),
            users.clone(),
            Arc::clone(&clock),
            Arc::new(HarnessResources),
            Arc::new(app_organizations::InMemoryActiveOrganizationStore::default()),
        ));
        let settings = Arc::new(SettingsService::new(Arc::new(
            domain_settings::fakes::InMemorySettingsRepository::default(),
        )));
        let sso = Arc::new(test_sso(
            users.clone(),
            organization_repo.clone(),
            Arc::clone(&clock),
        ));

        let api_keys = Arc::new(app_api_keys::ApiKeyService::new(
            Arc::new(domain_api_keys::fakes::InMemoryApiKeyRepository::default()),
            users.clone(),
            roles.clone(),
            organization_repo,
            Arc::clone(&clock),
            Arc::new(app_api_keys::Sha256SecretHasher),
        ));

        Self {
            state: AppState {
                auth,
                session_service,
                nodes: node_service,
                servers: server_service,
                access,
                organizations,
                settings,
                sso,
                stats_interval: std::time::Duration::from_millis(1),
                two_factor_requirement: leaf_kernel::policy::TwoFactorRequirement::None,
                api_keys: Some(api_keys),
                clock: clock.clone(),
            },
            users,
            roles,
            sessions,
            nodes,
            servers,
            jobs,
            gateway,
            store: MemoryStore::default(),
            clock,
            fixed_clock,
            mail,
        }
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
}
