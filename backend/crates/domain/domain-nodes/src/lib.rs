//! Nodes: compute nodes that host server instances and run the panel's agent.

pub mod config;
pub mod config_revision;
pub mod config_revision_repository;
#[cfg(feature = "fakes")]
pub mod fakes;
pub mod gateway;
pub mod grants;
pub mod node;
pub mod observed;
pub mod repository;
pub mod scheme;
pub mod status;

pub use config::{
    ENROLLMENT_TOKEN_PREFIX, ENROLLMENT_TOKEN_TTL_SECONDS, IssuedNodeCertificate,
    NODE_CREDENTIAL_PREFIX, NODE_CREDENTIAL_TTL_SECONDS, NODE_READ_SCOPE, NodeCertificateAuthority,
    NodeConfig, NodeCredentialGrant, NodePqPublicKey, REDACTED_VALUE,
};
pub use config_revision::{
    ConfigApplyOutcome, ConfigApplyReport, ConfigFieldError, ConfigFieldErrorKind, ConfigSubsystem,
    ConfigSubsystemStatus, ConfigSubsystemStatuses, DataRoot, DataRootPurpose, DesiredConfigDraft,
    DesiredNodeConfig, FeaturesConfig, FirewallConfig, FirewallToggles, NetworkSpec,
    NodeConfigRevision, PoolSpec, RevisionApplyStatus, UpnpConfig,
};
pub use config_revision_repository::{NodeConfigRevisionRepository, RevisionSeed};
pub use gateway::{
    BackupArchive, BackupStore, BandwidthCounters, CapabilityOperation, CapabilityScope,
    CapabilityState, CloneSpec, CreateBackupSpec, DiskResizeOutcome, DynamicMapping,
    DynamicMappingRequest, FileContent, FileEntry, FirewallRuleSpec, InstanceFirewallState,
    InstanceKind, InstanceRef, InstanceState, MediaEntry, MigrateDiskSpec, MigrateSpec,
    NodeActivityRecord, NodeCapabilities, NodeChannelControl, NodeDiagnostics, NodeFirewallGateway,
    NodeGateway, NodeInfo, NodeInstanceGateway, NodeResourceGateway, NodeStats, NodeSystemGateway,
    NodeSystemInfo, NodeTransferGateway, OrphanedDiskInfo, PassthroughDeviceInfo, PoolInfo,
    RaidArrayInfo, SmartDiskInfo, StoragePoolReading, VncSessionInfo, VolumeInfo,
};
pub use grants::{
    FileGrantAction, MintedGrant, NODE_GRANT_AUDIENCE, NodeGrantIssuer, NodeGrantSigner,
    ObjectStoreGrantAction, TransferGrantAction,
};
pub use node::{CapacityShortage, Node, NodeReadings};
pub use observed::{
    AppliedConfigStatus, FirewallEnforcement, NodeHealth, NodeObservedState, ObservedAppliedConfig,
    ObservedDataRoot, ObservedInstance, ObservedLifecycle,
};
pub use repository::NodeRepository;
pub use scheme::NodeScheme;
pub use status::NodeStatus;
