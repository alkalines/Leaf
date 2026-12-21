//! Shared fakes and fixtures for the panel SFTP session tests.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};

use app_sftp::{
    SftpAccessResolver, SftpAccount, SftpAuthenticator, SftpIdentity, SftpSessionService,
};
use app_tunnel::{
    OpenRateLimit, TunnelConfig, TunnelSessionManager, TunnelStream, TunnelTransport,
    TunnelTransportRequest,
};
use async_trait::async_trait;
use domain_access::{PermissionSet, ServerAccess, ServerPermission, ServerPermissionSet};
use domain_nodes::fakes::InMemoryNodeRepository;
use domain_nodes::{Node, NodeGrantSigner, NodeRepository, NodeStatus};
use domain_servers::fakes::InMemoryServerRepository;
use domain_servers::{Server, ServerKind, ServerOwner, ServerRepository, ServerSpec};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::fakes::FixedClock;
use leaf_kernel::grants::GrantClaims;
use leaf_kernel::id::{NodeId, ServerId, UserId};

pub(crate) const PANEL_ORIGIN: &str = "https://panel.example.com";
pub(crate) const GRANT_TTL_SECONDS: i64 = 60;
pub(crate) const PROVIDER_ID: &str = "leaf-sftp-1";

#[derive(Default)]
pub(crate) struct RecordingSigner {
    signed: Mutex<Vec<GrantClaims>>,
}

impl RecordingSigner {
    pub(crate) fn claims(&self) -> Vec<GrantClaims> {
        self.signed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[async_trait]
impl NodeGrantSigner for RecordingSigner {
    async fn sign_grant(&self, claims: &GrantClaims) -> Result<String, DomainError> {
        self.signed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(claims.clone());
        Ok(format!("token:{}", claims.id()))
    }
}

/// A transport that never opens a stream: direct SFTP sessions do not use one.
#[derive(Default)]
pub(crate) struct NoTunnelTransport;

#[async_trait]
impl TunnelTransport for NoTunnelTransport {
    async fn open(
        &self,
        _request: TunnelTransportRequest,
    ) -> Result<Arc<dyn TunnelStream>, DomainError> {
        Err(DomainError::unavailable(
            "direct SFTP sessions open no tunnel stream",
        ))
    }
}

/// Resolves the panel account names that exist, keyed by `leaf-<user-uuid>`.
#[derive(Default)]
pub(crate) struct FakeAuthenticator {
    accounts: Mutex<BTreeMap<String, UserId>>,
}

impl FakeAuthenticator {
    pub(crate) fn add(&self, user_id: UserId) {
        self.accounts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(SftpAccount::for_user(user_id).as_str().to_owned(), user_id);
    }
}

#[async_trait]
impl SftpAuthenticator for FakeAuthenticator {
    async fn authenticate(&self, account: &SftpAccount) -> Result<SftpIdentity, DomainError> {
        self.accounts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(account.as_str())
            .copied()
            .map(SftpIdentity::new)
            .ok_or(DomainError::Forbidden)
    }
}

#[derive(Default)]
pub(crate) struct FakeAccessResolver {
    entries: Mutex<BTreeMap<(UserId, ServerId), ServerAccess>>,
}

impl FakeAccessResolver {
    pub(crate) fn grant(&self, user_id: UserId, server_id: ServerId, access: ServerAccess) {
        self.entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert((user_id, server_id), access);
    }
}

#[async_trait]
impl SftpAccessResolver for FakeAccessResolver {
    async fn access_for(
        &self,
        user_id: UserId,
        server: &Server,
    ) -> Result<ServerAccess, DomainError> {
        self.entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&(user_id, server.id()))
            .cloned()
            .ok_or_else(|| DomainError::not_found("server"))
    }
}

pub(crate) struct Fixture {
    pub(crate) clock: FixedClock,
    pub(crate) signer: Arc<RecordingSigner>,
    pub(crate) servers: Arc<InMemoryServerRepository>,
    pub(crate) nodes: Arc<InMemoryNodeRepository>,
    pub(crate) authenticator: Arc<FakeAuthenticator>,
    pub(crate) access: Arc<FakeAccessResolver>,
    pub(crate) tunnel: Arc<TunnelSessionManager>,
    pub(crate) service: SftpSessionService,
}

impl Fixture {
    pub(crate) fn new() -> Self {
        let at = "2026-12-21T10:00:00Z".parse().expect("a valid timestamp");
        let clock = FixedClock::new(at);
        let clock_port: Arc<dyn Clock> = Arc::new(clock.clone());
        let signer = Arc::new(RecordingSigner::default());
        let transport = Arc::new(NoTunnelTransport);
        let tunnel_config = TunnelConfig::new(
            [PANEL_ORIGIN.to_owned()],
            GRANT_TTL_SECONDS,
            3_600,
            600,
            OpenRateLimit::new(100, 60).expect("a valid rate limit"),
        )
        .expect("a valid tunnel config")
        .with_origin_required(false);
        let tunnel = Arc::new(
            TunnelSessionManager::new(
                transport as Arc<dyn TunnelTransport>,
                Arc::clone(&signer) as Arc<dyn NodeGrantSigner>,
                Arc::clone(&clock_port),
                tunnel_config,
            )
            .expect("the test tunnel manager builds"),
        );
        let servers = Arc::new(InMemoryServerRepository::default());
        let nodes = Arc::new(InMemoryNodeRepository::default());
        let authenticator = Arc::new(FakeAuthenticator::default());
        let access = Arc::new(FakeAccessResolver::default());
        let service = SftpSessionService::new(
            Arc::clone(&authenticator) as Arc<dyn SftpAuthenticator>,
            Arc::clone(&servers) as Arc<dyn ServerRepository>,
            Arc::clone(&access) as Arc<dyn SftpAccessResolver>,
            Arc::clone(&nodes) as Arc<dyn NodeRepository>,
            Arc::clone(&tunnel),
        );
        Self {
            clock,
            signer,
            servers,
            nodes,
            authenticator,
            access,
            tunnel,
            service,
        }
    }

    pub(crate) fn now(&self) -> jiff::Timestamp {
        self.clock.now()
    }

    pub(crate) fn advance(&self, seconds: i64) {
        self.clock.advance(seconds);
    }
}

pub(crate) fn node_on(hostname: &str) -> Node {
    Node::new(
        NodeId::new(),
        "node-1".to_owned(),
        hostname.to_owned(),
        7171,
        "rack-a".to_owned(),
        NodeStatus::Online,
    )
    .expect("a valid node")
}

pub(crate) fn server_on(node_id: NodeId, owner: UserId, provider_id: &str) -> Server {
    let mut server = Server::new(
        ServerId::new(),
        ServerOwner::User(owner),
        node_id,
        "sftp-1".to_owned(),
        ServerKind::Vm,
        ServerSpec::builder()
            .cores(2)
            .memory_mb(2048)
            .disk_gb(20)
            .image("images:ubuntu/26.04")
            .build()
            .expect("a valid spec"),
    )
    .expect("a valid server");
    server.set_provider_id(Some(provider_id.to_owned()));
    server
}

pub(crate) fn unprovisioned_server(node_id: NodeId, owner: UserId) -> Server {
    let mut server = server_on(node_id, owner, PROVIDER_ID);
    server.set_provider_id(None);
    server
}

pub(crate) fn owner_access(user_id: UserId, server: &Server) -> ServerAccess {
    let (owner_id, owner_organization) = match server.owner() {
        ServerOwner::User(owner) => (Some(owner), None),
        ServerOwner::Organization(organization) => (None, Some(organization)),
    };
    ServerAccess::new(
        user_id,
        PermissionSet::empty(),
        None,
        owner_id,
        server.node_id(),
        None,
    )
    .with_organization_owner(owner_organization, BTreeSet::new())
}

pub(crate) fn subuser_access(
    user_id: UserId,
    owner: UserId,
    node_id: NodeId,
    permissions: &[ServerPermission],
) -> ServerAccess {
    ServerAccess::new(
        user_id,
        PermissionSet::empty(),
        None,
        Some(owner),
        node_id,
        Some(ServerPermissionSet::new(permissions.iter().copied())),
    )
}

pub(crate) fn stranger_access(user_id: UserId, owner: UserId, node_id: NodeId) -> ServerAccess {
    ServerAccess::new(
        user_id,
        PermissionSet::empty(),
        None,
        Some(owner),
        node_id,
        None,
    )
}
