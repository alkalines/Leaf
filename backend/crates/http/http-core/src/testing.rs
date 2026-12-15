//! A router harness: services over fakes, a session cookie, and request helpers.
//!
//! Every HTTP crate's tests assemble the same shape, so the shape lives here
//! once. A test builds a [`Harness`], registers the accounts it needs, and then
//! drives requests through the router with [`Harness::send`].

use std::sync::Arc;

use app_auth::{AuthService, PasswordHasher, TotpProvider};
use app_nodes::NodeService;
use app_servers::ServerService;
use domain_nodes::fakes::{FakeNodeGateway, InMemoryNodeRepository};
use domain_servers::fakes::{FakeJobQueue, InMemoryServerRepository};
use domain_users::PasswordHash;
use domain_users::fakes::InMemoryUserRepository;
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
    /// The session store, shared with the middleware.
    pub store: MemoryStore,
    /// The clock every service reads.
    pub clock: Arc<dyn Clock>,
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
        let nodes = Arc::new(InMemoryNodeRepository::default());
        let servers = Arc::new(InMemoryServerRepository::default());
        let jobs = Arc::new(FakeJobQueue::default());
        let gateway = Arc::new(FakeNodeGateway::answering_for(known_node));
        let clock: Arc<dyn Clock> =
            Arc::new(FixedClock::new(NOW.parse().expect("a valid instant")));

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
        let server_service = Arc::new(ServerService::new(
            servers.clone(),
            nodes.clone(),
            jobs.clone(),
            gateway.clone(),
        ));

        Self {
            state: AppState {
                auth,
                nodes: node_service,
                servers: server_service,
                stats_interval: std::time::Duration::from_millis(1),
            },
            users,
            nodes,
            servers,
            jobs,
            gateway,
            store: MemoryStore::default(),
            clock,
        }
    }
}
