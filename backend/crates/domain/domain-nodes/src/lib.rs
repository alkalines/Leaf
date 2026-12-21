//! Nodes: compute nodes that host server instances and run the panel's agent.

pub mod config;
pub mod gateway;
pub mod node;
pub mod repository;
pub mod scheme;
pub mod status;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use config::{
    ENROLLMENT_TOKEN_PREFIX, ENROLLMENT_TOKEN_TTL_SECONDS, NODE_CREDENTIAL_PREFIX,
    NODE_CREDENTIAL_TTL_SECONDS, NODE_READ_SCOPE, NodeCertificateAuthority, NodeConfig,
    NodeCredentialGrant, REDACTED_VALUE,
};
pub use gateway::{
    BackupArchive, BackupStore, BandwidthCounters, CloneSpec, CreateBackupSpec, DiskResizeOutcome,
    FileContent, FileEntry, FirewallRuleSpec, InstanceState, MediaEntry, MigrateDiskSpec,
    MigrateSpec, NodeActivityRecord, NodeDiagnostics, NodeGateway, NodeGatewayParity, NodeInfo,
    NodeStats, NodeSystemInfo, OrphanedDiskInfo, PassthroughDeviceInfo, PoolInfo, RaidArrayInfo,
    SmartDiskInfo, StoragePoolReading, VncSessionInfo, VolumeInfo,
};
pub use node::{CapacityShortage, Node, NodeReadings};
pub use repository::NodeRepository;
pub use scheme::NodeScheme;
pub use status::NodeStatus;
