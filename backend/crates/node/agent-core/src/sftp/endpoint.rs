//! The node's SFTP endpoint: verify the panel-issued capability, consult the
//! panel for the login and permission, serve the instance's files through the
//! filesystem port, and record one audit record per closed session.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use jiff::Timestamp;
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::grants::GrantInstance;
use leaf_kernel::id::{ServerId, UserId};
use node_protocol::session_auth::SessionValidatePayload;
use node_protocol::tunnel::{TunnelInstanceRef, TunnelKind};
use tokio::sync::watch;
use uuid::Uuid;

use super::audit::{SftpAuditRecord, SftpSessionCloseReason, SftpSessionId};
use super::filesystem::{SftpFilesystem, SftpFilesystems};
use super::login::{SftpLoginAttempt, SftpPanelValidator};
use crate::files::{FileEntry, RootPath};
use crate::grants::NodeGrantAuthority;

/// The capability action a direct SFTP session requires.
pub const SFTP_ACTION: &str = "tunnel.sftp";

struct ActiveSession {
    capability_id: String,
    instance: GrantInstance,
    user_id: UserId,
    server_id: ServerId,
    filesystem: Arc<dyn SftpFilesystem>,
    opened_at: Timestamp,
    bytes_in: u64,
    bytes_out: u64,
    closed: watch::Sender<Option<SftpSessionCloseReason>>,
}

/// The node's capability-authenticated SFTP endpoint.
///
/// A client connects with a panel-issued single-use capability as its SFTP
/// password. The endpoint verifies the capability with the panel's public
/// grant key only, consumes the single-use id, asks the panel to validate the
/// login and permission over the authenticated node channel, and only then
/// opens the instance's filesystem. The panel can revoke active sessions with
/// [`revoke_capability`](Self::revoke_capability) or
/// [`revoke_instance`](Self::revoke_instance).
pub struct SftpEndpoint {
    authority: Arc<NodeGrantAuthority>,
    panel: Arc<dyn SftpPanelValidator>,
    filesystems: Arc<dyn SftpFilesystems>,
    clock: Arc<dyn Clock>,
    sessions: Mutex<BTreeMap<SftpSessionId, ActiveSession>>,
    audit: Mutex<Vec<SftpAuditRecord>>,
}

impl SftpEndpoint {
    /// Build the endpoint over its grant authority, panel consult port,
    /// instance filesystems, and clock.
    #[must_use]
    pub fn new(
        authority: Arc<NodeGrantAuthority>,
        panel: Arc<dyn SftpPanelValidator>,
        filesystems: Arc<dyn SftpFilesystems>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            authority,
            panel,
            filesystems,
            clock,
            sessions: Mutex::new(BTreeMap::new()),
            audit: Mutex::new(Vec::new()),
        }
    }

    /// Authenticate one SFTP login and open its session.
    ///
    /// The capability is verified and consumed before the panel is consulted,
    /// and the panel is consulted before any instance filesystem is opened, so
    /// a missing, expired, replayed, foreign, or denied login touches no files.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the capability is malformed,
    /// expired, replayed, bound to another node, action, or instance, or when
    /// the panel refuses the login; [`DomainError::Unavailable`] when the panel
    /// cannot answer or returns no identity; and [`DomainError::NotFound`] when
    /// the node hosts no filesystem for the bound instance.
    pub async fn connect(
        self: &Arc<Self>,
        attempt: &SftpLoginAttempt,
    ) -> Result<SftpSession, DomainError> {
        let now = self.clock.now();
        let token = attempt.secret();

        // Read the instance binding from the verified capability, then verify
        // the bindings and consume the single-use id.
        let claims = self.authority.claims_of(token)?;
        if claims.action() != SFTP_ACTION {
            return Err(DomainError::Forbidden);
        }
        let instance = claims.instance().cloned().ok_or(DomainError::Forbidden)?;
        let claims = self.authority.authorize_operation(
            token,
            SFTP_ACTION,
            Some(instance.clone()),
            claims.resource(),
            claims.max_size(),
            now,
        )?;
        let capability_id = claims.id().to_string();

        let session_id = SftpSessionId::new();
        let request =
            validation_request(&session_id, &capability_id, &instance, attempt.username())?;
        let result = self.panel.validate(request).await?;
        if !result.allowed() {
            return Err(DomainError::Forbidden);
        }
        let user_id = require_id(result.user_id(), "user")?;
        let server_id = require_id(result.server_id(), "server")?;

        let filesystem = self.filesystems.open(&instance).await?;
        let (closed, closed_rx) = watch::channel(None);
        let active = ActiveSession {
            capability_id: capability_id.clone(),
            instance,
            user_id,
            server_id,
            filesystem,
            opened_at: now,
            bytes_in: 0,
            bytes_out: 0,
            closed,
        };
        self.sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(session_id.clone(), active);
        Ok(SftpSession::new(
            Arc::clone(self),
            session_id,
            capability_id,
            closed_rx,
        ))
    }

    /// Close every active session opened by `capability_id`.
    #[must_use]
    pub fn revoke_capability(&self, capability_id: &str) -> Vec<SftpSessionId> {
        self.revoke_where(|active| active.capability_id == capability_id)
    }

    /// Close every active session bound to `instance`.
    #[must_use]
    pub fn revoke_instance(&self, instance: &GrantInstance) -> Vec<SftpSessionId> {
        self.revoke_where(|active| active.instance == *instance)
    }

    /// The active session identifiers, in order.
    #[must_use]
    pub fn active_sessions(&self) -> Vec<SftpSessionId> {
        self.sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .keys()
            .cloned()
            .collect()
    }

    /// Every audit record recorded so far, oldest first.
    #[must_use]
    pub fn audit_records(&self) -> Vec<SftpAuditRecord> {
        self.audit
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub(crate) fn filesystem_for(
        &self,
        session_id: &SftpSessionId,
    ) -> Result<Arc<dyn SftpFilesystem>, DomainError> {
        self.sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(session_id)
            .map(|active| Arc::clone(&active.filesystem))
            .ok_or(DomainError::Forbidden)
    }

    pub(crate) fn ensure_active(&self, session_id: &SftpSessionId) -> Result<(), DomainError> {
        let sessions = self.sessions.lock().unwrap_or_else(PoisonError::into_inner);
        if sessions.contains_key(session_id) {
            Ok(())
        } else {
            Err(DomainError::Forbidden)
        }
    }

    pub(crate) fn record_bytes(&self, session_id: &SftpSessionId, bytes_in: u64, bytes_out: u64) {
        if let Some(active) = self
            .sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_mut(session_id)
        {
            active.bytes_in = active.bytes_in.saturating_add(bytes_in);
            active.bytes_out = active.bytes_out.saturating_add(bytes_out);
        }
    }

    pub(crate) fn close_session(
        &self,
        session_id: &SftpSessionId,
        reason: SftpSessionCloseReason,
    ) -> Result<(), DomainError> {
        let active = self
            .sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(session_id)
            .ok_or_else(|| DomainError::not_found("sftp session"))?;
        let closed_at = self.clock.now();
        self.finish(active, session_id.clone(), reason, closed_at);
        Ok(())
    }

    pub(crate) fn close_from_drop(&self, session_id: &SftpSessionId) {
        let active = self
            .sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(session_id);
        if let Some(active) = active {
            let closed_at = self.clock.now();
            self.finish(
                active,
                session_id.clone(),
                SftpSessionCloseReason::ClosedByClient,
                closed_at,
            );
        }
    }

    fn revoke_where<F>(&self, matches: F) -> Vec<SftpSessionId>
    where
        F: Fn(&ActiveSession) -> bool,
    {
        let mut removed = Vec::new();
        {
            let mut sessions = self.sessions.lock().unwrap_or_else(PoisonError::into_inner);
            let ids: Vec<SftpSessionId> = sessions
                .iter()
                .filter(|(_, active)| matches(active))
                .map(|(id, _)| id.clone())
                .collect();
            for id in ids {
                if let Some(active) = sessions.remove(&id) {
                    removed.push((id, active));
                }
            }
        }
        let closed_at = self.clock.now();
        let mut closed = Vec::with_capacity(removed.len());
        for (id, active) in removed {
            self.finish(
                active,
                id.clone(),
                SftpSessionCloseReason::Revoked,
                closed_at,
            );
            closed.push(id);
        }
        closed
    }

    fn finish(
        &self,
        active: ActiveSession,
        session_id: SftpSessionId,
        reason: SftpSessionCloseReason,
        closed_at: Timestamp,
    ) {
        let ActiveSession {
            capability_id,
            instance: _,
            user_id,
            server_id,
            filesystem: _,
            opened_at,
            bytes_in,
            bytes_out,
            closed,
        } = active;
        let _ = closed.send(Some(reason));
        let record = SftpAuditRecord::new(
            session_id,
            capability_id,
            user_id,
            server_id,
            self.authority.node_id().to_owned(),
            opened_at,
            closed_at,
            bytes_in,
            bytes_out,
            reason,
        );
        self.audit
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(record);
    }
}

/// One live SFTP session bound to an instance filesystem.
///
/// Dropping the handle closes the session and records its audit record, so a
/// disconnected client releases its attachment without an explicit close.
pub struct SftpSession {
    endpoint: Arc<SftpEndpoint>,
    session_id: SftpSessionId,
    capability_id: String,
    closed: watch::Receiver<Option<SftpSessionCloseReason>>,
}

impl SftpSession {
    pub(crate) fn new(
        endpoint: Arc<SftpEndpoint>,
        session_id: SftpSessionId,
        capability_id: String,
        closed: watch::Receiver<Option<SftpSessionCloseReason>>,
    ) -> Self {
        Self {
            endpoint,
            session_id,
            capability_id,
            closed,
        }
    }

    /// The node-chosen session identifier.
    #[must_use]
    pub fn id(&self) -> &SftpSessionId {
        &self.session_id
    }

    /// The capability id the session was opened with.
    #[must_use]
    pub fn capability_id(&self) -> &str {
        &self.capability_id
    }

    /// A receiver that resolves when the session closes, carrying the reason.
    ///
    /// The SSH/SFTP adapter watches this to close the client connection when
    /// the panel revokes the session.
    #[must_use]
    pub fn closed(&self) -> watch::Receiver<Option<SftpSessionCloseReason>> {
        self.closed.clone()
    }

    /// List one directory of the instance filesystem.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the session is closed,
    /// [`DomainError::Validation`] for a path outside the instance root, and
    /// the filesystem's failure otherwise.
    pub async fn list(&self, path: &str) -> Result<Vec<FileEntry>, DomainError> {
        let root = parse_path(path)?;
        let filesystem = self.endpoint.filesystem_for(&self.session_id)?;
        let entries = filesystem.list(&root).await?;
        self.endpoint.ensure_active(&self.session_id)?;
        Ok(entries)
    }

    /// Read one file's bytes from the instance filesystem.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the session is closed,
    /// [`DomainError::Validation`] for a path outside the instance root, and
    /// the filesystem's failure otherwise.
    pub async fn read(&self, path: &str) -> Result<Vec<u8>, DomainError> {
        let root = parse_path(path)?;
        let filesystem = self.endpoint.filesystem_for(&self.session_id)?;
        let data = filesystem.read(&root).await?;
        self.endpoint.ensure_active(&self.session_id)?;
        let len = u64::try_from(data.len()).unwrap_or(u64::MAX);
        self.endpoint.record_bytes(&self.session_id, 0, len);
        Ok(data)
    }

    /// Write one file's bytes to the instance filesystem.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the session is closed,
    /// [`DomainError::Validation`] for a path outside the instance root, and
    /// the filesystem's failure otherwise.
    pub async fn write(&self, path: &str, data: &[u8]) -> Result<(), DomainError> {
        let root = parse_path(path)?;
        let filesystem = self.endpoint.filesystem_for(&self.session_id)?;
        filesystem.write(&root, data).await?;
        let len = u64::try_from(data.len()).unwrap_or(u64::MAX);
        self.endpoint.record_bytes(&self.session_id, len, 0);
        self.endpoint.ensure_active(&self.session_id)
    }

    /// Create one directory in the instance filesystem.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the session is closed,
    /// [`DomainError::Validation`] for a path outside the instance root, and
    /// the filesystem's failure otherwise.
    pub async fn create_directory(&self, path: &str) -> Result<(), DomainError> {
        let root = parse_path(path)?;
        let filesystem = self.endpoint.filesystem_for(&self.session_id)?;
        filesystem.create_directory(&root).await?;
        self.endpoint.ensure_active(&self.session_id)
    }

    /// Remove one file or empty directory from the instance filesystem.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the session is closed,
    /// [`DomainError::Validation`] for a path outside the instance root, and
    /// the filesystem's failure otherwise.
    pub async fn remove(&self, path: &str) -> Result<(), DomainError> {
        let root = parse_path(path)?;
        let filesystem = self.endpoint.filesystem_for(&self.session_id)?;
        filesystem.remove(&root).await?;
        self.endpoint.ensure_active(&self.session_id)
    }

    /// Rename or move one entry in the instance filesystem.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the session is closed,
    /// [`DomainError::Validation`] for a path outside the instance root, and
    /// the filesystem's failure otherwise.
    pub async fn rename(&self, from: &str, to: &str) -> Result<(), DomainError> {
        let source = parse_path(from)?;
        let destination = parse_path(to)?;
        let filesystem = self.endpoint.filesystem_for(&self.session_id)?;
        filesystem.rename(&source, &destination).await?;
        self.endpoint.ensure_active(&self.session_id)
    }

    /// Close the session and record its audit record.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the session was already closed by
    /// a revocation.
    pub fn close(self) -> Result<(), DomainError> {
        self.endpoint
            .close_session(&self.session_id, SftpSessionCloseReason::ClosedByClient)
    }
}

impl Drop for SftpSession {
    fn drop(&mut self) {
        self.endpoint.close_from_drop(&self.session_id);
    }
}

impl std::fmt::Debug for SftpSession {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SftpSession")
            .field("session_id", &self.session_id)
            .field("capability_id", &self.capability_id)
            .finish_non_exhaustive()
    }
}

fn parse_path(path: &str) -> Result<RootPath, DomainError> {
    RootPath::parse(path).map_err(|error| DomainError::validation("path", error.to_string()))
}

fn require_id<T>(value: Option<&str>, what: &str) -> Result<T, DomainError>
where
    T: std::str::FromStr,
{
    let text = value.ok_or_else(|| {
        DomainError::unavailable(format!("the panel returned no {what} for the SFTP session"))
    })?;
    text.parse::<T>()
        .map_err(|_| DomainError::unavailable(format!("the panel returned a malformed {what} id")))
}

fn validation_request(
    session_id: &SftpSessionId,
    capability_id: &str,
    instance: &GrantInstance,
    username: &str,
) -> Result<SessionValidatePayload, DomainError> {
    let instance_ref = TunnelInstanceRef::new(instance.kind(), instance.id())
        .map_err(|error| DomainError::unavailable(error.to_string()))?;
    SessionValidatePayload::new(
        Uuid::now_v7().to_string(),
        session_id.as_str(),
        capability_id,
        TunnelKind::Sftp,
        Some(instance_ref),
    )
    .and_then(|payload| payload.with_action(SFTP_ACTION))
    .and_then(|payload| payload.with_username(username))
    .map_err(|error| DomainError::unavailable(error.to_string()))
}
