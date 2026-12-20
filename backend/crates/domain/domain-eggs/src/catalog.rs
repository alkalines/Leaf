//! The egg catalog: entries advertised by a configured index, their cached
//! form, and search matching.

use std::collections::BTreeSet;

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

use crate::egg::derive_identifier;

/// The default Pelican egg catalog index.
pub const DEFAULT_EGG_CATALOG_URL: &str = "https://raw.githubusercontent.com/pelican-eggs/pelican-eggs.github.io/refs/heads/main/content/pelican.json";

/// A raw egg document fetched from a repository during discovery.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepositoryDocument {
    /// The URL the document can be fetched from.
    pub url: String,
    /// The raw document text.
    pub document: String,
}

/// A GitHub repository parsed from a repository URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubRepository {
    /// Repository owner (user or organization).
    pub owner: String,
    /// Repository name.
    pub name: String,
    /// Branch named by a `/tree/<branch>` URL, when any.
    pub branch: Option<String>,
    /// Subdirectory under the branch, when any.
    pub path: Option<String>,
}

/// A GitHub source parsed from a URL: an organization or a repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GithubSource {
    /// An organization or user URL: crawl every repository it owns.
    Owner {
        /// Organization or user name.
        owner: String,
    },
    /// A repository URL, optionally on a branch and subdirectory.
    Repository(GithubRepository),
}

/// Parse a GitHub organization or repository URL.
///
/// Accepts `https://github.com/<owner>`,
/// `https://github.com/<owner>/<repo>`, and
/// `https://github.com/<owner>/<repo>/tree/<branch>[/<path>]`. Returns `None`
/// for any other URL.
#[must_use]
pub fn parse_github_source(url: &str) -> Option<GithubSource> {
    let trimmed = url.trim();
    let trimmed = trimmed.split(['?', '#']).next().unwrap_or(trimmed);
    let rest = trimmed
        .strip_prefix("https://github.com/")
        .or_else(|| trimmed.strip_prefix("http://github.com/"))?;
    let rest = rest.trim_end_matches('/');
    let mut segments = rest.split('/');
    let owner = segments.next().filter(|segment| !segment.is_empty())?;
    let Some(name) = segments.next() else {
        return Some(GithubSource::Owner {
            owner: owner.to_owned(),
        });
    };
    let name = name.trim_end_matches(".git");
    if name.is_empty() {
        return Some(GithubSource::Owner {
            owner: owner.to_owned(),
        });
    }
    let mut branch = None;
    let mut path = None;
    match segments.next() {
        None => {}
        Some("tree") => {
            let branch_segment = segments.next().filter(|segment| !segment.is_empty())?;
            branch = Some(branch_segment.to_owned());
            let remainder: Vec<&str> = segments.collect();
            if !remainder.is_empty() {
                path = Some(remainder.join("/"));
            }
        }
        Some(_) => return None,
    }
    Some(GithubSource::Repository(GithubRepository {
        owner: owner.to_owned(),
        name: name.to_owned(),
        branch,
        path,
    }))
}

/// Parse a GitHub repository URL.
///
/// Accepts `https://github.com/<owner>/<repo>` and
/// `https://github.com/<owner>/<repo>/tree/<branch>[/<path>]`. Returns `None`
/// for an organization URL or any other URL.
#[must_use]
pub fn parse_github_repository(url: &str) -> Option<GithubRepository> {
    match parse_github_source(url)? {
        GithubSource::Repository(repository) => Some(repository),
        GithubSource::Owner { .. } => None,
    }
}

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

/// A Pelican egg index: nests holding eggs with download URLs.
#[derive(Debug, Deserialize)]
struct PelicanIndex {
    #[serde(default)]
    nests: Vec<PelicanNest>,
}

#[derive(Debug, Deserialize)]
struct PelicanNest {
    #[serde(default, alias = "name", alias = "type")]
    nest_type: String,
    #[serde(default, rename = "Eggs", alias = "eggs")]
    eggs: Vec<PelicanEgg>,
}

#[derive(Debug, Deserialize)]
struct PelicanEgg {
    egg: PelicanEggSummary,
    #[serde(default)]
    download_url: String,
}

#[derive(Debug, Deserialize)]
struct PelicanEggSummary {
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    meta: PelicanMeta,
}

#[derive(Debug, Default, Deserialize)]
struct PelicanMeta {
    #[serde(default)]
    version: String,
}

/// Parse and validate a catalog index document.
///
/// Accepts a Leaf index (a JSON object with an `entries` or `eggs` array, or
/// a bare JSON array of entries) and a Pelican index (an object with a `nests`
/// array). Pelican entries derive their identifier from the egg name and tag
/// the entry with its nest.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when the document is not valid JSON,
/// when an entry has a blank identifier, name, or URL, or when two entries
/// share an identifier.
pub fn parse_catalog_index(document: &str) -> Result<Vec<CatalogEntry>, DomainError> {
    let trimmed = document.trim_start();
    let entries: Vec<CatalogEntry> = if trimmed.starts_with('[') {
        serde_json::from_str(document)
            .map_err(|error| DomainError::validation("catalog", error.to_string()))?
    } else {
        let value: serde_json::Value = serde_json::from_str(document)
            .map_err(|error| DomainError::validation("catalog", error.to_string()))?;
        if value.get("nests").is_some() {
            parse_pelican_index(value)?
        } else {
            serde_json::from_value::<EggCatalogIndex>(value)
                .map_err(|error| DomainError::validation("catalog", error.to_string()))?
                .entries
        }
    };

    let mut identifiers = BTreeSet::new();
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

fn parse_pelican_index(value: serde_json::Value) -> Result<Vec<CatalogEntry>, DomainError> {
    let index: PelicanIndex = serde_json::from_value(value)
        .map_err(|error| DomainError::validation("catalog", error.to_string()))?;
    let mut identifiers = BTreeSet::new();
    let mut entries = Vec::new();
    for nest in index.nests {
        let nest_type = nest.nest_type.trim();
        for item in nest.eggs {
            let name = item.egg.name.trim();
            let url = item.download_url.trim();
            if name.is_empty() || url.is_empty() {
                continue;
            }
            let base = derive_identifier(name);
            let base = if base.is_empty() {
                "egg".to_owned()
            } else {
                base
            };
            let mut identifier = base.clone();
            let mut suffix = 2;
            while !identifiers.insert(identifier.clone()) {
                identifier = format!("{base}-{suffix}");
                suffix += 1;
            }
            let tags = if nest_type.is_empty() {
                Vec::new()
            } else {
                vec![nest_type.to_owned()]
            };
            entries.push(CatalogEntry {
                identifier,
                name: name.to_owned(),
                author: item.egg.author.trim().to_owned(),
                description: item.egg.description.trim().to_owned(),
                version: item.egg.meta.version.trim().to_owned(),
                url: url.to_owned(),
                icon: None,
                tags,
                features: Vec::new(),
            });
        }
    }
    Ok(entries)
}
