//! The shim answers the Wings remote contract captured in `ENDPOINTS.md`.
//!
//! Wings calls the panel for the server list, one server's configuration, its
//! install script, and to report what happened. The shim holds that state in
//! memory, filled from what the agent received over gRPC, and never reaches the
//! panel's database. It also answers the daemon-facing SFTP authentication,
//! state reset, transfer callback, and container status endpoints.

mod backup;
mod routes;
mod sftp;

use backup::BackupTracker;
pub use backup::{
    BackupError, BackupPart, BackupRecord, BackupReport, BackupSubscription,
    MAX_CONCURRENT_UPLOADS, MAX_PART_SIZE, MAX_PARTS, MIN_PART_SIZE, PART_URL_EXPIRY_SECONDS,
    RestoreRecord, RestoreSubscription, UploadParts,
};

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, PoisonError, RwLock};

use agent_core::kind::InstanceKind;
use agent_core::state::InstanceState;
use axum::Router;
use axum::http::HeaderMap;
use jiff::Timestamp;
use leaf_kernel::clock::{Clock, SystemClock};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// How long a container status report stays authoritative, in seconds.
pub const STATUS_FRESHNESS_SECS: i64 = 30;

/// How many failed SFTP logins inside the window trigger throttling.
pub const SFTP_FAILURE_LIMIT: usize = 5;

/// The window in which failed SFTP logins count toward throttling, in seconds.
pub const SFTP_FAILURE_WINDOW_SECS: i64 = 60;

/// The identity Wings authenticates with.
///
/// The fork sends `Authorization: Bearer <token_id>.<token>` and repeats both in
/// the user agent; the shim accepts a credential from its configuration and
/// refuses anything else with a 4xx, which Wings does not retry. The credential's
/// token id names the node it belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Credentials {
    /// The token id, the part before the dot.
    pub token_id: String,
    /// The token, the part after the dot.
    pub token: String,
    /// When the credential stops being accepted; `None` means it never expires.
    pub expires_at: Option<Timestamp>,
}

impl Credentials {
    /// Build a pair that does not expire.
    #[must_use]
    pub fn new(token_id: impl Into<String>, token: impl Into<String>) -> Self {
        Self {
            token_id: token_id.into(),
            token: token.into(),
            expires_at: None,
        }
    }

    /// Build a short-lived pair that stops being accepted at `expires_at`.
    #[must_use]
    pub fn expiring(
        token_id: impl Into<String>,
        token: impl Into<String>,
        expires_at: Timestamp,
    ) -> Self {
        Self {
            token_id: token_id.into(),
            token: token.into(),
            expires_at: Some(expires_at),
        }
    }

    /// Whether the pair is this credential and has not expired at `now`.
    fn valid(&self, token: &str, now: Timestamp) -> bool {
        self.token == token && self.expires_at.is_none_or(|at| now < at)
    }
}

/// The resources an instance runs with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeResources {
    /// Virtual CPU cores.
    pub cores: u32,
    /// Memory in megabytes.
    pub memory_mb: u64,
    /// Disk in gigabytes.
    pub disk_gb: u64,
}

/// The game-specific runtime documents Wings reads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GameRuntimeSpec {
    /// Raw JSON the process reads.
    pub settings: Value,
    /// Raw JSON the process reads.
    pub process_configuration: Value,
    /// The installation script.
    pub install: InstallScript,
}

/// One server as Wings needs it: its runtime spec and nothing about the
/// client.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ServerRecord {
    /// The server's uuid, which is the panel's server id.
    pub uuid: String,
    /// The instance kind.
    pub kind: InstanceKind,
    /// The resources the instance runs with.
    pub resources: RuntimeResources,
    /// The container image the instance runs.
    pub image: String,
    /// The network addresses bound to the instance.
    #[serde(default)]
    pub network_addresses: Vec<String>,
    /// The game runtime spec Wings reads.
    pub runtime: GameRuntimeSpec,
    /// What the shim last heard about the server's state.
    pub state: InstanceState,
}

impl ServerRecord {
    /// The settings document Wings reads.
    #[must_use]
    pub fn settings(&self) -> &Value {
        &self.runtime.settings
    }

    /// The settings document Wings reads, for mutation.
    pub fn settings_mut(&mut self) -> &mut Value {
        &mut self.runtime.settings
    }

    /// The process configuration document Wings reads.
    #[must_use]
    pub fn process_configuration(&self) -> &Value {
        &self.runtime.process_configuration
    }

    /// The installation script Wings runs.
    #[must_use]
    pub fn install(&self) -> &InstallScript {
        &self.runtime.install
    }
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
            InstanceState::Provisioning | InstanceState::Starting => Self::Provisioning,
            InstanceState::Running => Self::Running,
            InstanceState::Stopping | InstanceState::Stopped => Self::Stopped,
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

/// How a user reaches a server over SFTP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SftpAccess {
    /// The server's owner, with every permission.
    Owner,
    /// A panel administrator, with every permission.
    Admin,
    /// A subuser with an explicit permission set.
    Subuser {
        /// The `<area>.<action>` permissions the subuser holds.
        permissions: Vec<String>,
    },
}

/// One user's SFTP login for one server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SftpAccount {
    /// The login username, the part before the dot in `user.server`.
    pub username: String,
    /// The server's uuid.
    pub server: String,
    /// The password, when password authentication is allowed.
    pub password: Option<String>,
    /// The registered SSH public keys, in `authorized_keys` form.
    pub ssh_keys: Vec<String>,
    /// The user's relation to the server.
    pub access: SftpAccess,
}

/// One activity record the shim keeps for the panel.
#[derive(Debug, Clone, PartialEq)]
pub struct ActivityEvent {
    /// The event name, such as `server:sftp.deny`.
    pub event: String,
    /// The server the event concerns.
    pub server: String,
    /// The user the event names, when known.
    pub user: Option<String>,
    /// The client address, when known.
    pub ip: Option<String>,
    /// Event-specific properties.
    pub properties: Value,
}

/// One activity record in the shape the agent drains to the panel.
#[derive(Debug, Clone, PartialEq)]
pub struct ActivityRecord {
    /// The user id that performed the action, when known.
    pub user: Option<String>,
    /// The server id the event concerns.
    pub server: Option<String>,
    /// The event name.
    pub event: String,
    /// Event-specific metadata.
    pub metadata: Value,
    /// The client address, when reported.
    pub ip: Option<String>,
    /// The reported timestamp.
    pub timestamp: Option<String>,
}

/// One server the shim answers for, with the daemon state around it.
#[derive(Debug, Clone)]
struct ServerEntry {
    record: ServerRecord,
    node: String,
    short_id: String,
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
    sftp_accounts: Arc<RwLock<Vec<SftpAccount>>>,
    sftp_failures: Arc<RwLock<BTreeMap<String, Vec<Timestamp>>>>,
    backups: Arc<RwLock<BTreeMap<String, BackupHolding>>>,
    backup_tracker: Arc<BackupTracker>,
    transfers: Arc<RwLock<BTreeMap<String, TransferEntry>>>,
    reports: Arc<RwLock<Vec<(String, String)>>>,
    activity: Arc<RwLock<Vec<ActivityEvent>>>,
    clock: Arc<dyn Clock>,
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
        let node = credentials.token_id.clone();
        let node_id = node.clone();
        let mut credentials_map = BTreeMap::new();
        credentials_map.insert(node.clone(), credentials);

        Self {
            node,
            credentials: Arc::new(RwLock::new(credentials_map)),
            servers: Arc::new(RwLock::new(BTreeMap::new())),
            sftp_accounts: Arc::new(RwLock::new(Vec::new())),
            sftp_failures: Arc::new(RwLock::new(BTreeMap::new())),
            backups: Arc::new(RwLock::new(BTreeMap::new())),
            backup_tracker: Arc::new(BackupTracker::new(node_id)),
            transfers: Arc::new(RwLock::new(BTreeMap::new())),
            reports: Arc::new(RwLock::new(Vec::new())),
            activity: Arc::new(RwLock::new(Vec::new())),
            clock: Arc::new(SystemClock),
        }
    }

    /// Accept another node's credential, so the shim can answer for both ends
    /// of a transfer.
    #[must_use]
    pub fn with_node(self, credentials: Credentials) -> Self {
        self.credentials
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(credentials.token_id.clone(), credentials);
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

    /// Replace the S3 transport the backup endpoints use.
    #[must_use]
    pub fn with_s3_transport(self, transport: Arc<dyn agent_core::S3Transport>) -> Self {
        self.backup_tracker.set_s3_transport(transport);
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
        self.backup_tracker.report_backup(backup_id, report).await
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
            .await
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
        let suspended = record.settings().get("suspended").and_then(Value::as_bool);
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
            short_id: short_id_for(&uuid),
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

    /// The short identifier an SFTP login may use for this server.
    #[must_use]
    pub fn short_id_of(&self, uuid: &str) -> Option<String> {
        self.servers
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(uuid)
            .map(|entry| entry.short_id.clone())
    }

    /// Override the short identifier an SFTP login may use for this server.
    pub fn set_short_id(&self, uuid: &str, short_id: impl Into<String>) {
        if let Some(entry) = self
            .servers
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .get_mut(uuid)
        {
            entry.short_id = short_id.into();
        }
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
        if let Some(settings) = entry.record.settings_mut().as_object_mut() {
            settings.insert("suspended".to_owned(), Value::Bool(true));
        }
        true
    }

    /// Register an SFTP login for one server.
    pub fn put_sftp_account(&self, account: SftpAccount) {
        let mut accounts = self
            .sftp_accounts
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        accounts.retain(|existing| {
            !(existing.username == account.username && existing.server == account.server)
        });
        accounts.push(account);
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

    /// The activity records the shim kept for the panel.
    #[must_use]
    pub fn activity(&self) -> Vec<ActivityEvent> {
        self.activity
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Drain the activity records waiting to be reported to the panel.
    pub fn take_activity(&self) -> Vec<ActivityEvent> {
        std::mem::take(
            &mut *self
                .activity
                .write()
                .unwrap_or_else(PoisonError::into_inner),
        )
    }

    /// Put activity records back at the front after a failed report.
    pub fn requeue_activity(&self, events: Vec<ActivityEvent>) {
        let mut activity = self
            .activity
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let mut combined = events;
        combined.append(&mut activity);
        *activity = combined;
    }

    /// Drain the activity records for the agent to forward to the panel.
    #[must_use]
    pub fn drain_activity(&self) -> Vec<ActivityRecord> {
        self.take_activity()
            .into_iter()
            .map(|event| ActivityRecord {
                user: event.user,
                server: Some(event.server),
                event: event.event,
                metadata: event.properties,
                ip: event.ip,
                timestamp: None,
            })
            .collect()
    }

    pub(crate) fn record(&self, what: &str, outcome: &str) {
        self.reports
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .push((what.to_owned(), outcome.to_owned()));
    }

    pub(crate) fn record_activity(&self, event: ActivityEvent) {
        self.activity
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .push(event);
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

fn short_id_for(uuid: &str) -> String {
    uuid.chars()
        .filter(|character| *character != '-')
        .take(8)
        .collect()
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
        let credentials = Credentials::new("leaf-dev-node", "leaf-dev-token");
        assert!(credentials.valid("leaf-dev-token", now));
        assert!(!credentials.valid("wrong", now));

        let expired = Credentials::expiring("leaf-dev-node", "leaf-dev-token", now);
        assert!(!expired.valid("leaf-dev-token", now));
    }
}

#[cfg(test)]
mod record_tests {
    use super::*;
    use agent_core::kind::InstanceKind;
    use serde_json::json;

    fn contains_key(value: &Value, key: &str) -> bool {
        match value {
            Value::Object(map) => map
                .iter()
                .any(|(name, child)| name.eq_ignore_ascii_case(key) || contains_key(child, key)),
            Value::Array(items) => items.iter().any(|item| contains_key(item, key)),
            _ => false,
        }
    }

    #[test]
    fn an_instance_record_carries_only_the_runtime_spec() {
        let record = ServerRecord {
            uuid: "6a1c1f1e-0000-4000-8000-0000000000b1".to_owned(),
            kind: InstanceKind::Game,
            resources: RuntimeResources {
                cores: 2,
                memory_mb: 2048,
                disk_gb: 20,
            },
            image: "pelican:paper".to_owned(),
            network_addresses: vec!["203.0.113.10:25565".to_owned()],
            runtime: GameRuntimeSpec {
                settings: json!({ "invocation": "java -jar server.jar" }),
                process_configuration: json!({}),
                install: InstallScript {
                    container_image: "ghcr.io/pelican/installers:alpine".to_owned(),
                    entrypoint: "ash".to_owned(),
                    script: "echo installing".to_owned(),
                },
            },
            state: InstanceState::Stopped,
        };
        let encoded = serde_json::to_value(&record).expect("encoded");

        assert_eq!(encoded["uuid"], "6a1c1f1e-0000-4000-8000-0000000000b1");
        assert_eq!(encoded["kind"], "game");
        assert_eq!(encoded["resources"]["cores"], 2);
        assert_eq!(encoded["resources"]["memory_mb"], 2048);
        assert_eq!(encoded["resources"]["disk_gb"], 20);
        assert_eq!(encoded["image"], "pelican:paper");
        assert_eq!(encoded["network_addresses"][0], "203.0.113.10:25565");
        assert_eq!(
            encoded["runtime"]["settings"]["invocation"],
            "java -jar server.jar"
        );
        for forbidden in [
            "owner",
            "owner_id",
            "user",
            "username",
            "password",
            "ssh_keys",
            "sftp",
            "credentials",
            "email",
            "billing",
            "display_name",
        ] {
            assert!(
                !contains_key(&encoded, forbidden),
                "the record must not carry `{forbidden}`: {encoded}"
            );
        }
    }
}
