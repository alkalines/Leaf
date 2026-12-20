//! Egg catalog use cases: refresh the index, search the cached catalog, and
//! install an egg from a catalog entry or a URL.

use std::collections::BTreeSet;
use std::sync::Arc;

use domain_eggs::{
    CachedCatalog, CatalogEntry, Egg, EggCatalogCache, EggCatalogSource, EggVariable,
    parse_catalog_index, parse_github_source,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{EggId, EggVariableId};

use crate::EggService;
use crate::document::{
    EggDocumentImporter, ImportedEgg, egg_spec, normalize_document, parse_document_text,
};

/// Catalog refresh, search, and install use cases.
pub struct EggCatalogService {
    eggs: Arc<EggService>,
    source: Arc<dyn EggCatalogSource>,
    cache: Arc<dyn EggCatalogCache>,
    importer: Arc<dyn EggDocumentImporter>,
}

impl EggCatalogService {
    /// Build the service over the egg service, catalog source, cache, and
    /// document importer.
    #[must_use]
    pub fn new(
        eggs: Arc<EggService>,
        source: Arc<dyn EggCatalogSource>,
        cache: Arc<dyn EggCatalogCache>,
        importer: Arc<dyn EggDocumentImporter>,
    ) -> Self {
        Self {
            eggs,
            source,
            cache,
            importer,
        }
    }

    /// Fetch the configured index, validate it, and replace the cached
    /// catalog. When a repository URL was set, it is used instead of the
    /// default index.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the source cannot be reached
    /// and [`DomainError::Validation`] when the index document is malformed.
    /// On failure the cached catalog is left unchanged.
    pub async fn refresh(&self) -> Result<Vec<CatalogEntry>, DomainError> {
        if let Some(url) = self
            .cache
            .load()
            .await?
            .and_then(|catalog| catalog.index_url)
        {
            return self.refresh_from(&url).await;
        }
        let document = self.source.fetch_index().await?;
        let entries = parse_catalog_index(&document)?;
        let catalog = CachedCatalog {
            entries,
            index_url: self.source.default_index_url(),
        };
        self.cache.store(&catalog).await?;
        Ok(catalog.entries)
    }

    /// Set the catalog repository URL and refresh from it.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a non-HTTP URL or a malformed
    /// index, and [`DomainError::Unavailable`] when the source cannot be
    /// reached. On failure the cached catalog and URL are left unchanged.
    pub async fn set_source_url(&self, url: &str) -> Result<Vec<CatalogEntry>, DomainError> {
        let url = url.trim();
        validate_url(url)?;
        self.refresh_from(url).await
    }

    /// The effective repository URL: the remembered one, else the configured
    /// default.
    ///
    /// # Errors
    ///
    /// Propagates cache failures.
    pub async fn source_url(&self) -> Result<Option<String>, DomainError> {
        let remembered = self
            .cache
            .load()
            .await?
            .and_then(|catalog| catalog.index_url);
        Ok(remembered.or_else(|| self.source.default_index_url()))
    }

    async fn refresh_from(&self, url: &str) -> Result<Vec<CatalogEntry>, DomainError> {
        let entries = if parse_github_source(url).is_some() {
            self.discover_repository(url).await?
        } else {
            let document = self.source.fetch_index_from(url).await?;
            parse_catalog_index(&document)?
        };
        let catalog = CachedCatalog {
            entries,
            index_url: Some(url.to_owned()),
        };
        self.cache.store(&catalog).await?;
        Ok(catalog.entries)
    }

    async fn discover_repository(&self, url: &str) -> Result<Vec<CatalogEntry>, DomainError> {
        let documents = self.source.fetch_repository_documents(url).await?;
        let mut candidates = Vec::new();
        for fetched in documents {
            let Ok(value) = parse_document_text(&fetched.document) else {
                continue;
            };
            let advertised = value
                .get("meta")
                .and_then(|meta| meta.get("version"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let Ok(document) = normalize_document(value) else {
                continue;
            };
            let Ok(egg) = Egg::new(EggId::new(), egg_spec(&document)) else {
                continue;
            };
            candidates.push((egg, advertised, fetched.url));
        }

        let mut entries: Vec<CatalogEntry> = Vec::new();
        let mut identifiers = BTreeSet::new();
        for (egg, advertised, url) in candidates {
            let base = egg.identifier().to_owned();
            let pelican = advertised.starts_with("PLCN");
            if let Some(existing) = entries.iter_mut().find(|entry| entry.identifier == base) {
                match (existing.version.starts_with("PLCN"), pelican) {
                    (false, true) => {
                        *existing = catalog_entry(&egg, &advertised, url, base);
                    }
                    (true, false) => {}
                    _ => {
                        let mut identifier = base.clone();
                        let mut suffix = 2;
                        while !identifiers.insert(identifier.clone()) {
                            identifier = format!("{base}-{suffix}");
                            suffix += 1;
                        }
                        entries.push(catalog_entry(&egg, &advertised, url, identifier));
                    }
                }
                continue;
            }
            identifiers.insert(base.clone());
            entries.push(catalog_entry(&egg, &advertised, url, base));
        }
        if entries.is_empty() {
            return Err(DomainError::validation(
                "repository",
                "no egg documents found",
            ));
        }
        Ok(entries)
    }

    /// Every cached catalog entry.
    ///
    /// # Errors
    ///
    /// Propagates cache failures.
    pub async fn entries(&self) -> Result<Vec<CatalogEntry>, DomainError> {
        Ok(self.cache.load().await?.unwrap_or_default().entries)
    }

    /// Search the cached catalog, matching the query case-insensitively over
    /// entry names, identifiers, authors, descriptions, and tags.
    ///
    /// # Errors
    ///
    /// Propagates cache failures.
    pub async fn search(&self, query: &str) -> Result<Vec<CatalogEntry>, DomainError> {
        Ok(self
            .entries()
            .await?
            .into_iter()
            .filter(|entry| entry.matches(query))
            .collect())
    }

    /// Install an egg from a cached catalog entry.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the identifier is not in the
    /// cached catalog, [`DomainError::Unavailable`] when the document cannot
    /// be reached, [`DomainError::Validation`] when the document is malformed,
    /// and [`DomainError::Conflict`] when the egg identifier already exists.
    pub async fn install_from_catalog(&self, identifier: &str) -> Result<Egg, DomainError> {
        let identifier = identifier.trim();
        let catalog = self.cache.load().await?.unwrap_or_default();
        let entry = catalog
            .entries
            .iter()
            .find(|entry| entry.identifier == identifier)
            .ok_or_else(|| DomainError::not_found("catalog entry"))?;
        self.install_document_from_url(&entry.url).await
    }

    /// Install an egg from a document at an HTTP or HTTPS URL.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a non-HTTP URL or a malformed
    /// document, [`DomainError::Unavailable`] when the URL cannot be reached,
    /// and [`DomainError::Conflict`] when the egg identifier already exists.
    pub async fn install_from_url(&self, url: &str) -> Result<Egg, DomainError> {
        self.install_document_from_url(url).await
    }

    /// Install an egg from a JSON egg document.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the document is malformed or
    /// an egg or variable field breaks its invariant, and
    /// [`DomainError::Conflict`] when the egg identifier already exists.
    pub async fn install_from_document(&self, document: &str) -> Result<Egg, DomainError> {
        let imported = self.importer.import_document(document).await?;
        self.store_imported(imported).await
    }

    async fn install_document_from_url(&self, url: &str) -> Result<Egg, DomainError> {
        validate_url(url)?;
        let document = self.source.fetch_document(url.trim()).await?;
        self.install_from_document(&document).await
    }

    async fn store_imported(&self, imported: ImportedEgg) -> Result<Egg, DomainError> {
        let mut env_names = BTreeSet::new();
        for variable in &imported.variables {
            let spec = domain_eggs::VariableSpec {
                name: variable.name.clone(),
                description: variable.description.clone(),
                env_variable: variable.env_variable.clone(),
                default_value: variable.default_value.clone(),
                rules: variable.rules.clone(),
                sort_order: variable.sort_order,
                user_viewable: variable.user_viewable,
                user_editable: variable.user_editable,
            };
            let validated = EggVariable::new(EggVariableId::new(), EggId::new(), spec)?;
            if !env_names.insert(validated.env_variable().to_owned()) {
                return Err(DomainError::validation(
                    "env_variable",
                    format!(
                        "duplicate environment name `{}` in the document",
                        validated.env_variable()
                    ),
                ));
            }
        }

        let egg = self.eggs.create_egg(imported.egg).await?;
        for variable in imported.variables {
            if let Err(error) = self.eggs.create_variable(egg.id(), variable).await {
                let _ = self.eggs.delete_egg(egg.id()).await;
                return Err(error);
            }
        }
        self.eggs.get_egg(egg.id()).await
    }
}

fn catalog_entry(egg: &Egg, advertised: &str, url: String, identifier: String) -> CatalogEntry {
    let version = if advertised.is_empty() {
        egg.version().to_owned()
    } else {
        advertised.to_owned()
    };
    CatalogEntry {
        identifier,
        name: egg.name().to_owned(),
        author: egg.author().to_owned(),
        description: egg.description().to_owned(),
        version,
        url,
        icon: None,
        tags: egg.tags().to_vec(),
        features: egg.features().to_vec(),
    }
}

fn validate_url(url: &str) -> Result<(), DomainError> {
    let url = url.trim();
    if url.is_empty() {
        return Err(DomainError::validation("url", "blank"));
    }
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(DomainError::validation(
            "url",
            "must be an http or https URL",
        ));
    }
    if url.chars().any(char::is_whitespace) {
        return Err(DomainError::validation(
            "url",
            "must not contain whitespace",
        ));
    }
    Ok(())
}
