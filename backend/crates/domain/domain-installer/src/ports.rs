//! The ports the installer adapters implement.

use async_trait::async_trait;
use leaf_kernel::error::DomainError;

use crate::config::{CatalogCategory, DatabaseConfig, EnvironmentDocument, Requirement};

/// The installation marker: whether the panel is installed, and writing the
/// marker once completion has succeeded.
#[async_trait]
pub trait InstallationMarker: Send + Sync {
    /// Whether the panel is installed.
    async fn is_installed(&self) -> Result<bool, DomainError>;

    /// Mark the panel installed.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the panel is already installed,
    /// and the storage error when the marker cannot be written.
    async fn mark_installed(&self) -> Result<(), DomainError>;
}

/// The runtime checks the requirements step runs.
#[async_trait]
pub trait RequirementsProbe: Send + Sync {
    /// Run every requirement check.
    async fn check(&self) -> Result<Vec<Requirement>, DomainError>;
}

/// Validating the database connection and running the migrations.
#[async_trait]
pub trait DatabaseProvisioner: Send + Sync {
    /// Check that the settings reach a database.
    async fn validate(&self, config: &DatabaseConfig) -> Result<(), DomainError>;

    /// Apply the panel migrations to the database.
    async fn migrate(&self, config: &DatabaseConfig) -> Result<(), DomainError>;
}

/// Writing the environment configuration at completion.
#[async_trait]
pub trait EnvironmentWriter: Send + Sync {
    /// Write the environment document.
    async fn write(&self, document: &EnvironmentDocument) -> Result<(), DomainError>;
}

/// The egg catalog the content step offers and the egg installation completion
/// starts.
#[async_trait]
pub trait EggCatalog: Send + Sync {
    /// The catalog, grouped by category.
    async fn catalog(&self) -> Result<Vec<CatalogCategory>, DomainError>;

    /// Start installing one catalog egg.
    async fn install(&self, egg_id: &str) -> Result<(), DomainError>;
}
