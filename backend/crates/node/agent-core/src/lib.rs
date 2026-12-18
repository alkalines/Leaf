//! `InstanceProvider` port, capability traits, `ProviderRegistry` and
//! `MockProvider` (`mock` feature).
//!
//! Transport-free on purpose: everything here is unit-tested without gRPC, and
//! `agent-grpc` is the only crate that turns these calls into the protocol.

pub mod console;
pub mod exec;
pub mod kind;
pub mod lifecycle;
pub mod media;
pub mod network;
pub mod passthrough;
pub mod provider;
pub mod registry;
pub mod spec;
pub mod state;
pub mod stats;
pub mod storage;

#[cfg(any(test, feature = "test-support"))]
pub mod testing;

#[cfg(any(test, feature = "mock"))]
pub mod mock;

pub use console::{ConsoleProvider, VncSession};
pub use exec::{ExecOutput, ExecProvider};
pub use kind::InstanceKind;
pub use lifecycle::{
    CloneRequest, LifecycleProvider, MigrateDiskRequest, MigrateRequest, RebuildRequest,
    ResizeRequest,
};
pub use media::{MediaDownload, MediaEntry, MediaKind, MediaProvider};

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
pub use stats::{InstanceStats, NodeStats};
pub use storage::{
    DiskResizeResult, OrphanedDiskInfo, PoolInfo, RaidArrayInfo, SmartDiskInfo, StorageProvider,
    VolumeInfo,
};

#[cfg(test)]
mod contract_tests;
