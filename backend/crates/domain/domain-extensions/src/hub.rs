//! Extension hub metadata, search queries, credentials, and the client port.

use std::fmt;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use semver::Version;
use serde::{Deserialize, Serialize};

use crate::points::ExtensionCategory;

/// One extension published by the configured extension hub.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HubExtension {
    /// Extension identifier, a lowercase slug.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Author name.
    pub author: String,
    /// Published version.
    pub version: Version,
    /// Short description.
    pub description: String,
    /// Extension or language pack.
    pub category: ExtensionCategory,
    /// Search tags.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Absolute URL of the extension archive.
    pub download_url: String,
    /// SHA-256 hex digest of the archive.
    pub checksum: String,
}

impl HubExtension {
    /// Check that the metadata needed to download and verify the archive is
    /// present.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank identifier, name,
    /// download URL, or checksum.
    pub fn validate(&self) -> Result<(), DomainError> {
        if self.id.trim().is_empty() {
            return Err(DomainError::validation("id", "must not be empty"));
        }
        if self.name.trim().is_empty() {
            return Err(DomainError::validation("name", "must not be empty"));
        }
        if !self.download_url.starts_with("http://") && !self.download_url.starts_with("https://") {
            return Err(DomainError::validation(
                "download_url",
                "must be an absolute HTTP(S) URL",
            ));
        }
        if self.checksum.trim().is_empty() {
            return Err(DomainError::validation("checksum", "must not be empty"));
        }
        Ok(())
    }
}

/// A hub browse request. Absent fields do not restrict the results.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HubQuery {
    /// Case-insensitive text matched against metadata and tags.
    pub search: Option<String>,
    /// Restrict to one category.
    pub category: Option<ExtensionCategory>,
    /// Restrict to one tag.
    pub tag: Option<String>,
}

impl HubQuery {
    /// Whether `entry` matches every present filter.
    #[must_use]
    pub fn matches(&self, entry: &HubExtension) -> bool {
        if let Some(category) = self.category
            && entry.category != category
        {
            return false;
        }
        if let Some(tag) = &self.tag
            && !entry.tags.iter().any(|item| item.eq_ignore_ascii_case(tag))
        {
            return false;
        }
        if let Some(search) = &self.search {
            let needle = search.trim().to_ascii_lowercase();
            if !needle.is_empty() {
                let haystacks = [
                    entry.id.to_ascii_lowercase(),
                    entry.name.to_ascii_lowercase(),
                    entry.author.to_ascii_lowercase(),
                    entry.description.to_ascii_lowercase(),
                    entry.tags.join(" ").to_ascii_lowercase(),
                ];
                if !haystacks.iter().any(|value| value.contains(&needle)) {
                    return false;
                }
            }
        }
        true
    }
}

/// Credentials used for hub requests.
#[derive(Clone, PartialEq, Eq)]
pub struct HubCredentials {
    /// Configured hub username; blank means bearer-token authentication.
    pub username: String,
    /// Configured hub token or password.
    pub token: String,
}

impl fmt::Debug for HubCredentials {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("HubCredentials")
            .field("username", &self.username)
            .field("token", &"[redacted]")
            .finish()
    }
}

/// Performs hub search and archive download over a configured transport.
#[async_trait]
pub trait ExtensionHubClient: Send + Sync {
    /// Search the hub at `hub_url` for extensions matching `query`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the hub cannot be reached or
    /// answers with an error, and [`DomainError::Validation`] when the response
    /// is malformed.
    async fn search(
        &self,
        hub_url: &str,
        query: &HubQuery,
        credentials: Option<&HubCredentials>,
    ) -> Result<Vec<HubExtension>, DomainError>;

    /// Download the archive at `url`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the archive cannot be
    /// downloaded.
    async fn download(
        &self,
        url: &str,
        credentials: Option<&HubCredentials>,
    ) -> Result<Vec<u8>, DomainError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry() -> HubExtension {
        HubExtension {
            id: "audit-log".into(),
            name: "Audit Log".into(),
            author: "Leaf".into(),
            version: Version::new(1, 2, 0),
            description: "Adds an audit screen".into(),
            category: ExtensionCategory::Extension,
            tags: vec!["audit".into(), "security".into()],
            download_url: "https://hub.example.test/audit-log.zip".into(),
            checksum: "abc".into(),
        }
    }

    #[test]
    fn queries_filter_by_text_category_and_tag() {
        let item = entry();
        assert!(HubQuery::default().matches(&item));
        assert!(
            HubQuery {
                search: Some("AUDIT".into()),
                ..HubQuery::default()
            }
            .matches(&item)
        );
        assert!(
            HubQuery {
                tag: Some("security".into()),
                ..HubQuery::default()
            }
            .matches(&item)
        );
        assert!(
            !HubQuery {
                tag: Some("billing".into()),
                ..HubQuery::default()
            }
            .matches(&item)
        );
        assert!(
            !HubQuery {
                category: Some(ExtensionCategory::Language),
                ..HubQuery::default()
            }
            .matches(&item)
        );
    }

    #[test]
    fn credentials_debug_redacts_the_token() {
        let credentials = HubCredentials {
            username: "leaf".into(),
            token: "super-secret".into(),
        };
        let rendered = format!("{credentials:?}");
        assert!(rendered.contains("[redacted]"));
        assert!(!rendered.contains("super-secret"));
    }

    #[test]
    fn hub_metadata_requires_a_download_url_and_checksum() {
        let mut item = entry();
        item.validate().expect("valid metadata");
        item.download_url = "file:///tmp/a.zip".into();
        assert!(item.validate().is_err());
        let mut item = entry();
        item.checksum.clear();
        assert!(item.validate().is_err());
    }
}
