//! `ServerService` and `ProvisioningService`: what a user may do, and what the
//! worker does.
pub mod configuration;
pub mod console;
pub mod lifecycle;
mod placeholders;
pub mod provisioning;
pub mod schedule_document;
pub mod schedule_runner;
pub mod schedules;
mod scrollback;
pub mod service;
pub mod startup;
pub mod task_types;
mod tasks;
mod tickets;
pub mod transfer;

pub use configuration::{
    ConfigurationAllocation, ConfigurationService, ProcessConfiguration, ProcessStartup,
    ResolvedConfigFile, ResolvedReplacement, ServerConfiguration, StopConfiguration, StopKind,
};
pub use placeholders::HIDDEN_VALUE;
pub use provisioning::ProvisioningService;
pub use schedule_document::{
    MAX_SCHEDULE_DOCUMENT_BYTES, SCHEDULE_DOCUMENT_VERSION, ScheduleDocument, ScheduleTaskDocument,
};
pub use schedule_runner::{ScheduleRunner, Sleeper, TokioSleeper};
pub use schedules::{NewTask, ScheduleEntry, ScheduleService};
pub use service::{
    Actor, NewServer, NewServerFromBackup, NewServerFromConfiguration, ServerService,
};
pub use startup::{StartupError, StartupService, StartupSettings, StartupVariable};
pub use task_types::{TaskType, TaskTypeRegistry};
