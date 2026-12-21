//! `BackupService`: destinations, plans, records, hosts, restore, history, and
//! panel database backups.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};

use domain_access::{ServerAccess, ServerPermission};
use domain_audit::{
    AuditContext, AuditDraft, AuditEvent, AuditOutcome, AuditSink, AuditSubject, FieldChange,
    SubjectType,
};
use domain_backups::{
    ArchiveUrl, Backup, BackupCredentials, BackupHistoryEntry, BackupHost, BackupHostId,
    BackupHostRepository, BackupHostSchema, BackupId, BackupPlan, BackupPlanId,
    BackupPlanRepository, BackupPriority, BackupRepository, BackupScheme, BackupServer,
    BackupServerId, BackupServerKind, BackupServerRepository, BackupSettings,
    BackupSettingsRepository, BackupStatus, BackupStorageAccess, BackupThrottle, BackupType,
    HostResolver, PanelDatabaseBackup, PendingUpload, PendingUploadRepository, RestoreId,
    RestoreRecord, RestoreRepository, RestoreStatus, eligible_hosts, is_public_address,
    plan_rotation_with_chains, redact_configuration,
};
use domain_extensions::ExtensionPointRegistry;
use domain_nodes::gateway::{InstanceRef, NodeGateway, NodeResourceGateway};
use domain_nodes::{BackupStore, CreateBackupSpec};
use domain_notifications::{NotificationEvent, Notifier};
use domain_servers::job::{Job, JobQueue};
use domain_servers::{Server, ServerConfiguration, ServerOwner, ServerRepository, ServerStatus};
use domain_settings::SettingsRepository;
use leaf_kernel::cipher::SecretCipher;
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ApiKeyId, NodeId, ServerId, UserId};
use leaf_kernel::transfer::{TransferAction, TransferSigner};
use serde_json::json;
use sha2::{Digest, Sha256};

pub mod tunnel;

pub use tunnel::{
    BACKUP_DOWNLOAD_ACTION, BACKUP_FRAME_BYTES, BACKUP_UPLOAD_ACTION, BackupNodeKeys, BackupTunnel,
    BackupTunnelRequest, BackupTunnelStream, NodeBackupTunnel,
};
/// What the node uses a backup store descriptor for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StorePurpose {
    /// Create an archive; no long-lived credentials are sent.
    Create,
    /// Upload an archive with an object-scoped PUT URL.
    Upload,
    /// Download an archive with an object-scoped GET URL.
    Download,
    /// Delete an archive with an object-scoped DELETE URL.
    Delete,
}
/// What a caller supplies to register a backup destination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewBackupServer {
    /// The display name.
    pub name: String,
    /// The storage kind.
    pub kind: BackupServerKind,
    /// The bucket for object storage.
    pub bucket: String,
    /// The directory or prefix.
    pub directory: String,
    /// The remote host (with optional port) the destination answers on.
    pub endpoint: Option<String>,
    /// Encrypted credentials, when the destination needs them.
    pub credentials: Option<BackupCredentials>,
    /// The nodes allowed to use the destination.
    pub nodes: Vec<NodeId>,
}

/// What a caller supplies to create a backup plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewBackupPlan {
    /// The plan name.
    pub name: String,
    /// The backup type.
    pub backup_type: BackupType,
    /// The backup scheme.
    pub scheme: BackupScheme,
    /// The cron schedule.
    pub frequency_cron: String,
    /// The run time.
    pub run_time: String,
    /// The rotation count.
    pub rotation: u32,
    /// How many chains the chain rotation keeps, when set.
    pub chain_rotation: Option<u32>,
    /// How many incremental members each chain keeps, when set.
    pub incremental_rotation: Option<u32>,
    /// Whether archives are compressed.
    pub compression: bool,
    /// The process priority for backup work.
    pub process_priority: BackupPriority,
    /// The I/O priority for backup work.
    pub io_priority: BackupPriority,
    /// The I/O speed limit in KiB per second; zero is unlimited.
    pub io_speed_limit: u32,
    /// The destination backups go to, when set.
    pub target: Option<BackupServerId>,
    /// The backup host backups go to, when set.
    pub host_id: Option<BackupHostId>,
    /// The maximum number of backups, when limited.
    pub backup_limit: Option<u32>,
    /// The maximum number of restores, when limited.
    pub restore_limit: Option<u32>,
}

/// The acting identity for backup host and backup operations.
#[derive(Debug, Clone)]
pub struct BackupActor {
    /// The authenticated user.
    pub user_id: UserId,
    /// Whether the user administers the installation.
    pub is_admin: bool,
    /// Nodes the user's node-restricted roles allow, or `None` when
    /// unrestricted.
    pub allowed_nodes: Option<BTreeSet<NodeId>>,
    /// The resolved access when the operation targets one server.
    pub server_access: Option<ServerAccess>,
    /// The API key the request came through, when any.
    pub access_token: Option<ApiKeyId>,
}

impl BackupActor {
    /// Whether the actor's node-restricted roles allow `node`.
    #[must_use]
    pub fn may_access_node(&self, node: NodeId) -> bool {
        self.allowed_nodes
            .as_ref()
            .is_none_or(|allowed| allowed.contains(&node))
    }

    /// The audit context for actions this actor performs.
    #[must_use]
    pub fn audit_context(&self) -> AuditContext {
        let actor = match self.access_token {
            Some(token) => domain_audit::Actor::user_with_token(
                self.user_id,
                self.user_id.to_string(),
                None,
                token,
            ),
            None => domain_audit::Actor::user(
                self.user_id,
                self.user_id.to_string(),
                None,
                domain_audit::AuthMethod::Session,
            ),
        };
        AuditContext::from_actor(actor)
    }
}

/// What a caller supplies to register a backup host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewBackupHost {
    /// The display name.
    pub name: String,
    /// The storage schema: `node_local`, `s3`, or an extension schema.
    pub schema: String,
    /// The plaintext configuration, encrypted before storage.
    pub configuration: BTreeMap<String, String>,
    /// The associated nodes; empty makes the host global.
    pub nodes: Vec<NodeId>,
}

/// One backup host storage schema an administrator may select.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupHostSchemaOption {
    /// The wire schema name.
    pub name: String,
    /// The human label shown in the host form.
    pub label: String,
    /// Whether the schema is built into the panel.
    pub builtin: bool,
}

/// What a caller changes on an existing backup host.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackupHostChanges {
    /// A new display name.
    pub name: Option<String>,
    /// A new storage schema.
    pub schema: Option<String>,
    /// A replacement configuration, encrypted before storage.
    pub configuration: Option<BTreeMap<String, String>>,
    /// Replacement node associations.
    pub nodes: Option<Vec<NodeId>>,
}

/// What a caller supplies to request a backup through a host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewHostedBackup {
    /// The display name.
    pub name: String,
    /// Files and patterns to leave out of the archive.
    pub ignored_files: Vec<String>,
    /// Whether the backup starts locked.
    pub lock: bool,
    /// Whether the archive includes the server configuration.
    pub include_configuration: bool,
}

/// The inputs to one hosted backup, including plan-driven schedule details.
struct HostedBackupSpec {
    server: Server,
    created_by: Option<UserId>,
    access_token: Option<ApiKeyId>,
    request: NewHostedBackup,
    scheduled: bool,
    plan_id: Option<BackupPlanId>,
    backup_type: BackupType,
    host_id: Option<BackupHostId>,
    destination_id: Option<BackupServerId>,
}

/// What the node reports when a backup finishes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupCompletionReport {
    /// Whether the backup succeeded.
    pub success: bool,
    /// The archive size in bytes.
    pub size_bytes: u64,
    /// The archive checksum.
    pub checksum: String,
    /// Where the archive lives in its store.
    pub location: String,
    /// When the node finished, when reported.
    pub completed_at: Option<jiff::Timestamp>,
    /// Why the backup failed, when it did.
    pub reason: Option<String>,
}

/// A short-lived signed download link for a backup archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupDownloadLink {
    /// The URL that downloads the archive without a session.
    pub url: String,
    /// When the URL expires.
    pub expires_at: jiff::Timestamp,
}

/// The smallest part S3 accepts for a multipart upload.
pub const MIN_PART_SIZE: u64 = 5 * 1024 * 1024;
/// The largest part S3 accepts.
pub const MAX_PART_SIZE: u64 = 5 * 1024 * 1024 * 1024;
/// The most parts one S3 multipart upload may contain.
pub const MAX_PARTS: u64 = 10_000;
/// The concurrent uploads the panel lets a node run at once.
pub const MAX_CONCURRENT_UPLOADS: u32 = 5;
/// How long a presigned part URL stays valid.
pub const PART_URL_EXPIRY_SECONDS: u64 = 900;

/// One part a node uploaded, as its completion report names it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct RemoteBackupPart {
    /// The `ETag` S3 answered for the part.
    #[serde(default)]
    pub etag: String,
    /// The part's one-based number.
    #[serde(default)]
    pub part_number: u32,
}

/// What a node reports after a backup finishes.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Deserialize)]
pub struct RemoteBackupReport {
    /// The archive checksum.
    #[serde(default)]
    pub checksum: String,
    /// The checksum algorithm, such as `sha1`.
    #[serde(default)]
    pub checksum_type: String,
    /// The archive size in bytes.
    #[serde(default)]
    pub size: u64,
    /// Whether the backup succeeded.
    #[serde(default)]
    pub successful: bool,
    /// The parts uploaded to S3, for a multipart upload.
    #[serde(default)]
    pub parts: Vec<RemoteBackupPart>,
}

/// One object-scoped presigned URL the panel issued and when it expires.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupObjectAccess {
    /// The presigned URL bound to one object and operation.
    pub url: String,
    /// When the storage host stops accepting the URL.
    pub expires_at: jiff::Timestamp,
}

/// The presigned upload parts and limits a node reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadParts {
    /// One object-scoped presigned URL per part, in part order.
    pub parts: Vec<BackupObjectAccess>,
    /// The size of every part except the last.
    pub part_size: u64,
    /// The maximum number of concurrent uploads.
    pub max_concurrent_uploads: u32,
}

pub struct BackupService {
    destinations: Arc<dyn BackupServerRepository>,
    plans: Arc<dyn BackupPlanRepository>,
    backups: Arc<dyn BackupRepository>,
    restores: Arc<dyn RestoreRepository>,
    servers: Arc<dyn ServerRepository>,
    jobs: Arc<dyn JobQueue>,
    tasks: Arc<dyn domain_operations::TaskRepository>,
    notifier: Option<Arc<dyn Notifier>>,
    hosts: Arc<dyn BackupHostRepository>,
    settings: Arc<dyn BackupSettingsRepository>,
    panel_settings: Option<Arc<dyn SettingsRepository>>,
    gateway: Arc<dyn NodeResourceGateway>,
    cipher: Arc<dyn SecretCipher>,
    resolver: Option<Arc<dyn HostResolver>>,
    audit: Arc<dyn AuditSink>,
    signer: Arc<TransferSigner>,
    clock: Arc<dyn Clock>,
    extension_points: Option<Arc<ExtensionPointRegistry>>,
    create_gates: Mutex<BTreeMap<ServerId, Arc<tokio::sync::Mutex<()>>>>,
    plan_runs: Mutex<BTreeMap<BackupPlanId, i64>>,
    storage_access: Option<Arc<dyn BackupStorageAccess>>,
    backup_tunnel: Option<Arc<dyn BackupTunnel>>,
    pending_uploads: Arc<dyn PendingUploadRepository>,
}
impl BackupService {
    /// Build the service over its ports.
    #[expect(
        clippy::too_many_arguments,
        reason = "the backup service composes its repositories, gateway, cipher, activity, signer, and clock in one place"
    )]
    #[must_use]
    pub fn new(
        destinations: Arc<dyn BackupServerRepository>,
        plans: Arc<dyn BackupPlanRepository>,
        backups: Arc<dyn BackupRepository>,
        restores: Arc<dyn RestoreRepository>,
        servers: Arc<dyn ServerRepository>,
        jobs: Arc<dyn JobQueue>,
        tasks: Arc<dyn domain_operations::TaskRepository>,
        audit: Arc<dyn AuditSink>,
        hosts: Arc<dyn BackupHostRepository>,
        settings: Arc<dyn BackupSettingsRepository>,
        gateway: Arc<dyn NodeGateway>,
        cipher: Arc<dyn SecretCipher>,
        signer: Arc<TransferSigner>,
        clock: Arc<dyn Clock>,
        pending_uploads: Arc<dyn PendingUploadRepository>,
    ) -> Self {
        let gateway: Arc<dyn NodeResourceGateway> = gateway;
        Self {
            destinations,
            plans,
            backups,
            restores,
            servers,
            jobs,
            tasks,
            notifier: None,
            hosts,
            settings,
            panel_settings: None,
            gateway,
            cipher,
            resolver: None,
            audit,
            signer,
            clock,
            extension_points: None,
            create_gates: Mutex::new(BTreeMap::new()),
            plan_runs: Mutex::new(BTreeMap::new()),
            storage_access: None,
            backup_tunnel: None,
            pending_uploads,
        }
    }

    /// Include backup storage adapters registered by enabled extensions.
    #[must_use]
    pub fn with_extension_points(mut self, registry: Arc<ExtensionPointRegistry>) -> Self {
        self.extension_points = Some(registry);
        self
    }

    /// Read the panel backup throttle from the runtime panel settings.
    #[must_use]
    pub fn with_panel_settings(mut self, settings: Arc<dyn SettingsRepository>) -> Self {
        self.panel_settings = Some(settings);
        self
    }

    /// Attach the panel storage access that issues object-scoped presigned
    /// URLs and completes S3 multipart uploads.
    #[must_use]
    pub fn with_backup_storage_access(mut self, access: Arc<dyn BackupStorageAccess>) -> Self {
        self.storage_access = Some(access);
        self
    }

    /// Attach the tunnel port used to stream backup archives to and from nodes.
    #[must_use]
    pub fn with_backup_tunnel(mut self, tunnel: Arc<dyn BackupTunnel>) -> Self {
        self.backup_tunnel = Some(tunnel);
        self
    }

    /// The storage schemas an administrator may select, built-ins first and
    /// extension adapters after.
    #[must_use]
    pub fn host_schemas(&self) -> Vec<BackupHostSchemaOption> {
        let mut schemas = vec![
            BackupHostSchemaOption {
                name: "node_local".into(),
                label: "Node local".into(),
                builtin: true,
            },
            BackupHostSchemaOption {
                name: "s3".into(),
                label: "S3-compatible".into(),
                builtin: true,
            },
        ];
        if let Some(registry) = &self.extension_points {
            for adapter in registry.backup_adapters() {
                if !schemas.iter().any(|schema| schema.name == adapter.name) {
                    schemas.push(BackupHostSchemaOption {
                        name: adapter.name,
                        label: adapter.label,
                        builtin: false,
                    });
                }
            }
        }
        schemas
    }

    fn ensure_schema_available(&self, schema: &BackupHostSchema) -> Result<(), DomainError> {
        let name = schema.as_str();
        if self.host_schemas().iter().any(|option| option.name == name) {
            Ok(())
        } else {
            Err(DomainError::validation(
                "schema",
                format!("unknown backup schema `{name}`"),
            ))
        }
    }

    /// Attach the notifier used for backup completion events.
    ///
    /// The notifier's contract is infallible, so a delivery failure never
    /// fails the backup action that triggered it.
    #[must_use]
    pub fn with_notifier(mut self, notifier: Arc<dyn Notifier>) -> Self {
        self.notifier = Some(notifier);
        self
    }

    /// Attach the resolver used to reject URLs that point at private
    /// addresses.
    #[must_use]
    pub fn with_host_resolver(mut self, resolver: Arc<dyn HostResolver>) -> Self {
        self.resolver = Some(resolver);
        self
    }

    async fn notify_backup_completed(&self, backup: &Backup) {
        let Some(notifier) = &self.notifier else {
            return;
        };
        let server = match self.servers.find_by_id(backup.server_id()).await {
            Ok(Some(server)) => server,
            Ok(None) => return,
            Err(error) => {
                tracing::warn!(
                    server = %backup.server_id(),
                    error = %error,
                    "backup notification lookup failed"
                );
                return;
            }
        };
        let ServerOwner::User(owner) = server.owner() else {
            return;
        };
        let backup_name = backup
            .archive_path()
            .map_or_else(|| backup.id().to_string(), ToOwned::to_owned);
        let event = if backup.plan_id().is_some() || backup.is_scheduled() {
            NotificationEvent::ScheduledBackupCompleted {
                server_id: server.id(),
                server_name: server.name().to_owned(),
                backup: backup_name,
            }
        } else {
            NotificationEvent::ManualBackupCompleted {
                server_id: server.id(),
                server_name: server.name().to_owned(),
                backup: backup_name,
            }
        };
        notifier.notify(owner, event).await;
    }
    async fn notify_restore(&self, server: &Server, outcome: Result<(), String>) {
        let Some(notifier) = &self.notifier else {
            return;
        };
        let ServerOwner::User(owner) = server.owner() else {
            return;
        };
        let event = match outcome {
            Ok(()) => NotificationEvent::RestoreCompleted {
                server_id: server.id(),
                server_name: server.name().to_owned(),
            },
            Err(reason) => NotificationEvent::RestoreFailed {
                server_id: server.id(),
                server_name: server.name().to_owned(),
                reason,
            },
        };
        notifier.notify(owner, event).await;
    }
    /// Register a backup destination.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank name or an S3
    /// destination without a bucket.
    pub async fn create_destination(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        new: NewBackupServer,
    ) -> Result<BackupServer, DomainError> {
        let mut destination = BackupServer::new(
            BackupServerId::new(),
            new.name,
            new.kind,
            new.bucket,
            new.directory,
        )?;
        destination.set_credentials(new.credentials);
        destination.set_endpoint(new.endpoint);
        for node in new.nodes {
            destination.add_node(node);
        }
        self.destinations.create(&destination).await?;
        self.record_admin_activity(
            actor,
            access_token,
            AuditEvent::AdminBackupDestinationCreated,
            serde_json::json!({
                "destination": destination.id().to_string(),
                "name": destination.name(),
            }),
        )
        .await?;
        Ok(destination)
    }

    /// Every destination.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_destinations(&self) -> Result<Vec<BackupServer>, DomainError> {
        self.destinations.list().await
    }

    /// Delete a destination.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown destination.
    pub async fn delete_destination(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        id: BackupServerId,
    ) -> Result<(), DomainError> {
        self.destinations.delete(id).await?;
        self.record_admin_activity(
            actor,
            access_token,
            AuditEvent::AdminBackupDestinationDeleted,
            serde_json::json!({ "destination": id.to_string() }),
        )
        .await
    }

    /// Test a destination's connectivity with a real probe.
    ///
    /// A local destination checks its directory exists; a remote destination
    /// opens a TCP connection to its endpoint within two seconds.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown destination.
    pub async fn test_destination(
        &self,
        id: BackupServerId,
    ) -> Result<domain_backups::ConnectivityResult, DomainError> {
        let destination = self
            .destinations
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("backup server"))?;
        if destination.kind() != BackupServerKind::Local && !destination.has_credentials() {
            return Ok(domain_backups::ConnectivityResult::Failed(
                "the destination has no credentials".to_owned(),
            ));
        }
        if destination.directory().trim().is_empty() {
            return Ok(domain_backups::ConnectivityResult::Failed(
                "the destination has no directory".to_owned(),
            ));
        }
        if destination.kind() == BackupServerKind::Local {
            return Ok(if std::path::Path::new(destination.directory()).is_dir() {
                domain_backups::ConnectivityResult::Reachable
            } else {
                domain_backups::ConnectivityResult::Failed(
                    "the backup directory does not exist".to_owned(),
                )
            });
        }
        let Some(endpoint) = destination.endpoint() else {
            return Ok(domain_backups::ConnectivityResult::Failed(
                "the destination has no endpoint".to_owned(),
            ));
        };
        let default_port = match destination.kind() {
            BackupServerKind::Ssh => 22,
            BackupServerKind::Ftp => 21,
            _ => 443,
        };
        let address = if endpoint.contains(':') {
            endpoint.to_owned()
        } else {
            format!("{endpoint}:{default_port}")
        };
        let probe = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            tokio::net::TcpStream::connect(&address),
        )
        .await;
        Ok(match probe {
            Ok(Ok(_stream)) => domain_backups::ConnectivityResult::Reachable,
            Ok(Err(error)) => {
                domain_backups::ConnectivityResult::Failed(format!("{address}: {error}"))
            }
            Err(_) => domain_backups::ConnectivityResult::Failed(format!(
                "{address}: the connection timed out"
            )),
        })
    }

    /// Create a backup plan.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown destination,
    /// [`DomainError::Validation`] for a blank name or cron, a zero rotation or
    /// limit, or a directory containing spaces.
    pub async fn create_plan(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        new: NewBackupPlan,
    ) -> Result<BackupPlan, DomainError> {
        if new.target.is_none() && new.host_id.is_none() {
            return Err(DomainError::validation(
                "target",
                "a backup destination or host is required",
            ));
        }
        if let Some(target) = new.target {
            let destination = self
                .destinations
                .find_by_id(target)
                .await?
                .ok_or_else(|| DomainError::not_found("backup server"))?;
            if destination.directory().contains(' ') {
                return Err(DomainError::validation(
                    "directory",
                    "the backup directory must not contain spaces",
                ));
            }
        }
        if let Some(host_id) = new.host_id {
            self.hosts
                .find_by_id(host_id)
                .await?
                .ok_or_else(|| DomainError::not_found("backup host"))?;
        }
        let mut plan = BackupPlan::new(
            BackupPlanId::new(),
            new.name,
            new.backup_type,
            new.scheme,
            new.frequency_cron,
            new.run_time,
            new.rotation,
            new.compression,
            new.target,
            new.host_id,
        )?;
        plan.set_limits(new.backup_limit, new.restore_limit)?;
        plan.set_rotation_counts(new.chain_rotation, new.incremental_rotation)?;
        plan.set_priorities(new.process_priority, new.io_priority);
        plan.set_io_speed_limit(new.io_speed_limit);
        self.plans.create(&plan).await?;
        self.record_admin_activity(
            actor,
            access_token,
            AuditEvent::AdminBackupPlanCreated,
            serde_json::json!({
                "plan": plan.id().to_string(),
                "name": plan.name(),
            }),
        )
        .await?;
        Ok(plan)
    }

    /// Every backup plan.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_plans(&self) -> Result<Vec<BackupPlan>, DomainError> {
        self.plans.list().await
    }

    /// Delete a backup plan.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown plan.
    pub async fn delete_plan(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        id: BackupPlanId,
    ) -> Result<(), DomainError> {
        self.plans.delete(id).await?;
        self.record_admin_activity(
            actor,
            access_token,
            AuditEvent::AdminBackupPlanDeleted,
            serde_json::json!({ "plan": id.to_string() }),
        )
        .await
    }

    /// Request a manual backup of a server on a legacy destination.
    ///
    /// Creates are serialized per server so a concurrent request sees the
    /// first request's backup in the count. The server's backup limit and the
    /// configured throttle apply. The backup record starts in progress and a
    /// worker job runs it on the node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server or destination,
    /// [`DomainError::Conflict`] when the destination is not allowed for the
    /// server's node or the backup limit is reached, and
    /// [`DomainError::RateLimited`] when the throttle refuses the request.
    #[expect(
        clippy::too_many_arguments,
        reason = "a manual backup carries its server, destination, plan, type, creator, and request token"
    )]
    pub async fn create_backup(
        &self,
        server: ServerId,
        destination: BackupServerId,
        plan: Option<BackupPlanId>,
        backup_type: BackupType,
        created_by: Option<UserId>,
        access_token: Option<ApiKeyId>,
        now: jiff::Timestamp,
    ) -> Result<Backup, DomainError> {
        let server_record = self
            .servers
            .find_by_id(server)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        let destination_record = self
            .destinations
            .find_by_id(destination)
            .await?
            .ok_or_else(|| DomainError::not_found("backup server"))?;
        if !destination_record.is_allowed_for(server_record.node_id()) {
            return Err(DomainError::conflict(
                "the destination is not allowed for the server's node",
            ));
        }
        let gate = self.create_gate(server);
        let _guard = gate.lock().await;
        let settings = self.settings.load().await?;
        let throttle = self.effective_throttle(&settings).await?;
        self.check_throttle(server, throttle).await?;
        let limit = server_record.feature_limits().backups();
        if limit == 0 {
            return Err(DomainError::conflict("the server's backup limit is zero"));
        }
        let existing = self.backups.list_by_server(server).await?;
        let count = existing
            .iter()
            .filter(|backup| {
                !matches!(
                    backup.status(),
                    BackupStatus::Failed(_) | BackupStatus::Skipped(_)
                )
            })
            .count();
        if count >= usize::try_from(limit).unwrap_or(usize::MAX) {
            return Err(DomainError::conflict(
                "the server has reached its backup limit",
            ));
        }
        let mut backup = Backup::new(
            BackupId::new(),
            server,
            plan,
            destination,
            backup_type,
            created_by,
            now,
        );
        backup.rename(format!("{} backup", server_record.name()))?;
        backup.set_node_id(Some(server_record.node_id()));
        backup.set_server_name(server_record.name().to_owned());
        backup.set_server_owner(match server_record.owner() {
            ServerOwner::User(owner) => Some(owner),
            ServerOwner::Organization(_) => None,
        });
        self.backups.create(&backup).await?;
        let context = match (created_by, access_token) {
            (Some(user), Some(token)) => AuditContext::from_actor(
                domain_audit::Actor::user_with_token(user, user.to_string(), None, token),
            ),
            (Some(user), None) => AuditContext::user(user),
            (None, _) => AuditContext::system("backup-scheduler", Some("scheduled_backup")),
        };
        let draft = scoped_to_server(
            context
                .draft(AuditEvent::ServerBackupRequested, now)
                .with_outcome(AuditOutcome::Pending)
                .with_subject(backup_subject(&backup)?)
                .with_properties(json!({
                    "backup_id": backup.id().to_string(),
                    "backup_type": backup.backup_type().as_str(),
                    "destination_id": destination.to_string(),
                    "plan_id": plan.map(|id| id.to_string()),
                    "server_id": server.to_string(),
                })),
            Some(&server_record),
        );
        self.audit.append(&draft).await?;
        self.start_backup_job(&mut backup, created_by, access_token)
            .await?;
        Ok(backup)
    }

    /// Complete a backup with its archive path and size, then apply rotation.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown backup and propagates
    /// storage or audit failures.
    pub async fn complete_backup(
        &self,
        id: BackupId,
        archive_path: String,
        size_bytes: u64,
        actor: impl Into<AuditContext>,
    ) -> Result<Backup, DomainError> {
        let context: AuditContext = actor.into();
        let mut backup = self
            .backups
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("backup"))?;
        let previous_status = backup_status_name(backup.status());
        let archive = archive_path.clone();
        backup.mark_successful(archive_path, size_bytes);
        self.backups.update(&backup).await?;
        let server_record = self.servers.find_by_id(backup.server_id()).await?;
        let changes: Vec<FieldChange> = FieldChange::diff(
            "status",
            Some(json!(previous_status)),
            Some(json!("successful")),
        )
        .into_iter()
        .collect();
        let draft = scoped_to_server(
            context
                .draft(AuditEvent::ServerBackupSucceeded, jiff::Timestamp::now())
                .with_outcome(AuditOutcome::Success)
                .with_subject(backup_subject(&backup)?)
                .with_changes(changes)
                .with_properties(json!({
                    "backup_id": backup.id().to_string(),
                    "server_id": backup.server_id().to_string(),
                    "archive_path": archive,
                    "size_bytes": size_bytes,
                })),
            server_record.as_ref(),
        );
        self.audit.append(&draft).await?;
        self.rotate(backup.server_id()).await?;
        self.record_activity(
            backup.created_by(),
            None,
            AuditEvent::ServerBackupComplete,
            backup.server_id(),
            serde_json::json!({
                "backup": backup.id().to_string(),
                "size_bytes": backup.size_bytes(),
            }),
        )
        .await?;
        self.notify_backup_completed(&backup).await;
        Ok(backup)
    }

    /// Record a failed backup.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown backup and propagates
    /// storage or audit failures.
    pub async fn fail_backup(
        &self,
        id: BackupId,
        reason: String,
        actor: impl Into<AuditContext>,
    ) -> Result<Backup, DomainError> {
        let context: AuditContext = actor.into();
        let mut backup = self
            .backups
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("backup"))?;
        let previous_status = backup_status_name(backup.status());

        backup.mark_failed(reason.clone());
        self.backups.update(&backup).await?;
        let server_record = self.servers.find_by_id(backup.server_id()).await?;
        let changes: Vec<FieldChange> = FieldChange::diff(
            "status",
            Some(json!(previous_status)),
            Some(json!("failed")),
        )
        .into_iter()
        .collect();
        let draft = scoped_to_server(
            context
                .draft(AuditEvent::ServerBackupFailed, jiff::Timestamp::now())
                .with_outcome(AuditOutcome::Failure)
                .with_subject(backup_subject(&backup)?)
                .with_changes(changes)
                .with_properties(json!({
                    "backup_id": backup.id().to_string(),
                    "server_id": backup.server_id().to_string(),
                    "reason": reason,
                })),
            server_record.as_ref(),
        );
        self.audit.append(&draft).await?;
        Ok(backup)
    }

    /// Delete the oldest backups beyond every plan's rotation count.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn rotate(&self, server: ServerId) -> Result<Vec<BackupId>, DomainError> {
        let backups = self.backups.list_by_server(server).await?;
        let mut deleted = Vec::new();
        for plan in self.plans.list().await? {
            let members: Vec<Backup> = backups
                .iter()
                .filter(|backup| backup.plan_id() == Some(plan.id()))
                .cloned()
                .collect();
            for id in plan_rotation_with_chains(
                &members,
                plan.rotation(),
                plan.chain_rotation(),
                plan.incremental_rotation(),
            ) {
                self.backups.delete(id).await?;
                deleted.push(id);
            }
        }
        Ok(deleted)
    }

    /// Restore a server from a completed backup.
    ///
    /// The server enters `restoring_backup` and the worker restores the archive
    /// on the node, returning the server to running or recording the failure.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown backup or server,
    /// [`DomainError::Conflict`] when the backup did not succeed,
    /// [`DomainError::Conflict`] when the server cannot enter restoring, and
    /// propagates storage, queue, or audit failures.
    #[expect(
        clippy::too_many_lines,
        reason = "restore validates the backup, transitions the server, records the restore and task, and audits both outcomes"
    )]
    pub async fn restore(
        &self,
        id: BackupId,
        actor: impl Into<AuditContext>,
    ) -> Result<Backup, DomainError> {
        let context: AuditContext = actor.into();
        let backup = self
            .backups
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("backup"))?;
        if *backup.status() != BackupStatus::Successful {
            return Err(DomainError::conflict(
                "only a successful backup can be restored",
            ));
        }
        let archive = backup
            .archive_path()
            .ok_or_else(|| DomainError::conflict("the backup has no archive"))?
            .to_owned();
        let mut server = self
            .servers
            .find_by_id(backup.server_id())
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        Self::ensure_restoreable(&server)?;
        server.begin_restore()?;
        let now = self.clock.now();
        let mut restore = RestoreRecord::pending(
            RestoreId::new(),
            server.id(),
            Some(id),
            backup.host_id(),
            Some(archive.clone()),
            false,
            now,
        );
        restore.set_destination_id(backup.destination_id());
        self.restores.create(&restore).await?;
        let mut task = domain_operations::Task::queued(
            domain_operations::TaskId::new(),
            domain_operations::TaskType::Restore,
            domain_operations::TaskSubject::Server(server.id()),
            None,
            now,
        );
        self.tasks.create(&task).await?;
        self.servers.update(&server).await?;
        let subject = backup_subject(&backup)?;
        let requested = scoped_to_server(
            context
                .draft(AuditEvent::ServerRestoreRequested, jiff::Timestamp::now())
                .with_outcome(AuditOutcome::Pending)
                .with_subject(subject.clone())
                .with_properties(json!({
                    "backup_id": id.to_string(),
                    "server_id": server.id().to_string(),
                    "archive_path": archive.clone(),
                })),
            Some(&server),
        );
        self.audit.append(&requested).await?;
        if let Err(error) = self
            .jobs
            .enqueue(Job::Restore {
                server_id: server.id(),
                backup_id: Some(id.as_uuid()),
                archive: archive.clone(),
            })
            .await
        {
            let reason = error.to_string();
            let _ = server.fail_restore(reason.clone());
            let _ = self.servers.update(&server).await;
            let failed_at = self.clock.now();
            let _ = restore.fail(error.to_string(), failed_at);
            let _ = self.restores.update(&restore).await;
            let _ = task.start(failed_at);
            let _ = task.fail(error.to_string(), failed_at);
            let _ = self.tasks.update(&task).await;
            self.notify_restore(&server, Err(reason)).await;
            let failed = scoped_to_server(
                context
                    .draft(AuditEvent::ServerRestoreFailed, now)
                    .with_outcome(AuditOutcome::Failure)
                    .with_subject(subject)
                    .with_properties(json!({
                        "backup_id": id.to_string(),
                        "server_id": server.id().to_string(),
                        "archive_path": archive,
                        "reason": error.to_string(),
                    })),
                Some(&server),
            );
            self.audit.append(&failed).await?;
            return Err(error);
        }
        self.record_activity(
            backup.created_by(),
            context.actor().token_id(),
            AuditEvent::ServerBackupRestore,
            backup.server_id(),
            serde_json::json!({ "backup": id.to_string() }),
        )
        .await?;
        Ok(backup)
    }

    /// A server's backup history.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn server_history(&self, server: ServerId) -> Result<Vec<Backup>, DomainError> {
        self.backups.list_by_server(server).await
    }

    /// The master backup history across servers.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn master_history(&self) -> Result<Vec<BackupHistoryEntry>, DomainError> {
        let servers = self.servers.list().await?;
        let backups = self.backups.list_all().await?;
        Ok(backups
            .into_iter()
            .map(|backup| {
                let server_name = servers
                    .iter()
                    .find(|server| server.id() == backup.server_id())
                    .map_or_else(String::new, |server| server.name().to_owned());
                BackupHistoryEntry {
                    backup,
                    server_name,
                }
            })
            .collect())
    }

    /// Record a panel database backup.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank location.
    pub async fn record_panel_backup(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        location: String,
        size_bytes: u64,
        now: jiff::Timestamp,
    ) -> Result<PanelDatabaseBackup, DomainError> {
        let record = PanelDatabaseBackup::new(location, size_bytes, now)?;
        self.backups.record_panel_backup(&record).await?;
        self.record_admin_activity(
            actor,
            access_token,
            AuditEvent::AdminPanelBackupCreated,
            serde_json::json!({
                "location": &record.location,
                "size_bytes": record.size_bytes,
            }),
        )
        .await?;
        Ok(record)
    }

    /// Every panel database backup.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn panel_backups(&self) -> Result<Vec<PanelDatabaseBackup>, DomainError> {
        self.backups.list_panel_backups().await
    }

    /// Whether a backup can be restored now.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown backup and
    /// [`DomainError::Conflict`] when the backup did not succeed.
    pub async fn ensure_restorable(&self, id: BackupId) -> Result<Backup, DomainError> {
        let backup = self
            .backups
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("backup"))?;
        if !matches!(backup.status(), BackupStatus::Successful) {
            return Err(DomainError::conflict(
                "only a successful backup can be restored",
            ));
        }
        Ok(backup)
    }

    /// Remove a server's backups, optionally keeping successful ones.
    ///
    /// A kept backup is marked orphaned and keeps the server's name so the
    /// owner can still list and restore it.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn delete_for_server(
        &self,
        server: ServerId,
        keep_successful: bool,
        access_token: Option<ApiKeyId>,
    ) -> Result<u64, DomainError> {
        let server_name = self
            .servers
            .find_by_id(server)
            .await?
            .map(|stored| stored.name().to_owned());
        let mut removed = 0;
        let mut changed = false;
        for mut backup in self.backups.list_by_server(server).await? {
            if keep_successful && backup.is_successful() {
                if backup.server_name().is_none()
                    && let Some(name) = &server_name
                {
                    backup.set_server_name(name.clone());
                }
                backup.mark_orphaned();
                self.backups.update(&backup).await?;
                changed = true;
                continue;
            }
            self.backups.delete(backup.id()).await?;
            removed += 1;
            changed = true;
        }
        if changed {
            self.record_activity(
                None,
                access_token,
                AuditEvent::ServerBackupDelete,
                server,
                serde_json::json!({
                    "keep_successful": keep_successful,
                    "removed": removed,
                }),
            )
            .await?;
        }
        Ok(removed)
    }

    fn create_gate(&self, server: ServerId) -> Arc<tokio::sync::Mutex<()>> {
        let mut gates = self
            .create_gates
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        gates
            .entry(server)
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    }

    async fn record_activity(
        &self,
        actor: Option<UserId>,
        access_token: Option<ApiKeyId>,
        event: AuditEvent,
        server: ServerId,
        properties: serde_json::Value,
    ) -> Result<(), DomainError> {
        let context = activity_context(actor, access_token);
        let draft = context
            .activity(event, self.clock.now())
            .with_server(server)
            .with_subject(AuditSubject::server(server, None))
            .with_properties(properties);
        self.audit.append_activity(&draft).await.map(|_| ())
    }

    async fn record_admin_activity(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        event: AuditEvent,
        properties: serde_json::Value,
    ) -> Result<(), DomainError> {
        let context = activity_context(Some(actor), access_token);
        let draft = context
            .draft(event, self.clock.now())
            .with_outcome(AuditOutcome::Success)
            .with_subject(AuditSubject::user(actor, None))
            .with_properties(properties);
        self.audit.append(&draft).await.map(|_| ())
    }

    fn encrypt_configuration(
        &self,
        configuration: &BTreeMap<String, String>,
    ) -> Result<String, DomainError> {
        let document = serde_json::to_string(configuration)
            .map_err(|error| DomainError::validation("configuration", error.to_string()))?;
        self.cipher.encrypt(&document)
    }

    fn decrypt_configuration(
        &self,
        host: &BackupHost,
    ) -> Result<BTreeMap<String, String>, DomainError> {
        let document = self.cipher.decrypt(host.configuration_ciphertext())?;
        serde_json::from_str(&document)
            .map_err(|error| DomainError::validation("configuration", error.to_string()))
    }

    fn ensure_nodes_accessible(actor: &BackupActor, nodes: &[NodeId]) -> Result<(), DomainError> {
        if let Some(allowed) = &actor.allowed_nodes
            && nodes.iter().any(|node| !allowed.contains(node))
        {
            return Err(DomainError::Forbidden);
        }
        Ok(())
    }

    fn host_visible_to(actor: &BackupActor, host: &BackupHost) -> bool {
        host.is_global() || host.nodes().iter().any(|node| actor.may_access_node(*node))
    }

    /// The decrypted configuration of a host, with secret keys removed.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the stored configuration does
    /// not decrypt or parse.
    pub fn reveal_configuration(
        &self,
        host: &BackupHost,
    ) -> Result<BTreeMap<String, String>, DomainError> {
        Ok(redact_configuration(&self.decrypt_configuration(host)?))
    }

    /// Register a backup host.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for a non-administrator or an
    /// inaccessible node association, and [`DomainError::Validation`] for a
    /// blank name, blank schema, or configuration that fails to encrypt.
    pub async fn create_host(
        &self,
        actor: &BackupActor,
        new: NewBackupHost,
    ) -> Result<BackupHost, DomainError> {
        if !actor.is_admin {
            return Err(DomainError::Forbidden);
        }
        let schema = BackupHostSchema::parse(&new.schema)?;
        self.ensure_schema_available(&schema)?;
        Self::ensure_nodes_accessible(actor, &new.nodes)?;
        let ciphertext = self.encrypt_configuration(&new.configuration)?;
        let host = BackupHost::new(BackupHostId::new(), new.name, schema, ciphertext, new.nodes)?;
        self.hosts.create(&host).await?;
        self.record_admin_activity(
            actor.user_id,
            actor.access_token,
            AuditEvent::AdminBackupHostCreated,
            serde_json::json!({
                "host": host.id().to_string(),
                "name": host.name(),
            }),
        )
        .await?;
        Ok(host)
    }

    /// Every backup host the administrator may see.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for a non-administrator.
    pub async fn list_hosts(&self, actor: &BackupActor) -> Result<Vec<BackupHost>, DomainError> {
        if !actor.is_admin {
            return Err(DomainError::Forbidden);
        }
        Ok(self
            .hosts
            .list()
            .await?
            .into_iter()
            .filter(|host| Self::host_visible_to(actor, host))
            .collect())
    }

    /// One backup host.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for a non-administrator and
    /// [`DomainError::NotFound`] for an unknown or out-of-scope host.
    pub async fn host(
        &self,
        actor: &BackupActor,
        id: BackupHostId,
    ) -> Result<BackupHost, DomainError> {
        if !actor.is_admin {
            return Err(DomainError::Forbidden);
        }
        let host = self
            .hosts
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("backup host"))?;
        if !Self::host_visible_to(actor, &host) {
            return Err(DomainError::not_found("backup host"));
        }
        Ok(host)
    }

    /// Change a backup host.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for a non-administrator or an
    /// inaccessible node association, [`DomainError::NotFound`] for an unknown
    /// host, and [`DomainError::Validation`] for invalid fields.
    pub async fn update_host(
        &self,
        actor: &BackupActor,
        id: BackupHostId,
        changes: BackupHostChanges,
    ) -> Result<BackupHost, DomainError> {
        let mut host = self.host(actor, id).await?;
        let before = backup_host_audit_json(&host);
        if let Some(nodes) = &changes.nodes {
            Self::ensure_nodes_accessible(actor, nodes)?;
        }
        if let Some(name) = changes.name {
            host.rename(name)?;
        }
        if let Some(schema) = changes.schema {
            let schema = BackupHostSchema::parse(&schema)?;
            self.ensure_schema_available(&schema)?;
            host.set_schema(schema);
        }
        if let Some(configuration) = changes.configuration {
            let ciphertext = self.encrypt_configuration(&configuration)?;
            host.set_configuration_ciphertext(ciphertext)?;
        }
        if let Some(nodes) = changes.nodes {
            host.set_nodes(nodes);
        }
        self.hosts.update(&host).await?;
        let after = backup_host_audit_json(&host);
        let changes = domain_audit::field_changes(&before, &after);
        if !changes.is_empty() {
            let draft = actor
                .audit_context()
                .draft(AuditEvent::AdminBackupHostUpdated, self.clock.now())
                .with_outcome(AuditOutcome::Success)
                .with_subject(AuditSubject::user(actor.user_id, None))
                .with_changes(changes)
                .with_properties(json!({ "host": host.id().to_string() }));
            self.audit.append(&draft).await?;
        }
        Ok(host)
    }

    /// Delete a backup host.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for a non-administrator and
    /// [`DomainError::NotFound`] for an unknown host.
    pub async fn delete_host(
        &self,
        actor: &BackupActor,
        id: BackupHostId,
    ) -> Result<(), DomainError> {
        let _ = self.host(actor, id).await?;
        self.hosts.delete(id).await?;
        self.record_admin_activity(
            actor.user_id,
            actor.access_token,
            AuditEvent::AdminBackupHostDeleted,
            serde_json::json!({ "host": id.to_string() }),
        )
        .await
    }

    /// The backup selection and throttle settings.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn backup_settings(&self) -> Result<BackupSettings, DomainError> {
        self.settings.load().await
    }

    /// Replace the backup selection and throttle settings.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for a non-administrator.
    pub async fn save_backup_settings(
        &self,
        actor: &BackupActor,
        settings: BackupSettings,
    ) -> Result<BackupSettings, DomainError> {
        if !actor.is_admin {
            return Err(DomainError::Forbidden);
        }
        self.settings.save(&settings).await?;
        self.record_admin_activity(
            actor.user_id,
            actor.access_token,
            AuditEvent::AdminBackupSettingsUpdated,
            serde_json::json!({
                "random_host_selection": settings.random_host_selection(),
                "throttled": settings.throttle().is_some(),
            }),
        )
        .await?;
        Ok(settings)
    }

    /// Mark every backup left in progress past the configured prune age as
    /// failed with zero bytes so it can be deleted.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn prune_stale_backups(&self) -> Result<Vec<Backup>, DomainError> {
        let settings = self.settings.load().await?;
        let age = jiff::SignedDuration::from_secs(
            i64::try_from(settings.prune_age_seconds()).unwrap_or(i64::MAX),
        );
        let cutoff = self.clock.now() - age;
        let mut pruned = Vec::new();
        for mut backup in self.backups.list_all().await? {
            if !backup.is_in_progress() || backup.created_at() >= cutoff {
                continue;
            }
            backup.mark_failed("the backup stayed in progress beyond the prune age");
            self.backups.update(&backup).await?;
            self.record_activity(
                backup.created_by(),
                None,
                AuditEvent::ServerBackupFail,
                backup.server_id(),
                serde_json::json!({
                    "backup": backup.id().to_string(),
                    "reason": "pruned",
                }),
            )
            .await?;
            pruned.push(backup);
        }
        Ok(pruned)
    }

    fn node_safe_configuration(
        &self,
        schema: &str,
        configuration: &BTreeMap<String, String>,
        location: &str,
        purpose: StorePurpose,
    ) -> Result<BTreeMap<String, String>, DomainError> {
        if schema != "s3" {
            return Ok(configuration.clone());
        }
        let access = self
            .storage_access
            .as_ref()
            .ok_or_else(|| DomainError::unavailable("backup storage access"))?;
        let mut node = BTreeMap::new();
        for key in ["endpoint", "bucket", "region"] {
            if let Some(value) = configuration.get(key) {
                node.insert(key.to_owned(), value.clone());
            }
        }
        match purpose {
            StorePurpose::Create => {}
            StorePurpose::Upload => {
                let url =
                    access.presign_upload(configuration, location, PART_URL_EXPIRY_SECONDS)?;
                node.insert("presigned_put_url".to_owned(), url);
            }
            StorePurpose::Download => {
                let url =
                    access.presign_download(configuration, location, PART_URL_EXPIRY_SECONDS)?;
                node.insert("presigned_get_url".to_owned(), url);
            }
            StorePurpose::Delete => {
                let url =
                    access.presign_delete(configuration, location, PART_URL_EXPIRY_SECONDS)?;
                node.insert("presigned_delete_url".to_owned(), url);
            }
        }
        Ok(node)
    }

    fn node_store_for_host(
        &self,
        host: &BackupHost,
        location: &str,
        purpose: StorePurpose,
    ) -> Result<BackupStore, DomainError> {
        let configuration = self.decrypt_configuration(host)?;
        let schema = host.schema().as_str();
        Ok(BackupStore {
            schema: schema.to_owned(),
            configuration: self.node_safe_configuration(
                schema,
                &configuration,
                location,
                purpose,
            )?,
            location: location.to_owned(),
        })
    }

    fn node_store_for_destination(
        &self,
        destination: &BackupServer,
        location: &str,
        purpose: StorePurpose,
    ) -> Result<BackupStore, DomainError> {
        let credentials = destination
            .credentials_ciphertext()
            .map(|ciphertext| self.cipher.decrypt(ciphertext))
            .transpose()?;
        let configuration = destination.store_configuration(credentials.as_deref());
        let schema = destination.store_schema();
        Ok(BackupStore {
            schema: schema.to_owned(),
            configuration: self.node_safe_configuration(
                schema,
                &configuration,
                location,
                purpose,
            )?,
            location: location.to_owned(),
        })
    }

    async fn node_store(
        &self,
        backup: &Backup,
        location: &str,
        purpose: StorePurpose,
    ) -> Result<BackupStore, DomainError> {
        if let Some(host_id) = backup.host_id() {
            let host = self
                .hosts
                .find_by_id(host_id)
                .await?
                .ok_or_else(|| DomainError::not_found("backup host"))?;
            return self.node_store_for_host(&host, location, purpose);
        }
        if let Some(destination_id) = backup.destination_id() {
            let destination = self
                .destinations
                .find_by_id(destination_id)
                .await?
                .ok_or_else(|| DomainError::not_found("backup server"))?;
            return self.node_store_for_destination(&destination, location, purpose);
        }
        Err(DomainError::conflict(
            "the backup has no storage destination",
        ))
    }

    async fn restore_store(&self, restore: &RestoreRecord) -> Result<BackupStore, DomainError> {
        let archive = restore
            .archive()
            .ok_or_else(|| DomainError::conflict("the restore has no archive"))?;
        if let Some(host_id) = restore.host_id() {
            let host = self
                .hosts
                .find_by_id(host_id)
                .await?
                .ok_or_else(|| DomainError::not_found("backup host"))?;
            return self.node_store_for_host(&host, archive, StorePurpose::Download);
        }
        if let Some(destination_id) = restore.destination_id() {
            let destination = self
                .destinations
                .find_by_id(destination_id)
                .await?
                .ok_or_else(|| DomainError::not_found("backup server"))?;
            return self.node_store_for_destination(&destination, archive, StorePurpose::Download);
        }
        Err(DomainError::conflict("the restore has no source"))
    }

    async fn start_backup_job(
        &self,
        backup: &mut Backup,
        created_by: Option<UserId>,
        access_token: Option<ApiKeyId>,
    ) -> Result<(), DomainError> {
        if let Err(error) = self
            .jobs
            .enqueue(Job::Backup {
                backup_id: backup.id().as_uuid(),
            })
            .await
        {
            backup.mark_failed(error.to_string());
            self.backups.update(backup).await?;
            self.record_activity(
                created_by,
                access_token,
                AuditEvent::ServerBackupFail,
                backup.server_id(),
                serde_json::json!({
                    "backup": backup.id().to_string(),
                    "reason": error.to_string(),
                }),
            )
            .await?;
            return Err(error);
        }
        Ok(())
    }

    async fn authorize_server(
        &self,
        actor: &BackupActor,
        server_id: ServerId,
        permission: ServerPermission,
    ) -> Result<Server, DomainError> {
        let server = self
            .servers
            .find_by_id(server_id)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        if !actor.may_access_node(server.node_id()) {
            return Err(DomainError::not_found("server"));
        }
        if actor.is_admin {
            return Ok(server);
        }
        if let Some(access) = &actor.server_access {
            access.require(permission)?;
            return Ok(server);
        }
        if server.owner() == ServerOwner::User(actor.user_id) {
            return Ok(server);
        }
        Err(DomainError::not_found("server"))
    }

    async fn authorize_backup(
        &self,
        actor: &BackupActor,
        id: BackupId,
        permission: ServerPermission,
    ) -> Result<Backup, DomainError> {
        let backup = self.backup_record(id).await?;
        if actor.is_admin {
            return Ok(backup);
        }
        if let Some(server) = self.servers.find_by_id(backup.server_id()).await? {
            if !actor.may_access_node(server.node_id()) {
                return Err(DomainError::not_found("backup"));
            }
            if let Some(access) = &actor.server_access {
                access.require(permission)?;
                return Ok(backup);
            }
            if server.owner() == ServerOwner::User(actor.user_id) {
                return Ok(backup);
            }
            return Err(DomainError::not_found("backup"));
        }
        let owned = backup.server_owner() == Some(actor.user_id)
            || backup.created_by() == Some(actor.user_id);
        if owned {
            Ok(backup)
        } else {
            Err(DomainError::not_found("backup"))
        }
    }

    /// Read one backup record without an authorization check.
    ///
    /// Callers at the HTTP boundary authorize before exposing the record.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown backup.
    pub async fn backup_record(&self, id: BackupId) -> Result<Backup, DomainError> {
        self.backups
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("backup"))
    }

    /// One backup, authorized for reading.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown or invisible backup
    /// and [`DomainError::Forbidden`] when the caller lacks backup read.
    pub async fn backup(&self, actor: &BackupActor, id: BackupId) -> Result<Backup, DomainError> {
        self.authorize_backup(actor, id, ServerPermission::BackupRead)
            .await
    }

    async fn effective_throttle(
        &self,
        settings: &BackupSettings,
    ) -> Result<Option<BackupThrottle>, DomainError> {
        if let Some(panel) = &self.panel_settings {
            let panel_settings = panel.load_panel_settings().await?;
            let limit = panel_settings.backup_throttle_limit();
            if limit > 0 {
                let minutes = u64::from(panel_settings.backup_throttle_period_minutes().max(1));
                return Ok(Some(BackupThrottle::new(
                    limit,
                    minutes.saturating_mul(60),
                )?));
            }
        }
        Ok(settings.throttle())
    }

    async fn check_throttle(
        &self,
        server: ServerId,
        throttle: Option<BackupThrottle>,
    ) -> Result<(), DomainError> {
        let Some(throttle) = throttle else {
            return Ok(());
        };
        let now = self.clock.now();
        let window = jiff::SignedDuration::from_secs(
            i64::try_from(throttle.period_seconds()).unwrap_or(i64::MAX),
        );
        let cutoff = now - window;
        let recent: Vec<jiff::Timestamp> = self
            .backups
            .list_by_server(server)
            .await?
            .into_iter()
            .map(|backup| backup.created_at())
            .filter(|created| *created > cutoff)
            .collect();
        let limit = usize::try_from(throttle.limit()).unwrap_or(usize::MAX);
        if recent.len() >= limit {
            let oldest = recent.iter().min().copied().unwrap_or(now);
            let retry = (oldest + window).as_second() - now.as_second();
            return Err(DomainError::rate_limited(
                u64::try_from(retry.max(1)).unwrap_or(1),
            ));
        }
        Ok(())
    }

    async fn select_host(
        &self,
        node: NodeId,
        settings: &BackupSettings,
    ) -> Result<BackupHost, DomainError> {
        let hosts = self.hosts.list().await?;
        let eligible = eligible_hosts(&hosts, node, settings.random_host_selection())?;
        eligible.first().map(|host| (*host).clone()).ok_or_else(|| {
            DomainError::conflict("no backup host is available for the server's node")
        })
    }

    /// Request a backup through the node's selected backup host.
    ///
    /// Creates are serialized per server so a concurrent request sees the
    /// first request's backup in the count. The server's backup limit and the
    /// configured throttle apply. A node failure records the backup as failed
    /// and returns it.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server,
    /// [`DomainError::Forbidden`] without backup create permission,
    /// [`DomainError::Conflict`] when the limit is reached, the limit is zero,
    /// no host is available, or the server has no instance, and
    /// [`DomainError::RateLimited`] when the throttle refuses the request.
    pub async fn create_hosted_backup(
        &self,
        actor: &BackupActor,
        server_id: ServerId,
        request: NewHostedBackup,
        scheduled: bool,
    ) -> Result<Backup, DomainError> {
        let server = self
            .authorize_server(actor, server_id, ServerPermission::BackupCreate)
            .await?;
        self.create_hosted_backup_for(HostedBackupSpec {
            server,
            created_by: Some(actor.user_id),
            access_token: actor.access_token,
            request,
            scheduled,
            plan_id: None,
            backup_type: BackupType::Full,
            host_id: None,
            destination_id: None,
        })
        .await
    }

    /// Run one scheduled backup for `server_id` without a user actor.
    ///
    /// A suspended server is skipped and the skip is recorded.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server, and the same
    /// limit, host, and node failures as [`BackupService::create_hosted_backup`].
    pub async fn create_scheduled_backup(
        &self,
        server_id: ServerId,
    ) -> Result<Backup, DomainError> {
        let server = self
            .servers
            .find_by_id(server_id)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        let request = NewHostedBackup {
            name: format!("{} scheduled backup", server.name()),
            ignored_files: Vec::new(),
            lock: false,
            include_configuration: false,
        };
        self.create_hosted_backup_for(HostedBackupSpec {
            server,
            created_by: None,
            access_token: None,
            request,
            scheduled: true,
            plan_id: None,
            backup_type: BackupType::Full,
            host_id: None,
            destination_id: None,
        })
        .await
    }

    /// Run every backup plan whose cron matches now for its matching servers.
    ///
    /// A suspended server is skipped and the skip is recorded. A plan runs at
    /// most once per minute. Each created backup records its plan so rotation
    /// applies.
    ///
    /// # Errors
    ///
    /// Propagates storage failures. A failure to start one server's backup is
    /// logged and does not stop the other servers or plans.
    pub async fn run_due_scheduled_backups(&self) -> Result<Vec<Backup>, DomainError> {
        let now = self.clock.now();
        let minute = now.as_second() / 60;
        let plans = self.plans.list().await?;
        let servers = self.servers.list().await?;
        let mut created = Vec::new();
        for plan in plans {
            if !plan.matches_cron(now) {
                continue;
            }
            {
                let mut runs = self
                    .plan_runs
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                if runs.get(&plan.id()) == Some(&minute) {
                    continue;
                }
                runs.insert(plan.id(), minute);
            }
            let host = match plan.host_id() {
                Some(id) => {
                    if let Some(host) = self.hosts.find_by_id(id).await? {
                        Some(host)
                    } else {
                        tracing::warn!(
                            plan = %plan.id(),
                            host = %id,
                            "the plan's backup host no longer exists"
                        );
                        continue;
                    }
                }
                None => None,
            };
            let destination = match (plan.host_id(), plan.target()) {
                (None, Some(id)) => {
                    if let Some(destination) = self.destinations.find_by_id(id).await? {
                        Some(destination)
                    } else {
                        tracing::warn!(
                            plan = %plan.id(),
                            destination = %id,
                            "the plan's backup destination no longer exists"
                        );
                        continue;
                    }
                }
                _ => None,
            };
            for server in &servers {
                let matches = if let Some(host) = &host {
                    host.is_global() || host.associates_node(server.node_id())
                } else if let Some(destination) = &destination {
                    destination.is_allowed_for(server.node_id())
                } else {
                    false
                };
                if !matches {
                    continue;
                }
                let request = NewHostedBackup {
                    name: format!("{} scheduled backup", server.name()),
                    ignored_files: Vec::new(),
                    lock: false,
                    include_configuration: false,
                };
                match self
                    .create_hosted_backup_for(HostedBackupSpec {
                        server: server.clone(),
                        created_by: None,
                        access_token: None,
                        request,
                        scheduled: true,
                        plan_id: Some(plan.id()),
                        backup_type: plan.backup_type_at(now),
                        host_id: plan.host_id(),
                        destination_id: plan.target(),
                    })
                    .await
                {
                    Ok(backup) => created.push(backup),
                    Err(error) => tracing::warn!(
                        plan = %plan.id(),
                        server = %server.id(),
                        %error,
                        "the scheduled backup could not start"
                    ),
                }
            }
        }
        Ok(created)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "the hosted backup path handles skip recording, limits, host selection, and job enqueue in one flow"
    )]
    async fn create_hosted_backup_for(
        &self,
        spec: HostedBackupSpec,
    ) -> Result<Backup, DomainError> {
        let HostedBackupSpec {
            server,
            created_by,
            access_token,
            request,
            scheduled,
            plan_id,
            backup_type,
            host_id,
            destination_id,
        } = spec;
        let server_id = server.id();
        if scheduled && server.is_suspended() {
            let mut backup = Backup::skipped(
                BackupId::new(),
                server_id,
                plan_id,
                destination_id,
                host_id,
                request.name,
                self.clock.now(),
                "the server is suspended",
            );
            backup.set_node_id(Some(server.node_id()));
            backup.set_server_name(server.name().to_owned());
            backup.set_server_owner(match server.owner() {
                ServerOwner::User(owner) => Some(owner),
                ServerOwner::Organization(_) => None,
            });
            backup.set_backup_type(backup_type);
            self.backups.create(&backup).await?;
            self.record_activity(
                created_by,
                access_token,
                AuditEvent::ServerBackupSkip,
                server_id,
                serde_json::json!({
                    "backup": backup.id().to_string(),
                    "plan": plan_id.map(|id| id.to_string()),
                    "reason": "suspended",
                }),
            )
            .await?;
            return Ok(backup);
        }

        let gate = self.create_gate(server_id);
        let _guard = gate.lock().await;

        let settings = self.settings.load().await?;
        let throttle = self.effective_throttle(&settings).await?;
        self.check_throttle(server_id, throttle).await?;

        let limit = server.feature_limits().backups();
        if limit == 0 {
            return Err(DomainError::conflict("the server's backup limit is zero"));
        }
        let existing = self.backups.list_by_server(server_id).await?;
        let count = existing
            .iter()
            .filter(|backup| {
                !matches!(
                    backup.status(),
                    BackupStatus::Failed(_) | BackupStatus::Skipped(_)
                )
            })
            .count();
        if count >= usize::try_from(limit).unwrap_or(usize::MAX) {
            return Err(DomainError::conflict(
                "the server has reached its backup limit",
            ));
        }

        let document = if request.include_configuration {
            Some(ServerConfiguration::from_server(&server).to_json()?)
        } else {
            None
        };
        let now = self.clock.now();
        if host_id.is_none()
            && let Some(destination_id) = destination_id
        {
            let destination = self
                .destinations
                .find_by_id(destination_id)
                .await?
                .ok_or_else(|| DomainError::not_found("backup server"))?;
            if !destination.is_allowed_for(server.node_id()) {
                return Err(DomainError::conflict(
                    "the destination is not allowed for the server's node",
                ));
            }
            let mut backup = Backup::new(
                BackupId::new(),
                server.id(),
                plan_id,
                destination.id(),
                backup_type,
                created_by,
                now,
            );
            backup.rename(request.name)?;
            backup.set_node_id(Some(server.node_id()));
            backup.set_server_name(server.name().to_owned());
            backup.set_server_owner(match server.owner() {
                ServerOwner::User(owner) => Some(owner),
                ServerOwner::Organization(_) => None,
            });
            backup.set_ignored_files(request.ignored_files.clone());
            backup.set_include_configuration(request.include_configuration);
            backup.set_configuration(document);
            backup.set_locked(request.lock);
            backup.set_scheduled(scheduled);
            self.backups.create(&backup).await?;
            self.record_activity(
                created_by,
                access_token,
                AuditEvent::ServerBackupCreate,
                server.id(),
                serde_json::json!({
                    "backup": backup.id().to_string(),
                    "destination": destination.id().to_string(),
                    "plan": plan_id.map(|id| id.to_string()),
                    "scheduled": scheduled,
                }),
            )
            .await?;
            self.start_backup_job(&mut backup, created_by, access_token)
                .await?;
            return Ok(backup);
        }

        let host = match host_id {
            Some(id) => self
                .hosts
                .find_by_id(id)
                .await?
                .ok_or_else(|| DomainError::not_found("backup host"))?,
            None => self.select_host(server.node_id(), &settings).await?,
        };
        let mut backup = Backup::new_hosted(
            BackupId::new(),
            server.id(),
            host.id(),
            request.name,
            created_by,
            now,
        )?;
        backup.set_plan_id(plan_id);
        backup.set_backup_type(backup_type);
        backup.set_node_id(Some(server.node_id()));
        backup.set_server_name(server.name().to_owned());
        backup.set_server_owner(match server.owner() {
            ServerOwner::User(owner) => Some(owner),
            ServerOwner::Organization(_) => None,
        });
        backup.set_ignored_files(request.ignored_files.clone());
        backup.set_include_configuration(request.include_configuration);
        backup.set_configuration(document);
        backup.set_locked(request.lock);
        backup.set_scheduled(scheduled);
        self.backups.create(&backup).await?;
        self.record_activity(
            created_by,
            access_token,
            AuditEvent::ServerBackupCreate,
            server.id(),
            serde_json::json!({
                "backup": backup.id().to_string(),
                "host": host.id().to_string(),
                "scheduled": scheduled,
            }),
        )
        .await?;
        self.start_backup_job(&mut backup, created_by, access_token)
            .await?;
        Ok(backup)
    }

    /// Run a queued hosted backup on its node.
    ///
    /// Idempotent: a retried job for a backup that already has an outcome does
    /// nothing.
    ///
    /// # Errors
    ///
    /// Propagates storage failures and node failures recorded on the backup.
    #[expect(
        clippy::too_many_lines,
        reason = "the backup job rebuilds the spec, runs the node call, and records the outcome"
    )]
    pub async fn run_backup(&self, backup_id: BackupId) -> Result<(), DomainError> {
        let mut backup = self
            .backups
            .find_by_id(backup_id)
            .await?
            .ok_or_else(|| DomainError::not_found("backup"))?;
        if !backup.is_in_progress() {
            return Ok(());
        }
        if backup.is_dispatched() {
            return Ok(());
        }
        let server = self
            .servers
            .find_by_id(backup.server_id())
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        let instance = InstanceRef::parse(
            server.kind().as_str(),
            server
                .provider_id()
                .ok_or_else(|| DomainError::conflict("the server has no instance on its node"))?,
        )?;
        let store = if backup.host_id().is_some() {
            self.node_store(&backup, "", StorePurpose::Create).await?
        } else if let Some(destination_id) = backup.destination_id() {
            let destination = self
                .destinations
                .find_by_id(destination_id)
                .await?
                .ok_or_else(|| DomainError::not_found("backup server"))?;
            let location = backup.archive_path().map_or_else(
                || destination.archive_location(server.id(), backup.id()),
                ToOwned::to_owned,
            );
            self.node_store_for_destination(&destination, &location, StorePurpose::Create)?
        } else {
            return Err(DomainError::conflict(
                "the backup has no storage destination",
            ));
        };
        let configuration = match backup.configuration() {
            Some(document) if backup.include_configuration() => serde_json::to_vec(document)
                .map_err(|error| DomainError::validation("configuration", error.to_string()))?,
            _ => Vec::new(),
        };
        let name = if backup.name().trim().is_empty() {
            format!("{} backup", backup.id())
        } else {
            backup.name().to_owned()
        };
        let spec = CreateBackupSpec {
            backup_id: backup.id().to_string(),
            name,
            ignored_files: backup.ignored_files().to_vec(),
            include_configuration: backup.include_configuration(),
            configuration,
            store,
        };
        let created_by = backup.created_by();
        backup.mark_dispatched(self.clock.now());
        self.backups.update(&backup).await?;
        match self
            .gateway
            .create_backup(server.node_id(), &instance, &spec)
            .await
        {
            Ok(archive) => {
                if archive.status == "successful" {
                    let completed_at = if archive.completed_at_unix_ms > 0 {
                        jiff::Timestamp::from_millisecond(archive.completed_at_unix_ms)
                            .unwrap_or_else(|_| self.clock.now())
                    } else {
                        self.clock.now()
                    };
                    backup.complete_success(
                        archive.location,
                        archive.size_bytes,
                        archive.checksum,
                        completed_at,
                    );
                    self.backups.update(&backup).await?;
                    self.rotate(server.id()).await?;
                    self.record_activity(
                        created_by,
                        None,
                        AuditEvent::ServerBackupComplete,
                        server.id(),
                        serde_json::json!({
                            "backup": backup.id().to_string(),
                            "size_bytes": backup.size_bytes(),
                        }),
                    )
                    .await?;
                    self.notify_backup_completed(&backup).await;
                } else if archive.status == "failed" {
                    backup.mark_failed("the node reported a failed backup");
                    self.backups.update(&backup).await?;
                    self.record_activity(
                        created_by,
                        None,
                        AuditEvent::ServerBackupFail,
                        server.id(),
                        serde_json::json!({ "backup": backup.id().to_string() }),
                    )
                    .await?;
                }
            }
            Err(error) => {
                backup.mark_failed(error.to_string());
                self.backups.update(&backup).await?;
                self.record_activity(
                    created_by,
                    None,
                    AuditEvent::ServerBackupFail,
                    server.id(),
                    serde_json::json!({
                        "backup": backup.id().to_string(),
                        "reason": error.to_string(),
                    }),
                )
                .await?;
            }
        }
        Ok(())
    }

    /// Report the node's completion outcome for a backup.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown backup and
    /// [`DomainError::Conflict`] when the backup already has an outcome.
    pub async fn report_completion(
        &self,
        id: BackupId,
        report: BackupCompletionReport,
    ) -> Result<Backup, DomainError> {
        let mut backup = self.backup_record(id).await?;
        if !backup.is_in_progress() {
            return Err(DomainError::conflict(
                "the backup completion was already reported",
            ));
        }
        let actor = backup.created_by();
        if report.success {
            if let Some(host_id) = backup.host_id()
                && let Some(host) = self.hosts.find_by_id(host_id).await?
                && *host.schema() == BackupHostSchema::S3
                && backup.configuration().is_none()
                && let Some(server) = self.servers.find_by_id(backup.server_id()).await?
            {
                backup
                    .set_configuration(Some(ServerConfiguration::from_server(&server).to_json()?));
            }
            let completed_at = report.completed_at.unwrap_or_else(|| self.clock.now());
            backup.complete_success(
                report.location,
                report.size_bytes,
                report.checksum,
                completed_at,
            );
            self.backups.update(&backup).await?;
            self.rotate(backup.server_id()).await?;
            self.record_activity(
                actor,
                None,
                AuditEvent::ServerBackupComplete,
                backup.server_id(),
                serde_json::json!({
                    "backup": backup.id().to_string(),
                    "size_bytes": backup.size_bytes(),
                }),
            )
            .await?;
            self.notify_backup_completed(&backup).await;
        } else {
            backup.mark_failed(
                report
                    .reason
                    .unwrap_or_else(|| "the node reported a failed backup".to_owned()),
            );
            self.backups.update(&backup).await?;
            self.record_activity(
                actor,
                None,
                AuditEvent::ServerBackupFail,
                backup.server_id(),
                serde_json::json!({ "backup": backup.id().to_string() }),
            )
            .await?;
        }
        Ok(backup)
    }

    /// Rename a backup.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible backup,
    /// [`DomainError::Forbidden`] without backup delete permission, and
    /// [`DomainError::Validation`] for a blank name.
    pub async fn rename_backup(
        &self,
        actor: &BackupActor,
        id: BackupId,
        name: String,
    ) -> Result<Backup, DomainError> {
        let mut backup = self
            .authorize_backup(actor, id, ServerPermission::BackupDelete)
            .await?;
        let previous = backup.name().to_owned();
        backup.rename(name.clone())?;
        self.backups.update(&backup).await?;
        self.record_activity(
            Some(actor.user_id),
            actor.access_token,
            AuditEvent::ServerBackupRename,
            backup.server_id(),
            serde_json::json!({
                "backup": backup.id().to_string(),
                "from": previous,
                "to": name,
            }),
        )
        .await?;
        Ok(backup)
    }

    /// Lock or unlock a backup.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible backup and
    /// [`DomainError::Forbidden`] without backup delete permission.
    pub async fn set_backup_lock(
        &self,
        actor: &BackupActor,
        id: BackupId,
        locked: bool,
    ) -> Result<Backup, DomainError> {
        let mut backup = self
            .authorize_backup(actor, id, ServerPermission::BackupDelete)
            .await?;
        backup.set_locked(locked);
        self.backups.update(&backup).await?;
        let event = if locked {
            AuditEvent::ServerBackupLock
        } else {
            AuditEvent::ServerBackupUnlock
        };
        self.record_activity(
            Some(actor.user_id),
            actor.access_token,
            event,
            backup.server_id(),
            serde_json::json!({ "backup": backup.id().to_string() }),
        )
        .await?;
        Ok(backup)
    }

    /// Delete a backup and its archive.
    ///
    /// A locked successful backup is refused; a failed backup is always
    /// deletable.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible backup,
    /// [`DomainError::Forbidden`] without backup delete permission,
    /// [`DomainError::Conflict`] for a locked successful backup, and
    /// propagates node or storage failures.
    pub async fn delete_backup(
        &self,
        actor: &BackupActor,
        id: BackupId,
    ) -> Result<(), DomainError> {
        let backup = self
            .authorize_backup(actor, id, ServerPermission::BackupDelete)
            .await?;
        backup.ensure_deletable()?;
        if let Some(archive_path) = backup.archive_path() {
            let store = if let Some(host_id) = backup.host_id() {
                match self.hosts.find_by_id(host_id).await? {
                    Some(host) => {
                        Some(self.node_store_for_host(&host, archive_path, StorePurpose::Delete)?)
                    }
                    None => None,
                }
            } else if let Some(destination_id) = backup.destination_id() {
                match self.destinations.find_by_id(destination_id).await? {
                    Some(destination) => Some(self.node_store_for_destination(
                        &destination,
                        archive_path,
                        StorePurpose::Delete,
                    )?),
                    None => None,
                }
            } else {
                None
            };
            if let Some(store) = store
                && let Some(server) = self.servers.find_by_id(backup.server_id()).await?
                && let Some(provider_id) = server.provider_id()
            {
                let instance = InstanceRef::parse(server.kind().as_str(), provider_id)?;
                self.gateway
                    .delete_backup(
                        server.node_id(),
                        &instance,
                        &backup.id().to_string(),
                        &store,
                    )
                    .await?;
            }
        }
        self.backups.delete(id).await?;
        self.record_activity(
            Some(actor.user_id),
            actor.access_token,
            AuditEvent::ServerBackupDelete,
            backup.server_id(),
            serde_json::json!({ "backup": backup.id().to_string() }),
        )
        .await?;
        Ok(())
    }

    /// Mint a short-lived signed download link for a successful backup.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible backup,
    /// [`DomainError::Forbidden`] without backup download permission, and
    /// [`DomainError::Conflict`] when the backup has no archive.
    pub async fn download_link(
        &self,
        actor: &BackupActor,
        id: BackupId,
    ) -> Result<BackupDownloadLink, DomainError> {
        let backup = self
            .authorize_backup(actor, id, ServerPermission::BackupDownload)
            .await?;
        if !backup.is_successful() {
            return Err(DomainError::conflict(
                "only a successful backup can be downloaded",
            ));
        }
        let archive_path = backup
            .archive_path()
            .ok_or_else(|| DomainError::conflict("the backup has no archive"))?
            .to_owned();
        let (token, expires_at) = self.signer.mint(
            backup.server_id(),
            backup.id().to_string(),
            archive_path,
            TransferAction::Download,
        )?;
        self.record_activity(
            Some(actor.user_id),
            actor.access_token,
            AuditEvent::ServerBackupDownload,
            backup.server_id(),
            serde_json::json!({ "backup": backup.id().to_string() }),
        )
        .await?;
        Ok(BackupDownloadLink {
            url: format!("/api/v1/signed/backups/{token}"),
            expires_at,
        })
    }

    /// Open a streamed download of a backup archive through the node tunnel.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for an invalid, expired, or
    /// wrong-action token, [`DomainError::NotFound`] for an unknown backup,
    /// and propagates node or tunnel failures.
    pub async fn open_download(&self, token: &str) -> Result<BackupArchiveDownload, DomainError> {
        let grant = self.signer.verify(token)?;
        if grant.action() != TransferAction::Download {
            return Err(DomainError::Forbidden);
        }
        let id: BackupId = grant
            .instance()
            .parse()
            .map_err(|_| DomainError::Forbidden)?;
        let backup = self.backup_record(id).await?;
        if backup.server_id() != grant.server_id()
            || backup.archive_path() != Some(grant.path())
            || !backup.is_successful()
        {
            return Err(DomainError::Forbidden);
        }
        let server = self
            .servers
            .find_by_id(backup.server_id())
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        let provider_id = server
            .provider_id()
            .ok_or_else(|| DomainError::conflict("the server has no instance on its node"))?;
        let instance = InstanceRef::parse(server.kind().as_str(), provider_id)?;
        let store = self
            .node_store(&backup, grant.path(), StorePurpose::Download)
            .await?;
        let tunnel = self
            .backup_tunnel
            .clone()
            .ok_or_else(|| DomainError::unavailable("backup tunnel"))?;
        let stream = tunnel
            .open_download(BackupTunnelRequest::new(
                server.node_id(),
                instance,
                id,
                store,
                backup.checksum().map(ToOwned::to_owned),
                Some(backup.size_bytes()),
            ))
            .await?;
        Ok(BackupArchiveDownload::new(
            stream,
            backup.checksum().map(ToOwned::to_owned),
            Arc::clone(&self.backups),
            id,
        ))
    }

    /// Download a backup archive through a signed token, collecting its
    /// chunks and verifying the archive checksum.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for an invalid, expired, or
    /// wrong-action token, [`DomainError::NotFound`] for an unknown backup,
    /// [`DomainError::Unavailable`] when the checksum does not match, and
    /// propagates node or tunnel failures.
    pub async fn download_archive(&self, token: &str) -> Result<Vec<u8>, DomainError> {
        let mut download = self.open_download(token).await?;
        let mut bytes = Vec::new();
        while let Some(chunk) = download.next_chunk().await? {
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    }

    /// Stream an archive to a node over the tunnel and let the panel finalize
    /// the backup from the node's checksum-verified outcome.
    ///
    /// # Errors
    ///
    /// Returns `403` for a foreign node, `404` for an unknown backup or
    /// server, `409` when the backup already has an outcome, and propagates
    /// tunnel, node, or storage failures.
    pub async fn upload_archive(
        &self,
        node: NodeId,
        id: BackupId,
        chunks: &[Vec<u8>],
    ) -> Result<Backup, DomainError> {
        let backup = self.backup_record(id).await?;
        let server = self
            .servers
            .find_by_id(backup.server_id())
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        if server.node_id() != node {
            return Err(DomainError::Forbidden);
        }
        if !backup.is_in_progress() {
            return Err(DomainError::conflict("the backup is already completed"));
        }
        let provider_id = server
            .provider_id()
            .ok_or_else(|| DomainError::conflict("the server has no instance on its node"))?;
        let instance = InstanceRef::parse(server.kind().as_str(), provider_id)?;
        let location = archive_location(&backup, &server);
        let store = self
            .node_store(&backup, &location, StorePurpose::Upload)
            .await?;
        let mut hasher = Sha256::new();
        let mut size = 0u64;
        for chunk in chunks {
            hasher.update(chunk);
            size = size.saturating_add(u64::try_from(chunk.len()).unwrap_or(u64::MAX));
        }
        let checksum = hex_encode(&hasher.finalize());
        let tunnel = self
            .backup_tunnel
            .clone()
            .ok_or_else(|| DomainError::unavailable("backup tunnel"))?;
        let mut stream = tunnel
            .open_upload(BackupTunnelRequest::new(
                node,
                instance,
                id,
                store,
                Some(checksum.clone()),
                Some(size),
            ))
            .await?;
        for chunk in chunks {
            if let Err(error) = stream.send_chunk(chunk.clone()).await {
                stream.cancel();
                return Err(error);
            }
        }
        if let Err(error) = stream.finish_input().await {
            stream.cancel();
            return Err(error);
        }
        let status = stream.recv_chunk().await?.unwrap_or_default();
        let status: serde_json::Value = serde_json::from_slice(&status)
            .map_err(|error| DomainError::unavailable(format!("backup tunnel status: {error}")))?;
        if status["ok"].as_bool() != Some(true) {
            let reason = status["message"]
                .as_str()
                .unwrap_or("the node refused the backup archive")
                .to_owned();
            return self
                .report_completion(
                    id,
                    BackupCompletionReport {
                        success: false,
                        size_bytes: 0,
                        checksum: String::new(),
                        location,
                        completed_at: None,
                        reason: Some(reason),
                    },
                )
                .await;
        }
        self.report_completion(
            id,
            BackupCompletionReport {
                success: true,
                size_bytes: size,
                checksum,
                location,
                completed_at: None,
                reason: None,
            },
        )
        .await
    }

    /// Restore a hosted backup into its server, choosing whether to truncate.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible backup or server,
    /// [`DomainError::Forbidden`] without backup restore permission,
    /// [`DomainError::Conflict`] when the server is not installed, suspended,
    /// already restoring, locked, or otherwise busy, and propagates node
    /// failures after returning the server to its prior state.
    pub async fn restore_hosted_backup(
        &self,
        actor: &BackupActor,
        id: BackupId,
        truncate: bool,
    ) -> Result<Backup, DomainError> {
        let backup = self
            .authorize_backup(actor, id, ServerPermission::BackupRestore)
            .await?;
        if !backup.is_successful() {
            return Err(DomainError::conflict(
                "only a successful backup can be restored",
            ));
        }
        let archive_path = backup
            .archive_path()
            .ok_or_else(|| DomainError::conflict("the backup has no archive"))?
            .to_owned();
        let mut server = self
            .servers
            .find_by_id(backup.server_id())
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        Self::ensure_restoreable(&server)?;
        let host_id = backup
            .host_id()
            .ok_or_else(|| DomainError::conflict("the backup has no host"))?;
        self.hosts
            .find_by_id(host_id)
            .await?
            .ok_or_else(|| DomainError::not_found("backup host"))?;

        server.begin_restore()?;
        let now = self.clock.now();
        let mut restore = RestoreRecord::pending(
            RestoreId::new(),
            server.id(),
            Some(backup.id()),
            Some(host_id),
            Some(archive_path),
            truncate,
            now,
        );
        self.restores.create(&restore).await?;
        self.create_restore_task(server.id(), Some(actor.user_id), now)
            .await?;
        self.servers.update(&server).await?;
        restore.start(now)?;
        self.restores.update(&restore).await?;
        self.record_activity(
            Some(actor.user_id),
            actor.access_token,
            AuditEvent::ServerBackupRestore,
            server.id(),
            serde_json::json!({
                "backup": backup.id().to_string(),
                "truncate": truncate,
            }),
        )
        .await?;

        if let Err(error) = self
            .jobs
            .enqueue(Job::RestoreHosted {
                restore_id: restore.id().as_uuid(),
                actor: actor.user_id,
            })
            .await
        {
            self.fail_restore(
                actor.user_id,
                actor.access_token,
                &mut server,
                &mut restore,
                error.to_string(),
            )
            .await?;
            return Err(error);
        }
        Ok(backup)
    }

    /// Run a queued hosted restore on its node.
    ///
    /// Idempotent: a retried job for a restore that already has an outcome does
    /// nothing.
    ///
    /// # Errors
    ///
    /// Propagates storage failures; a node failure is recorded on the restore
    /// and the server.
    pub async fn run_hosted_restore(
        &self,
        restore_id: RestoreId,
        actor: UserId,
    ) -> Result<(), DomainError> {
        enum Source {
            Url(String),
            Store(BackupStore),
        }

        let Some(mut restore) = self.restores.find_by_id(restore_id).await? else {
            return Ok(());
        };
        if !restore.is_in_progress() || restore.is_dispatched() {
            return Ok(());
        }
        let mut server = self
            .servers
            .find_by_id(restore.server_id())
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        let instance = InstanceRef::parse(
            server.kind().as_str(),
            server
                .provider_id()
                .ok_or_else(|| DomainError::conflict("the server has no instance on its node"))?,
        )?;
        let mut backup = match restore.backup_id() {
            Some(backup_id) => Some(
                self.backups
                    .find_by_id(backup_id)
                    .await?
                    .ok_or_else(|| DomainError::not_found("backup"))?,
            ),
            None => None,
        };
        let source = if let Some(url) = restore.source_url() {
            Source::Url(url.to_owned())
        } else if restore.host_id().is_some() || restore.destination_id().is_some() {
            Source::Store(self.restore_store(&restore).await?)
        } else {
            return Err(DomainError::conflict("the restore has no source"));
        };
        if restore.status() == RestoreStatus::Pending {
            restore.start(self.clock.now())?;
        }
        restore.mark_dispatched(self.clock.now());
        self.restores.update(&restore).await?;
        self.start_restore_task(server.id(), self.clock.now())
            .await?;
        let truncate = restore.truncate();
        let outcome = match source {
            Source::Url(url) => {
                self.gateway
                    .restore_backup_from_url(server.node_id(), &instance, &url, truncate)
                    .await
            }
            Source::Store(store) => {
                if let Some(backup) = &backup {
                    self.gateway
                        .restore_backup_from_store(
                            server.node_id(),
                            &instance,
                            &backup.id().to_string(),
                            &store,
                            truncate,
                        )
                        .await
                } else {
                    self.gateway
                        .restore_backup_from_key(server.node_id(), &instance, &store, truncate)
                        .await
                }
            }
        };
        match outcome {
            Ok(()) => {
                self.complete_restore(actor, None, &mut server, &mut restore, backup.as_mut())
                    .await?;
            }
            Err(error) => {
                self.fail_restore(actor, None, &mut server, &mut restore, error.to_string())
                    .await?;
            }
        }
        Ok(())
    }

    /// Restore an S3 object key from a configured backup host into a server.
    ///
    /// The restore is recorded and queued for the worker, which asks the node
    /// to restore the object and records the outcome.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for a non-administrator,
    /// [`DomainError::Validation`] for a blank key or a host that is not an
    /// S3 host, [`DomainError::NotFound`] for an invisible server or host,
    /// [`DomainError::Conflict`] when the server cannot be restored, and
    /// propagates queue failures after returning the server to its prior state.
    pub async fn restore_from_s3_key(
        &self,
        actor: &BackupActor,
        server_id: ServerId,
        host_id: BackupHostId,
        key: String,
        truncate: bool,
    ) -> Result<RestoreRecord, DomainError> {
        if !actor.is_admin {
            return Err(DomainError::Forbidden);
        }
        let key = key.trim().to_owned();
        if key.is_empty() {
            return Err(DomainError::validation("key", "must not be blank"));
        }
        let (mut server, _) = self.restore_target(actor, server_id).await?;
        let host = self.host(actor, host_id).await?;
        if *host.schema() != BackupHostSchema::S3 {
            return Err(DomainError::validation(
                "host_id",
                "the backup host is not an S3 host",
            ));
        }
        let now = self.clock.now();
        server.begin_restore()?;
        let mut restore = RestoreRecord::pending(
            RestoreId::new(),
            server.id(),
            None,
            Some(host_id),
            Some(key.clone()),
            truncate,
            now,
        );
        self.restores.create(&restore).await?;
        self.create_restore_task(server.id(), Some(actor.user_id), now)
            .await?;
        self.servers.update(&server).await?;
        restore.start(now)?;
        self.restores.update(&restore).await?;
        self.record_activity(
            Some(actor.user_id),
            actor.access_token,
            AuditEvent::ServerBackupRestore,
            server.id(),
            serde_json::json!({
                "host": host_id.to_string(),
                "key": key,
                "truncate": truncate,
            }),
        )
        .await?;
        if let Err(error) = self
            .jobs
            .enqueue(Job::RestoreHosted {
                restore_id: restore.id().as_uuid(),
                actor: actor.user_id,
            })
            .await
        {
            self.fail_restore(
                actor.user_id,
                actor.access_token,
                &mut server,
                &mut restore,
                error.to_string(),
            )
            .await?;
            return Err(error);
        }
        Ok(restore)
    }

    /// Restore a public archive URL into a server.
    ///
    /// The restore is recorded and queued for the worker, which asks the node
    /// to download and restore the archive and records the outcome.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for a non-administrator,
    /// [`DomainError::Validation`] for a malformed URL or one resolving to a
    /// private address, [`DomainError::NotFound`] for an invisible server,
    /// [`DomainError::Conflict`] when the server cannot be restored, and
    /// propagates queue failures after returning the server to its prior state.
    pub async fn restore_from_url(
        &self,
        actor: &BackupActor,
        server_id: ServerId,
        url: String,
        truncate: bool,
    ) -> Result<RestoreRecord, DomainError> {
        if !actor.is_admin {
            return Err(DomainError::Forbidden);
        }
        let url = ArchiveUrl::parse(&url)?;
        self.ensure_public_archive_url(&url).await?;
        let (mut server, _) = self.restore_target(actor, server_id).await?;
        let now = self.clock.now();
        server.begin_restore()?;
        let mut restore = RestoreRecord::pending_url(
            RestoreId::new(),
            server.id(),
            url.as_str().to_owned(),
            truncate,
            now,
        );
        self.restores.create(&restore).await?;
        self.create_restore_task(server.id(), Some(actor.user_id), now)
            .await?;
        self.servers.update(&server).await?;
        restore.start(now)?;
        self.restores.update(&restore).await?;
        self.record_activity(
            Some(actor.user_id),
            actor.access_token,
            AuditEvent::ServerBackupRestore,
            server.id(),
            serde_json::json!({
                "source": "url",
                "truncate": truncate,
            }),
        )
        .await?;
        if let Err(error) = self
            .jobs
            .enqueue(Job::RestoreHosted {
                restore_id: restore.id().as_uuid(),
                actor: actor.user_id,
            })
            .await
        {
            self.fail_restore(
                actor.user_id,
                actor.access_token,
                &mut server,
                &mut restore,
                error.to_string(),
            )
            .await?;
            return Err(error);
        }
        Ok(restore)
    }

    fn ensure_restoreable(server: &Server) -> Result<String, DomainError> {
        if !server.is_installed() {
            return Err(DomainError::conflict(
                "a server that is not installed cannot be restored",
            ));
        }
        if server.is_suspended() {
            return Err(DomainError::conflict(
                "a suspended server cannot be restored",
            ));
        }
        if server.status() == domain_servers::ServerStatus::RestoringBackup {
            return Err(DomainError::conflict("the server is already restoring"));
        }
        server
            .provider_id()
            .map(ToOwned::to_owned)
            .ok_or_else(|| DomainError::conflict("the server has no instance on its node"))
    }

    async fn restore_target(
        &self,
        actor: &BackupActor,
        server_id: ServerId,
    ) -> Result<(Server, String), DomainError> {
        let server = self
            .authorize_server(actor, server_id, ServerPermission::BackupRestore)
            .await?;
        let provider_id = Self::ensure_restoreable(&server)?;
        Ok((server, provider_id))
    }

    async fn ensure_public_archive_url(&self, url: &ArchiveUrl) -> Result<(), DomainError> {
        let Some(domain) = url.domain() else {
            return Ok(());
        };
        let Some(resolver) = &self.resolver else {
            return Err(DomainError::validation(
                "url",
                "the URL host could not be resolved",
            ));
        };
        let addresses = resolver.resolve(domain, url.port()).await?;
        if addresses.is_empty() || addresses.iter().any(|address| !is_public_address(*address)) {
            return Err(DomainError::validation(
                "url",
                "the URL resolves to a private address",
            ));
        }
        Ok(())
    }

    async fn create_restore_task(
        &self,
        server_id: ServerId,
        actor: Option<UserId>,
        now: jiff::Timestamp,
    ) -> Result<(), DomainError> {
        let task = domain_operations::Task::queued(
            domain_operations::TaskId::new(),
            domain_operations::TaskType::Restore,
            domain_operations::TaskSubject::Server(server_id),
            actor,
            now,
        );
        self.tasks.create(&task).await
    }

    async fn start_restore_task(
        &self,
        server_id: ServerId,
        now: jiff::Timestamp,
    ) -> Result<(), DomainError> {
        let filter = domain_operations::TaskFilter {
            task_type: Some(domain_operations::TaskType::Restore),
            subject: Some(domain_operations::TaskSubject::Server(server_id)),
            status: None,
            actor: None,
        };
        let Some(mut task) = self
            .tasks
            .list(&filter)
            .await?
            .into_iter()
            .rev()
            .find(|task| task.status().is_active())
        else {
            return Ok(());
        };
        if task.status() == domain_operations::TaskStatus::Queued {
            task.start(now)?;
            self.tasks.update(&task).await?;
        }
        Ok(())
    }

    async fn finish_restore_task(
        &self,
        server_id: ServerId,
        outcome: Result<serde_json::Value, String>,
        now: jiff::Timestamp,
    ) -> Result<(), DomainError> {
        let filter = domain_operations::TaskFilter {
            task_type: Some(domain_operations::TaskType::Restore),
            subject: Some(domain_operations::TaskSubject::Server(server_id)),
            status: None,
            actor: None,
        };
        let Some(mut task) = self
            .tasks
            .list(&filter)
            .await?
            .into_iter()
            .rev()
            .find(|task| task.status().is_active())
        else {
            return Ok(());
        };
        if task.status() == domain_operations::TaskStatus::Queued {
            task.start(now)?;
        }
        match outcome {
            Ok(result) => task.succeed(result, now)?,
            Err(error) => task.fail(error, now)?,
        }
        self.tasks.update(&task).await
    }

    async fn complete_restore(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        server: &mut Server,
        restore: &mut RestoreRecord,
        backup: Option<&mut Backup>,
    ) -> Result<(), DomainError> {
        let now = self.clock.now();
        let outcome = server.complete_restore();
        if let Err(error) = &outcome {
            let _ = server.fail_restore(error.to_string());
        }
        self.servers.update(server).await?;
        if let Some(backup) = backup {
            backup.mark_restored();
            self.backups.update(backup).await?;
        }
        restore.complete(now)?;
        self.restores.update(restore).await?;
        let task_outcome = outcome
            .as_ref()
            .map(|()| serde_json::json!({ "restore": restore.id().to_string() }))
            .map_err(ToString::to_string);
        self.finish_restore_task(server.id(), task_outcome, now)
            .await?;
        self.record_activity(
            Some(actor),
            access_token,
            AuditEvent::ServerBackupRestoreComplete,
            server.id(),
            restore_properties(restore),
        )
        .await?;
        self.notify_restore(server, outcome.map_err(|error| error.to_string()))
            .await;
        Ok(())
    }

    async fn fail_restore(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        server: &mut Server,
        restore: &mut RestoreRecord,
        reason: String,
    ) -> Result<(), DomainError> {
        let now = self.clock.now();
        let _ = server.fail_restore(reason.clone());
        self.servers.update(server).await?;
        let _ = restore.fail(reason.clone(), now);
        self.restores.update(restore).await?;
        self.finish_restore_task(server.id(), Err(reason.clone()), now)
            .await?;
        let mut properties = restore_properties(restore);
        properties["reason"] = serde_json::Value::String(reason.clone());
        self.record_activity(
            Some(actor),
            access_token,
            AuditEvent::ServerBackupRestoreFail,
            server.id(),
            properties,
        )
        .await?;
        self.notify_restore(server, Err(reason)).await;
        Ok(())
    }

    /// Export a server's configuration document for an administrator.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for a non-administrator and
    /// [`DomainError::NotFound`] for an unknown or out-of-scope server.
    pub async fn export_configuration(
        &self,
        actor: &BackupActor,
        server_id: ServerId,
    ) -> Result<ServerConfiguration, DomainError> {
        if !actor.is_admin {
            return Err(DomainError::Forbidden);
        }
        let server = self
            .authorize_server(actor, server_id, ServerPermission::BackupRead)
            .await?;
        Ok(ServerConfiguration::from_server(&server))
    }

    /// Every restore record of a server, oldest first.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server and
    /// propagates storage failures.
    pub async fn restores(
        &self,
        actor: &BackupActor,
        server_id: ServerId,
    ) -> Result<Vec<RestoreRecord>, DomainError> {
        self.authorize_server(actor, server_id, ServerPermission::BackupRead)
            .await?;
        self.restores.list_by_server(server_id).await
    }

    /// The latest restore record of a server, when one exists.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server and
    /// propagates storage failures.
    pub async fn restore_status(
        &self,
        actor: &BackupActor,
        server_id: ServerId,
    ) -> Result<Option<RestoreRecord>, DomainError> {
        Ok(self.restores(actor, server_id).await?.pop())
    }

    /// One restore record, authorized for reading.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown or invisible restore
    /// and propagates storage failures.
    pub async fn restore_record(
        &self,
        actor: &BackupActor,
        id: RestoreId,
    ) -> Result<RestoreRecord, DomainError> {
        let record = self
            .restores
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("restore"))?;
        self.authorize_server(actor, record.server_id(), ServerPermission::BackupRead)
            .await?;
        Ok(record)
    }

    /// List orphaned backups: successful backups kept after their server was
    /// deleted.
    ///
    /// An administrator sees every orphaned backup; another caller sees only
    /// backups of servers they owned or created.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn orphaned_backups(&self, actor: &BackupActor) -> Result<Vec<Backup>, DomainError> {
        let servers = self.servers.list().await?;
        Ok(self
            .backups
            .list_all()
            .await?
            .into_iter()
            .filter(|backup| {
                let server_gone = !servers
                    .iter()
                    .any(|server| server.id() == backup.server_id());
                (backup.is_orphaned() || server_gone) && backup.is_successful()
            })
            .filter(|backup| {
                actor.is_admin
                    || backup.server_owner() == Some(actor.user_id)
                    || backup.created_by() == Some(actor.user_id)
            })
            .collect())
    }

    /// The presigned upload parts for an in-progress S3 backup of `node`'s
    /// server.
    ///
    /// # Errors
    ///
    /// Returns `403` for a foreign node, `404` for an unknown backup or host,
    /// `409` for a completed backup, `400` for a non-S3 host, and storage or
    /// store failures.
    pub async fn remote_upload_parts(
        &self,
        node: NodeId,
        id: BackupId,
        size: u64,
    ) -> Result<UploadParts, DomainError> {
        let backup = self.backup_record(id).await?;
        let server = self
            .servers
            .find_by_id(backup.server_id())
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        if server.node_id() != node {
            return Err(DomainError::Forbidden);
        }
        if !backup.is_in_progress() {
            return Err(DomainError::conflict("the backup is already completed"));
        }
        let host_id = backup
            .host_id()
            .ok_or_else(|| DomainError::validation("backup", "not an S3 host"))?;
        let host = self
            .hosts
            .find_by_id(host_id)
            .await?
            .ok_or_else(|| DomainError::not_found("backup host"))?;
        if *host.schema() != BackupHostSchema::S3 {
            return Err(DomainError::validation("backup", "not an S3 host"));
        }
        let transport = self
            .storage_access
            .clone()
            .ok_or_else(|| DomainError::unavailable("backup storage access"))?;
        let (part_size, part_count) = upload_plan(size)?;
        let location = archive_location(&backup, &server);
        let configuration = self.decrypt_configuration(&host)?;

        let existing = self.pending_uploads.find_by_id(id).await?.filter(|upload| {
            upload.part_size() == part_size
                && upload.part_count() == part_count
                && upload.location() == location.as_str()
        });
        let upload = if let Some(upload) = existing {
            upload
        } else {
            if let Some(previous) = self.pending_uploads.find_by_id(id).await? {
                let _ = transport
                    .abort_multipart(&configuration, previous.location(), previous.upload_id())
                    .await;
                self.pending_uploads.delete(id).await?;
            }
            let upload_id = transport.start_multipart(&configuration, &location).await?;
            let upload =
                PendingUpload::new(id, upload_id, part_size, part_count, location.clone())?;
            self.pending_uploads.save(&upload).await?;
            upload
        };
        let expires_at = self.clock.now()
            + jiff::SignedDuration::from_secs(
                i64::try_from(PART_URL_EXPIRY_SECONDS).unwrap_or(i64::MAX),
            );
        let mut parts = Vec::with_capacity(usize::try_from(upload.part_count()).unwrap_or(0));
        for part_number in 1..=upload.part_count() {
            let url = transport.presign_upload_part(
                &configuration,
                upload.location(),
                upload.upload_id(),
                part_number,
                PART_URL_EXPIRY_SECONDS,
            )?;
            parts.push(BackupObjectAccess { url, expires_at });
        }
        Ok(UploadParts {
            parts,
            part_size: upload.part_size(),
            max_concurrent_uploads: MAX_CONCURRENT_UPLOADS,
        })
    }

    /// Record a node's backup completion report and finish its S3 upload.
    ///
    /// # Errors
    ///
    /// Returns `403` for a foreign node, `404` for an unknown backup, `409`
    /// when the backup already has an outcome, and store failures.
    pub async fn remote_report_backup(
        &self,
        node: NodeId,
        id: BackupId,
        report: RemoteBackupReport,
    ) -> Result<Backup, DomainError> {
        let backup = self.backup_record(id).await?;
        let server = self
            .servers
            .find_by_id(backup.server_id())
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        if server.node_id() != node {
            return Err(DomainError::Forbidden);
        }
        if !backup.is_in_progress() {
            return Err(DomainError::conflict("the backup is already completed"));
        }
        let location = archive_location(&backup, &server);
        let pending = self.pending_uploads.find_by_id(id).await?;
        if let Some(upload) = pending {
            let host_id = backup
                .host_id()
                .ok_or_else(|| DomainError::validation("backup", "not an S3 host"))?;
            let host = self
                .hosts
                .find_by_id(host_id)
                .await?
                .ok_or_else(|| DomainError::not_found("backup host"))?;
            let configuration = self.decrypt_configuration(&host)?;
            let transport = self
                .storage_access
                .clone()
                .ok_or_else(|| DomainError::unavailable("backup storage access"))?;
            if report.successful {
                let parts: Vec<(u32, String)> = report
                    .parts
                    .iter()
                    .map(|part| (part.part_number, part.etag.clone()))
                    .collect();
                transport
                    .complete_multipart(
                        &configuration,
                        upload.location(),
                        upload.upload_id(),
                        &parts,
                    )
                    .await?;
            } else {
                let _ = transport
                    .abort_multipart(&configuration, upload.location(), upload.upload_id())
                    .await;
            }
            self.pending_uploads.delete(id).await?;
        }
        self.report_completion(
            id,
            BackupCompletionReport {
                success: report.successful,
                size_bytes: report.size,
                checksum: report.checksum,
                location,
                completed_at: None,
                reason: None,
            },
        )
        .await
    }

    /// Record a node's restore report and update the restore, server, and
    /// backup.
    ///
    /// # Errors
    ///
    /// Returns `403` for a foreign node, `404` for an unknown backup or
    /// server, and propagates storage failures.
    pub async fn remote_report_restore(
        &self,
        node: NodeId,
        id: BackupId,
        successful: bool,
    ) -> Result<(), DomainError> {
        let backup = self.backup_record(id).await?;
        let mut records = self.restores.list_all().await?;
        records.retain(|record| record.backup_id() == Some(id));
        records.sort_by_key(domain_backups::RestoreRecord::created_at);
        let restore = records
            .iter()
            .rev()
            .find(|record| record.is_in_progress())
            .or_else(|| records.last())
            .cloned();
        let server_id = restore
            .as_ref()
            .map_or(backup.server_id(), domain_backups::RestoreRecord::server_id);
        let mut server = self
            .servers
            .find_by_id(server_id)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        if server.node_id() != node {
            return Err(DomainError::Forbidden);
        }
        let now = self.clock.now();
        if successful {
            let outcome = if server.status() == ServerStatus::RestoringBackup {
                server.complete_restore()
            } else {
                Ok(())
            };
            if let Err(error) = &outcome {
                let _ = server.fail_restore(error.to_string());
            }
            self.servers.update(&server).await?;
            if let Some(mut restore) = restore {
                if restore.status() == domain_backups::RestoreStatus::Pending {
                    let _ = restore.start(now);
                }
                let _ = restore.complete(now);
                self.restores.update(&restore).await?;
            }
            let mut backup = backup;
            backup.mark_restored();
            self.backups.update(&backup).await?;
            self.finish_restore_task(
                server.id(),
                outcome
                    .as_ref()
                    .map(|()| serde_json::json!({ "backup": backup.id().to_string() }))
                    .map_err(ToString::to_string),
                now,
            )
            .await?;
            self.record_activity(
                None,
                None,
                AuditEvent::ServerBackupRestoreComplete,
                server.id(),
                serde_json::json!({ "backup": backup.id().to_string() }),
            )
            .await?;
            self.notify_restore(&server, outcome.map_err(|error| error.to_string()))
                .await;
        } else {
            let reason = "the node reported a failed restore".to_owned();
            if server.status() == ServerStatus::RestoringBackup {
                let _ = server.fail_restore(reason.clone());
                self.servers.update(&server).await?;
            }
            if let Some(mut restore) = restore {
                let _ = restore.fail(reason.clone(), now);
                self.restores.update(&restore).await?;
            }
            self.finish_restore_task(server.id(), Err(reason.clone()), now)
                .await?;
            self.record_activity(
                None,
                None,
                AuditEvent::ServerBackupRestoreFail,
                server.id(),
                serde_json::json!({
                    "backup": backup.id().to_string(),
                    "reason": reason,
                }),
            )
            .await?;
            self.notify_restore(&server, Err(reason)).await;
        }
        Ok(())
    }

    /// Move listed backups with a transferred server and delete the unlisted
    /// backups the old node holds, asking it to delete its archive copy.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn settle_transfer_backups(
        &self,
        server_id: ServerId,
        old_node: NodeId,
        new_node: NodeId,
        listed: &[String],
    ) -> Result<(), DomainError> {
        let server = self.servers.find_by_id(server_id).await?;
        for backup in self.backups.list_by_server(server_id).await? {
            if listed.iter().any(|id| id == &backup.id().to_string()) {
                continue;
            }
            let mut held_by_old_node = false;
            if let Some(host_id) = backup.host_id()
                && let Some(host) = self.hosts.find_by_id(host_id).await?
            {
                held_by_old_node =
                    host.associates_node(old_node) && !host.associates_node(new_node);
            } else if let Some(destination_id) = backup.destination_id()
                && let Some(destination) = self.destinations.find_by_id(destination_id).await?
            {
                held_by_old_node = destination.nodes().contains(&old_node)
                    && !destination.nodes().contains(&new_node);
            }
            if !held_by_old_node {
                continue;
            }
            if let Some(host_id) = backup.host_id()
                && let Some(archive_path) = backup.archive_path()
                && let Some(host) = self.hosts.find_by_id(host_id).await?
                && let Some(server) = &server
                && let Some(provider_id) = server.provider_id()
            {
                let store = self.node_store_for_host(&host, archive_path, StorePurpose::Delete)?;
                let instance = InstanceRef::parse(server.kind().as_str(), provider_id)?;
                let _ = self
                    .gateway
                    .delete_backup(old_node, &instance, &backup.id().to_string(), &store)
                    .await;
            }
            self.backups.delete(backup.id()).await?;
        }
        Ok(())
    }
}

/// One streamed backup archive download with end-of-stream checksum
/// verification.
///
/// Dropping the handle before the stream ends cancels the node transfer.
pub struct BackupArchiveDownload {
    stream: Box<dyn BackupTunnelStream>,
    expected_checksum: Option<String>,
    hasher: Sha256,
    finished: bool,
    backups: Arc<dyn BackupRepository>,
    backup_id: BackupId,
}

impl std::fmt::Debug for BackupArchiveDownload {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("BackupArchiveDownload")
            .field("backup_id", &self.backup_id)
            .field("finished", &self.finished)
            .finish_non_exhaustive()
    }
}

impl BackupArchiveDownload {
    fn new(
        stream: Box<dyn BackupTunnelStream>,
        expected_checksum: Option<String>,
        backups: Arc<dyn BackupRepository>,
        backup_id: BackupId,
    ) -> Self {
        Self {
            stream,
            expected_checksum,
            hasher: Sha256::new(),
            finished: false,
            backups,
            backup_id,
        }
    }

    /// The next archive chunk, or `None` once the archive ended and its
    /// checksum matched.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the archive checksum does not
    /// match, and propagates the tunnel failure.
    pub async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, DomainError> {
        if self.finished {
            return Ok(None);
        }
        match self.stream.recv_chunk().await {
            Ok(Some(chunk)) => {
                self.hasher.update(&chunk);
                Ok(Some(chunk))
            }
            Ok(None) => {
                self.finished = true;
                let checksum = hex_encode(&self.hasher.clone().finalize());
                if let Some(expected) = &self.expected_checksum
                    && !checksum.eq_ignore_ascii_case(expected)
                {
                    mark_backup_failed(
                        Arc::clone(&self.backups),
                        self.backup_id,
                        "the backup archive checksum did not match",
                    )
                    .await;
                    return Err(DomainError::unavailable(
                        "the backup archive checksum did not match",
                    ));
                }
                Ok(None)
            }
            Err(error) => {
                self.cancel();
                self.finished = true;
                Err(error)
            }
        }
    }

    /// Cancel the stream so the node stops reading the archive.
    pub fn cancel(&mut self) {
        self.stream.cancel();
    }
}

async fn mark_backup_failed(backups: Arc<dyn BackupRepository>, backup_id: BackupId, reason: &str) {
    let Ok(Some(mut backup)) = backups.find_by_id(backup_id).await else {
        return;
    };
    backup.mark_failed(reason);
    let _ = backups.update(&backup).await;
}
impl Drop for BackupArchiveDownload {
    fn drop(&mut self) {
        if !self.finished {
            self.stream.cancel();
        }
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        encoded.push(char::from(HEX[usize::from(byte >> 4)]));
        encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    encoded
}

/// The archive location of a backup, defaulting to the node's path convention.
fn archive_location(backup: &Backup, server: &Server) -> String {
    backup.archive_path().map_or_else(
        || format!("{}/{}.tar.gz", server.id(), backup.id()),
        ToOwned::to_owned,
    )
}

/// The part size and count for an archive of `size` bytes.
fn upload_plan(size: u64) -> Result<(u64, u32), DomainError> {
    let needed = size.max(1).div_ceil(MAX_PARTS);
    let part_size = needed.max(MIN_PART_SIZE);
    if part_size > MAX_PART_SIZE {
        return Err(DomainError::validation(
            "size",
            "the archive is too large for a multipart upload",
        ));
    }
    let part_count = size.max(1).div_ceil(part_size);
    let part_count = u32::try_from(part_count)
        .map_err(|_| DomainError::validation("size", "the archive needs too many upload parts"))?;
    Ok((part_size, part_count))
}

fn restore_properties(restore: &RestoreRecord) -> serde_json::Value {
    if let Some(backup_id) = restore.backup_id() {
        serde_json::json!({ "backup": backup_id.to_string() })
    } else {
        serde_json::json!({ "restore": restore.id().to_string() })
    }
}

fn backup_host_audit_json(host: &BackupHost) -> serde_json::Value {
    serde_json::json!({
        "name": host.name(),
        "schema": host.schema().as_str(),
        "configuration": host.configuration_ciphertext(),
        "nodes": host.nodes().iter().map(ToString::to_string).collect::<Vec<_>>(),
    })
}
#[async_trait::async_trait]
impl domain_backups::ScheduledBackup for BackupService {
    async fn run_scheduled_backup(&self, server_id: ServerId) -> Result<(), DomainError> {
        self.create_scheduled_backup(server_id).await.map(|_| ())
    }
}

fn backup_status_name(status: &BackupStatus) -> &'static str {
    match status {
        BackupStatus::Pending => "pending",
        BackupStatus::Successful => "successful",
        BackupStatus::Failed(_) => "failed",
        BackupStatus::Skipped(_) => "skipped",
        BackupStatus::Restored => "restored",
    }
}

fn backup_subject(backup: &Backup) -> Result<AuditSubject, DomainError> {
    AuditSubject::new(
        SubjectType::Backup,
        backup.id().to_string(),
        Some(backup.backup_type().as_str().to_owned()),
    )
}

fn scoped_to_server(mut draft: AuditDraft, server: Option<&domain_servers::Server>) -> AuditDraft {
    if let Some(server) = server {
        draft = draft
            .with_server(server.id())
            .with_node(server.node_id())
            .with_subject(AuditSubject::server(
                server.id(),
                Some(server.name().to_owned()),
            ));
        if let ServerOwner::Organization(organization) = server.owner() {
            draft = draft
                .with_organization(organization)
                .with_subject(AuditSubject::organization(organization, None));
        }
    }
    draft
}

fn activity_context(actor: Option<UserId>, access_token: Option<ApiKeyId>) -> AuditContext {
    match (actor, access_token) {
        (Some(user), Some(token)) => AuditContext::from_actor(
            domain_audit::Actor::user_with_token(user, user.to_string(), None, token),
        ),
        (Some(user), None) => AuditContext::user(user),
        (None, _) => AuditContext::system("backup-scheduler", Some("scheduled_backup")),
    }
}
