//! Catalog service behavior: refresh, search, catalog and URL install,
//! validation, and unreachable sources.

use std::sync::Arc;

use app_eggs::{EggCatalogService, EggService, JsonEggDocumentImporter};
use domain_eggs::fakes::{
    FakeEggCatalogSource, InMemoryEggCatalogCache, InMemoryEggRepository, InMemoryEggUpdateSource,
    InMemoryEggUsage, InMemoryEggVariableRepository,
};
use domain_eggs::{EggRepository, EggVariableRepository};
use leaf_kernel::error::DomainError;

struct Fixture {
    service: EggCatalogService,
    eggs_service: Arc<EggService>,
    eggs: Arc<InMemoryEggRepository>,
    variables: Arc<InMemoryEggVariableRepository>,
    source: Arc<FakeEggCatalogSource>,
    cache: Arc<InMemoryEggCatalogCache>,
}

fn fixture() -> Fixture {
    let eggs = Arc::new(InMemoryEggRepository::default());
    let variables = Arc::new(InMemoryEggVariableRepository::default());
    let usage = Arc::new(InMemoryEggUsage::default());
    let eggs_service = Arc::new(EggService::new(
        eggs.clone(),
        variables.clone(),
        usage,
        Arc::new(InMemoryEggUpdateSource::default()),
    ));
    let source = Arc::new(FakeEggCatalogSource::default());
    let cache = Arc::new(InMemoryEggCatalogCache::default());
    let service = EggCatalogService::new(
        eggs_service.clone(),
        source.clone(),
        cache.clone(),
        Arc::new(JsonEggDocumentImporter),
    );
    Fixture {
        service,
        eggs_service,
        eggs,
        variables,
        source,
        cache,
    }
}

fn index(entries: &serde_json::Value) -> String {
    serde_json::json!({ "entries": entries }).to_string()
}

fn catalog_entry(identifier: &str, name: &str, url: &str) -> serde_json::Value {
    serde_json::json!({
        "identifier": identifier,
        "name": name,
        "author": "support",
        "description": "A server template",
        "version": "1.0.0",
        "url": url,
        "tags": [identifier]
    })
}
fn egg_document(identifier: &str, name: &str) -> String {
    serde_json::json!({
        "name": name,
        "identifier": identifier,
        "author": "support",
        "description": "A server template",
        "docker_images": ["ghcr.io/pelican-eggs/yolks:java_21"],
        "startup_commands": ["java -jar server.jar"],
        "features": ["eula"],
        "variables": [{
            "name": "Java Version",
            "description": "The Java runtime",
            "env_variable": "JAVA_VERSION",
            "default_value": "21",
            "rules": "required|numeric",
            "sort_order": 1,
            "user_viewable": true,
            "user_editable": true
        }]
    })
    .to_string()
}

fn standard_index() -> String {
    index(&serde_json::json!([
        catalog_entry("paper", "Paper", "https://example.com/eggs/paper.json"),
        catalog_entry(
            "vanilla",
            "Vanilla Minecraft",
            "https://example.com/eggs/vanilla.json"
        )
    ]))
}

#[tokio::test]
async fn refresh_stores_the_index_and_search_matches_case_insensitively() {
    let fixture = fixture();
    fixture.source.set_index(standard_index());

    let refreshed = fixture.service.refresh().await.expect("refreshes");
    assert_eq!(refreshed.len(), 2);
    assert_eq_identifiers(
        &fixture.service.search("").await.expect("all"),
        &["paper", "vanilla"],
    );
    assert_eq_identifiers(
        &fixture.service.search("PAPER").await.expect("search"),
        &["paper"],
    );
    assert_eq_identifiers(
        &fixture.service.search("MINECRAFT").await.expect("search"),
        &["vanilla"],
    );
    assert_eq_identifiers(
        &fixture.service.search("absent").await.expect("search"),
        &[],
    );
    assert!(fixture.cache.snapshot().is_some());
}

fn assert_eq_identifiers(entries: &[domain_eggs::CatalogEntry], expected: &[&str]) {
    let identifiers: Vec<&str> = entries
        .iter()
        .map(|entry| entry.identifier.as_str())
        .collect();
    assert_eq!(identifiers, expected);
}

#[tokio::test]
async fn install_from_catalog_stores_the_definition_and_variables() {
    let fixture = fixture();
    fixture.source.set_index(standard_index());
    fixture.source.set_document(
        "https://example.com/eggs/vanilla.json",
        egg_document("vanilla", "Vanilla Minecraft"),
    );
    fixture.service.refresh().await.expect("refreshes");

    let installed = fixture
        .service
        .install_from_catalog("vanilla")
        .await
        .expect("installs");
    assert_eq!(installed.identifier(), "vanilla");
    assert_eq!(
        installed.docker_images(),
        ["ghcr.io/pelican-eggs/yolks:java_21"]
    );
    assert_eq!(installed.startup_commands(), ["java -jar server.jar"]);
    assert_eq!(installed.features(), ["eula"]);

    let variables = fixture
        .variables
        .list_by_egg(installed.id())
        .await
        .expect("lists");
    assert_eq!(variables.len(), 1);
    assert_eq!(variables[0].env_variable(), "JAVA_VERSION");
    assert_eq!(variables[0].default_value(), "21");
    assert_eq!(variables[0].rules(), ["required", "numeric"]);

    let error = fixture
        .service
        .install_from_catalog("vanilla")
        .await
        .expect_err("duplicate identifier");
    assert!(matches!(error, DomainError::Conflict(_)));
    assert_eq!(fixture.eggs.list().await.expect("lists").len(), 1);

    let error = fixture
        .service
        .install_from_catalog("missing")
        .await
        .expect_err("unknown entry");
    assert!(matches!(error, DomainError::NotFound { .. }));
}

#[tokio::test]
async fn install_from_url_validates_and_stores() {
    let fixture = fixture();
    let url = "https://example.com/eggs/paper.json";
    fixture
        .source
        .set_document(url, egg_document("paper", "Paper"));

    let installed = fixture
        .service
        .install_from_url(url)
        .await
        .expect("installs");
    assert_eq!(installed.identifier(), "paper");
    assert_eq!(fixture.eggs.list().await.expect("lists").len(), 1);

    fixture
        .source
        .set_document("https://example.com/broken.json", "not json");
    let error = fixture
        .service
        .install_from_url("https://example.com/broken.json")
        .await
        .expect_err("malformed document");
    assert!(matches!(
        error,
        DomainError::Validation {
            field: "document",
            ..
        }
    ));

    fixture.source.set_document(
        "https://example.com/empty.json",
        serde_json::json!({
            "name": "Empty",
            "startup_commands": ["run"]
        })
        .to_string(),
    );
    let error = fixture
        .service
        .install_from_url("https://example.com/empty.json")
        .await
        .expect_err("no images");
    assert!(matches!(
        error,
        DomainError::Validation {
            field: "docker_images",
            ..
        }
    ));

    let error = fixture
        .service
        .install_from_url("file:///etc/passwd")
        .await
        .expect_err("non-HTTP URL");
    assert!(matches!(
        error,
        DomainError::Validation { field: "url", .. }
    ));
    assert_eq!(fixture.eggs.list().await.expect("lists").len(), 1);
}

#[tokio::test]
async fn unreachable_sources_report_failure_and_leave_existing_state() {
    let fixture = fixture();
    let existing = fixture
        .eggs_service
        .create_egg(app_eggs::NewEgg {
            version: "1.0.0".to_owned(),
            name: "Existing".to_owned(),
            identifier: "existing".to_owned(),
            author: "support".to_owned(),
            description: "Already stored".to_owned(),
            icon: None,
            docker_images: vec!["ghcr.io/example/java:21".to_owned()],
            startup_commands: vec!["java -jar server.jar".to_owned()],
            install_script: None,
            config_files: None,
            startup_detection: None,
            stop_command: None,
            log_configuration: None,
            features: Vec::new(),
            file_denylist: Vec::new(),
            force_outgoing_ip: false,
            update_url: None,
            tags: Vec::new(),
            parent_id: None,
        })
        .await
        .expect("creates existing egg");
    fixture.source.set_index(standard_index());
    fixture.service.refresh().await.expect("refreshes");

    fixture
        .source
        .set_index_error(DomainError::unavailable("egg catalog"));
    let error = fixture.service.refresh().await.expect_err("unreachable");
    assert!(matches!(error, DomainError::Unavailable(_)));
    let cached = fixture.cache.snapshot().expect("cached catalog kept");
    assert_eq!(cached.entries.len(), 2);

    fixture.source.set_document_error(
        "https://example.com/eggs/paper.json",
        DomainError::unavailable("egg document"),
    );
    let error = fixture
        .service
        .install_from_catalog("paper")
        .await
        .expect_err("unreachable document");
    assert!(matches!(error, DomainError::Unavailable(_)));

    let error = fixture
        .service
        .install_from_url("https://example.com/eggs/unreachable.json")
        .await
        .expect_err("unreachable URL");
    assert!(matches!(error, DomainError::Unavailable(_)));

    let stored = fixture.eggs.list().await.expect("lists");
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].id(), existing.id());
}

#[tokio::test]
async fn malformed_indexes_and_documents_leave_eggs_and_cache_unchanged() {
    let fixture = fixture();
    fixture.source.set_index(standard_index());
    fixture.service.refresh().await.expect("refreshes");

    fixture.source.set_index("{ not json");
    let error = fixture
        .service
        .refresh()
        .await
        .expect_err("malformed index");
    assert!(matches!(
        error,
        DomainError::Validation {
            field: "catalog",
            ..
        }
    ));
    assert_eq!(
        fixture
            .cache
            .snapshot()
            .expect("cached catalog kept")
            .entries
            .len(),
        2
    );

    fixture.source.set_document(
        "https://example.com/duplicate.json",
        serde_json::json!({
            "name": "Duplicate Variables",
            "identifier": "duplicate",
            "docker_images": ["ghcr.io/example/java:21"],
            "startup_commands": ["run"],
            "variables": [
                { "name": "First", "env_variable": "JAVA_VERSION", "default_value": "21" },
                { "name": "Second", "env_variable": "JAVA_VERSION", "default_value": "17" }
            ]
        })
        .to_string(),
    );
    let error = fixture
        .service
        .install_from_url("https://example.com/duplicate.json")
        .await
        .expect_err("duplicate env names");
    assert!(matches!(
        error,
        DomainError::Validation {
            field: "env_variable",
            ..
        }
    ));
    assert_eq!(
        fixture.eggs.list().await.expect("lists"),
        Vec::<domain_eggs::Egg>::new()
    );
}
