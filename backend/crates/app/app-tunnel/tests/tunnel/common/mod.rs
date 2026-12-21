//! Shared fakes and fixtures for the panel tunnel-session tests.
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use app_tunnel::{
    OpenRateLimit, Origin, TunnelAction, TunnelActor, TunnelConfig, TunnelFrame, TunnelKind,
    TunnelOpenRequest, TunnelSessionHandle, TunnelSessionManager, TunnelStream, TunnelTransport,
    TunnelTransportRequest,
};
use async_trait::async_trait;
use domain_access::{
    Permission, PermissionSet, Role, ServerAccess, ServerPermission, ServerPermissionSet,
};
use domain_nodes::{NodeGrantSigner, NodePqPublicKey};
use domain_servers::{Server, ServerKind, ServerOwner, ServerSpec};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::fakes::FixedClock;
use leaf_kernel::grants::GrantClaims;
use leaf_kernel::id::{NodeId, RoleId, ServerId, UserId};

pub(crate) const PANEL_ORIGIN: &str = "https://panel.example.com";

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

    pub(crate) fn sign_count(&self) -> usize {
        self.signed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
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

pub(crate) struct FakeStream {
    sent: Mutex<Vec<TunnelFrame>>,
    incoming: Mutex<tokio::sync::mpsc::UnboundedReceiver<TunnelFrame>>,
    sender: tokio::sync::mpsc::UnboundedSender<TunnelFrame>,
    closed: AtomicBool,
    cancelled: AtomicBool,
    close_calls: AtomicU32,
    cancel_calls: AtomicU32,
    notify: tokio::sync::Notify,
}

impl Default for FakeStream {
    fn default() -> Self {
        let (sender, incoming) = tokio::sync::mpsc::unbounded_channel();
        Self {
            sent: Mutex::default(),
            incoming: Mutex::new(incoming),
            sender,
            closed: AtomicBool::default(),
            cancelled: AtomicBool::default(),
            close_calls: AtomicU32::default(),
            cancel_calls: AtomicU32::default(),
            notify: tokio::sync::Notify::new(),
        }
    }
}

impl FakeStream {
    pub(crate) fn push_incoming(&self, frame: TunnelFrame) {
        let _ = self.sender.send(frame);
        self.notify.notify_waiters();
    }

    pub(crate) fn sent(&self) -> Vec<TunnelFrame> {
        self.sent
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub(crate) fn close_calls(&self) -> u32 {
        self.close_calls.load(Ordering::SeqCst)
    }

    pub(crate) fn cancel_calls(&self) -> u32 {
        self.cancel_calls.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl TunnelStream for FakeStream {
    async fn send_frame(&self, frame: TunnelFrame) -> Result<(), DomainError> {
        self.sent
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(frame);
        Ok(())
    }

    async fn recv(&self) -> Result<Option<TunnelFrame>, DomainError> {
        loop {
            let notified = self.notify.notified();
            {
                let mut incoming = self.incoming.lock().unwrap_or_else(PoisonError::into_inner);
                if let Ok(frame) = incoming.try_recv() {
                    return Ok(Some(frame));
                }
                if self.closed.load(Ordering::SeqCst) || self.cancelled.load(Ordering::SeqCst) {
                    return Ok(None);
                }
            }
            notified.await;
        }
    }

    async fn close(&self) -> Result<(), DomainError> {
        self.closed.store(true, Ordering::SeqCst);
        self.close_calls.fetch_add(1, Ordering::SeqCst);
        self.notify.notify_waiters();
        Ok(())
    }

    fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.cancel_calls.fetch_add(1, Ordering::SeqCst);
        self.notify.notify_waiters();
    }
}

#[derive(Default)]
pub(crate) struct FakeTransport {
    opened: Mutex<Vec<TunnelTransportRequest>>,
    streams: Mutex<Vec<Arc<FakeStream>>>,
    fail_next: AtomicBool,
}

impl FakeTransport {
    pub(crate) fn fail_next_open(&self) {
        self.fail_next.store(true, Ordering::SeqCst);
    }

    pub(crate) fn opened(&self) -> Vec<TunnelTransportRequest> {
        self.opened
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub(crate) fn open_count(&self) -> usize {
        self.opened
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    pub(crate) fn stream(&self, index: usize) -> Arc<FakeStream> {
        self.streams
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(index)
            .cloned()
            .expect("the fake stream was opened")
    }
}

#[async_trait]
impl TunnelTransport for FakeTransport {
    async fn open(
        &self,
        request: TunnelTransportRequest,
    ) -> Result<Arc<dyn TunnelStream>, DomainError> {
        if self.fail_next.swap(false, Ordering::SeqCst) {
            return Err(DomainError::unavailable("the fake tunnel transport"));
        }
        self.opened
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(request);
        let stream = Arc::new(FakeStream::default());
        self.streams
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Arc::clone(&stream));
        Ok(stream)
    }
}

pub(crate) struct Fixture {
    pub(crate) clock: FixedClock,
    pub(crate) signer: Arc<RecordingSigner>,
    pub(crate) transport: Arc<FakeTransport>,
    pub(crate) manager: Arc<TunnelSessionManager>,
}

impl Fixture {
    pub(crate) fn new() -> Self {
        Self::with_config(default_config())
    }

    pub(crate) fn with_config(config: TunnelConfig) -> Self {
        let at = "2026-12-21T10:00:00Z".parse().expect("a valid timestamp");
        let clock = FixedClock::new(at);
        let clock_port: Arc<dyn Clock> = Arc::new(clock.clone());
        let signer = Arc::new(RecordingSigner::default());
        let transport = Arc::new(FakeTransport::default());
        let manager = TunnelSessionManager::new(
            Arc::clone(&transport) as Arc<dyn TunnelTransport>,
            Arc::clone(&signer) as Arc<dyn NodeGrantSigner>,
            clock_port,
            config,
        )
        .expect("the test tunnel manager builds");
        Self {
            clock,
            signer,
            transport,
            manager: Arc::new(manager),
        }
    }

    pub(crate) fn advance(&self, seconds: i64) {
        self.clock.advance(seconds);
    }

    pub(crate) fn now(&self) -> jiff::Timestamp {
        self.clock.now()
    }

    pub(crate) async fn open(
        &self,
        actor: TunnelActor,
        server: &Server,
        kind: TunnelKind,
        action: TunnelAction,
    ) -> Result<TunnelSessionHandle, DomainError> {
        self.manager
            .open(request(actor, server, kind, action))
            .await
    }
}

pub(crate) fn default_config() -> TunnelConfig {
    TunnelConfig::new(
        [PANEL_ORIGIN.to_owned()],
        60,
        3600,
        600,
        OpenRateLimit::new(100, 60).expect("a valid rate limit"),
    )
    .expect("a valid tunnel config")
}

pub(crate) fn origin() -> Origin {
    Origin::new(PANEL_ORIGIN).expect("a valid origin")
}

pub(crate) fn public_key() -> NodePqPublicKey {
    NodePqPublicKey::from_bytes(vec![0xAB; 32]).expect("a valid public key")
}

pub(crate) fn request(
    actor: TunnelActor,
    server: &Server,
    kind: TunnelKind,
    action: TunnelAction,
) -> TunnelOpenRequest {
    TunnelOpenRequest::new(actor, server.clone(), kind, action, public_key())
        .with_origin(Some(origin()))
}

pub(crate) fn server_on(node_id: NodeId, owner: UserId, provider_id: &str) -> Server {
    server_of_kind(node_id, owner, ServerKind::Vm, provider_id)
}

pub(crate) fn server_of_kind(
    node_id: NodeId,
    owner: UserId,
    kind: ServerKind,
    provider_id: &str,
) -> Server {
    let mut server = Server::new(
        ServerId::new(),
        ServerOwner::User(owner),
        node_id,
        "web-1".to_owned(),
        kind,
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
    Server::new(
        ServerId::new(),
        ServerOwner::User(owner),
        node_id,
        "web-1".to_owned(),
        ServerKind::Vm,
        ServerSpec::builder()
            .cores(2)
            .memory_mb(2048)
            .disk_gb(20)
            .image("images:ubuntu/26.04")
            .build()
            .expect("a valid spec"),
    )
    .expect("a valid server")
}

pub(crate) fn owner_actor(owner: UserId, node_id: NodeId) -> TunnelActor {
    let access = ServerAccess::new(
        owner,
        PermissionSet::empty(),
        None,
        Some(owner),
        node_id,
        None,
    );
    TunnelActor::new(owner, access)
}

pub(crate) fn subuser_actor(
    user_id: UserId,
    owner: UserId,
    node_id: NodeId,
    permissions: &[ServerPermission],
) -> TunnelActor {
    let access = ServerAccess::new(
        user_id,
        PermissionSet::empty(),
        None,
        Some(owner),
        node_id,
        Some(ServerPermissionSet::new(permissions.iter().copied())),
    );
    TunnelActor::new(user_id, access)
}

pub(crate) fn admin_actor(
    user_id: UserId,
    owner: UserId,
    node_id: NodeId,
    permissions: &[Permission],
) -> TunnelActor {
    let role = Role::new(
        RoleId::new(),
        "test-admin",
        permissions.iter().copied().collect(),
        None,
    )
    .expect("a valid role");
    let access = ServerAccess::new(
        user_id,
        PermissionSet::from_roles(&[role]),
        None,
        Some(owner),
        node_id,
        None,
    );
    TunnelActor::new(user_id, access)
}

pub(crate) fn stranger_actor(user_id: UserId, owner: UserId, node_id: NodeId) -> TunnelActor {
    let access = ServerAccess::new(
        user_id,
        PermissionSet::empty(),
        None,
        Some(owner),
        node_id,
        None,
    );
    TunnelActor::new(user_id, access)
}
