//! The panel tunnel-session manager: authorization, origin checks, rate
//! limits, capability minting, frame delegation, revocation, limits, and
//! cleanup.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use async_trait::async_trait;
use domain_nodes::{MintedGrant, NodeGrantIssuer, NodeGrantSigner, NodePqPublicKey};
use domain_servers::Server;
use jiff::{SignedDuration, Timestamp};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::grants::GrantInstance;
use leaf_kernel::id::{NodeId, ServerId, UserId};
use tokio::sync::{Mutex as AsyncMutex, mpsc};

use crate::config::{Origin, TunnelConfig};
use crate::kind::{TunnelAction, TunnelKind};
use crate::permission::{TunnelActor, authorize};
use crate::rate_limit::OpenRateLimiter;
use crate::session::{
    TunnelAuditRecord, TunnelCloseReason, TunnelSession, TunnelSessionHandle, TunnelSessionId,
    TunnelSessionState,
};
use crate::transport::{TunnelFrame, TunnelStream, TunnelTransport, TunnelTransportRequest};

/// What a caller supplies to open one tunnel session.
#[derive(Debug, Clone)]
pub struct TunnelOpenRequest {
    actor: TunnelActor,
    server: Server,
    kind: TunnelKind,
    action: TunnelAction,
    origin: Option<Origin>,
    public_key: NodePqPublicKey,
    resource: Option<String>,
    size: Option<u64>,
}

impl TunnelOpenRequest {
    /// Build an open request for `actor` on `server`, with the node's verified
    /// static post-quantum public key.
    #[must_use]
    pub fn new(
        actor: TunnelActor,
        server: Server,
        kind: TunnelKind,
        action: TunnelAction,
        public_key: NodePqPublicKey,
    ) -> Self {
        Self {
            actor,
            server,
            kind,
            action,
            origin: None,
            public_key,
            resource: None,
            size: None,
        }
    }

    /// Attach the browser `Origin` header, when the request carried one.
    #[must_use]
    pub fn with_origin(mut self, origin: Option<Origin>) -> Self {
        self.origin = origin;
        self
    }

    /// Bind the stream to one path or object.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the resource is blank.
    pub fn with_resource(mut self, resource: impl Into<String>) -> Result<Self, DomainError> {
        let resource = resource.into();
        if resource.trim().is_empty() {
            return Err(DomainError::validation("resource", "must not be blank"));
        }
        self.resource = Some(resource);
        Ok(self)
    }

    /// Cap the stream at `size` bytes.
    #[must_use]
    pub fn with_size(mut self, size: u64) -> Self {
        self.size = Some(size);
        self
    }
}

/// What a caller supplies to mint a capability for a direct VNC or SFTP
/// session that the node serves itself.
#[derive(Debug, Clone)]
pub struct TunnelCapabilityRequest {
    actor: TunnelActor,
    server: Server,
    kind: TunnelKind,
    action: TunnelAction,
    origin: Option<Origin>,
    resource: Option<String>,
    size: Option<u64>,
}

impl TunnelCapabilityRequest {
    /// Build a capability request for `actor` on `server`.
    #[must_use]
    pub fn new(actor: TunnelActor, server: Server, kind: TunnelKind, action: TunnelAction) -> Self {
        Self {
            actor,
            server,
            kind,
            action,
            origin: None,
            resource: None,
            size: None,
        }
    }

    /// Attach the browser `Origin` header, when the request carried one.
    #[must_use]
    pub fn with_origin(mut self, origin: Option<Origin>) -> Self {
        self.origin = origin;
        self
    }

    /// Bind the capability to one path, object, or keymap.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the resource is blank.
    pub fn with_resource(mut self, resource: impl Into<String>) -> Result<Self, DomainError> {
        let resource = resource.into();
        if resource.trim().is_empty() {
            return Err(DomainError::validation("resource", "must not be blank"));
        }
        self.resource = Some(resource);
        Ok(self)
    }

    /// Cap the session at `size` bytes.
    #[must_use]
    pub fn with_size(mut self, size: u64) -> Self {
        self.size = Some(size);
        self
    }
}

/// A minted capability for a direct VNC or SFTP session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TunnelCapability {
    token: String,
    capability_id: String,
    expires_at: Timestamp,
}

impl TunnelCapability {
    /// The panel-signed token the browser or client presents to the node.
    #[must_use]
    pub fn token(&self) -> &str {
        &self.token
    }

    /// The unique capability identifier recorded in the audit trail.
    #[must_use]
    pub fn capability_id(&self) -> &str {
        &self.capability_id
    }

    /// When the capability stops being accepted.
    #[must_use]
    pub fn expires_at(&self) -> Timestamp {
        self.expires_at
    }
}

/// Notifies a node that a direct session capability was revoked.
#[async_trait]
pub trait SessionRevocationNotifier: Send + Sync {
    /// Tell `node_id` that `capability_id` is no longer valid.
    ///
    /// # Errors
    ///
    /// Returns the transport's failure when the notification cannot be sent.
    async fn revoked(
        &self,
        node_id: NodeId,
        capability_id: &str,
        instance: &GrantInstance,
        kind: TunnelKind,
        reason: &str,
    ) -> Result<(), DomainError>;
}

struct PreparedOpen {
    user_id: UserId,
    server_id: ServerId,
    node_id: NodeId,
    instance: GrantInstance,
    minted: MintedGrant,
    now: Timestamp,
}

struct DirectCapability {
    capability_id: String,
    user_id: UserId,
    server_id: ServerId,
    node_id: NodeId,
    kind: TunnelKind,
    instance: GrantInstance,
    expires_at: Timestamp,
}

enum Inbound {
    Frame(TunnelFrame),
    End,
    Error(DomainError),
}

struct ActiveSession {
    session: TunnelSession,
    last_activity: Timestamp,
    stream: Arc<dyn TunnelStream>,
    inbound: Arc<AsyncMutex<mpsc::Receiver<Inbound>>>,
    bytes_in: Arc<AtomicU64>,
    bytes_out: Arc<AtomicU64>,
}

/// Tracks active panel tunnel sessions and enforces the tunnel policy.
pub struct TunnelSessionManager {
    transport: Arc<dyn TunnelTransport>,
    issuer: NodeGrantIssuer,
    clock: Arc<dyn Clock>,
    config: TunnelConfig,
    sessions: Mutex<BTreeMap<TunnelSessionId, ActiveSession>>,
    direct: Mutex<BTreeMap<String, DirectCapability>>,
    revoker: Option<Arc<dyn SessionRevocationNotifier>>,
    rate_limiter: OpenRateLimiter,
    audit: Mutex<Vec<TunnelAuditRecord>>,
    next_stream_id: AtomicU32,
}

impl TunnelSessionManager {
    /// Build the manager over its transport, grant signer, clock, and policy.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the configured capability
    /// lifetime is not positive.
    pub fn new(
        transport: Arc<dyn TunnelTransport>,
        signer: Arc<dyn NodeGrantSigner>,
        clock: Arc<dyn Clock>,
        config: TunnelConfig,
    ) -> Result<Self, DomainError> {
        let issuer = NodeGrantIssuer::new(signer, Arc::clone(&clock), config.grant_ttl_seconds())?;
        Ok(Self {
            transport,
            issuer,
            clock,
            config,
            sessions: Mutex::new(BTreeMap::new()),
            direct: Mutex::new(BTreeMap::new()),
            revoker: None,
            rate_limiter: OpenRateLimiter::new(),
            audit: Mutex::new(Vec::new()),
            next_stream_id: AtomicU32::new(1),
        })
    }

    /// Notify nodes when direct VNC or SFTP capabilities are revoked.
    #[must_use]
    pub fn with_revocation_notifier(
        mut self,
        notifier: Arc<dyn SessionRevocationNotifier>,
    ) -> Self {
        self.revoker = Some(notifier);
        self
    }

    /// Check the origin, authorize the stream and action, apply the open rate
    /// limit, mint a single-use capability, and ask the node to open the
    /// stream.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for a missing or foreign origin or a
    /// missing permission, [`DomainError::NotFound`] when the server is
    /// invisible, [`DomainError::RateLimited`] when the open allowance is
    /// exhausted, [`DomainError::Conflict`] when the server has no instance,
    /// and the grant or transport failure when the capability cannot be minted
    /// or the node refuses the stream.
    pub async fn open(
        self: &Arc<Self>,
        request: TunnelOpenRequest,
    ) -> Result<TunnelSessionHandle, DomainError> {
        let TunnelOpenRequest {
            actor,
            server,
            kind,
            action,
            origin,
            public_key,
            resource,
            size,
        } = request;
        let prepared = self
            .prepare(
                &actor,
                &server,
                kind,
                action,
                origin.as_ref(),
                resource.as_deref(),
                size,
            )
            .await?;

        let stream_id = self.allocate_stream_id();
        let transport_request = TunnelTransportRequest::new(
            prepared.node_id,
            public_key,
            stream_id,
            kind,
            prepared.minted.token.clone(),
            prepared.instance.clone(),
            resource.clone(),
            size,
        );
        let stream = self.transport.open(transport_request).await?;

        let expires_at =
            prepared.now + SignedDuration::from_secs(self.config.absolute_timeout_seconds());
        let session = TunnelSession::new(
            TunnelSessionId::new(),
            prepared.user_id,
            prepared.server_id,
            prepared.node_id,
            kind,
            prepared.minted.claims.id().to_string(),
            prepared.now,
            expires_at,
            TunnelSessionState::Open,
        );
        let session_id = session.id();
        let (tx, rx) = mpsc::channel(self.config.max_buffered_frames());
        let bytes_in = Arc::new(AtomicU64::new(0));
        let bytes_out = Arc::new(AtomicU64::new(0));
        self.sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(
                session_id,
                ActiveSession {
                    session: session.clone(),
                    last_activity: prepared.now,
                    stream: Arc::clone(&stream),
                    inbound: Arc::new(AsyncMutex::new(rx)),
                    bytes_in: Arc::clone(&bytes_in),
                    bytes_out,
                },
            );
        tokio::spawn(pump_inbound(
            Arc::downgrade(self),
            session_id,
            stream,
            tx,
            self.config.clone(),
            bytes_in,
        ));
        Ok(TunnelSessionHandle::new(Arc::clone(self), session))
    }

    /// Authorize and mint a short-lived single-use capability for a direct
    /// VNC or SFTP session served by the node.
    ///
    /// # Errors
    ///
    /// Returns the same authorization, rate-limit, instance, and signing
    /// failures as [`open`](Self::open).
    pub async fn issue_capability(
        &self,
        request: TunnelCapabilityRequest,
    ) -> Result<TunnelCapability, DomainError> {
        let TunnelCapabilityRequest {
            actor,
            server,
            kind,
            action,
            origin,
            resource,
            size,
        } = request;
        let prepared = self
            .prepare(
                &actor,
                &server,
                kind,
                action,
                origin.as_ref(),
                resource.as_deref(),
                size,
            )
            .await?;
        let capability_id = prepared.minted.claims.id().to_string();
        let expires_at = Timestamp::from_second(prepared.minted.claims.expires_at())
            .map_err(|error| DomainError::validation("expires_at", error.to_string()))?;
        let now = prepared.now;
        {
            let mut direct = self.direct.lock().unwrap_or_else(PoisonError::into_inner);
            direct.retain(|_, capability| capability.expires_at > now);
            direct.insert(
                capability_id.clone(),
                DirectCapability {
                    capability_id: capability_id.clone(),
                    user_id: prepared.user_id,
                    server_id: prepared.server_id,
                    node_id: prepared.node_id,
                    kind,
                    instance: prepared.instance,
                    expires_at,
                },
            );
        }
        Ok(TunnelCapability {
            token: prepared.minted.token,
            capability_id,
            expires_at,
        })
    }

    /// Confirm that a direct session capability is still active, unexpired,
    /// and bound to the claimed kind and instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the capability is unknown,
    /// expired, revoked, or bound to another kind or instance.
    pub fn validate_direct_session(
        &self,
        capability_id: &str,
        kind: TunnelKind,
        instance: Option<&GrantInstance>,
    ) -> Result<(), DomainError> {
        let now = self.clock.now();
        let mut direct = self.direct.lock().unwrap_or_else(PoisonError::into_inner);
        let expired = direct
            .get(capability_id)
            .is_some_and(|capability| capability.expires_at <= now);
        if expired {
            direct.remove(capability_id);
        }
        let capability = direct.get(capability_id).ok_or(DomainError::Forbidden)?;
        if capability.kind != kind {
            return Err(DomainError::Forbidden);
        }
        if let Some(instance) = instance
            && &capability.instance != instance
        {
            return Err(DomainError::Forbidden);
        }
        Ok(())
    }

    /// Delegate one frame to the session's node stream.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the session is not active,
    /// [`DomainError::Validation`] for an oversized frame or exhausted byte
    /// cap, and the transport's failure when the frame cannot be sent.
    pub async fn send_frame(
        &self,
        session_id: TunnelSessionId,
        frame: TunnelFrame,
    ) -> Result<(), DomainError> {
        let (stream, bytes_out) = self.stream_and_out(session_id)?;
        let len = u64::try_from(frame.data().len()).unwrap_or(u64::MAX);
        if frame.data().len() > self.config.max_frame_bytes() {
            return Err(DomainError::validation(
                "frame",
                format!(
                    "{} bytes exceeds the {}-byte frame bound",
                    frame.data().len(),
                    self.config.max_frame_bytes()
                ),
            ));
        }
        if bytes_out.load(Ordering::Relaxed).saturating_add(len) > self.config.max_stream_bytes() {
            let _ = self
                .close_with_reason(session_id, TunnelCloseReason::LimitExceeded)
                .await;
            return Err(DomainError::validation(
                "stream",
                "the stream byte limit is exhausted",
            ));
        }
        let slow_timeout = Duration::from_secs(
            u64::try_from(self.config.slow_consumer_timeout_seconds()).unwrap_or(1),
        );
        match tokio::time::timeout(slow_timeout, stream.send_frame(frame)).await {
            Ok(Ok(())) => {
                bytes_out.fetch_add(len, Ordering::Relaxed);
                self.touch(session_id);
                Ok(())
            }
            Ok(Err(error)) => {
                let reason = stream
                    .close_reason()
                    .unwrap_or(TunnelCloseReason::NodeClosed);
                let _ = self.close_with_reason(session_id, reason).await;
                Err(error)
            }
            Err(_) => {
                let _ = self
                    .close_with_reason(session_id, TunnelCloseReason::SlowConsumer)
                    .await;
                Err(DomainError::unavailable("the node tunnel consumer is slow"))
            }
        }
    }

    /// Receive the next frame from the session's node stream.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the session is not active and the
    /// transport's failure when the stream cannot be read.
    pub async fn recv(
        &self,
        session_id: TunnelSessionId,
    ) -> Result<Option<TunnelFrame>, DomainError> {
        let receiver = self.inbound_for(session_id)?;
        let item = receiver.lock().await.recv().await;
        match item {
            Some(Inbound::Frame(frame)) => {
                self.touch(session_id);
                Ok(Some(frame))
            }
            Some(Inbound::End) | None => Ok(None),
            Some(Inbound::Error(error)) => Err(error),
        }
    }

    /// Close one active session, notify the node, and record the audit entry.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the session is not active and the
    /// transport's failure when the close cannot be sent.
    pub async fn close(&self, session_id: TunnelSessionId) -> Result<(), DomainError> {
        self.close_with_reason(session_id, TunnelCloseReason::ClosedByClient)
            .await
    }

    /// Close one active session with `reason`.
    async fn close_with_reason(
        &self,
        session_id: TunnelSessionId,
        reason: TunnelCloseReason,
    ) -> Result<(), DomainError> {
        let Some(active) = self.remove_session(session_id) else {
            return Err(DomainError::not_found("tunnel session"));
        };
        let result = active.stream.close().await;
        if result.is_err() {
            active.stream.cancel();
        }
        self.record_audit(&active.session, reason, &active);
        result
    }

    /// Close every active session for `server_id`.
    ///
    /// # Errors
    ///
    /// Returns the first transport close failure after closing and auditing the
    /// remaining matching sessions.
    pub async fn revoke_server(
        &self,
        server_id: ServerId,
    ) -> Result<Vec<TunnelSessionId>, DomainError> {
        let result = self
            .revoke_where(
                |session| session.server_id() == server_id,
                TunnelCloseReason::RevokedServer,
            )
            .await;
        self.revoke_direct_where(
            |capability| capability.server_id == server_id,
            TunnelCloseReason::RevokedServer,
        )
        .await?;
        result
    }

    /// Close every active session for `user_id`.
    ///
    /// # Errors
    ///
    /// Returns the first transport close failure after closing and auditing the
    /// remaining matching sessions.
    pub async fn revoke_user(&self, user_id: UserId) -> Result<Vec<TunnelSessionId>, DomainError> {
        let result = self
            .revoke_where(
                |session| session.user_id() == user_id,
                TunnelCloseReason::RevokedUser,
            )
            .await;
        self.revoke_direct_where(
            |capability| capability.user_id == user_id,
            TunnelCloseReason::RevokedUser,
        )
        .await?;
        result
    }

    /// Close every active session on `node_id`.
    ///
    /// # Errors
    ///
    /// Returns the first transport close failure after closing and auditing the
    /// remaining matching sessions.
    pub async fn revoke_node(&self, node_id: NodeId) -> Result<Vec<TunnelSessionId>, DomainError> {
        let result = self
            .revoke_where(
                |session| session.node_id() == node_id,
                TunnelCloseReason::RevokedNode,
            )
            .await;
        self.revoke_direct_where(
            |capability| capability.node_id == node_id,
            TunnelCloseReason::RevokedNode,
        )
        .await?;
        result
    }

    /// Close every active session of a user whose permissions changed.
    ///
    /// # Errors
    ///
    /// Returns the first transport close failure after closing and auditing the
    /// remaining matching sessions.
    pub async fn on_permission_changed(
        &self,
        user_id: UserId,
    ) -> Result<Vec<TunnelSessionId>, DomainError> {
        let result = self
            .revoke_where(
                |session| session.user_id() == user_id,
                TunnelCloseReason::PermissionChanged,
            )
            .await;
        self.revoke_direct_where(
            |capability| capability.user_id == user_id,
            TunnelCloseReason::PermissionChanged,
        )
        .await?;
        result
    }

    /// Close every active session on a node whose credentials rotated.
    ///
    /// # Errors
    ///
    /// Returns the first transport close failure after closing and auditing the
    /// remaining matching sessions.
    pub async fn on_credential_rotated(
        &self,
        node_id: NodeId,
    ) -> Result<Vec<TunnelSessionId>, DomainError> {
        let result = self
            .revoke_where(
                |session| session.node_id() == node_id,
                TunnelCloseReason::CredentialRotated,
            )
            .await;
        self.revoke_direct_where(
            |capability| capability.node_id == node_id,
            TunnelCloseReason::CredentialRotated,
        )
        .await?;
        result
    }

    /// Close sessions past their absolute lifetime or idle timeout.
    ///
    /// # Errors
    ///
    /// Returns the first transport close failure after closing and auditing the
    /// remaining expired sessions.
    pub async fn cleanup_expired(&self) -> Result<Vec<TunnelSessionId>, DomainError> {
        let now = self.clock.now();
        let idle_timeout = self.config.idle_timeout_seconds();
        let mut removed = Vec::new();
        {
            let mut sessions = self.sessions.lock().unwrap_or_else(PoisonError::into_inner);
            let ids: Vec<TunnelSessionId> = sessions.keys().copied().collect();
            for id in ids {
                let reason = sessions.get(&id).and_then(|active| {
                    if now >= active.session.expires_at() {
                        Some(TunnelCloseReason::Expired)
                    } else if now.as_second() - active.last_activity.as_second() >= idle_timeout {
                        Some(TunnelCloseReason::IdleTimeout)
                    } else {
                        None
                    }
                });
                if let Some(reason) = reason
                    && let Some(active) = sessions.remove(&id)
                {
                    removed.push((active, reason));
                }
            }
        }
        {
            let mut direct = self.direct.lock().unwrap_or_else(PoisonError::into_inner);
            direct.retain(|_, capability| capability.expires_at > now);
        }
        self.close_removed(removed).await
    }

    /// The active sessions, in identifier order.
    #[must_use]
    pub fn active_sessions(&self) -> Vec<TunnelSession> {
        self.sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .map(|active| active.session.clone())
            .collect()
    }

    /// One active session, when it is still open.
    #[must_use]
    pub fn session(&self, session_id: TunnelSessionId) -> Option<TunnelSession> {
        self.sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&session_id)
            .map(|active| active.session.clone())
    }

    /// Every audit record recorded so far, oldest first.
    #[must_use]
    pub fn audit_records(&self) -> Vec<TunnelAuditRecord> {
        self.audit
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Close a session when its browser handle is dropped.
    pub(crate) fn close_from_drop(&self, session_id: TunnelSessionId, reason: TunnelCloseReason) {
        if let Some(active) = self.remove_session(session_id) {
            active.stream.cancel();
            self.record_audit(&active.session, reason, &active);
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "the prepare step mirrors the open request's authorization and binding fields"
    )]
    async fn prepare(
        &self,
        actor: &TunnelActor,
        server: &Server,
        kind: TunnelKind,
        action: TunnelAction,
        origin: Option<&Origin>,
        resource: Option<&str>,
        size: Option<u64>,
    ) -> Result<PreparedOpen, DomainError> {
        self.config.check_origin(origin)?;
        authorize(actor, server, kind, action)?;

        let now = self.clock.now();
        let server_id = server.id();
        let node_id = server.node_id();
        self.rate_limiter.check_and_record(
            now,
            actor.user_id(),
            server_id,
            self.config.open_rate_limit(),
        )?;

        let provider_id = server
            .provider_id()
            .ok_or_else(|| DomainError::conflict("the server has no instance yet"))?
            .to_owned();
        let instance = GrantInstance::new(server.kind().as_str(), provider_id)?;
        let minted = self
            .issuer
            .issue(
                &node_id,
                kind.action(),
                Some(instance.clone()),
                resource,
                size,
                true,
            )
            .await?;
        Ok(PreparedOpen {
            user_id: actor.user_id(),
            server_id,
            node_id,
            instance,
            minted,
            now,
        })
    }

    fn stream_and_out(
        &self,
        session_id: TunnelSessionId,
    ) -> Result<(Arc<dyn TunnelStream>, Arc<AtomicU64>), DomainError> {
        self.sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&session_id)
            .map(|active| (Arc::clone(&active.stream), Arc::clone(&active.bytes_out)))
            .ok_or_else(|| DomainError::not_found("tunnel session"))
    }

    fn inbound_for(
        &self,
        session_id: TunnelSessionId,
    ) -> Result<Arc<AsyncMutex<mpsc::Receiver<Inbound>>>, DomainError> {
        self.sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&session_id)
            .map(|active| Arc::clone(&active.inbound))
            .ok_or_else(|| DomainError::not_found("tunnel session"))
    }

    fn touch(&self, session_id: TunnelSessionId) {
        let now = self.clock.now();
        if let Some(active) = self
            .sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_mut(&session_id)
        {
            active.last_activity = now;
        }
    }

    fn remove_session(&self, session_id: TunnelSessionId) -> Option<ActiveSession> {
        self.sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&session_id)
    }

    fn record_audit(
        &self,
        session: &TunnelSession,
        reason: TunnelCloseReason,
        active: &ActiveSession,
    ) {
        let closed_at = self.clock.now();
        let record = TunnelAuditRecord::from_session(
            session,
            closed_at,
            reason,
            active.bytes_in.load(Ordering::Relaxed),
            active.bytes_out.load(Ordering::Relaxed),
        );
        self.audit
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(record);
    }

    fn allocate_stream_id(&self) -> u32 {
        loop {
            let id = self.next_stream_id.fetch_add(1, Ordering::Relaxed);
            if id != 0 {
                return id;
            }
        }
    }

    async fn revoke_where<F>(
        &self,
        matches: F,
        reason: TunnelCloseReason,
    ) -> Result<Vec<TunnelSessionId>, DomainError>
    where
        F: Fn(&TunnelSession) -> bool,
    {
        let mut removed = Vec::new();
        {
            let mut sessions = self.sessions.lock().unwrap_or_else(PoisonError::into_inner);
            let ids: Vec<TunnelSessionId> = sessions
                .iter()
                .filter(|(_, active)| matches(&active.session))
                .map(|(id, _)| *id)
                .collect();
            for id in ids {
                if let Some(active) = sessions.remove(&id) {
                    removed.push((active, reason));
                }
            }
        }
        self.close_removed(removed).await
    }

    async fn revoke_direct_where<F>(
        &self,
        matches: F,
        reason: TunnelCloseReason,
    ) -> Result<(), DomainError>
    where
        F: Fn(&DirectCapability) -> bool,
    {
        let removed: Vec<DirectCapability> = {
            let mut direct = self.direct.lock().unwrap_or_else(PoisonError::into_inner);
            let ids: Vec<String> = direct
                .iter()
                .filter(|(_, capability)| matches(capability))
                .map(|(id, _)| id.clone())
                .collect();
            ids.into_iter()
                .filter_map(|id| direct.remove(&id))
                .collect()
        };
        let Some(notifier) = &self.revoker else {
            return Ok(());
        };
        let mut first_error = None;
        for capability in removed {
            if let Err(error) = notifier
                .revoked(
                    capability.node_id,
                    &capability.capability_id,
                    &capability.instance,
                    capability.kind,
                    reason.as_str(),
                )
                .await
            {
                first_error.get_or_insert(error);
            }
        }
        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    async fn close_removed(
        &self,
        removed: Vec<(ActiveSession, TunnelCloseReason)>,
    ) -> Result<Vec<TunnelSessionId>, DomainError> {
        let mut closed = Vec::with_capacity(removed.len());
        let mut first_error = None;
        for (active, reason) in removed {
            closed.push(active.session.id());
            if let Err(error) = active.stream.close().await {
                first_error.get_or_insert(error);
                active.stream.cancel();
            }
            self.record_audit(&active.session, reason, &active);
        }
        match first_error {
            Some(error) => Err(error),
            None => Ok(closed),
        }
    }
}

/// Drain node frames into the session's bounded inbound buffer.
///
/// Backpressure is the bounded channel: a browser that stops draining fills
/// the buffer, and after the configured timeout the stream is cancelled and
/// audited as a slow consumer instead of dropping frames.
async fn pump_inbound(
    manager: Weak<TunnelSessionManager>,
    session_id: TunnelSessionId,
    stream: Arc<dyn TunnelStream>,
    tx: mpsc::Sender<Inbound>,
    config: TunnelConfig,
    bytes_in: Arc<AtomicU64>,
) {
    let slow_timeout =
        Duration::from_secs(u64::try_from(config.slow_consumer_timeout_seconds()).unwrap_or(1));
    loop {
        match stream.recv().await {
            Ok(Some(frame)) => {
                let len = u64::try_from(frame.data().len()).unwrap_or(u64::MAX);
                if frame.data().len() > config.max_frame_bytes() {
                    let _ = tokio::time::timeout(
                        slow_timeout,
                        tx.send(Inbound::Error(DomainError::validation(
                            "frame",
                            "the node frame exceeds the configured bound",
                        ))),
                    )
                    .await;
                    close_from_pump(
                        &manager,
                        session_id,
                        TunnelCloseReason::LimitExceeded,
                        &stream,
                    )
                    .await;
                    return;
                }
                let total = bytes_in
                    .fetch_add(len, Ordering::Relaxed)
                    .saturating_add(len);
                if total > config.max_stream_bytes() {
                    let _ = tokio::time::timeout(
                        slow_timeout,
                        tx.send(Inbound::Error(DomainError::validation(
                            "stream",
                            "the stream byte limit is exhausted",
                        ))),
                    )
                    .await;
                    close_from_pump(
                        &manager,
                        session_id,
                        TunnelCloseReason::LimitExceeded,
                        &stream,
                    )
                    .await;
                    return;
                }
                if let Some(manager) = manager.upgrade() {
                    manager.touch(session_id);
                }
                match tokio::time::timeout(slow_timeout, tx.send(Inbound::Frame(frame))).await {
                    Ok(Ok(())) => {}
                    Ok(Err(_)) => {
                        close_from_pump(
                            &manager,
                            session_id,
                            TunnelCloseReason::ClosedByClient,
                            &stream,
                        )
                        .await;
                        return;
                    }
                    Err(_) => {
                        close_from_pump(
                            &manager,
                            session_id,
                            TunnelCloseReason::SlowConsumer,
                            &stream,
                        )
                        .await;
                        return;
                    }
                }
            }
            Ok(None) => {
                let reason = stream
                    .close_reason()
                    .unwrap_or(TunnelCloseReason::NodeClosed);
                let _ = tokio::time::timeout(slow_timeout, tx.send(Inbound::End)).await;
                close_from_pump(&manager, session_id, reason, &stream).await;
                return;
            }
            Err(error) => {
                let reason = stream
                    .close_reason()
                    .unwrap_or(TunnelCloseReason::NodeClosed);
                let _ = tokio::time::timeout(slow_timeout, tx.send(Inbound::Error(error))).await;
                close_from_pump(&manager, session_id, reason, &stream).await;
                return;
            }
        }
    }
}

async fn close_from_pump(
    manager: &Weak<TunnelSessionManager>,
    session_id: TunnelSessionId,
    reason: TunnelCloseReason,
    stream: &Arc<dyn TunnelStream>,
) {
    if let Some(manager) = manager.upgrade() {
        if manager.close_with_reason(session_id, reason).await.is_err() {
            stream.cancel();
        }
    } else {
        stream.cancel();
    }
}
