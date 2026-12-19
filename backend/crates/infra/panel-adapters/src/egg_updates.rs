//! Egg update URL fetching over HTTP.

use domain_eggs::EggUpdateSource;
use leaf_kernel::error::DomainError;
use serde_yaml::Value;

/// Fetches the version advertised at an egg's update URL.
pub struct HttpEggUpdateSource {
    client: reqwest::Client,
}

impl HttpEggUpdateSource {
    /// Build the source with a default HTTP client.
    #[must_use]
    pub fn new() -> Self {
        Self {
            client: reqwest::Client::new(),
        }
    }
}

impl Default for HttpEggUpdateSource {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait::async_trait]
impl EggUpdateSource for HttpEggUpdateSource {
    async fn latest_version(&self, url: &str) -> Result<Option<String>, DomainError> {
        let response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|error| DomainError::unavailable(format!("egg update source: {error}")))?;
        if !response.status().is_success() {
            return Err(DomainError::unavailable(format!(
                "egg update source answered {}",
                response.status()
            )));
        }
        let body = response
            .text()
            .await
            .map_err(|error| DomainError::unavailable(format!("egg update source: {error}")))?;
        parse_advertised_version(&body)
    }
}

/// Parse the version advertised by an update URL response.
///
/// Accepts a full exported egg document (`egg_version`) or a minimal
/// `{"version": "1.2.0"}` feed, in JSON or YAML.
fn parse_advertised_version(body: &str) -> Result<Option<String>, DomainError> {
    let document: Value = serde_yaml::from_str(body)
        .map_err(|error| DomainError::validation("update", error.to_string()))?;
    let mapping = document.as_mapping().ok_or_else(|| {
        DomainError::validation("update", "the update document must be a mapping")
    })?;
    let egg_version = Value::String("egg_version".to_owned());
    let version = Value::String("version".to_owned());
    let raw = match mapping
        .get(&egg_version)
        .or_else(|| mapping.get(&version))
        .and_then(Value::as_str)
    {
        Some(value) => value.trim(),
        None => "",
    };
    if raw.is_empty() {
        return Ok(None);
    }
    Ok(Some(raw.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::parse_advertised_version;

    #[test]
    fn parses_a_minimal_json_feed() {
        let version = parse_advertised_version(r#"{"version":"1.2.0"}"#).expect("parses");
        assert_eq!(version.as_deref(), Some("1.2.0"));
    }

    #[test]
    fn parses_an_exported_yaml_egg_document() {
        let version = parse_advertised_version("version: 1\negg_version: 1.3.0\n").expect("parses");
        assert_eq!(version.as_deref(), Some("1.3.0"));
    }

    #[test]
    fn returns_none_when_no_version_is_advertised() {
        let version = parse_advertised_version("{}").expect("parses");
        assert_eq!(version, None);
    }

    #[test]
    fn rejects_a_malformed_feed() {
        assert!(parse_advertised_version("version: [unterminated").is_err());
    }
}
