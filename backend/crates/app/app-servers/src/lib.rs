//! `ServerService` and `ProvisioningService`: what a user may do, and what the
//! worker does.
pub mod console;
pub mod lifecycle;
pub mod provisioning;
pub mod schedules;
pub mod service;

pub use provisioning::ProvisioningService;
pub mod transfer;
pub use schedules::{ScheduleEntry, ScheduleService};
pub use service::{Actor, NewServer, ServerService};
