//! Update manifest fetching over HTTP.

use base64::Engine as _;
use domain_platform::{UpdateManifest, UpdateSource};
use leaf_kernel::error::DomainError;
use serde::Deserialize;

/// Fetches a signed update manifest from a configured URL.
pub struct HttpUpdateSource {
    client: reqwest::Client,
    url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ManifestDocument {
    version: String,
    checksum: String,
    signature: String,
    payload_base64: String,
}

impl HttpUpdateSource {
    /// Build the source; no URL means no update is advertised.
    #[must_use]
    pub fn new(url: Option<String>) -> Self {
        Self {
            client: reqwest::Client::new(),
            url,
        }
    }
}

#[async_trait::async_trait]
impl UpdateSource for HttpUpdateSource {
    async fn latest(&self) -> Result<Option<UpdateManifest>, DomainError> {
        let Some(url) = &self.url else {
            return Ok(None);
        };
        let response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|error| DomainError::unavailable(format!("update source: {error}")))?;
        if !response.status().is_success() {
            return Err(DomainError::unavailable(format!(
                "update source answered {}",
                response.status()
            )));
        }
        let document: ManifestDocument = response
            .json()
            .await
            .map_err(|error| DomainError::validation("update", error.to_string()))?;
        let payload = base64::engine::general_purpose::STANDARD
            .decode(document.payload_base64)
            .map_err(|error| DomainError::validation("update", error.to_string()))?;
        Ok(Some(UpdateManifest {
            version: document.version,
            checksum: document.checksum,
            signature: document.signature,
            payload,
        }))
    }
}
