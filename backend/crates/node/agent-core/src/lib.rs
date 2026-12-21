//! `InstanceProvider` port, capability traits, `ProviderRegistry` and
//! `MockProvider` (`mock` feature).
//!
//! Transport-free on purpose: everything here is unit-tested without gRPC, and
//! `agent-grpc` is the only crate that turns these calls into the protocol.

pub mod backup_store;
pub mod backups;
pub mod capabilities;
pub mod console;
pub mod direct_session;
pub mod exec;
pub mod files;
pub mod firewall;
pub mod grants;
pub mod kind;
pub mod lifecycle;
pub mod media;
pub mod network;
pub mod node_events;
pub mod observed_state;
pub mod operations;
pub mod passthrough;
pub mod provider;
pub mod registry;
pub mod runtime;
pub mod sftp;
pub mod shim_events;
pub mod spec;
pub mod state;
pub mod stats;
pub mod storage;
pub mod system;
pub mod transfer;
pub mod tunnel;

pub use capabilities::{
    CapabilityOperation, CapabilityScope, CapabilitySnapshot, CapabilityState, ClosureReadiness,
    NoReadiness, ProviderDeclaration, ReadinessOverlay, ReadinessSource,
};
#[cfg(any(test, feature = "test-support"))]
pub mod testing;

#[cfg(any(test, feature = "mock"))]
pub mod mock;

pub use backups::{
    BackupArchive, BackupChunkStream, BackupProgressSink, BackupProvider, BackupStatus,
    BackupStore, BackupTunnelTarget, BackupUploadSink, CreateBackupRequest, DeleteBackupRequest,
    DownloadBackupRequest, RestoreBackupRequest, STORE_NODE_LOCAL, STORE_S3,
};

pub use backup_store::{
    BackupStoreAdapter, BackupStores, NODE_LOCAL_DIRECTORY, NodeLocalBackupStore,
    ReqwestS3Transport, S3_BUCKET, S3_ENDPOINT, S3_PRESIGNED_DELETE_URL, S3_PRESIGNED_GET_URL,
    S3_PRESIGNED_PUT_URL, S3BackupStore, S3Request, S3Response, S3Transport,
    run_backup_store_contract,
};
pub use console::{ConsoleProvider, VncSession};
pub use direct_session::{
    DirectSessionAuditEvent, DirectSessionCloseReason, DirectSessionGate, DirectSessionLimits,
    DirectSessionPermit, SessionConsultant, SessionControlHub,
};
pub use exec::{ExecOutput, ExecProvider};
pub use files::{
    DEFAULT_READ_LIMIT_BYTES, DEFAULT_UPLOAD_LIMIT_BYTES, FileContent, FileEntry, FileError,
    FileKind, FileProvider, RootPath, check_upload_size,
};
#[cfg(any(test, feature = "mock"))]
pub use firewall::MockInstanceFirewall;
pub use firewall::{
    DynamicMapping, DynamicMappingRequest, FirewallAction, FirewallPorts, FirewallProtocol,
    InstanceFirewallProvider, InstanceFirewallState, InstanceFirewallTarget,
    MAX_DYNAMIC_TTL_SECONDS, PrivateNetwork, ValidatedRule, instance_network_name,
    validate_mapping,
};
pub use grants::{
    BACKUP_DOWNLOAD_ACTION, BACKUP_UPLOAD_ACTION, FILE_DOWNLOAD_ACTION, FILE_UPLOAD_ACTION,
    NODE_GRANT_AUDIENCE, NodeGrantAuthority, TRANSFER_EXPORT_ACTION, TRANSFER_IMPORT_ACTION,
    TRANSFER_OBJECT_GET_ACTION, TRANSFER_OBJECT_PUT_ACTION,
};
pub use kind::InstanceKind;
pub use lifecycle::{
    CloneRequest, InstanceAllocation, InstanceConfiguration, InstanceMount, LifecycleProvider,
    MigrateDiskRequest, MigrateRequest, RebuildRequest, ResizeRequest,
};
pub use media::{MediaDownload, MediaEntry, MediaKind, MediaProvider, OsImage};
pub use node_events::{DEFAULT_OUTBOX_CAPACITY, DEFAULT_RETRY_INTERVAL, NodeEventHub};
pub use operations::{
    Begin, DEFAULT_RETENTION_SECONDS, FileOperationStore, InMemoryOperationStore,
    MAX_OPERATION_ID_LEN, OperationContext, OperationDeadline, OperationError, OperationId,
    OperationLedger, OperationOutcome, OperationRecord, OperationStore, payload_digest,
    run_operation_ledger_contract,
};
pub use sftp::{
    SFTP_ACTION, SftpAuditRecord, SftpEndpoint, SftpFilesystem, SftpFilesystems, SftpLoginAttempt,
    SftpPanelValidator, SftpSession, SftpSessionCloseReason, SftpSessionId,
};
pub use shim_events::{
    ActivityReport, ArchiveCallbackEventPayload, ContainerStatusEventPayload, EventId,
    InstallLogEventPayload, ResetEventPayload, ShimEvent, ShimEventError, ShimEventKind,
    ShimEventSink, TransferStatusEventPayload,
};
pub use transfer::{
    ExportRequest, ImportRequest, TransferEventSink, TransferProvider, TransferRoute,
    TransferTunnelAttachment,
};
pub use tunnel::{
    BackupTunnelAttachment, FileTunnelAttachment, TunnelAttachment, TunnelAttachments,
    TunnelAuditEvent, TunnelCloseReason, TunnelError, TunnelHandle, TunnelKind, TunnelLimits,
    TunnelManager, TunnelOutput, TunnelRequest, TunnelStream, UnavailableAttachment,
};

pub use observed_state::{
    AppliedConfigState, AppliedConfigStatus, BootId, DEFAULT_JOURNAL_CAPACITY,
    DEFAULT_RESYNC_INTERVAL, FirewallEnforcement, NodeHealth, ObservedChange, ObservedDataRoot,
    ObservedDelta, ObservedInstance, ObservedLifecycle, ObservedState, ObservedStateTracker,
    ResyncRequired,
};

#[cfg(any(test, feature = "mock"))]
pub use mock::MockProvider;
pub use network::{
    BandwidthUsage, FirewallRuleSpec, NetworkProvider, VpcSubnetConfig, VpcTunnelConfig,
};
pub use passthrough::{PassthroughDeviceInfo, PassthroughKind, PassthroughProvider};
pub use provider::{
    ActivityRecord, ConsoleInput, ConsoleSession, ExternalId, InstanceProvider, PowerAction,
    ProgressSink,
};
pub use registry::ProviderRegistry;
pub use spec::InstanceSpec;
pub use state::InstanceState;
pub use stats::{InstanceStats, NodeStats, StoragePoolUsage};
pub use storage::{
    DiskResizeResult, OrphanedDiskInfo, PoolInfo, RaidArrayInfo, SmartDiskInfo, StorageProvider,
    VolumeInfo,
};
pub use system::{NodeDiagnostics, NodeSystemInfo};

pub use runtime::{Firewall, InstanceRef, Instances, NodeRuntime, Resources, System, Transfers};
#[cfg(test)]
mod contract_tests;
