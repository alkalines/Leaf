//! Servers: instances (VMs, containers, game servers) users create and control.

pub mod advanced;
pub mod allocation;
pub mod bandwidth;
pub mod job;
pub mod kind;
pub mod power;
pub mod repository;
pub mod server;
pub mod shutdown;
pub mod spec;
pub mod status;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use advanced::{
    AdvancedConfig, BootDevice, CdRomSlot, CpuMode, CpuTopology, DiskCacheMode, IoMode, NumaConfig,
    OvercommitRatio,
};
pub use allocation::Allocation;
pub use bandwidth::{BandwidthLimitGb, BandwidthUsage, SpeedCapMbps, SpeedCaps};
pub use job::JobQueue;
pub use kind::ServerKind;
pub use power::{PowerAction, PowerActionRecord, PowerActionStatus};
pub use repository::ServerRepository;
pub use server::Server;
pub use shutdown::SelfShutdown;
pub use spec::ServerSpec;
pub use status::ServerStatus;
