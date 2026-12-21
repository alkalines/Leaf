//! Direct VNC and SFTP session authorization, panel consultation, limits,
//! revocation, and audit records.
//!
//! Traffic-heavy VNC and SFTP sessions connect directly to a node with a
//! panel-issued capability. The node verifies the capability with public
//! material only, asks the panel to confirm the session over the authenticated
//! node channel, enforces session lifetime, idle, and byte limits, and records
//! an audit event when the session closes. A panel revocation cancels matching
//! active sessions immediately.

use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::grants::GrantInstance;
use node_protocol::session_auth::{
    SessionRevokedPayload, SessionValidatePayload, SessionValidateResultPayload,
};
use node_protocol::tunnel::{TunnelInstanceRef, TunnelKind};
use node_protocol::{ControlKind, ControlMessage};
use tokio::sync::{broadcast, mpsc, oneshot, watch};

use crate::grants::NodeGrantAuthority;

/// Default total lifetime of one direct session.
pub const DEFAULT_DIRECT_SESSION_SECONDS: i64 = 3_600;
/// Default idle time before a direct session closes.
pub const DEFAULT_DIRECT_IDLE_SECONDS: i64 = 60;
/// Default cumulative byte cap for one direct session.
pub const DEFAULT_DIRECT_MAX_BYTES: u64 = 1024 * 1024 * 1024;
/// Default number of concurrent direct sessions on one node.
pub const DEFAULT_DIRECT_MAX_SESSIONS: usize = 16;
/// How long the node waits for the panel's validation answer.
const VALIDATION_TIMEOUT: Duration = Duration::from_secs(30);

/// Consults the panel about one direct session.
#[async_trait]
pub trait SessionConsultant: Send + Sync {
    /// Ask the panel whether the session is allowed to continue.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when no panel session-control
    /// channel is attached or the answer does not arrive.
    async fn validate(
        &self,
        request: SessionValidatePayload,
    ) -> Result<SessionValidateResultPayload, DomainError>;
}

/// The node-side hub that carries `SessionValidate` requests over an active
/// panel envelope and fans out `SessionRevoked` notifications.
pub struct SessionControlHub {
    sender: Mutex<Option<mpsc::Sender<ControlMessage>>>,
    pending: Mutex<HashMap<String, oneshot::Sender<SessionValidateResultPayload>>>,
    revoked: broadcast::Sender<SessionRevokedPayload>,
}

impl Default for SessionControlHub {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionControlHub {
    /// Build an unattached hub.
    #[must_use]
    pub fn new() -> Self {
        let (revoked, _) = broadcast::channel(16);
        Self {
            sender: Mutex::new(None),
            pending: Mutex::new(HashMap::new()),
            revoked,
        }
    }

    /// Attach the outgoing control channel of an envelope connection.
    pub fn attach(&self, sender: mpsc::Sender<ControlMessage>) {
        *self.sender.lock().unwrap_or_else(PoisonError::into_inner) = Some(sender);
    }

    /// Forget the attached control channel.
    pub fn detach(&self) {
        *self.sender.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// Whether a panel control channel is currently attached.
    #[must_use]
    pub fn is_attached(&self) -> bool {
        self.sender
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    /// Complete a pending validation request with the panel's answer.
    pub fn complete(&self, result: SessionValidateResultPayload) -> bool {
        let sender = self
            .pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(result.request_id());
        sender.is_some_and(|sender| sender.send(result).is_ok())
    }

    /// Publish a panel revocation to every subscribed direct-session endpoint.
    pub fn publish_revocation(&self, payload: SessionRevokedPayload) {
        let _ = self.revoked.send(payload);
    }

    /// Subscribe to panel revocations.
    #[must_use]
    pub fn subscribe_revocations(&self) -> broadcast::Receiver<SessionRevokedPayload> {
        self.revoked.subscribe()
    }
}

#[async_trait]
impl SessionConsultant for SessionControlHub {
    async fn validate(
        &self,
        request: SessionValidatePayload,
    ) -> Result<SessionValidateResultPayload, DomainError> {
        let request_id = request.request_id().to_owned();
        let (tx, rx) = oneshot::channel();
        self.pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(request_id.clone(), tx);
        let sender = self
            .sender
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let Some(sender) = sender else {
            self.pending
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&request_id);
            return Err(DomainError::unavailable(
                "no panel session-control channel is attached",
            ));
        };
        let message = ControlMessage::from_payload(ControlKind::SessionValidate, &request)
            .map_err(|error| DomainError::unavailable(error.to_string()))?;
        if sender.send(message).await.is_err() {
            self.pending
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&request_id);
            return Err(DomainError::unavailable(
                "the panel session-control channel is closed",
            ));
        }
        match tokio::time::timeout(VALIDATION_TIMEOUT, rx).await {
            Ok(Ok(result)) => Ok(result),
            Ok(Err(_)) => Err(DomainError::unavailable(
                "the panel closed before answering session validation",
            )),
            Err(_) => {
                self.pending
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .remove(&request_id);
                Err(DomainError::unavailable(
                    "the panel session validation timed out",
                ))
            }
        }
    }
}

/// The limits a direct VNC or SFTP session enforces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DirectSessionLimits {
    max_session_seconds: i64,
    idle_timeout_seconds: i64,
    max_bytes: u64,
    max_sessions: usize,
}

impl Default for DirectSessionLimits {
    fn default() -> Self {
        Self {
            max_session_seconds: DEFAULT_DIRECT_SESSION_SECONDS,
            idle_timeout_seconds: DEFAULT_DIRECT_IDLE_SECONDS,
            max_bytes: DEFAULT_DIRECT_MAX_BYTES,
            max_sessions: DEFAULT_DIRECT_MAX_SESSIONS,
        }
    }
}

impl DirectSessionLimits {
    /// Build limits with positive lifetimes, byte cap, and session count.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when any value is not positive.
    pub fn new(
        max_session_seconds: i64,
        idle_timeout_seconds: i64,
        max_bytes: u64,
        max_sessions: usize,
    ) -> Result<Self, DomainError> {
        if max_session_seconds <= 0 {
            return Err(DomainError::validation(
                "max_session_seconds",
                "must be positive",
            ));
        }
        if idle_timeout_seconds <= 0 {
            return Err(DomainError::validation(
                "idle_timeout_seconds",
                "must be positive",
            ));
        }
        if max_bytes == 0 {
            return Err(DomainError::validation("max_bytes", "must be positive"));
        }
        if max_sessions == 0 {
            return Err(DomainError::validation("max_sessions", "must be positive"));
        }
        Ok(Self {
            max_session_seconds,
            idle_timeout_seconds,
            max_bytes,
            max_sessions,
        })
    }

    /// The total lifetime of one session, in seconds.
    #[must_use]
    pub fn max_session_seconds(self) -> i64 {
        self.max_session_seconds
    }

    /// The idle timeout of one session, in seconds.
    #[must_use]
    pub fn idle_timeout_seconds(self) -> i64 {
        self.idle_timeout_seconds
    }

    /// The cumulative byte cap of one session.
    #[must_use]
    pub fn max_bytes(self) -> u64 {
        self.max_bytes
    }

    /// The number of concurrent direct sessions allowed.
    #[must_use]
    pub fn max_sessions(self) -> usize {
        self.max_sessions
    }
}

/// Why a direct session closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectSessionCloseReason {
    /// The local attachment ended normally.
    Completed,
    /// The client disconnected.
    ClientClosed,
    /// The panel revoked the capability or instance.
    Revoked,
    /// The user's permissions changed.
    PermissionChanged,
    /// The node's credentials rotated.
    CredentialRotated,
    /// The session went idle.
    IdleTimeout,
    /// The session outlived its absolute lifetime.
    AbsoluteTimeout,
    /// The session exceeded its byte or concurrency limit.
    LimitExceeded,
    /// The session was refused before relaying.
    Refused,
}

impl DirectSessionCloseReason {
    /// The stable `snake_case` name recorded in the audit event.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::ClientClosed => "client_closed",
            Self::Revoked => "revoked",
            Self::PermissionChanged => "permission_changed",
            Self::CredentialRotated => "credential_rotated",
            Self::IdleTimeout => "idle_timeout",
            Self::AbsoluteTimeout => "absolute_timeout",
            Self::LimitExceeded => "limit_exceeded",
            Self::Refused => "refused",
        }
    }

    /// Map a panel revocation reason onto a close reason.
    #[must_use]
    pub fn from_panel_reason(reason: &str) -> Self {
        match reason {
            "permission_changed" => Self::PermissionChanged,
            "credential_rotated" => Self::CredentialRotated,
            _ => Self::Revoked,
        }
    }
}

/// The audit record written when one direct session closes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectSessionAuditEvent {
    session_id: String,
    capability_id: String,
    kind: TunnelKind,
    instance: GrantInstance,
    opened_at: Timestamp,
    closed_at: Timestamp,
    reason: DirectSessionCloseReason,
    bytes_in: u64,
    bytes_out: u64,
}

impl DirectSessionAuditEvent {
    /// The node-chosen session identifier.
    #[must_use]
    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// The capability id that authorized the session.
    #[must_use]
    pub fn capability_id(&self) -> &str {
        &self.capability_id
    }

    /// The direct session kind.
    #[must_use]
    pub fn kind(&self) -> TunnelKind {
        self.kind
    }

    /// The instance the session attached to.
    #[must_use]
    pub fn instance(&self) -> &GrantInstance {
        &self.instance
    }

    /// When the session opened.
    #[must_use]
    pub fn opened_at(&self) -> Timestamp {
        self.opened_at
    }

    /// When the session closed.
    #[must_use]
    pub fn closed_at(&self) -> Timestamp {
        self.closed_at
    }

    /// Why the session closed.
    #[must_use]
    pub fn reason(&self) -> DirectSessionCloseReason {
        self.reason
    }

    /// Bytes the client sent to the node.
    #[must_use]
    pub fn bytes_in(&self) -> u64 {
        self.bytes_in
    }

    /// Bytes the node sent to the client.
    #[must_use]
    pub fn bytes_out(&self) -> u64 {
        self.bytes_out
    }
}

struct ActiveDirectSession {
    session_id: String,
    capability_id: String,
    kind: TunnelKind,
    instance: GrantInstance,
    opened_at: Timestamp,
    expires_at: Timestamp,
    last_activity_second: AtomicI64,
    bytes_in: AtomicU64,
    bytes_out: AtomicU64,
    cancel: watch::Sender<bool>,
}

/// Enforces direct-session capabilities, panel validation, limits, revocation,
/// and audit records for one node.
pub struct DirectSessionGate {
    authority: Arc<NodeGrantAuthority>,
    consultant: Arc<dyn SessionConsultant>,
    clock: Arc<dyn Clock>,
    limits: DirectSessionLimits,
    sessions: Mutex<HashMap<String, Arc<ActiveDirectSession>>>,
    audit: Mutex<Vec<DirectSessionAuditEvent>>,
}

impl DirectSessionGate {
    /// Build the gate over its grant authority, panel consultant, clock, and
    /// limits.
    #[must_use]
    pub fn new(
        authority: Arc<NodeGrantAuthority>,
        consultant: Arc<dyn SessionConsultant>,
        clock: Arc<dyn Clock>,
        limits: DirectSessionLimits,
    ) -> Self {
        Self {
            authority,
            consultant,
            clock,
            limits,
            sessions: Mutex::new(HashMap::new()),
            audit: Mutex::new(Vec::new()),
        }
    }

    /// Verify a direct-session capability, ask the panel, enforce the
    /// concurrency limit, and register the active session.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for an invalid, expired, replayed, or
    /// panel-refused capability, [`DomainError::TooManyRequests`] when the
    /// session limit is reached, and the consultant's failure.
    pub async fn open(
        self: &Arc<Self>,
        kind: TunnelKind,
        capability_token: &str,
        session_id: Option<String>,
        username: Option<String>,
    ) -> Result<DirectSessionPermit, DomainError> {
        let now = self.clock.now();
        let claims = self.authority.claims_of(capability_token)?;
        let action = kind.action();
        let instance = claims.instance().cloned().ok_or(DomainError::Forbidden)?;
        let resource = claims.resource().map(str::to_owned);
        let size = claims.max_size();
        let claims = self.authority.authorize_operation(
            capability_token,
            action,
            Some(instance.clone()),
            resource.as_deref(),
            size,
            now,
        )?;
        let capability_id = claims.id().to_string();
        let session_id = session_id.unwrap_or_else(|| capability_id.clone());
        {
            let sessions = self.sessions.lock().unwrap_or_else(PoisonError::into_inner);
            if sessions.len() >= self.limits.max_sessions() {
                return Err(DomainError::TooManyRequests(
                    "the node direct session limit is reached".to_owned(),
                ));
            }
            if sessions.contains_key(&session_id) {
                return Err(DomainError::conflict("the session id is already open"));
            }
        }
        let instance_ref = TunnelInstanceRef::new(instance.kind(), instance.id())
            .map_err(|error| DomainError::validation("instance", error.to_string()))?;
        let request_id = format!("validate-{session_id}");
        let mut request = SessionValidatePayload::new(
            request_id,
            session_id.clone(),
            capability_id.clone(),
            kind,
            Some(instance_ref),
        )
        .map_err(|error| DomainError::validation("session_validate", error.to_string()))?
        .with_action(action)
        .map_err(|error| DomainError::validation("session_validate", error.to_string()))?;
        if let Some(username) = username {
            request = request
                .with_username(username)
                .map_err(|error| DomainError::validation("session_validate", error.to_string()))?;
        }
        let result = self.consultant.validate(request).await?;
        if !result.allowed() {
            return Err(DomainError::Forbidden);
        }
        let (cancel, cancel_rx) = watch::channel(false);
        let expires_at = Timestamp::from_second(
            now.as_second() + self.limits.max_session_seconds(),
        )
        .map_err(|error| DomainError::validation("max_session_seconds", error.to_string()))?;
        let active = Arc::new(ActiveDirectSession {
            session_id: session_id.clone(),
            capability_id,
            kind,
            instance,
            opened_at: now,
            expires_at,
            last_activity_second: AtomicI64::new(now.as_second()),
            bytes_in: AtomicU64::new(0),
            bytes_out: AtomicU64::new(0),
            cancel,
        });
        self.sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(session_id.clone(), Arc::clone(&active));
        Ok(DirectSessionPermit {
            gate: Arc::clone(self),
            session_id,
            instance: active.instance.clone(),
            cancel_rx,
            closed: false,
        })
    }

    /// Record bytes relayed and refresh the session's idle timer.
    pub fn record_bytes(&self, session_id: &str, bytes_in: u64, bytes_out: u64) {
        if let Some(session) = self.session(session_id) {
            session.bytes_in.fetch_add(bytes_in, Ordering::Relaxed);
            session.bytes_out.fetch_add(bytes_out, Ordering::Relaxed);
            session
                .last_activity_second
                .store(self.clock.now().as_second(), Ordering::Relaxed);
        }
    }

    /// Check whether the session exceeded a lifetime, idle, or byte limit.
    #[must_use]
    pub fn check_limits(&self, session_id: &str) -> Option<DirectSessionCloseReason> {
        let session = self.session(session_id)?;
        let now = self.clock.now().as_second();
        if now >= session.expires_at.as_second() {
            return Some(DirectSessionCloseReason::AbsoluteTimeout);
        }
        if now - session.last_activity_second.load(Ordering::Relaxed)
            >= self.limits.idle_timeout_seconds()
        {
            return Some(DirectSessionCloseReason::IdleTimeout);
        }
        let total = session
            .bytes_in
            .load(Ordering::Relaxed)
            .saturating_add(session.bytes_out.load(Ordering::Relaxed));
        if total > self.limits.max_bytes() {
            return Some(DirectSessionCloseReason::LimitExceeded);
        }
        None
    }

    /// Close one active session and record its audit event.
    pub fn finish(&self, session_id: &str, reason: DirectSessionCloseReason) {
        let removed = self
            .sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(session_id);
        if let Some(session) = removed {
            self.record_audit(&session, reason);
        }
    }

    /// Cancel every active session opened by `capability_id`.
    pub fn revoke_capability(
        &self,
        capability_id: &str,
        reason: DirectSessionCloseReason,
    ) -> usize {
        self.revoke_where(|session| session.capability_id == capability_id, reason)
    }

    /// Cancel every active session bound to `instance`.
    pub fn revoke_instance(
        &self,
        instance: &GrantInstance,
        reason: DirectSessionCloseReason,
    ) -> usize {
        self.revoke_where(|session| &session.instance == instance, reason)
    }

    /// Dispatch one panel revocation payload.
    pub fn revoke_payload(&self, payload: &SessionRevokedPayload) -> usize {
        let reason = DirectSessionCloseReason::from_panel_reason(payload.reason());
        let mut revoked = 0;
        if let Some(capability_id) = payload.capability_id() {
            revoked += self.revoke_capability(capability_id, reason);
        }
        if let Some(instance) = payload.instance() {
            let instance = GrantInstance::new(instance.kind(), instance.id()).ok();
            if let Some(instance) = instance {
                revoked += self.revoke_instance(&instance, reason);
            }
        }
        revoked
    }

    /// Every audit event recorded so far.
    #[must_use]
    pub fn audit_events(&self) -> Vec<DirectSessionAuditEvent> {
        self.audit
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// How many direct sessions are active.
    #[must_use]
    pub fn active_sessions(&self) -> usize {
        self.sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    fn session(&self, session_id: &str) -> Option<Arc<ActiveDirectSession>> {
        self.sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(session_id)
            .cloned()
    }

    fn revoke_where(
        &self,
        matches: impl Fn(&ActiveDirectSession) -> bool,
        reason: DirectSessionCloseReason,
    ) -> usize {
        let mut removed = Vec::new();
        {
            let mut sessions = self.sessions.lock().unwrap_or_else(PoisonError::into_inner);
            let ids: Vec<String> = sessions
                .iter()
                .filter(|(_, session)| matches(session))
                .map(|(id, _)| id.clone())
                .collect();
            for id in ids {
                if let Some(session) = sessions.remove(&id) {
                    removed.push(session);
                }
            }
        }
        let count = removed.len();
        for session in removed {
            let _ = session.cancel.send(true);
            self.record_audit(&session, reason);
        }
        count
    }

    fn record_audit(&self, session: &ActiveDirectSession, reason: DirectSessionCloseReason) {
        let event = DirectSessionAuditEvent {
            session_id: session.session_id.clone(),
            capability_id: session.capability_id.clone(),
            kind: session.kind,
            instance: session.instance.clone(),
            opened_at: session.opened_at,
            closed_at: self.clock.now(),
            reason,
            bytes_in: session.bytes_in.load(Ordering::Relaxed),
            bytes_out: session.bytes_out.load(Ordering::Relaxed),
        };
        self.audit
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(event);
    }
}

/// A live direct session lease.
///
/// Dropping the permit records a client close, so a disconnected client always
/// releases its slot and writes its audit event.
pub struct DirectSessionPermit {
    gate: Arc<DirectSessionGate>,
    session_id: String,
    instance: GrantInstance,
    cancel_rx: watch::Receiver<bool>,
    closed: bool,
}

impl std::fmt::Debug for DirectSessionPermit {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DirectSessionPermit")
            .field("session_id", &self.session_id)
            .field("closed", &self.closed)
            .finish_non_exhaustive()
    }
}

impl DirectSessionPermit {
    /// The instance the session is bound to.
    #[must_use]
    pub fn instance(&self) -> &GrantInstance {
        &self.instance
    }

    /// The node-chosen session identifier.
    #[must_use]
    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// Record bytes relayed in both directions.
    pub fn record_bytes(&self, bytes_in: u64, bytes_out: u64) {
        self.gate
            .record_bytes(&self.session_id, bytes_in, bytes_out);
    }

    /// Whether the panel revoked the session.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        *self.cancel_rx.borrow()
    }

    /// A cloneable receiver that fires when the panel revokes the session.
    #[must_use]
    pub fn cancellation(&self) -> watch::Receiver<bool> {
        self.cancel_rx.clone()
    }

    /// Wait until the panel revokes the session.
    pub async fn cancelled(&mut self) {
        if *self.cancel_rx.borrow() {
            return;
        }
        let _ = self.cancel_rx.changed().await;
    }

    /// Check whether the session exceeded a lifetime, idle, or byte limit.
    #[must_use]
    pub fn check_limits(&self) -> Option<DirectSessionCloseReason> {
        self.gate.check_limits(&self.session_id)
    }

    /// Close the session with `reason` and record its audit event.
    pub fn close(mut self, reason: DirectSessionCloseReason) {
        self.closed = true;
        self.gate.finish(&self.session_id, reason);
    }
}

impl Drop for DirectSessionPermit {
    fn drop(&mut self) {
        if !self.closed {
            self.gate
                .finish(&self.session_id, DirectSessionCloseReason::ClientClosed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;
    use leaf_kernel::fakes::FixedClock;
    use leaf_kernel::grants::{GrantClaims, GrantPublicKey};

    fn authority() -> (Arc<NodeGrantAuthority>, SigningKey) {
        let key = SigningKey::from_bytes(&[7; 32]);
        let public = GrantPublicKey::from_bytes(key.verifying_key().to_bytes());
        let authority =
            Arc::new(NodeGrantAuthority::for_node(public, "node-1").expect("valid authority"));
        (authority, key)
    }

    fn capability(key: &SigningKey, kind: TunnelKind, now: i64) -> String {
        GrantClaims::new("leaf-node", "node-1", kind.action(), now - 5, now + 300)
            .expect("valid claims")
            .with_instance(GrantInstance::new("vm", "leaf-1").expect("valid instance"))
            .with_resource("en-us")
            .expect("valid resource")
            .single_use()
            .sign(key)
            .expect("signs")
    }

    struct RecordingConsultant {
        allowed: bool,
        calls: Mutex<Vec<SessionValidatePayload>>,
    }

    #[async_trait]
    impl SessionConsultant for RecordingConsultant {
        async fn validate(
            &self,
            request: SessionValidatePayload,
        ) -> Result<SessionValidateResultPayload, DomainError> {
            let request_id = request.request_id().to_owned();
            self.calls
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(request);
            SessionValidateResultPayload::new(
                request_id,
                self.allowed,
                (!self.allowed).then_some("permission changed"),
            )
            .map_err(|error| DomainError::validation("session", error.to_string()))
        }
    }

    fn gate(
        allowed: bool,
        limits: DirectSessionLimits,
    ) -> (
        Arc<DirectSessionGate>,
        Arc<RecordingConsultant>,
        SigningKey,
        FixedClock,
    ) {
        let at = "2026-12-21T10:00:00Z".parse().expect("valid timestamp");
        let clock = FixedClock::new(at);
        let (authority, key) = authority();
        let consultant = Arc::new(RecordingConsultant {
            allowed,
            calls: Mutex::new(Vec::new()),
        });
        let gate = Arc::new(DirectSessionGate::new(
            authority,
            Arc::clone(&consultant) as Arc<dyn SessionConsultant>,
            Arc::new(clock.clone()),
            limits,
        ));
        (gate, consultant, key, clock)
    }

    #[tokio::test]
    async fn a_valid_capability_is_consulted_and_audited_on_close() {
        let (gate, consultant, key, clock) = gate(true, DirectSessionLimits::default());
        let now = clock.now().as_second();
        let token = capability(&key, TunnelKind::Vnc, now);
        let permit = gate
            .open(TunnelKind::Vnc, &token, None, None)
            .await
            .expect("the panel allows the session");
        let calls = consultant
            .calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].action(), Some("tunnel.vnc"));
        drop(calls);
        permit.record_bytes(10, 20);
        permit.close(DirectSessionCloseReason::Completed);

        let audit = gate.audit_events();
        assert_eq!(audit.len(), 1);
        assert_eq!(audit[0].kind(), TunnelKind::Vnc);
        assert_eq!(audit[0].reason(), DirectSessionCloseReason::Completed);
        assert_eq!(audit[0].bytes_in(), 10);
        assert_eq!(audit[0].bytes_out(), 20);
        assert_eq!(audit[0].instance().id(), "leaf-1");
        assert_ne!(audit[0].capability_id(), "");
        assert_eq!(gate.active_sessions(), 0);
    }

    #[tokio::test]
    async fn a_replayed_expired_or_refused_capability_is_refused() {
        let (gate_one, consultant, key, clock) = gate(false, DirectSessionLimits::default());
        let now = clock.now().as_second();
        let token = capability(&key, TunnelKind::Vnc, now);
        let error = gate_one
            .open(TunnelKind::Vnc, &token, None, None)
            .await
            .expect_err("the panel refuses the login");
        assert_eq!(error, DomainError::Forbidden);
        assert_eq!(consultant.calls.lock().expect("calls").len(), 1);
        assert_eq!(gate_one.active_sessions(), 0);

        let (gate, _consultant, key, clock) = gate(true, DirectSessionLimits::default());
        let now = clock.now().as_second();
        let token = capability(&key, TunnelKind::Vnc, now);
        gate.open(TunnelKind::Vnc, &token, None, None)
            .await
            .expect("first use");
        let replay = gate
            .open(TunnelKind::Vnc, &token, None, None)
            .await
            .expect_err("a single-use capability cannot be replayed");
        assert_eq!(replay, DomainError::Forbidden);
        let expired = capability(&key, TunnelKind::Vnc, now - 1000);
        let error = gate
            .open(TunnelKind::Vnc, &expired, None, None)
            .await
            .expect_err("an expired capability is refused");
        assert_eq!(error, DomainError::Forbidden);
    }

    #[tokio::test]
    async fn revocation_closes_the_matching_active_session() {
        let (gate, _consultant, key, clock) = gate(true, DirectSessionLimits::default());
        let now = clock.now().as_second();
        let token = capability(&key, TunnelKind::Vnc, now);
        let mut permit = gate
            .open(TunnelKind::Vnc, &token, None, None)
            .await
            .expect("opens");
        let session_id = permit.session_id().to_owned();
        let payload = SessionRevokedPayload::new(
            Some(&session_id),
            None,
            Some(TunnelKind::Vnc),
            "permission_changed",
        )
        .expect("valid revocation");
        let count = gate.revoke_payload(&payload);
        assert_eq!(count, 1);
        assert!(permit.is_cancelled());
        tokio::time::timeout(Duration::from_secs(1), permit.cancelled())
            .await
            .expect("the cancellation wakes the session");
        assert_eq!(gate.active_sessions(), 0);
        let audit = gate.audit_events();
        assert_eq!(audit.len(), 1);
        assert_eq!(
            audit[0].reason(),
            DirectSessionCloseReason::PermissionChanged
        );
    }

    #[tokio::test]
    async fn idle_absolute_and_byte_limits_close_the_session() {
        let limits = DirectSessionLimits::new(10, 5, 15, 2).expect("valid limits");
        let (gate, _consultant, key, clock) = gate(true, limits);
        let now = clock.now().as_second();
        let token = capability(&key, TunnelKind::Vnc, now);
        let permit = gate
            .open(TunnelKind::Vnc, &token, None, None)
            .await
            .expect("opens");
        assert_eq!(permit.check_limits(), None);
        permit.record_bytes(10, 10);
        assert_eq!(
            permit.check_limits(),
            Some(DirectSessionCloseReason::LimitExceeded)
        );
        clock.advance(6);
        assert_eq!(
            permit.check_limits(),
            Some(DirectSessionCloseReason::IdleTimeout)
        );
        clock.advance(5);
        assert_eq!(
            permit.check_limits(),
            Some(DirectSessionCloseReason::AbsoluteTimeout)
        );
    }

    #[tokio::test]
    async fn the_session_limit_refuses_extra_sessions() {
        let limits = DirectSessionLimits::new(60, 30, 1024, 1).expect("valid limits");
        let (gate, _consultant, key, clock) = gate(true, limits);
        let now = clock.now().as_second();
        let first = capability(&key, TunnelKind::Vnc, now);
        let _permit = gate
            .open(TunnelKind::Vnc, &first, None, None)
            .await
            .expect("first opens");
        let second_claims =
            GrantClaims::new("leaf-node", "node-1", "tunnel.vnc", now - 5, now + 300)
                .expect("valid claims")
                .with_instance(GrantInstance::new("vm", "leaf-2").expect("valid instance"))
                .single_use();
        let second = second_claims.sign(&key).expect("signs");
        let error = gate
            .open(TunnelKind::Vnc, &second, None, None)
            .await
            .expect_err("the session limit refuses another session");
        assert!(matches!(error, DomainError::TooManyRequests(_)), "{error}");
    }

    #[tokio::test]
    async fn the_hub_correlates_validation_requests_and_publishes_revocations() {
        let hub = Arc::new(SessionControlHub::new());
        let (tx, mut rx) = mpsc::channel(4);
        hub.attach(tx);
        let task_hub = Arc::clone(&hub);
        let task = tokio::spawn(async move {
            let message = rx.recv().await.expect("a validation request");
            assert_eq!(message.kind(), ControlKind::SessionValidate);
            let payload = message
                .payload_as::<SessionValidatePayload>()
                .expect("typed payload");
            let result = SessionValidateResultPayload::new(payload.request_id(), true, None)
                .expect("valid result");
            assert!(task_hub.complete(result));
        });
        let request = SessionValidatePayload::new(
            "req-1",
            "session-1",
            "capability-1",
            TunnelKind::Vnc,
            None,
        )
        .expect("valid request");
        let result = hub.validate(request).await.expect("the panel answers");
        assert!(result.allowed());
        task.await.expect("task completes");

        let mut revocations = hub.subscribe_revocations();
        let payload = SessionRevokedPayload::new(Some("capability-1"), None, None, "revoked")
            .expect("valid revocation");
        hub.publish_revocation(payload.clone());
        assert_eq!(revocations.recv().await.expect("revocation"), payload);
    }

    #[tokio::test]
    async fn the_hub_refuses_validation_without_an_attached_channel() {
        let hub = SessionControlHub::new();
        let request = SessionValidatePayload::new(
            "req-1",
            "session-1",
            "capability-1",
            TunnelKind::Vnc,
            None,
        )
        .expect("valid request");
        let error = hub.validate(request).await.expect_err("no channel");
        assert!(matches!(error, DomainError::Unavailable(_)), "{error}");
    }
}
