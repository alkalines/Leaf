//! HTTP update sources and archive downloads for extensions.

use async_trait::async_trait;
use semver::Version;
use serde_json::Value;

use crate::error::ExtensionError;
use crate::manifest::validate_http_url;
use crate::ports::{
    ExtensionArchiveFetcher, ExtensionUpdate, ExtensionUpdateSource, FetchedArchive,
};

/// Fetches extension update documents over HTTP.
#[derive(Clone)]
pub struct HttpExtensionUpdateSource {
    client: reqwest::Client,
}

impl HttpExtensionUpdateSource {
    /// Build the source with a default HTTP client.
    #[must_use]
    pub fn new() -> Self {
        Self {
            client: reqwest::Client::new(),
        }
    }
}

impl Default for HttpExtensionUpdateSource {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl ExtensionUpdateSource for HttpExtensionUpdateSource {
    async fn latest_update(&self, source: &str) -> Result<Option<ExtensionUpdate>, ExtensionError> {
        validate_http_url(source)?;
        let response = self.client.get(source).send().await.map_err(|error| {
            ExtensionError::Unavailable(format!("update source `{source}`: {error}"))
        })?;
        if !response.status().is_success() {
            return Err(ExtensionError::Unavailable(format!(
                "update source `{source}` answered {}",
                response.status()
            )));
        }
        let body = response.text().await.map_err(|error| {
            ExtensionError::Unavailable(format!("update source `{source}`: {error}"))
        })?;
        parse_update_document(&body)
    }
}

/// Downloads extension archives over HTTP.
#[derive(Clone)]
pub struct HttpExtensionArchiveFetcher {
    client: reqwest::Client,
}

impl HttpExtensionArchiveFetcher {
    /// Build the fetcher with a default HTTP client.
    #[must_use]
    pub fn new() -> Self {
        Self {
            client: reqwest::Client::new(),
        }
    }
}

impl Default for HttpExtensionArchiveFetcher {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl ExtensionArchiveFetcher for HttpExtensionArchiveFetcher {
    async fn fetch(&self, url: &str) -> Result<FetchedArchive, ExtensionError> {
        validate_http_url(url)?;
        let response = self.client.get(url).send().await.map_err(|error| {
            ExtensionError::Unavailable(format!("archive download `{url}`: {error}"))
        })?;
        if !response.status().is_success() {
            return Err(ExtensionError::Unavailable(format!(
                "archive download `{url}` answered {}",
                response.status()
            )));
        }
        let bytes = response
            .bytes()
            .await
            .map_err(|error| {
                ExtensionError::Unavailable(format!("archive download `{url}`: {error}"))
            })?
            .to_vec();
        Ok(FetchedArchive {
            bytes,
            checksum: None,
        })
    }
}

/// Parse the update document advertised by an extension update source.
///
/// The document is a JSON object carrying `version`, `download_url` (or
/// `url`), and an optional `checksum`. A document without a version
/// advertises no update.
pub(crate) fn parse_update_document(body: &str) -> Result<Option<ExtensionUpdate>, ExtensionError> {
    let document: Value = serde_json::from_str(body)
        .map_err(|error| ExtensionError::Validation(format!("update source: {error}")))?;
    let object = document.as_object().ok_or_else(|| {
        ExtensionError::Validation("update source: document must be an object".into())
    })?;
    let Some(raw_version) = object
        .get("version")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Ok(None);
    };
    let version = Version::parse(raw_version).map_err(|error| {
        ExtensionError::Validation(format!("update source version `{raw_version}`: {error}"))
    })?;
    let raw_url = object
        .get("download_url")
        .or_else(|| object.get("url"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            ExtensionError::Validation(
                "update source: document must advertise an archive URL".into(),
            )
        })?;
    validate_http_url(raw_url)?;
    let checksum = object
        .get("checksum")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned);
    Ok(Some(ExtensionUpdate {
        version,
        archive_url: raw_url.to_owned(),
        checksum,
    }))
}

#[cfg(test)]
mod tests {
    use super::parse_update_document;
    use crate::error::ExtensionError;
    use semver::Version;

    #[test]
    fn parses_an_advertised_update() {
        let update = parse_update_document(
            r#"{"version":"1.1.0","download_url":"https://updates.example.test/alpha.zip"}"#,
        )
        .expect("parses")
        .expect("advertises an update");
        assert_eq!(update.version, Version::new(1, 1, 0));
        assert_eq!(update.archive_url, "https://updates.example.test/alpha.zip");
        assert_eq!(update.checksum, None);
    }

    #[test]
    fn accepts_url_alias_and_checksum() {
        let update = parse_update_document(
            r#"{"version":"1.2.0","url":"https://updates.example.test/alpha.zip","checksum":"sha256:abc"}"#,
        )
        .expect("parses")
        .expect("advertises an update");
        assert_eq!(update.checksum.as_deref(), Some("sha256:abc"));
    }

    #[test]
    fn document_without_version_advertises_nothing() {
        let update = parse_update_document("{}").expect("parses");
        assert!(update.is_none());
    }

    #[test]
    fn rejects_malformed_documents() {
        for body in [
            "not json",
            r#"{"version":"nope","url":"https://updates.example.test/alpha.zip"}"#,
            r#"{"version":"1.1.0"}"#,
            r#"{"version":"1.1.0","url":"ftp://updates.example.test/alpha.zip"}"#,
        ] {
            let error = parse_update_document(body).expect_err("rejected");
            assert!(matches!(error, ExtensionError::Validation(_)));
        }
    }
}
