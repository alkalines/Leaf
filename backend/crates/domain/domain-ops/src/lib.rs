//! Panel operations: health check model, log files, and the system probe port.

pub mod health;
pub mod logs;
pub mod version;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use health::{
    DiskSpace, HealthCheck, HealthCheckKind, HealthConfig, HealthProbe, HealthReport, HealthStatus,
    RuntimeInfo,
};
pub use logs::{LogFileName, LogLevelCounts, PanelLogFile, PanelLogStore, PanelLogUploader};
pub use version::Version;
