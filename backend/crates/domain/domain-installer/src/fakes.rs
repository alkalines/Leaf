//! In-memory doubles for the installer ports, behind the `fakes` feature.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;

use crate::config::{CatalogCategory, DatabaseConfig, EnvironmentDocument, Requirement};
use crate::ports::{
    DatabaseProvisioner, EggCatalog, EnvironmentWriter, InstallationMarker, RequirementsProbe,
};

/// An [`InstallationMarker`] kept in memory.
#[derive(Debug, Default)]
pub struct InMemoryInstallationMarker {
    installed: AtomicBool,
}

impl InMemoryInstallationMarker {
    /// Whether the marker is set.
    #[must_use]
    pub fn is_installed_now(&self) -> bool {
        self.installed.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl InstallationMarker for InMemoryInstallationMarker {
    async fn is_installed(&self) -> Result<bool, DomainError> {
        Ok(self.is_installed_now())
    }

    async fn mark_installed(&self) -> Result<(), DomainError> {
        if self.installed.swap(true, Ordering::SeqCst) {
            return Err(DomainError::conflict("the panel is already installed"));
        }
        Ok(())
    }
}

/// A [`RequirementsProbe`] whose checks the test sets.
#[derive(Debug, Default)]
pub struct FakeRequirementsProbe {
    requirements: Mutex<Vec<Requirement>>,
}

impl FakeRequirementsProbe {
    /// A probe that reports the given checks.
    #[must_use]
    pub fn with(requirements: Vec<Requirement>) -> Self {
        Self {
            requirements: Mutex::new(requirements),
        }
    }

    /// Replace the checks the probe reports.
    pub fn set(&self, requirements: Vec<Requirement>) {
        *self
            .requirements
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = requirements;
    }
}

#[async_trait]
impl RequirementsProbe for FakeRequirementsProbe {
    async fn check(&self) -> Result<Vec<Requirement>, DomainError> {
        Ok(self
            .requirements
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone())
    }
}

/// A [`DatabaseProvisioner`] that records calls and can be told to fail.
#[derive(Debug, Default)]
pub struct FakeDatabaseProvisioner {
    validate_failure: Mutex<Option<String>>,
    migrate_failure: Mutex<Option<String>>,
    validated: AtomicUsize,
    migrated: AtomicUsize,
}

impl FakeDatabaseProvisioner {
    /// Make [`DatabaseProvisioner::validate`] fail with `reason`.
    pub fn fail_validate(&self, reason: impl Into<String>) {
        *self
            .validate_failure
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(reason.into());
    }

    /// Make [`DatabaseProvisioner::migrate`] fail with `reason`.
    pub fn fail_migrate(&self, reason: impl Into<String>) {
        *self
            .migrate_failure
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(reason.into());
    }

    /// Clear both configured failures, so a retry can succeed.
    pub fn clear_failures(&self) {
        *self
            .validate_failure
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
        *self
            .migrate_failure
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// How many times validation ran.
    #[must_use]
    pub fn validated(&self) -> usize {
        self.validated.load(Ordering::SeqCst)
    }

    /// How many times migration ran.
    #[must_use]
    pub fn migrated(&self) -> usize {
        self.migrated.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl DatabaseProvisioner for FakeDatabaseProvisioner {
    async fn validate(&self, _config: &DatabaseConfig) -> Result<(), DomainError> {
        self.validated.fetch_add(1, Ordering::SeqCst);
        if let Some(reason) = self
            .validate_failure
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
        {
            return Err(DomainError::unavailable(reason));
        }
        Ok(())
    }

    async fn migrate(&self, _config: &DatabaseConfig) -> Result<(), DomainError> {
        self.migrated.fetch_add(1, Ordering::SeqCst);
        if let Some(reason) = self
            .migrate_failure
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
        {
            return Err(DomainError::unavailable(reason));
        }
        Ok(())
    }
}

/// An [`EnvironmentWriter`] that records the last document written.
#[derive(Debug, Default)]
pub struct RecordingEnvironmentWriter {
    document: Mutex<Option<EnvironmentDocument>>,
}

impl RecordingEnvironmentWriter {
    /// The last document written, when any.
    #[must_use]
    pub fn document(&self) -> Option<EnvironmentDocument> {
        self.document
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[async_trait]
impl EnvironmentWriter for RecordingEnvironmentWriter {
    async fn write(&self, document: &EnvironmentDocument) -> Result<(), DomainError> {
        *self.document.lock().unwrap_or_else(PoisonError::into_inner) = Some(document.clone());
        Ok(())
    }
}

/// An [`EggCatalog`] whose catalog and installed eggs live in memory.
#[derive(Debug, Default)]
pub struct InMemoryEggCatalog {
    categories: Mutex<Vec<CatalogCategory>>,
    installed: Mutex<Vec<String>>,
    install_failure: Mutex<Option<String>>,
}

impl InMemoryEggCatalog {
    /// A catalog offering the given categories.
    #[must_use]
    pub fn with_catalog(categories: Vec<CatalogCategory>) -> Self {
        Self {
            categories: Mutex::new(categories),
            installed: Mutex::new(Vec::new()),
            install_failure: Mutex::new(None),
        }
    }

    /// Replace the catalog.
    pub fn set_catalog(&self, categories: Vec<CatalogCategory>) {
        *self
            .categories
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = categories;
    }

    /// The egg identifiers whose installation was started.
    #[must_use]
    pub fn installed(&self) -> Vec<String> {
        self.installed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Make [`EggCatalog::install`] fail with `reason`.
    pub fn fail_install(&self, reason: impl Into<String>) {
        *self
            .install_failure
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(reason.into());
    }
}

#[async_trait]
impl EggCatalog for InMemoryEggCatalog {
    async fn catalog(&self) -> Result<Vec<CatalogCategory>, DomainError> {
        Ok(self
            .categories
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone())
    }

    async fn install(&self, egg_id: &str) -> Result<(), DomainError> {
        if let Some(reason) = self
            .install_failure
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
        {
            return Err(DomainError::unavailable(reason));
        }
        self.installed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(egg_id.to_owned());
        Ok(())
    }
}
