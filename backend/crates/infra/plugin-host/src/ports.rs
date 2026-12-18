//! External services the extension host calls during lifecycle and sandbox
//! execution.

use std::sync::Arc;

use domain_extensions::{ExtensionPointRegistry, ResolvedExtensionPoints};
use semver::Version;

use crate::error::ExtensionError;
use crate::manifest::ExtensionId;

/// An archive downloaded from a URL together with its optional checksum.
#[derive(Debug, Clone)]
pub struct FetchedArchive {
    /// Raw archive bytes.
    pub bytes: Vec<u8>,
    /// Expected SHA-256 hex digest when the source publishes one.
    pub checksum: Option<String>,
}

/// An update advertised by an extension's update source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionUpdate {
    /// Newer version advertised by the source.
    pub version: Version,
    /// Absolute HTTP(S) URL of the advertised archive.
    pub archive_url: String,
    /// Expected SHA-256 hex digest of the archive, when published.
    pub checksum: Option<String>,
}

/// Resolves the latest update advertised at an extension's update source URL.
#[async_trait::async_trait]
pub trait ExtensionUpdateSource: Send + Sync {
    /// Return the update advertised at `source`, or `None` when the source
    /// advertises nothing.
    ///
    /// # Errors
    ///
    /// Returns an error when the source cannot be reached or its response is
    /// malformed.
    async fn latest_update(&self, source: &str) -> Result<Option<ExtensionUpdate>, ExtensionError>;
}

/// Downloads extension archives for URL imports and update-source updates.
#[async_trait::async_trait]
pub trait ExtensionArchiveFetcher: Send + Sync {
    /// Download the archive at `url`.
    ///
    /// # Errors
    ///
    /// Returns an error when the URL cannot be reached or the response is
    /// malformed.
    async fn fetch(&self, url: &str) -> Result<FetchedArchive, ExtensionError>;
}

/// Performs HTTP requests on behalf of a sandboxed extension after the host
/// checked the manifest allowlist.
pub trait ExtensionHttpClient: Send + Sync {
    /// Perform one request to `host` and `path`.
    ///
    /// # Errors
    ///
    /// Returns an error when the request fails.
    fn request(&self, host: &str, path: &str) -> Result<(), ExtensionError>;
}

/// Receives lifecycle notifications so extension points are registered while
/// an extension is loaded and dropped when it is disabled, failed, or
/// uninstalled.
pub trait ExtensionRegistrationHook: Send + Sync {
    /// Publish `points` contributed by the enabled extension `id`.
    fn register(&self, _id: &ExtensionId, _points: &ResolvedExtensionPoints) {}

    /// Remove everything `id` registered.
    fn unregister(&self, id: &ExtensionId);
}

/// No update source configured.
#[derive(Debug, Default)]
pub struct NoUpdateSource;

#[async_trait::async_trait]
impl ExtensionUpdateSource for NoUpdateSource {
    async fn latest_update(
        &self,
        _source: &str,
    ) -> Result<Option<ExtensionUpdate>, ExtensionError> {
        Ok(None)
    }
}

/// URL imports disabled.
#[derive(Debug, Default)]
pub struct NoArchiveFetcher;

#[async_trait::async_trait]
impl ExtensionArchiveFetcher for NoArchiveFetcher {
    async fn fetch(&self, _url: &str) -> Result<FetchedArchive, ExtensionError> {
        Err(ExtensionError::Unavailable(
            "archive downloads are not configured".into(),
        ))
    }
}

/// No outbound HTTP bridge configured; allowlisted requests fail.
#[derive(Debug, Default)]
pub struct NoHttpClient;

impl ExtensionHttpClient for NoHttpClient {
    fn request(&self, host: &str, _path: &str) -> Result<(), ExtensionError> {
        Err(ExtensionError::Unavailable(format!(
            "HTTP bridge is not configured for host `{host}`"
        )))
    }
}

/// No registration cleanup needed.
#[derive(Debug, Default)]
pub struct NoRegistrationHook;

impl ExtensionRegistrationHook for NoRegistrationHook {
    fn unregister(&self, _id: &ExtensionId) {}
}

/// Publishes enabled extensions' points into a shared registry.
pub struct RegistryRegistrationHook {
    registry: Arc<ExtensionPointRegistry>,
}

impl RegistryRegistrationHook {
    /// Wrap `registry` so the host can register and unregister contributions.
    #[must_use]
    pub fn new(registry: Arc<ExtensionPointRegistry>) -> Self {
        Self { registry }
    }

    /// The shared registry this hook writes to.
    #[must_use]
    pub fn registry(&self) -> &Arc<ExtensionPointRegistry> {
        &self.registry
    }
}

impl ExtensionRegistrationHook for RegistryRegistrationHook {
    fn register(&self, id: &ExtensionId, points: &ResolvedExtensionPoints) {
        if let Err(error) = self.registry.register(id.as_str(), points.clone()) {
            tracing::warn!(extension = %id, %error, "cannot register extension points");
        }
    }

    fn unregister(&self, id: &ExtensionId) {
        self.registry.unregister(id.as_str());
    }
}

/// The external services an [`crate::ExtensionHost`] uses.
#[derive(Clone)]
pub struct HostPorts {
    /// Update source checker.
    pub update_source: Arc<dyn ExtensionUpdateSource>,
    /// Archive downloader for URL imports.
    pub archive_fetcher: Arc<dyn ExtensionArchiveFetcher>,
    /// HTTP bridge used by sandboxed extensions.
    pub http_client: Arc<dyn ExtensionHttpClient>,
    /// Cleanup hook invoked on uninstall.
    pub registration_hook: Arc<dyn ExtensionRegistrationHook>,
}

impl Default for HostPorts {
    fn default() -> Self {
        Self {
            update_source: Arc::new(NoUpdateSource),
            archive_fetcher: Arc::new(NoArchiveFetcher),
            http_client: Arc::new(NoHttpClient),
            registration_hook: Arc::new(NoRegistrationHook),
        }
    }
}
