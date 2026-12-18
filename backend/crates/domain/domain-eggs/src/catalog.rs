//! The egg catalog: entries advertised by a configured index, their cached
//! form, and search matching.

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// One egg advertised by the catalog index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogEntry {
    /// The egg identifier slug, unique within the index.
    pub identifier: String,
    /// The operator-facing name.
    pub name: String,
    /// The egg author.
    #[serde(default)]
    pub author: String,
    /// What the egg runs.
    #[serde(default)]
    pub description: String,
    /// The advertised document version.
    #[serde(default)]
    pub version: String,
    /// Where the egg document can be downloaded.
    #[serde(alias = "document_url")]
    pub url: String,
    /// Icon URL or identifier.
    #[serde(default)]
    pub icon: Option<String>,
    /// Free-form tags.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Features the egg declares.
    #[serde(default)]
    pub features: Vec<String>,
}

impl CatalogEntry {
    /// Whether this entry matches a case-insensitive search over its name,
    /// identifier, author, description, and tags.
    ///
    /// A blank query matches every entry.
    #[must_use]
    pub fn matches(&self, query: &str) -> bool {
        let query = query.trim().to_ascii_lowercase();
        if query.is_empty() {
            return true;
        }
        let haystacks = [
            self.name.as_str(),
            self.identifier.as_str(),
            self.author.as_str(),
            self.description.as_str(),
        ];
        haystacks
            .iter()
            .any(|value| value.to_ascii_lowercase().contains(&query))
            || self
                .tags
                .iter()
                .any(|tag| tag.to_ascii_lowercase().contains(&query))
    }
}

/// The index document as the catalog source serves it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EggCatalogIndex {
    /// The entries the index advertises.
    #[serde(default, alias = "eggs")]
    pub entries: Vec<CatalogEntry>,
}

/// The last catalog fetched from the configured index.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedCatalog {
    /// The entries in the index.
    #[serde(default)]
    pub entries: Vec<CatalogEntry>,
    /// The index URL the entries came from, when known.
    #[serde(default)]
    pub index_url: Option<String>,
}

/// Parse and validate a catalog index document.
///
/// Accepts either a JSON object with an `entries` (or `eggs`) array or a bare
/// JSON array of entries.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when the document is not valid JSON,
/// when an entry has a blank identifier, name, or URL, or when two entries
/// share an identifier.
pub fn parse_catalog_index(document: &str) -> Result<Vec<CatalogEntry>, DomainError> {
    let entries: Vec<CatalogEntry> = if document.trim_start().starts_with('[') {
        serde_json::from_str(document)
            .map_err(|error| DomainError::validation("catalog", error.to_string()))?
    } else {
        serde_json::from_str::<EggCatalogIndex>(document)
            .map_err(|error| DomainError::validation("catalog", error.to_string()))?
            .entries
    };

    let mut identifiers = std::collections::BTreeSet::new();
    for entry in &entries {
        if entry.identifier.trim().is_empty() {
            return Err(DomainError::validation(
                "catalog",
                "every entry needs an identifier",
            ));
        }
        if entry.name.trim().is_empty() {
            return Err(DomainError::validation(
                "catalog",
                format!("entry `{}` needs a name", entry.identifier),
            ));
        }
        if entry.url.trim().is_empty() {
            return Err(DomainError::validation(
                "catalog",
                format!("entry `{}` needs a url", entry.identifier),
            ));
        }
        if !identifiers.insert(entry.identifier.as_str()) {
            return Err(DomainError::validation(
                "catalog",
                format!("duplicate catalog entry `{}`", entry.identifier),
            ));
        }
    }
    Ok(entries)
}
