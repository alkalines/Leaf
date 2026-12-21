//! The shim answers the Wings remote contract captured in `ENDPOINTS.md`.
//!
//! Wings calls the shim for the server list, one server's configuration, its
//! install script, and to report what happened. The shim holds that state in
//! memory, filled from what the agent received over gRPC, and never reaches the
//! panel's database. It also answers the state reset, transfer callback, and
//! container status endpoints. Its listener binds loopback or a Unix socket
//! only, and it no longer authenticates direct SFTP logins.

mod backup;
mod bind;
mod credential;
mod routes;

use backup::BackupTracker;
pub use backup::{
    BackupError, BackupPart, BackupRecord, BackupReport, BackupStorageAccess, BackupSubscription,
    MAX_CONCURRENT_UPLOADS, MAX_PART_SIZE, MAX_PARTS, MIN_PART_SIZE, PART_URL_EXPIRY_SECONDS,
    RestoreRecord, RestoreSubscription, UploadParts,
};
pub use bind::{ShimBind, ShimBindError, ShimListener, ShimServeError, serve};
pub use credential::{CredentialError, NodeLocalCredential, PANEL_CREDENTIAL_PREFIXES};

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, PoisonError, RwLock};

use agent_core::state::InstanceState;
use agent_core::{ShimEvent, ShimEventError, ShimEventKind, ShimEventSink};
use axum::Router;
use axum::http::HeaderMap;
use jiff::Timestamp;
use leaf_kernel::clock::{Clock, SystemClock};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// How long a container status report stays authoritative, in seconds.
pub const STATUS_FRESHNESS_SECS: i64 = 30;

/// The identity Wings authenticates with.
///
/// The fork sends `Authorization: Bearer <token_id>.<token>` and repeats both in
/// the user agent; the shim accepts a validated node-local credential and
/// refuses anything else with a 4xx, which Wings does not retry. The token id
/// names the node it belongs to, and the token is distinct from panel-issued
/// credentials.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Credentials {
    token_id: String,
    token: NodeLocalCredential,
    expires_at: Option<Timestamp>,
}

impl Credentials {
    /// Build a pair that does not expire.
    ///
    /// # Errors
    ///
    /// Returns [`CredentialError`] when the token id is malformed or the token
    /// is not a valid node-local credential.
    pub fn new(
        token_id: impl Into<String>,
        token: impl Into<String>,
    ) -> Result<Self, CredentialError> {
        let credential = NodeLocalCredential::new(token)?;
        Self::node_local(token_id, credential)
    }

    /// Build a short-lived pair that stops being accepted at `expires_at`.
    ///
    /// # Errors
    ///
    /// Returns [`CredentialError`] when the token id is malformed or the token
    /// is not a valid node-local credential.
    pub fn expiring(
        token_id: impl Into<String>,
        token: impl Into<String>,
        expires_at: Timestamp,
    ) -> Result<Self, CredentialError> {
        let credential = NodeLocalCredential::new(token)?;
        Self::expiring_node_local(token_id, credential, expires_at)
    }

    /// Build a pair from an already validated node-local credential.
    ///
    /// # Errors
    ///
    /// Returns [`CredentialError`] when the token id is malformed.
    pub fn node_local(
        token_id: impl Into<String>,
        credential: NodeLocalCredential,
    ) -> Result<Self, CredentialError> {
        let token_id = validate_token_id(token_id.into())?;
        Ok(Self {
            token_id,
            token: credential,
            expires_at: None,
        })
    }

    /// Build a short-lived pair from an already validated node-local credential.
    ///
    /// # Errors
    ///
    /// Returns [`CredentialError`] when the token id is malformed.
    pub fn expiring_node_local(
        token_id: impl Into<String>,
        credential: NodeLocalCredential,
        expires_at: Timestamp,
    ) -> Result<Self, CredentialError> {
        let mut credentials = Self::node_local(token_id, credential)?;
        credentials.expires_at = Some(expires_at);
        Ok(credentials)
    }

    /// The node identity the token id names.
    #[must_use]
    pub fn token_id(&self) -> &str {
        &self.token_id
    }

    /// Whether the pair is this credential and has not expired at `now`.
    fn valid(&self, token: &str, now: Timestamp) -> bool {
        self.token.expose_secret() == token && self.expires_at.is_none_or(|at| now < at)
    }
}

fn validate_token_id(token_id: String) -> Result<String, CredentialError> {
    if token_id.is_empty()
        || token_id.len() > 256
        || token_id.chars().any(|character| {
            character.is_whitespace() || character.is_control() || character == '.'
        })
    {
        return Err(CredentialError::InvalidTokenId);
    }
    Ok(token_id)
}

/// One server as Wings needs it: an id and the two raw documents it passes to
/// the process.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ServerRecord {
    /// The server's uuid, which is the panel's server id.
    pub uuid: String,
    /// Raw JSON the process reads.
    pub settings: Value,
    /// Raw JSON the process reads.
    pub process_configuration: Value,
    /// The installation script.
    pub install: InstallScript,
    /// What the shim last heard about the server's state.
    pub state: InstanceState,
}

/// The script Wings runs to install a server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallScript {
    /// The image the installer runs in.
    pub container_image: String,
    /// The installer's entrypoint.
    pub entrypoint: String,
    /// The script itself.
    pub script: String,
}

/// What Wings reported after an install, an archive, or a transfer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Report {
    /// Whether the run succeeded.
    pub successful: bool,
    /// Whether it was a reinstall.
    pub reinstall: bool,
}

/// The daemon-facing state of a server on its node.
///
/// Wings names more states than the agent's protocol carries, so the shim keeps
/// this set and maps it to [`InstanceState`] when the agent asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ServerState {
    /// The instance is being created.
    Provisioning,
    /// The egg install script is running.
    Installing,
    /// The initial install failed.
    InstallFailed,
    /// A reinstall failed.
    ReinstallFailed,
    /// The instance's disks are being restored from a backup.
    RestoringBackup,
    /// The instance is powered on.
    Running,
    /// The instance is powered off.
    Stopped,
    /// The last operation failed.
    Error,
    /// The instance is being removed.
    Deleting,
}

impl ServerState {
    /// The name the shim and the logs use.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Provisioning => "provisioning",
            Self::Installing => "installing",
            Self::InstallFailed => "install_failed",
            Self::ReinstallFailed => "reinstall_failed",
            Self::RestoringBackup => "restoring_backup",
            Self::Running => "running",
            Self::Stopped => "stopped",
            Self::Error => "error",
            Self::Deleting => "deleting",
        }
    }

    /// The state the agent's protocol carries for this server state.
    #[must_use]
    pub fn instance_state(self) -> InstanceState {
        match self {
            Self::Running => InstanceState::Running,
            Self::Stopped => InstanceState::Stopped,
            Self::Deleting => InstanceState::Deleting,
            Self::Error | Self::InstallFailed | Self::ReinstallFailed => InstanceState::Error,
            Self::Provisioning | Self::Installing | Self::RestoringBackup => {
                InstanceState::Provisioning
            }
        }
    }

    fn from_instance(state: InstanceState) -> Self {
        match state {
            InstanceState::Provisioning => Self::Provisioning,
            InstanceState::Running => Self::Running,
            InstanceState::Stopped => Self::Stopped,
            InstanceState::Error => Self::Error,
            InstanceState::Deleting => Self::Deleting,
        }
    }
}

/// The state Wings names, as the shim names it.
pub(crate) fn state_from_wings(name: &str) -> ServerState {
    match name {
        "running" => ServerState::Running,
        "starting" => ServerState::Provisioning,
        "installing" => ServerState::Installing,
        "restoring_backup" => ServerState::RestoringBackup,
        "install_failed" => ServerState::InstallFailed,
        "reinstall_failed" => ServerState::ReinstallFailed,
        "stopping" | "offline" => ServerState::Stopped,
        "deleting" => ServerState::Deleting,
        _ => ServerState::Error,
    }
}

/// One transfer the node is part of, as the panel asked for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferRecord {
    /// The server being moved.
    pub uuid: String,
    /// The node the server is leaving.
    pub source_node: String,
    /// The node the server is moving to.
    pub target_node: String,
    /// The target allocations reserved for the move.
    pub allocations: Vec<String>,
    /// The backup identifiers listed to move with the server.
    pub backups: Vec<String>,
}

/// What happened to a transfer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferStatus {
    /// The transfer is in progress.
    Active,
    /// The new node reported success.
    Succeeded,
    /// A node reported failure, with the reason.
    Failed(String),
}

/// One server the shim answers for, with the daemon state around it.
#[derive(Debug, Clone)]
struct ServerEntry {
    record: ServerRecord,
    node: String,
    state: ServerState,
    previous: Option<ServerState>,
    suspended: bool,
    installed: bool,
    install_time: Option<Timestamp>,
    pending_restore: Option<String>,
    reported: Option<ReportedStatus>,
    allocations: Vec<String>,
}

/// The latest container status Wings reported, and when it arrived.
#[derive(Debug, Clone, Copy)]
struct ReportedStatus {
    state: ServerState,
    at: Timestamp,
}

impl ServerEntry {
    /// The state to report: a fresh container status wins over the stored one.
    fn effective_state(&self, now: Timestamp) -> ServerState {
        if let Some(reported) = self.reported
            && reported.at + jiff::SignedDuration::from_secs(STATUS_FRESHNESS_SECS) >= now
        {
            return reported.state;
        }
        self.state
    }
}

/// One transfer and its status.
#[derive(Debug, Clone)]
struct TransferEntry {
    record: TransferRecord,
    status: TransferStatus,
}

/// Which node holds one backup of a server.
#[derive(Debug, Clone)]
struct BackupHolding {
    server: String,
    node: String,
}

/// The shim's whole state: the credentials, the servers, and the daemon reports.
#[derive(Clone)]
pub struct Shim {
    node: String,
    credentials: Arc<RwLock<BTreeMap<String, Credentials>>>,
    servers: Arc<RwLock<BTreeMap<String, ServerEntry>>>,
    backups: Arc<RwLock<BTreeMap<String, BackupHolding>>>,
    backup_tracker: Arc<BackupTracker>,
    transfers: Arc<RwLock<BTreeMap<String, TransferEntry>>>,
    reports: Arc<RwLock<Vec<(String, String)>>>,
    events: Arc<dyn ShimEventSink>,
    clock: Arc<dyn Clock>,
}

struct NoopEventSink;

#[async_trait::async_trait]
impl ShimEventSink for NoopEventSink {
    async fn publish(&self, _event: ShimEvent) -> Result<(), ShimEventError> {
        Ok(())
    }
}

impl std::fmt::Debug for Shim {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Shim")
            .field("node", &self.node)
            .finish_non_exhaustive()
    }
}

impl Shim {
    /// Build a shim that answers for these credentials, whose token id names
    /// this node.
    #[must_use]
    pub fn new(credentials: Credentials) -> Self {
        let node = credentials.token_id().to_owned();
        let node_id = node.clone();
        let mut credentials_map = BTreeMap::new();
        credentials_map.insert(node.clone(), credentials);

        Self {
            node,
            credentials: Arc::new(RwLock::new(credentials_map)),
            servers: Arc::new(RwLock::new(BTreeMap::new())),
            backups: Arc::new(RwLock::new(BTreeMap::new())),
            backup_tracker: Arc::new(BackupTracker::new(node_id)),
            transfers: Arc::new(RwLock::new(BTreeMap::new())),
            reports: Arc::new(RwLock::new(Vec::new())),
            events: Arc::new(NoopEventSink),
            clock: Arc::new(SystemClock),
        }
    }

    /// Deliver shim reports to the node channel event sink.
    #[must_use]
    pub fn with_event_sink(mut self, sink: Arc<dyn ShimEventSink>) -> Self {
        self.events = sink;
        self
    }

    /// Replace this node's credential, invalidating the previous token.
    ///
    /// The caller also writes the new credential to Wings' file and restarts
    /// or reloads Wings so it stops presenting the old token.
    ///
    /// # Errors
    ///
    /// Returns [`CredentialError`] when the node id is invalid.
    pub fn rotate_credential(
        &self,
        credential: NodeLocalCredential,
    ) -> Result<(), CredentialError> {
        let credentials = Credentials::node_local(self.node.clone(), credential)?;
        self.credentials
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(self.node.clone(), credentials);
        Ok(())
    }

    /// Accept another node's credential, so the shim can answer for both ends
    /// of a transfer.
    #[must_use]
    pub fn with_node(self, credentials: Credentials) -> Self {
        self.credentials
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(credentials.token_id().to_owned(), credentials);
        self
    }

    /// Read time from `clock` instead of the system clock.
    #[must_use]
    pub fn with_clock(mut self, clock: Arc<dyn Clock>) -> Self {
        self.clock = clock;
        self
    }

    /// The node identity this shim answers for.
    #[must_use]
    pub fn node_id(&self) -> &str {
        self.backup_tracker.node_id()
    }

    /// Replace the panel storage access the backup endpoints ask for
    /// object-scoped presigned parts.
    #[must_use]
    pub fn with_backup_storage_access(self, access: Arc<dyn BackupStorageAccess>) -> Self {
        self.backup_tracker.set_storage_access(access);
        self
    }

    /// Track a backup the agent started and subscribe to its report.
    #[must_use]
    pub async fn track_backup(&self, record: BackupRecord) -> BackupSubscription {
        self.backup_tracker.track_backup(record).await
    }

    /// Stop tracking a backup after the agent finishes with it.
    pub async fn untrack_backup(&self, backup_id: &str) {
        self.backup_tracker.untrack_backup(backup_id).await;
    }

    /// Track a restore the agent started and subscribe to its report.
    #[must_use]
    pub async fn track_restore(&self, record: RestoreRecord) -> RestoreSubscription {
        self.backup_tracker.track_restore(record).await
    }

    /// Stop tracking a restore after the agent finishes with it.
    pub async fn untrack_restore(&self, backup_id: &str) {
        self.backup_tracker.untrack_restore(backup_id).await;
    }

    /// Presign the upload parts for an in-progress backup.
    ///
    /// # Errors
    ///
    /// Returns a [`BackupError`] when the backup is unknown, foreign, completed,
    /// not on S3, invalid, or the store fails.
    pub async fn backup_upload_parts(
        &self,
        backup_id: &str,
        size: u64,
    ) -> Result<UploadParts, BackupError> {
        self.backup_tracker.upload_parts(backup_id, size).await
    }

    /// Record Wings' backup completion report and forward it to the agent.
    ///
    /// # Errors
    ///
    /// Returns a [`BackupError`] when the report cannot be accepted.
    pub async fn report_backup(
        &self,
        backup_id: &str,
        report: BackupReport,
    ) -> Result<(), BackupError> {
        let successful = report.successful;
        self.backup_tracker
            .report_backup(backup_id, report.clone())
            .await?;
        let payload = serde_json::json!({
            "backup_id": backup_id,
            "successful": successful,
            "report": report,
        });
        self.emit(ShimEventKind::BackupCallback, payload)
            .await
            .map_err(|error| BackupError::Store(error.to_string()))
    }

    /// Record Wings' restore report and forward it to the agent.
    ///
    /// # Errors
    ///
    /// Returns a [`BackupError`] when the report cannot be accepted.
    pub async fn report_restore(
        &self,
        backup_id: &str,
        successful: bool,
    ) -> Result<(), BackupError> {
        self.backup_tracker
            .report_restore(backup_id, successful)
            .await?;
        let payload = serde_json::json!({
            "backup_id": backup_id,
            "successful": successful,
        });
        self.emit(ShimEventKind::RestoreCallback, payload)
            .await
            .map_err(|error| BackupError::Store(error.to_string()))
    }

    /// Add or replace a server on this shim's node, which is how the agent's
    /// data arrives.
    pub fn put(&self, record: ServerRecord) {
        let node = self.node.clone();
        self.put_on(&node, record);
    }

    /// Add or replace a server assigned to `node`.
    pub fn put_on(&self, node: &str, record: ServerRecord) {
        let uuid = record.uuid.clone();
        let suspended = record.settings.get("suspended").and_then(Value::as_bool);
        let mut servers = self.servers.write().unwrap_or_else(PoisonError::into_inner);

        if let Some(entry) = servers.get_mut(&uuid) {
            if let Some(suspended) = suspended {
                entry.suspended = suspended;
            }
            entry.record = record;
            node.clone_into(&mut entry.node);
            return;
        }

        let state = ServerState::from_instance(record.state);
        let entry = ServerEntry {
            record,
            node: node.to_owned(),
            state,
            previous: None,
            suspended: suspended.unwrap_or(false),
            installed: true,
            install_time: None,
            pending_restore: None,
            reported: None,
            allocations: Vec::new(),
        };
        servers.insert(uuid, entry);
    }

    /// Remove a server, so Wings stops seeing it.
    pub fn remove(&self, uuid: &str) {
        self.servers
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(uuid);
    }

    /// The state the shim reports for one server, as the agent names it.
    #[must_use]
    pub fn state_of(&self, uuid: &str) -> Option<InstanceState> {
        self.daemon_state_of(uuid).map(ServerState::instance_state)
    }

    /// The state the shim reports for one server.
    #[must_use]
    pub fn daemon_state_of(&self, uuid: &str) -> Option<ServerState> {
        let now = self.now();
        let servers = self.servers.read().unwrap_or_else(PoisonError::into_inner);
        servers.get(uuid).map(|entry| entry.effective_state(now))
    }

    /// The node a server currently belongs to.
    #[must_use]
    pub fn server_node(&self, uuid: &str) -> Option<String> {
        self.servers
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(uuid)
            .map(|entry| entry.node.clone())
    }

    /// The allocations bound to a server.
    #[must_use]
    pub fn server_allocations(&self, uuid: &str) -> Vec<String> {
        self.servers
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(uuid)
            .map_or_default(|entry| entry.allocations.clone())
    }

    /// Whether a server is suspended.
    #[must_use]
    pub fn is_suspended(&self, uuid: &str) -> bool {
        self.servers
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(uuid)
            .is_some_and(|entry| entry.suspended)
    }

    /// When a server last completed an install.
    #[must_use]
    pub fn install_time_of(&self, uuid: &str) -> Option<Timestamp> {
        self.servers
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(uuid)
            .and_then(|entry| entry.install_time)
    }

    /// Move a server into the installing state, remembering the state to
    /// return to when a reinstall finishes.
    #[must_use]
    pub fn begin_install(&self, uuid: &str) -> bool {
        let mut servers = self.servers.write().unwrap_or_else(PoisonError::into_inner);
        let Some(entry) = servers.get_mut(uuid) else {
            return false;
        };
        entry.previous = match entry.state {
            ServerState::Running | ServerState::Stopped => Some(entry.state),
            _ => None,
        };
        entry.state = ServerState::Installing;
        entry.reported = None;
        true
    }

    /// Move a server into the restoring state, remembering the state to
    /// return to when the restore finishes or fails.
    #[must_use]
    pub fn begin_restore(&self, uuid: &str) -> bool {
        let mut servers = self.servers.write().unwrap_or_else(PoisonError::into_inner);
        let Some(entry) = servers.get_mut(uuid) else {
            return false;
        };
        entry.previous = match entry.state {
            ServerState::Running | ServerState::Stopped => Some(entry.state),
            _ => None,
        };
        entry.state = ServerState::RestoringBackup;
        entry.reported = None;
        true
    }

    /// Record a restore that starts once the server's install completes.
    #[must_use]
    pub fn schedule_restore(&self, uuid: &str, backup: impl Into<String>) -> bool {
        let mut servers = self.servers.write().unwrap_or_else(PoisonError::into_inner);
        let Some(entry) = servers.get_mut(uuid) else {
            return false;
        };
        entry.pending_restore = Some(backup.into());
        true
    }

    /// Suspend a server, so an install completion leaves it suspended.
    #[must_use]
    pub fn suspend(&self, uuid: &str) -> bool {
        let mut servers = self.servers.write().unwrap_or_else(PoisonError::into_inner);
        let Some(entry) = servers.get_mut(uuid) else {
            return false;
        };
        entry.suspended = true;
        if let Some(settings) = entry.record.settings.as_object_mut() {
            settings.insert("suspended".to_owned(), Value::Bool(true));
        }
        true
    }

    /// Record which node holds one backup of a server.
    pub fn put_backup(&self, server: &str, backup: &str, node: &str) {
        self.backups
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(
                backup.to_owned(),
                BackupHolding {
                    server: server.to_owned(),
                    node: node.to_owned(),
                },
            );
    }

    /// The node that holds a backup, or `None` when it was deleted or unknown.
    #[must_use]
    pub fn backup_node(&self, backup: &str) -> Option<String> {
        self.backups
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(backup)
            .map(|holding| holding.node.clone())
    }

    /// Start tracking a transfer of one server between two nodes.
    pub fn begin_transfer(&self, transfer: TransferRecord) {
        self.transfers
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(
                transfer.uuid.clone(),
                TransferEntry {
                    record: transfer,
                    status: TransferStatus::Active,
                },
            );
    }

    /// The latest status of a server's transfer.
    #[must_use]
    pub fn transfer_status(&self, uuid: &str) -> Option<TransferStatus> {
        self.transfers
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(uuid)
            .map(|entry| entry.status.clone())
    }

    /// The allocations reserved by active transfers.
    #[must_use]
    pub fn reserved_allocations(&self) -> Vec<String> {
        let transfers = self
            .transfers
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        let mut reserved = BTreeSet::new();
        for entry in transfers.values() {
            if entry.status == TransferStatus::Active {
                reserved.extend(entry.record.allocations.iter().cloned());
            }
        }
        reserved.into_iter().collect()
    }

    /// The reports Wings sent, in order, as `(what, outcome)`.
    #[must_use]
    pub fn reports(&self) -> Vec<(String, String)> {
        self.reports
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub(crate) fn record(&self, what: &str, outcome: &str) {
        self.reports
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .push((what.to_owned(), outcome.to_owned()));
    }

    /// Emit one report to the node channel event sink with a fresh event id.
    pub(crate) async fn emit(
        &self,
        kind: ShimEventKind,
        payload: Value,
    ) -> Result<(), ShimEventError> {
        self.events.publish(ShimEvent::new(kind, payload)).await
    }

    pub(crate) fn now(&self) -> Timestamp {
        self.clock.now()
    }

    /// The node a request's credential belongs to, when the credential is
    /// known, unexpired, and matches its token.
    pub(crate) fn authenticate(&self, headers: &HeaderMap) -> Option<String> {
        let now = self.now();
        let value = headers.get("authorization")?.to_str().ok()?;
        let bearer = value.strip_prefix("Bearer ")?;
        let (token_id, token) = bearer.split_once('.')?;
        let credentials = self
            .credentials
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        let credential = credentials.get(token_id)?;
        credential.valid(token, now).then(|| token_id.to_owned())
    }

    /// Whether an active transfer of `uuid` involves `node`.
    pub(crate) fn transfer_involving(&self, uuid: &str, node: &str) -> bool {
        let transfers = self
            .transfers
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        transfers.get(uuid).is_some_and(|entry| {
            entry.status == TransferStatus::Active
                && (entry.record.source_node == node || entry.record.target_node == node)
        })
    }

    /// Apply a success report from the new node: move the server, its
    /// allocations, and its listed backups, and drop the unlisted backups held
    /// by the old node. Returns `false` when the transfer is no longer active.
    pub(crate) fn complete_transfer(&self, record: &TransferRecord) -> bool {
        {
            let mut transfers = self
                .transfers
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            let Some(entry) = transfers.get_mut(&record.uuid) else {
                return false;
            };
            if entry.status != TransferStatus::Active {
                return false;
            }
            entry.status = TransferStatus::Succeeded;
        }
        {
            let mut servers = self.servers.write().unwrap_or_else(PoisonError::into_inner);
            if let Some(entry) = servers.get_mut(&record.uuid) {
                entry.node.clone_from(&record.target_node);
                entry.allocations.clone_from(&record.allocations);
                entry.reported = None;
            }
        }
        {
            let mut backups = self.backups.write().unwrap_or_else(PoisonError::into_inner);
            let mut deleted = Vec::new();
            for (backup, holding) in backups.iter_mut() {
                if holding.server != record.uuid {
                    continue;
                }
                if record.backups.contains(backup) {
                    holding.node.clone_from(&record.target_node);
                } else if holding.node == record.source_node {
                    deleted.push(backup.clone());
                }
            }
            for backup in deleted {
                backups.remove(&backup);
            }
        }
        self.record(&format!("delete copy {}", record.uuid), &record.source_node);
        true
    }

    /// Apply a failure report: fail the transfer and release its reservations.
    /// Returns `false` when the transfer is no longer active.
    pub(crate) fn fail_transfer(&self, uuid: &str, reason: &str) -> bool {
        let mut transfers = self
            .transfers
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let Some(entry) = transfers.get_mut(uuid) else {
            return false;
        };
        if entry.status != TransferStatus::Active {
            return false;
        }
        entry.status = TransferStatus::Failed(reason.to_owned());
        true
    }

    /// The router Wings talks to.
    pub fn router(self) -> Router {
        routes::router(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wings_states_map_to_the_shims_and_the_agents() {
        assert_eq!(state_from_wings("running"), ServerState::Running);
        assert_eq!(state_from_wings("starting"), ServerState::Provisioning);
        assert_eq!(state_from_wings("stopping"), ServerState::Stopped);
        assert_eq!(
            state_from_wings("install_failed"),
            ServerState::InstallFailed
        );
        assert_eq!(
            ServerState::InstallFailed.instance_state(),
            InstanceState::Error
        );
        assert_eq!(
            ServerState::Installing.instance_state(),
            InstanceState::Provisioning
        );
    }

    #[test]
    fn only_the_configured_pair_is_accepted() {
        let now: Timestamp = "2026-12-17T12:00:00Z".parse().expect("a timestamp");
        let secret = "node-local-credential-0123456789abcdef";
        let credentials = Credentials::new("node-1", secret).expect("valid credentials");
        assert!(credentials.valid(secret, now));
        assert!(!credentials.valid("wrong", now));

        let expired = Credentials::expiring("node-1", secret, now).expect("valid credentials");
        assert!(!expired.valid(secret, now));
    }
}
