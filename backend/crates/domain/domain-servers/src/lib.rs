//! Servers: instances (VMs, containers, game servers) users create and control.

pub mod addresses;

pub mod advanced;
pub mod allocation;
pub mod bandwidth;
pub mod configuration;
pub mod console;
pub mod cron;
pub mod job;
pub mod kind;
pub mod limits;
pub mod observed;
pub mod owner;
pub mod power;
pub mod repository;
pub mod schedule;
pub mod server;
pub mod shutdown;
pub mod spec;
pub mod status;
pub mod transfer;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use addresses::{ServerAddress, ServerAddressAllocator};

pub use advanced::{
    AdvancedConfig, BootDevice, CdRomSlot, CpuMode, CpuTopology, DiskCacheMode, IoMode, NumaConfig,
    OvercommitRatio,
};
pub use allocation::Allocation;
pub use bandwidth::{BandwidthLimitGb, BandwidthUsage, SpeedCapMbps, SpeedCaps};
pub use configuration::ServerConfiguration;
pub use console::{ConsoleSession, ConsoleSessionRepository};
pub use job::JobQueue;
pub use kind::ServerKind;
pub use limits::{FeatureLimits, ResourceLimits};
pub use observed::{
    DesiredPower, DriftRecord, INTERRUPTED_BY_RESTART, ObservedInstanceState, ObservedLifecycle,
    OrphanInstance,
};
pub use owner::ServerOwner;
pub use power::{PowerAction, PowerActionRecord, PowerActionStatus};
pub use repository::{PlacementLock, ServerRepository};
pub use schedule::{
    MAX_TASK_OFFSET_SECONDS, NewSchedule, NewScheduleTask, Schedule, ScheduleChanges,
    ScheduleRepository, ScheduleTask, ScheduleTaskChanges, StoredSchedule,
};
pub use server::{Server, validate_rebuild_password};
pub use shutdown::SelfShutdown;
pub use spec::ServerSpec;
pub use status::ServerStatus;
pub use transfer::{
    BatchItem, BatchItemStatus, BatchStatus, Transfer, TransferBatch, TransferBatchRepository,
    TransferRepository, TransferStatus, run_transfer_batch_contract,
};
