//! Egg catalog fetching over HTTP.

use domain_eggs::EggCatalogSource;
use leaf_kernel::error::DomainError;

/// Fetches the catalog index from a configured URL and egg documents by URL.
pub struct HttpEggCatalogSource {
    client: reqwest::Client,
    index_url: Option<String>,
}

impl HttpEggCatalogSource {
    /// Build the source; no index URL means the catalog is not configured.
    #[must_use]
    pub fn new(index_url: Option<String>) -> Self {
        Self {
            client: reqwest::Client::new(),
            index_url,
        }
    }
}

#[async_trait::async_trait]
impl EggCatalogSource for HttpEggCatalogSource {
    async fn fetch_index(&self) -> Result<String, DomainError> {
        let Some(url) = &self.index_url else {
            return Err(DomainError::unavailable("egg catalog index"));
        };
        fetch(&self.client, url).await
    }

    async fn fetch_document(&self, url: &str) -> Result<String, DomainError> {
        fetch(&self.client, url).await
    }
}

async fn fetch(client: &reqwest::Client, url: &str) -> Result<String, DomainError> {
    let url = url.trim();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(DomainError::validation(
            "url",
            "must be an http or https URL",
        ));
    }
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|error| DomainError::unavailable(format!("egg catalog: {error}")))?;
    if !response.status().is_success() {
        return Err(DomainError::unavailable(format!(
            "egg catalog answered {}",
            response.status()
        )));
    }
    response
        .text()
        .await
        .map_err(|error| DomainError::unavailable(format!("egg catalog: {error}")))
}
