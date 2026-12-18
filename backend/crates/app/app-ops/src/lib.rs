//! Panel operations: health checks over the system probes and repositories.

pub mod health;

pub use health::{HealthPorts, HealthService};
