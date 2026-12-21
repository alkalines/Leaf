//! Node-local `config.yml`: versioned bootstrap, desired, and applied sections
//! with local validation, atomic persistence, and subsystem apply rollback.

mod apply;
mod document;
mod error;
mod handle;
mod model;
mod roots;
mod secret;
mod store;

pub use apply::{
    ApplyEngine, ApplyReport, ApplyResult, SubsystemApplier, SubsystemAppliers, SubsystemFailure,
};
pub use document::{
    DataRoot, DataRootPurpose, DesiredConfig, FeaturesConfig, FirewallConfig, FirewallToggles,
    NetworkSpec, PoolSpec, UpnpConfig,
};
pub use error::{ConfigError, FieldError, FieldErrorKind};
pub use handle::ConfigHandle;
pub use model::{
    AppliedState, BootstrapConfig, NodeConfig, ProviderEndpoints, SCHEMA_VERSION, Subsystem,
    SubsystemStatus, SubsystemStatuses,
};
pub use roots::{
    DataRootHealth, DataRootProbe, FilesystemDataRootProbe, RootCapacityProbe, probe_roots,
    probe_roots_with,
};
pub use store::{ApplyOutcome, BootstrapOutcome, ConfigSnapshot, NodeConfigStore};
