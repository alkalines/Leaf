//! First-run installer: the installation marker, step configuration, and the
//! ports the installer adapters implement.

pub mod config;
pub mod ports;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use config::{
    AdminAccount, CacheConfig, CatalogCategory, CatalogEgg, DatabaseConfig, EnvironmentConfig,
    EnvironmentDocument, InstallationOutcome, InstallationRequest, InstallerStep, QueueConfig,
    Requirement, RequirementsReport, SUPPORTED_LANGUAGES, SessionConfig,
};
pub use ports::{
    DatabaseProvisioner, EggCatalog, EnvironmentWriter, InstallationMarker, RequirementsProbe,
};
