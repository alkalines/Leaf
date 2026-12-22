//! Nodes: compute nodes that host server instances and run the panel's agent.

pub mod config;
pub mod gateway;
pub mod node;
pub mod repository;
pub mod scheme;
pub mod snapshot;
pub mod status;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use config::{
    DataEndpoint, DataRoots, DataTlsMode, ENROLLMENT_TOKEN_PREFIX, ENROLLMENT_TOKEN_TTL_SECONDS,
    IncusConfig, IncusNetworkConfig, IncusPoolConfig, IncusProfileConfig, NODE_CREDENTIAL_PREFIX,
    NODE_CREDENTIAL_TTL_SECONDS, NODE_READ_SCOPE, NodeCertificateAuthority, NodeConfig,
    NodeCredentialGrant, REDACTED_VALUE, RelayPolicy, StorageLocation,
};
pub use gateway::{
    BackupArchive, BackupStore, BandwidthCounters, CloneSpec, CreateBackupSpec, DataPortTicket,
    DiskResizeOutcome, FileContent, FileEntry, FileTicketAction, FirewallRuleSpec, InstanceState,
    MediaEntry, MigrateDiskSpec, MigrateSpec, NewPoolSpec, NodeActivityRecord, NodeDiagnostics,
    NodeGateway, NodeGatewayParity, NodeInfo, NodeStats, NodeSystemInfo, OrphanedDiskInfo,
    PassthroughDeviceInfo, PoolConfig, PoolInfo, PoolSource, RaidArrayInfo, SmartDiskInfo,
    StoragePoolReading, VncSessionInfo, VolumeInfo,
};
pub use node::{CapacityShortage, Node, NodeReadings};
pub use repository::NodeRepository;
pub use scheme::NodeScheme;
pub use snapshot::{
    DynamicPortMapping, FirewallStatus, InstanceFirewallState, LocationSnapshot, PoolSnapshot,
    PublicPort, ReportedInstance, SnapshotReadings, StatusSnapshot, StorageLocationKind,
    StorageLocationPurpose,
};
pub use status::NodeStatus;
