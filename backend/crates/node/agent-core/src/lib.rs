//! `InstanceProvider` port, capability traits, `ProviderRegistry` and
//! `MockProvider` (`mock` feature).
//!
//! Transport-free on purpose: everything here is unit-tested without the wire,
//! and `agent-http` is the only crate that turns these calls into actions.

pub mod activity;
pub mod backup_store;
pub mod backups;
pub mod console;
pub mod e2ee;
pub mod exec;
pub mod files;
pub mod firewall;
pub mod kind;
pub mod lifecycle;
pub mod location;
pub mod media;
pub mod network;
pub mod passthrough;
pub mod provider;
pub mod reconcile;
pub mod registry;
pub mod spec;
pub mod state;
pub mod stats;
pub mod status;
pub mod storage;
pub mod system;
pub mod ticket;
pub mod transfer;

#[cfg(any(test, feature = "test-support"))]
pub mod testing;

#[cfg(any(test, feature = "mock"))]
pub mod mock;

pub use backups::{
    BackupArchive, BackupProgressSink, BackupProvider, BackupStatus, BackupStore,
    CreateBackupRequest, DeleteBackupRequest, DownloadBackupRequest, RestoreBackupRequest,
    STORE_NODE_LOCAL, STORE_S3,
};

pub use activity::{ActivityClient, ActivityReport};
pub use backup_store::{
    BackupStoreAdapter, BackupStores, NODE_LOCAL_DIRECTORY, NodeLocalBackupStore,
    ReqwestS3Transport, S3_ACCESS_KEY, S3_BUCKET, S3_DEFAULT_REGION, S3_ENDPOINT, S3_REGION,
    S3_SECRET_KEY, S3_SESSION_TOKEN, S3BackupStore, S3Request, S3Response, S3Transport,
    run_backup_store_contract,
};
pub use console::{ConsoleProvider, VncSession};
pub use e2ee::{E2eeAnswer, NodeE2eeClient};
pub use exec::{ExecOutput, ExecProvider};
pub use files::{
    DEFAULT_READ_LIMIT_BYTES, DEFAULT_UPLOAD_LIMIT_BYTES, FileContent, FileEntry, FileError,
    FileKind, FileProvider, RootPath, TransferVerifier, check_upload_size,
};
#[cfg(any(test, feature = "mock"))]
pub use firewall::MockInstanceFirewall;
pub use firewall::{
    DynamicMapping, DynamicMappingRequest, FirewallAction, FirewallPorts, FirewallProtocol,
    InstanceFirewallProvider, InstanceFirewallState, InstanceFirewallTarget,
    MAX_DYNAMIC_TTL_SECONDS, PrivateNetwork, PublicPort, ValidatedRule, instance_network_name,
    validate_mapping,
};
pub use kind::InstanceKind;
pub use lifecycle::{
    CloneRequest, InstanceAllocation, InstanceConfiguration, InstanceMount, LifecycleProvider,
    MigrateDiskRequest, MigrateRequest, RebuildRequest, ResizeRequest,
};
pub use location::{LocationKind, LocationPurpose, StorageLocation};
pub use media::{MediaDownload, MediaEntry, MediaKind, MediaProvider, OsImage};
#[cfg(any(test, feature = "mock"))]
pub use status::MockStatusProvider;
pub use status::{
    FirewallSnapshot, InstanceSnapshot, LocationSnapshot, NodeReadings, PoolSnapshot,
    ProviderStatus, ServiceHealth, SnapshotInput, StatusProvider, StatusSnapshot,
    assemble_snapshot,
};
pub use ticket::{
    MintedTicket, TICKET_FAILURE_LIMIT, TICKET_TTL_SECONDS, TicketAction, TicketClaims,
    TicketError, TicketManager,
};
pub use transfer::{ExportRequest, ImportRequest, TransferProvider};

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
    DiskResizeResult, OrphanedDiskInfo, PoolConfig, PoolInfo, PoolSource, RaidArrayInfo,
    SmartDiskInfo, StorageProvider, VolumeInfo,
};
pub use system::{NodeDiagnostics, NodeSystemInfo};

#[cfg(test)]
mod contract_tests;
