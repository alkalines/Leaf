//! Extension hub browsing and install/update with checksum verification.

use std::sync::Arc;

use async_trait::async_trait;
use domain_extensions::{ExtensionHubClient, HubCredentials, HubExtension, HubQuery};
use leaf_kernel::error::DomainError;

use crate::archive::sha256_hex;
use crate::error::ExtensionError;
use crate::host::ExtensionHost;
use crate::manifest::{ExtensionId, validate_http_url};

/// A configured extension hub and the host lifecycle it installs into.
pub struct ExtensionHub {
    base_url: String,
    credentials: Option<HubCredentials>,
    client: Arc<dyn ExtensionHubClient>,
}

impl ExtensionHub {
    /// Build the hub over a base URL, optional credentials, and a transport.
    ///
    /// A blank token leaves requests unauthenticated; a token with a blank
    /// username is sent as a bearer token and a username switches to basic
    /// authentication.
    #[must_use]
    pub fn new(
        base_url: impl Into<String>,
        username: impl Into<String>,
        token: Option<String>,
        client: Arc<dyn ExtensionHubClient>,
    ) -> Self {
        let base_url = base_url.into().trim().trim_end_matches('/').to_owned();
        let username = username.into().trim().to_owned();
        let credentials = token
            .filter(|token| !token.trim().is_empty())
            .map(|token| HubCredentials { username, token });
        Self {
            base_url,
            credentials,
            client,
        }
    }

    /// The configured hub base URL.
    #[must_use]
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Whether a hub URL is configured.
    #[must_use]
    pub fn is_configured(&self) -> bool {
        !self.base_url.is_empty()
    }

    /// Browse and search the hub. Results are filtered by the query and sorted
    /// by identifier.
    ///
    /// # Errors
    ///
    /// Returns [`ExtensionError::Unavailable`] when the hub is not configured
    /// or cannot be reached, and [`ExtensionError::Validation`] when the hub
    /// returns malformed metadata.
    pub async fn browse(&self, query: &HubQuery) -> Result<Vec<HubExtension>, ExtensionError> {
        if self.base_url.is_empty() {
            return Err(ExtensionError::Unavailable(
                "extension hub is not configured".into(),
            ));
        }
        let entries = self
            .client
            .search(&self.base_url, query, self.credentials.as_ref())
            .await
            .map_err(map_hub_error)?;
        let mut matching = Vec::new();
        for entry in entries {
            entry
                .validate()
                .map_err(|error| ExtensionError::Validation(error.to_string()))?;
            if query.matches(&entry) {
                matching.push(entry);
            }
        }
        matching.sort_by(|left, right| left.id.cmp(&right.id));
        Ok(matching)
    }

    /// Download and checksum-verify the archive for `id` without touching a
    /// host.
    ///
    /// # Errors
    ///
    /// Returns [`ExtensionError::NotFound`] when the hub does not publish the
    /// extension, [`ExtensionError::ChecksumMismatch`] when the archive does
    /// not match its published digest, or a hub transport error.
    pub async fn fetch_archive(
        &self,
        id: &ExtensionId,
    ) -> Result<(Vec<u8>, String), ExtensionError> {
        let entry = self.entry(id).await?;
        let checksum = normalize_checksum(&entry.checksum);
        let bytes = self.download_verified(&entry).await?;
        Ok((bytes, checksum))
    }

    /// Download and install a hub extension. Nothing is written until the
    /// checksum and archive are verified.
    ///
    /// # Errors
    ///
    /// Returns [`ExtensionError::NotFound`] when the hub does not publish the
    /// extension, [`ExtensionError::ChecksumMismatch`] when the archive does
    /// not match its published digest, or an archive/installation error.
    pub async fn install(
        &self,
        host: &mut ExtensionHost,
        id: &ExtensionId,
    ) -> Result<ExtensionId, ExtensionError> {
        let (bytes, checksum) = self.fetch_archive(id).await?;
        host.import_expected(id, &bytes, Some(&checksum))
    }

    /// Download and apply a newer hub version of an installed extension.
    /// Nothing changes when the hub, checksum, or archive fails.
    ///
    /// # Errors
    ///
    /// Returns [`ExtensionError::NotFound`] when the extension is not
    /// installed or not published by the hub, [`ExtensionError::ChecksumMismatch`]
    /// when the archive does not match its published digest, or an
    /// archive/update error.
    pub async fn update(
        &self,
        host: &mut ExtensionHost,
        id: &ExtensionId,
    ) -> Result<(), ExtensionError> {
        if host.get(id).is_none() {
            return Err(ExtensionError::NotFound(id.clone()));
        }
        let (bytes, checksum) = self.fetch_archive(id).await?;
        host.update(id, &bytes, Some(&checksum))
    }

    async fn entry(&self, id: &ExtensionId) -> Result<HubExtension, ExtensionError> {
        let query = HubQuery {
            search: Some(id.as_str().to_owned()),
            ..HubQuery::default()
        };
        self.browse(&query)
            .await?
            .into_iter()
            .find(|entry| entry.id == id.as_str())
            .ok_or_else(|| ExtensionError::NotFound(id.clone()))
    }

    async fn download_verified(&self, entry: &HubExtension) -> Result<Vec<u8>, ExtensionError> {
        validate_http_url(&entry.download_url)?;
        let checksum = normalize_checksum(&entry.checksum);
        if checksum.is_empty() {
            return Err(ExtensionError::Validation(
                "hub entry has no checksum".into(),
            ));
        }
        let bytes = self
            .client
            .download(&entry.download_url, self.credentials.as_ref())
            .await
            .map_err(map_hub_error)?;
        if sha256_hex(&bytes) != checksum {
            return Err(ExtensionError::ChecksumMismatch);
        }
        Ok(bytes)
    }
}

fn normalize_checksum(value: &str) -> String {
    let trimmed = value.trim();
    trimmed
        .strip_prefix("sha256:")
        .unwrap_or(trimmed)
        .to_ascii_lowercase()
}

fn map_hub_error(error: DomainError) -> ExtensionError {
    match error {
        DomainError::Validation { field, reason } => {
            ExtensionError::Validation(format!("hub {field}: {reason}"))
        }
        DomainError::Unavailable(message) => ExtensionError::Unavailable(format!("hub: {message}")),
        other => ExtensionError::Unavailable(format!("hub: {other}")),
    }
}

/// Hub transport over HTTP with optional basic or bearer credentials.
#[derive(Clone)]
pub struct HttpExtensionHubClient {
    client: reqwest::Client,
}

impl HttpExtensionHubClient {
    /// Build a client with a fresh connection pool.
    #[must_use]
    pub fn new() -> Self {
        Self {
            client: reqwest::Client::new(),
        }
    }
}

impl Default for HttpExtensionHubClient {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl ExtensionHubClient for HttpExtensionHubClient {
    async fn search(
        &self,
        hub_url: &str,
        query: &HubQuery,
        credentials: Option<&HubCredentials>,
    ) -> Result<Vec<HubExtension>, DomainError> {
        let base = format!("{}/api/v1/extensions", hub_url.trim_end_matches('/'));
        let mut url = url::Url::parse(&base)
            .map_err(|error| DomainError::validation("hub_url", error.to_string()))?;
        {
            let mut pairs = url.query_pairs_mut();
            if let Some(search) = &query.search
                && !search.trim().is_empty()
            {
                pairs.append_pair("search", search.trim());
            }
            if let Some(category) = query.category {
                pairs.append_pair("category", category.as_str());
            }
            if let Some(tag) = &query.tag
                && !tag.trim().is_empty()
            {
                pairs.append_pair("tag", tag.trim());
            }
        }
        let request = authorize(self.client.get(url), credentials);
        let response = request
            .send()
            .await
            .map_err(|error| DomainError::unavailable(format!("hub request failed: {error}")))?;
        if !response.status().is_success() {
            return Err(DomainError::unavailable(format!(
                "hub answered {}",
                response.status()
            )));
        }
        response
            .json::<Vec<HubExtension>>()
            .await
            .map_err(|error| DomainError::validation("hub", error.to_string()))
    }

    async fn download(
        &self,
        url: &str,
        credentials: Option<&HubCredentials>,
    ) -> Result<Vec<u8>, DomainError> {
        let request = authorize(self.client.get(url), credentials);
        let response = request
            .send()
            .await
            .map_err(|error| DomainError::unavailable(format!("hub download failed: {error}")))?;
        if !response.status().is_success() {
            return Err(DomainError::unavailable(format!(
                "hub download answered {}",
                response.status()
            )));
        }
        response
            .bytes()
            .await
            .map(|bytes| bytes.to_vec())
            .map_err(|error| DomainError::unavailable(format!("hub download failed: {error}")))
    }
}

fn authorize(
    request: reqwest::RequestBuilder,
    credentials: Option<&HubCredentials>,
) -> reqwest::RequestBuilder {
    match credentials {
        Some(credentials) if !credentials.username.trim().is_empty() => {
            request.basic_auth(credentials.username.trim(), Some(&credentials.token))
        }
        Some(credentials) => request.bearer_auth(&credentials.token),
        None => request,
    }
}
