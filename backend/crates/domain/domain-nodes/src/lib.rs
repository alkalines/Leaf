//! Nodes: compute nodes that host server instances and run the panel's agent.

pub mod gateway;
pub mod node;
pub mod repository;
pub mod status;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use gateway::{
    BandwidthCounters, CloneSpec, DiskResizeOutcome, FirewallRuleSpec, MediaEntry, MigrateDiskSpec,
    MigrateSpec, NodeActivityRecord, NodeGateway, NodeGatewayParity, NodeInfo, NodeStats,
    OrphanedDiskInfo, PassthroughDeviceInfo, PoolInfo, RaidArrayInfo, SmartDiskInfo,
    VncSessionInfo, VolumeInfo,
};
pub use node::Node;
pub use repository::NodeRepository;
pub use status::NodeStatus;
