//! External services the extension host calls during lifecycle and sandbox
//! execution.

use std::sync::Arc;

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

/// Resolves the latest published version for an extension update source URL.
pub trait ExtensionUpdateSource: Send + Sync {
    /// Return the latest version advertised at `source`, or `None` when the
    /// source advertises nothing.
    ///
    /// # Errors
    ///
    /// Returns an error when the source cannot be reached or its response is
    /// malformed.
    fn latest_version(&self, source: &str) -> Result<Option<Version>, ExtensionError>;
}

/// Downloads extension archives for URL imports.
pub trait ExtensionArchiveFetcher: Send + Sync {
    /// Download the archive at `url`.
    ///
    /// # Errors
    ///
    /// Returns an error when the URL cannot be reached or the response is
    /// malformed.
    fn fetch(&self, url: &str) -> Result<FetchedArchive, ExtensionError>;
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

/// Receives lifecycle notifications so extension points can drop the state an
/// uninstalled extension registered.
pub trait ExtensionRegistrationHook: Send + Sync {
    /// Remove everything `id` registered.
    fn unregister(&self, id: &ExtensionId);
}

/// No update source configured.
#[derive(Debug, Default)]
pub struct NoUpdateSource;

impl ExtensionUpdateSource for NoUpdateSource {
    fn latest_version(&self, _source: &str) -> Result<Option<Version>, ExtensionError> {
        Ok(None)
    }
}

/// URL imports disabled.
#[derive(Debug, Default)]
pub struct NoArchiveFetcher;

impl ExtensionArchiveFetcher for NoArchiveFetcher {
    fn fetch(&self, _url: &str) -> Result<FetchedArchive, ExtensionError> {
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
