//! `ExtensionService`: extension management use cases over the extension host
//! port.

use std::collections::BTreeMap;
mod background;
use std::sync::Arc;

pub use background::{BackgroundTaskOutcome, BackgroundTaskRunner};
use domain_extensions::{
    ExtensionCategory, ExtensionHostPort, ExtensionHubConfig, ExtensionSettingsForm,
    ExtensionSummary, HubExtension, HubQuery,
};
use leaf_kernel::error::DomainError;

/// Extension discovery, lifecycle, settings, and hub use cases.
pub struct ExtensionService {
    host: Arc<dyn ExtensionHostPort>,
}

impl ExtensionService {
    /// Build the service over its extension host port.
    #[must_use]
    pub fn new(host: Arc<dyn ExtensionHostPort>) -> Self {
        Self { host }
    }

    /// Every discovered extension, optionally filtered by category.
    ///
    /// # Errors
    ///
    /// Propagates host failures.
    pub fn list(
        &self,
        category: Option<ExtensionCategory>,
    ) -> Result<Vec<ExtensionSummary>, DomainError> {
        self.host.list(category)
    }

    /// One installed extension by identifier.
    ///
    /// # Errors
    ///
    /// Returns not-found for an unknown identifier and validation for a
    /// malformed identifier.
    pub fn get(&self, id: &str) -> Result<ExtensionSummary, DomainError> {
        self.host.get(id)
    }

    /// Import an archive.
    ///
    /// # Errors
    ///
    /// Returns validation errors when the archive or manifest is rejected and
    /// propagates host failures.
    pub fn import_archive(
        &self,
        archive: Vec<u8>,
        checksum: Option<String>,
    ) -> Result<ExtensionSummary, DomainError> {
        self.host.import_archive(archive, checksum)
    }

    /// Download an archive from `url` and import it.
    ///
    /// # Errors
    ///
    /// Returns validation errors for an invalid URL or rejected archive and
    /// propagates download failures.
    pub async fn install_from_url(
        &self,
        url: &str,
        checksum: Option<String>,
    ) -> Result<ExtensionSummary, DomainError> {
        self.host.install_from_url(url, checksum).await
    }

    /// Enable an installed extension and load its contributions.
    ///
    /// # Errors
    ///
    /// Returns validation errors for an incompatible extension, a conflict in
    /// safe mode, and not-found for an unknown identifier.
    pub fn enable(&self, id: &str) -> Result<ExtensionSummary, DomainError> {
        self.host.enable(id)
    }

    /// Disable an installed extension and unload it.
    ///
    /// # Errors
    ///
    /// Returns not-found for an unknown identifier and propagates host failures.
    pub fn disable(&self, id: &str) -> Result<ExtensionSummary, DomainError> {
        self.host.disable(id)
    }

    /// Replace an installed extension with a newer archive.
    ///
    /// # Errors
    ///
    /// Returns validation errors for an archive that is not newer or belongs to
    /// another identifier, and not-found for an unknown identifier.
    pub fn update(
        &self,
        id: &str,
        archive: Vec<u8>,
        checksum: Option<String>,
    ) -> Result<ExtensionSummary, DomainError> {
        self.host.update(id, archive, checksum)
    }

    /// Check every installed extension's update source and return refreshed
    /// summaries.
    ///
    /// # Errors
    ///
    /// Propagates host failures.
    pub async fn check_updates(&self) -> Result<Vec<ExtensionSummary>, DomainError> {
        self.host.check_updates().await
    }

    /// Check one extension's update source and return its refreshed summary.
    ///
    /// # Errors
    ///
    /// Returns not-found for an unknown identifier, validation for a malformed
    /// identifier or unreadable manifest, and unavailable when the update
    /// source fails.
    pub async fn check_update(&self, id: &str) -> Result<ExtensionSummary, DomainError> {
        self.host.check_update(id).await
    }

    /// Download and apply the newer version advertised by the extension's
    /// update source.
    ///
    /// # Errors
    ///
    /// Returns not-found for an unknown identifier, validation when the
    /// extension has no update source, the source advertises no newer version,
    /// or the archive is rejected, and unavailable when the source or archive
    /// download fails.
    pub async fn update_from_source(&self, id: &str) -> Result<ExtensionSummary, DomainError> {
        self.host.update_from_source(id).await
    }

    /// Remove an installed extension and its contributions.
    ///
    /// # Errors
    ///
    /// Returns not-found for an unknown identifier and propagates host failures.
    pub fn uninstall(&self, id: &str) -> Result<(), DomainError> {
        self.host.uninstall(id)
    }

    /// Assign load orders in the given order.
    ///
    /// # Errors
    ///
    /// Returns validation errors for a duplicate identifier and not-found for an
    /// unknown identifier.
    pub fn reorder(&self, ids: &[String]) -> Result<(), DomainError> {
        self.host.reorder(ids)
    }

    /// The settings form for an installed extension.
    ///
    /// # Errors
    ///
    /// Returns not-found for an unknown identifier and validation when the
    /// manifest is unreadable.
    pub fn settings_form(&self, id: &str) -> Result<ExtensionSettingsForm, DomainError> {
        self.host.settings_form(id)
    }

    /// Save administrator-provided settings for an installed extension.
    ///
    /// # Errors
    ///
    /// Returns validation errors for undeclared or oversized values and
    /// not-found for an unknown identifier.
    pub fn save_settings(
        &self,
        id: &str,
        values: BTreeMap<String, String>,
    ) -> Result<ExtensionSettingsForm, DomainError> {
        self.host.save_settings(id, values)
    }

    /// Browse and search the configured hub.
    ///
    /// # Errors
    ///
    /// Returns unavailable when the hub is not configured or cannot be reached
    /// and validation for malformed hub metadata.
    pub async fn browse_hub(
        &self,
        config: &ExtensionHubConfig,
        query: &HubQuery,
    ) -> Result<Vec<HubExtension>, DomainError> {
        self.host.browse_hub(config, query).await
    }

    /// Download, verify, and install a hub extension.
    ///
    /// # Errors
    ///
    /// Returns not-found when the hub does not publish the extension,
    /// validation when the checksum or archive is rejected, and unavailable
    /// when the hub cannot be reached.
    pub async fn install_from_hub(
        &self,
        config: &ExtensionHubConfig,
        id: &str,
    ) -> Result<ExtensionSummary, DomainError> {
        self.host.install_from_hub(config, id).await
    }

    /// Download, verify, and apply a newer hub version.
    ///
    /// # Errors
    ///
    /// Returns not-found when the extension or hub entry is missing,
    /// validation when the checksum or archive is rejected, and unavailable
    /// when the hub cannot be reached.
    pub async fn update_from_hub(
        &self,
        config: &ExtensionHubConfig,
        id: &str,
    ) -> Result<ExtensionSummary, DomainError> {
        self.host.update_from_hub(config, id).await
    }

    /// Apply runtime-tunable host settings.
    ///
    /// # Errors
    ///
    /// Propagates host failures when the host cannot reopen.
    pub fn apply_settings(
        &self,
        safe_mode: bool,
        development_mode: bool,
        import_size_limit_bytes: u64,
    ) -> Result<(), DomainError> {
        self.host
            .apply_settings(safe_mode, development_mode, import_size_limit_bytes)
    }
}
