//! Panel operations: health check model and the system probe port.

pub mod health;
pub mod version;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use health::{
    DiskSpace, HealthCheck, HealthCheckKind, HealthConfig, HealthProbe, HealthReport, HealthStatus,
    RuntimeInfo,
};
pub use version::Version;
