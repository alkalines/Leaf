//! Panel operations: health checks over the system probes and repositories,
//! and the panel log viewer.

pub mod health;
pub mod logs;

pub use health::{HealthPorts, HealthService};
pub use logs::{
    DEFAULT_TAIL_LINES, LogDownload, LogPorts, LogService, LogTail, LogUpload, MAX_TAIL_LINES,
};
