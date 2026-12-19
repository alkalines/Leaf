//! Extension management contracts: installed extension summaries, hub
//! configuration, and the extension host port.

use std::collections::BTreeMap;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use semver::Version;

use crate::hub::{HubExtension, HubQuery};
use crate::points::ExtensionCategory;
use crate::settings::ExtensionSettingsForm;
use crate::status::ExtensionStatus;

/// Hub endpoint and credentials for one hub request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionHubConfig {
    /// Base URL of the configured hub; blank when no hub is configured.
    pub base_url: String,
    /// Username for basic authentication; blank selects bearer tokens.
    pub username: String,
    /// Hub token or password, when configured.
    pub token: Option<String>,
}

/// Manifest fields of an installed extension.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionManifestSummary {
    /// Display name.
    pub name: String,
    /// Author name.
    pub author: String,
    /// Installed version.
    pub version: Version,
    /// Short description.
    pub description: String,
    /// Extension or language pack.
    pub category: ExtensionCategory,
    /// Panel areas the extension contributes to.
    pub panels: Vec<String>,
    /// Optional update source URL.
    pub update_source: Option<String>,
}

/// One installed or discovered extension.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionSummary {
    /// Extension identifier.
    pub id: String,
    /// Parsed manifest fields, absent when discovery failed to read it.
    pub manifest: Option<ExtensionManifestSummary>,
    /// Current lifecycle status.
    pub status: ExtensionStatus,
    /// Whether the extension is enabled in persisted state.
    pub enabled: bool,
    /// Effective load order; lower values load first.
    pub load_order: i64,
    /// Effective settings: declared defaults overlaid with saved values.
    pub settings: BTreeMap<String, String>,
    /// Installed readme text when present.
    pub readme: Option<String>,
    /// Newer version advertised by the update source.
    pub update_available: Option<Version>,
}

/// The extension host operations the panel exposes.
#[async_trait]
pub trait ExtensionHostPort: Send + Sync {
    /// Every discovered extension, optionally filtered by category.
    ///
    /// # Errors
    ///
    /// Propagates host failures.
    fn list(
        &self,
        category: Option<ExtensionCategory>,
    ) -> Result<Vec<ExtensionSummary>, DomainError>;

    /// One installed extension by identifier.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown identifier and
    /// [`DomainError::Validation`] for a malformed identifier.
    fn get(&self, id: &str) -> Result<ExtensionSummary, DomainError>;

    /// Import an archive, validating checksum, traversal, limits, layout, and
    /// manifest before writing anything.
    ///
    /// # Errors
    ///
    /// Returns validation errors when the archive or manifest is rejected and
    /// propagates host failures.
    fn import_archive(
        &self,
        archive: Vec<u8>,
        checksum: Option<String>,
    ) -> Result<ExtensionSummary, DomainError>;

    /// Download an archive from `url` and import it.
    ///
    /// # Errors
    ///
    /// Returns validation errors for an invalid URL or rejected archive and
    /// propagates download failures.
    async fn install_from_url(
        &self,
        url: &str,
        checksum: Option<String>,
    ) -> Result<ExtensionSummary, DomainError>;

    /// Enable an installed extension and load its contributions.
    ///
    /// # Errors
    ///
    /// Returns validation errors for an incompatible extension, a conflict in
    /// safe mode, and not-found for an unknown identifier.
    fn enable(&self, id: &str) -> Result<ExtensionSummary, DomainError>;

    /// Disable an installed extension and unload it.
    ///
    /// # Errors
    ///
    /// Returns not-found for an unknown identifier and propagates host failures.
    fn disable(&self, id: &str) -> Result<ExtensionSummary, DomainError>;

    /// Replace an installed extension with a newer archive.
    ///
    /// # Errors
    ///
    /// Returns validation errors for an archive that is not newer or belongs to
    /// another identifier, and not-found for an unknown identifier.
    fn update(
        &self,
        id: &str,
        archive: Vec<u8>,
        checksum: Option<String>,
    ) -> Result<ExtensionSummary, DomainError>;

    /// Check every installed extension's update source and return refreshed
    /// summaries. Failures from individual update sources are logged and do
    /// not fail the call.
    ///
    /// # Errors
    ///
    /// Propagates host failures.
    async fn check_updates(&self) -> Result<Vec<ExtensionSummary>, DomainError>;

    /// Check one extension's update source and return its refreshed summary.
    ///
    /// # Errors
    ///
    /// Returns not-found for an unknown identifier, validation for a malformed
    /// identifier or unreadable manifest, and unavailable when the update
    /// source fails.
    async fn check_update(&self, id: &str) -> Result<ExtensionSummary, DomainError>;

    /// Download and apply the newer version advertised by the extension's
    /// update source.
    ///
    /// # Errors
    ///
    /// Returns not-found for an unknown identifier, validation when the
    /// extension has no update source, the source advertises no newer version,
    /// or the archive is rejected, and unavailable when the source or archive
    /// download fails.
    async fn update_from_source(&self, id: &str) -> Result<ExtensionSummary, DomainError>;

    /// Remove an installed extension and its contributions.
    ///
    /// # Errors
    ///
    /// Returns not-found for an unknown identifier and propagates host failures.
    fn uninstall(&self, id: &str) -> Result<(), DomainError>;

    /// Assign load orders in the given order.
    ///
    /// # Errors
    ///
    /// Returns validation errors for a duplicate identifier and not-found for an
    /// unknown identifier.
    fn reorder(&self, ids: &[String]) -> Result<(), DomainError>;

    /// The settings form for an installed extension.
    ///
    /// # Errors
    ///
    /// Returns not-found for an unknown identifier and validation when the
    /// manifest is unreadable.
    fn settings_form(&self, id: &str) -> Result<ExtensionSettingsForm, DomainError>;

    /// Save administrator-provided settings for an installed extension.
    ///
    /// # Errors
    ///
    /// Returns validation errors for undeclared or oversized values and
    /// not-found for an unknown identifier.
    fn save_settings(
        &self,
        id: &str,
        values: BTreeMap<String, String>,
    ) -> Result<ExtensionSettingsForm, DomainError>;

    /// Browse and search the configured hub.
    ///
    /// # Errors
    ///
    /// Returns unavailable when the hub is not configured or cannot be reached
    /// and validation for malformed hub metadata.
    async fn browse_hub(
        &self,
        config: &ExtensionHubConfig,
        query: &HubQuery,
    ) -> Result<Vec<HubExtension>, DomainError>;

    /// Download, verify, and install a hub extension.
    ///
    /// # Errors
    ///
    /// Returns not-found when the hub does not publish the extension,
    /// validation when the checksum or archive is rejected, and unavailable
    /// when the hub cannot be reached.
    async fn install_from_hub(
        &self,
        config: &ExtensionHubConfig,
        id: &str,
    ) -> Result<ExtensionSummary, DomainError>;

    /// Download, verify, and apply a newer hub version.
    ///
    /// # Errors
    ///
    /// Returns not-found when the extension or hub entry is missing,
    /// validation when the checksum or archive is rejected, and unavailable
    /// when the hub cannot be reached.
    async fn update_from_hub(
        &self,
        config: &ExtensionHubConfig,
        id: &str,
    ) -> Result<ExtensionSummary, DomainError>;

    /// Apply runtime-tunable host settings.
    ///
    /// # Errors
    ///
    /// Propagates host failures when the host cannot reopen.
    fn apply_settings(
        &self,
        safe_mode: bool,
        development_mode: bool,
        import_size_limit_bytes: u64,
    ) -> Result<(), DomainError>;
}

/// Reports enabled extensions whose declared compatibility excludes a target
/// panel version.
pub trait ExtensionCompatibility: Send + Sync {
    /// Enabled extensions whose declared compatibility excludes
    /// `target_version`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when `target_version` is not a
    /// valid version, and propagates host failures.
    fn incompatible_enabled_extensions(
        &self,
        target_version: &str,
    ) -> Result<Vec<String>, DomainError>;
}
