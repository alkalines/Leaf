//! Catalog service behavior: refresh, search, catalog and URL install,
//! validation, and unreachable sources.

use std::sync::Arc;

use app_eggs::{EggCatalogService, EggService, JsonEggDocumentImporter};
use domain_eggs::fakes::{
    FakeEggCatalogSource, InMemoryEggCatalogCache, InMemoryEggRepository, InMemoryEggUpdateSource,
    InMemoryEggUsage, InMemoryEggVariableRepository,
};
use domain_eggs::{ConfigReplacement, EggRepository, EggVariableRepository};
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

fn pelican_egg_document() -> String {
    serde_json::json!({
        "_comment": "DO NOT EDIT: FILE GENERATED AUTOMATICALLY BY PANEL",
        "meta": {
            "version": "PLCN_v2",
            "update_url": "https://example.com/eggs/paper.json"
        },
        "exported_at": "2026-01-01T00:00:00+00:00",
        "name": "Paper",
        "author": "support@example.com",
        "uuid": "0f7b2f0a-0000-4000-8000-000000000001",
        "description": "Paper Minecraft server",
        "icon": "data:image/png;base64,AAAA",
        "tags": ["minecraft"],
        "features": null,
        "docker_images": {
            "Java 21": "ghcr.io/pelican-eggs/yolks:java_21"
        },
        "file_denylist": [],
        "startup": "java -Xms128M -jar {{SERVER_JARFILE}}",
        "config": {
            "files": {
                "server.properties": {
                    "parser": "properties",
                    "find": {
                        "server-ip": "0.0.0.0",
                        "server-port": "{{server.build.default.port}}"
                    }
                }
            },
            "startup": { "done": ")! For help, type \"stop\"" },
            "logs": { "location": "logs/latest.log" },
            "stop": "end"
        },
        "scripts": {
            "installation": {
                "script": "#!/bin/bash\necho install",
                "container": "ghcr.io/pelican-eggs/installers:debian",
                "entrypoint": "bash"
            }
        },
        "variables": [
            {
                "name": "Server Jar File",
                "description": "The jar",
                "env_variable": "SERVER_JARFILE",
                "default_value": "server.jar",
                "user_viewable": true,
                "user_editable": true,
                "rules": "required|string|max:20",
                "field_type": "text"
            },
            {
                "name": "Server Port",
                "description": "Port",
                "env_variable": "SERVER_PORT",
                "default_value": "25565",
                "user_viewable": true,
                "user_editable": false,
                "rules": "required|integer|between:1,65535",
                "field_type": "text"
            }
        ]
    })
    .to_string()
}

#[tokio::test]
async fn installing_a_pelican_egg_maps_its_nested_configuration() {
    let fixture = fixture();
    let installed = fixture
        .service
        .install_from_document(&pelican_egg_document())
        .await
        .expect("installs");

    assert_eq!(installed.identifier(), "paper");
    assert_eq!(
        installed.docker_images(),
        ["ghcr.io/pelican-eggs/yolks:java_21"]
    );
    assert_eq!(
        installed.startup_commands(),
        ["java -Xms128M -jar {{SERVER_JARFILE}}"]
    );
    assert_eq!(
        installed.update_url(),
        Some("https://example.com/eggs/paper.json")
    );
    assert_eq!(installed.stop_command(), Some("end"));
    assert_eq!(installed.icon(), None);
    assert_eq!(installed.tags(), ["minecraft"]);
    assert_eq!(installed.features(), Vec::<String>::new());

    let config_files = installed.config_files().expect("config files");
    assert_eq!(config_files.len(), 1);
    assert_eq!(config_files[0].path, "server.properties");
    assert_eq!(config_files[0].parser, "properties");
    assert_eq!(
        config_files[0].find.get("server-ip"),
        Some(&ConfigReplacement::Value("0.0.0.0".to_owned()))
    );

    let detection = installed.startup_detection().expect("detection");
    assert_eq!(detection.done, [")! For help, type \"stop\""]);
    assert_eq!(
        installed
            .log_configuration()
            .expect("logs")
            .location
            .as_deref(),
        Some("logs/latest.log")
    );

    let script = installed.install_script().expect("install script");
    assert_eq!(script.container, "ghcr.io/pelican-eggs/installers:debian");
    assert_eq!(script.entrypoint, "bash");
    assert!(!script.privileged);
    assert_eq!(script.script, "#!/bin/bash\necho install");

    let variables = fixture
        .variables
        .list_by_egg(installed.id())
        .await
        .expect("lists");
    assert_eq!(variables.len(), 2);
    let jar = variables
        .iter()
        .find(|variable| variable.env_variable() == "SERVER_JARFILE")
        .expect("jar variable");
    assert_eq!(jar.rules(), ["required", "string", "max:20"]);
    let port = variables
        .iter()
        .find(|variable| variable.env_variable() == "EGG_SERVER_PORT")
        .expect("renamed port variable");
    assert_eq!(port.rules(), ["required", "integer", "between:1,65535"]);
    assert!(!port.user_editable());
}

#[tokio::test]
async fn installing_a_pelican_v3_egg_accepts_map_commands_and_string_config() {
    let fixture = fixture();
    let document = serde_json::json!({
        "meta": { "version": "PLCN_v3", "update_url": null },
        "name": "Vanilla V3",
        "author": "support",
        "description": "",
        "features": ["eula"],
        "docker_images": { "Java 21": "ghcr.io/pelican-eggs/yolks:java_21" },
        "startup_commands": {
            "Default": "java -jar server.jar",
            "Alt": "java -Xmx1G -jar server.jar"
        },
        "config": {
            "files": "{\"server.properties\":{\"parser\":\"properties\",\"find\":{\"difficulty\":\"easy\"}}}",
            "startup": "{\"done\":[\"Done\"]}",
            "logs": "{\"location\":\"logs/latest.log\"}",
            "stop": "stop"
        },
        "scripts": {
            "installation": "{\"script\":\"echo hi\",\"container\":\"debian\",\"entrypoint\":\"bash\"}"
        },
        "variables": []
    });
    let installed = fixture
        .service
        .install_from_document(&document.to_string())
        .await
        .expect("installs");

    assert_eq!(
        installed.startup_commands(),
        ["java -jar server.jar", "java -Xmx1G -jar server.jar"]
    );
    assert_eq!(installed.features(), ["eula"]);
    assert_eq!(
        installed
            .config_files()
            .expect("config files")
            .first()
            .expect("one file")
            .path,
        "server.properties"
    );
    assert_eq!(
        installed.startup_detection().expect("detection").done,
        ["Done"]
    );
    assert_eq!(
        installed.install_script().expect("script").script,
        "echo hi"
    );
}

#[tokio::test]
async fn an_unknown_pelican_version_is_rejected() {
    let fixture = fixture();
    let mut document: serde_json::Value =
        serde_json::from_str(&pelican_egg_document()).expect("json");
    document["meta"]["version"] = "NOPE_v9".into();
    let error = fixture
        .service
        .install_from_document(&document.to_string())
        .await
        .expect_err("rejected");

    assert!(
        matches!(
            error,
            DomainError::Validation {
                field: "document",
                ..
            }
        ),
        "{error}"
    );
    assert_eq!(
        fixture.eggs.list().await.expect("lists"),
        Vec::<domain_eggs::Egg>::new()
    );
}

#[tokio::test]
async fn setting_the_catalog_repository_refreshes_and_is_reused() {
    let fixture = fixture();
    let custom = "https://example.com/custom/index.json";
    fixture.source.set_index_at(
        custom,
        index(&serde_json::json!([catalog_entry(
            "custom",
            "Custom Egg",
            "https://example.com/eggs/custom.json"
        )])),
    );

    let entries = fixture
        .service
        .set_source_url(custom)
        .await
        .expect("set repository");
    assert_eq_identifiers(&entries, &["custom"]);
    assert_eq!(
        fixture.service.source_url().await.expect("source url"),
        Some(custom.to_owned())
    );

    fixture.source.set_index(standard_index());
    let refreshed = fixture.service.refresh().await.expect("refresh");
    assert_eq_identifiers(&refreshed, &["custom"]);
}

#[tokio::test]
async fn a_failed_repository_change_leaves_the_catalog_and_url_unchanged() {
    let fixture = fixture();
    fixture.source.set_index(standard_index());
    fixture.service.refresh().await.expect("refresh");

    fixture.source.set_index_error_at(
        "https://example.com/unreachable/index.json",
        DomainError::unavailable("egg catalog"),
    );
    let error = fixture
        .service
        .set_source_url("https://example.com/unreachable/index.json")
        .await
        .expect_err("unreachable");
    assert!(matches!(error, DomainError::Unavailable(_)));
    assert_eq!(fixture.service.source_url().await.expect("url"), None);
    assert_eq_identifiers(
        &fixture.service.search("").await.expect("search"),
        &["paper", "vanilla"],
    );

    let error = fixture
        .service
        .set_source_url("file:///etc/passwd")
        .await
        .expect_err("bad url");
    assert!(matches!(
        error,
        DomainError::Validation { field: "url", .. }
    ));
}

fn pelican_yaml_document() -> String {
    r"
meta:
  version: PLCN_v3
  update_url: 'https://raw.example/bun.yaml'
name: Bun
author: support@example.com
description: Bun runtime
image: 'data:image/png;base64,AAAA'
tags: {  }
features: {  }
docker_images:
  'Bun Latest': 'ghcr.io/pelican-eggs/yolks:bun_latest'
file_denylist: {  }
startup_commands:
  Default: 'bun run {{MAIN_FILE}}'
config:
  files: {  }
  startup:
    done:
      - ready
  logs: {  }
  stop: ^^C
scripts:
  installation:
    script: |-
      echo install
    container: 'ghcr.io/pelican-eggs/installers:debian'
    entrypoint: bash
variables:
  -
    sort: 1
    name: 'Main file'
    description: 'Entry point'
    env_variable: MAIN_FILE
    default_value: index.js
    user_viewable: true
    user_editable: true
    rules:
      - required
      - string
  -
    sort: 2
    name: 'Auto Update'
    description: 'Pull on startup'
    env_variable: AUTO_UPDATE
    default_value: 0
    user_viewable: true
    user_editable: true
    rules: 'required|boolean'
"
    .to_owned()
}

#[tokio::test]
async fn installing_a_pelican_yaml_egg_document_maps_it() {
    let fixture = fixture();
    let installed = fixture
        .service
        .install_from_document(&pelican_yaml_document())
        .await
        .expect("installs");

    assert_eq!(installed.identifier(), "bun");
    assert_eq!(
        installed.docker_images(),
        ["ghcr.io/pelican-eggs/yolks:bun_latest"]
    );
    assert_eq!(installed.startup_commands(), ["bun run {{MAIN_FILE}}"]);
    assert_eq!(installed.stop_command(), Some("^^C"));
    assert_eq!(
        installed.startup_detection().expect("detection").done,
        ["ready"]
    );
    assert_eq!(installed.icon(), None);
    assert_eq!(installed.tags(), Vec::<String>::new());
    assert_eq!(installed.features(), Vec::<String>::new());

    let variables = fixture
        .variables
        .list_by_egg(installed.id())
        .await
        .expect("lists");
    let auto = variables
        .iter()
        .find(|variable| variable.env_variable() == "AUTO_UPDATE")
        .expect("auto update variable");
    assert_eq!(auto.default_value(), "0");
    assert_eq!(auto.rules(), ["required", "boolean"]);
    assert_eq!(auto.sort_order(), 2);
}

#[tokio::test]
async fn installing_a_pelican_yaml_egg_with_empty_map_rules_maps_them_to_no_rules() {
    let fixture = fixture();
    let document = r"
meta:
  version: PLCN_v3
name: Paper
docker_images:
  Paper: 'ghcr.io/pelican-eggs/yolks:java_21'
startup_commands:
  Default: 'java -jar server.jar'
variables:
  -
    sort: 1
    name: 'Project'
    description: 'Paper project'
    env_variable: PROJECT
    default_value: paper
    user_viewable: false
    user_editable: false
    rules: {  }
  -
    sort: 2
    name: 'Version'
    description: 'Minecraft version'
    env_variable: MINECRAFT_VERSION
    default_value: latest
    user_viewable: true
    user_editable: true
    rules:
      - required
      - string
";

    let installed = fixture
        .service
        .install_from_document(document)
        .await
        .expect("installs");

    let variables = fixture
        .variables
        .list_by_egg(installed.id())
        .await
        .expect("lists");
    let project = variables
        .iter()
        .find(|variable| variable.env_variable() == "PROJECT")
        .expect("project variable");
    assert_eq!(project.rules(), Vec::<String>::new());
}

#[tokio::test]
async fn installing_a_pelican_yaml_egg_keeps_the_docker_image_order() {
    let fixture = fixture();
    let document = r"
meta:
  version: PLCN_v3
name: Paper
docker_images:
  'Java 25': 'ghcr.io/pelican-eggs/yolks:java_25'
  'Java 21': 'ghcr.io/pelican-eggs/yolks:java_21'
  'Java 11': 'ghcr.io/pelican-eggs/yolks:java_11'
startup: java -jar server.jar
";

    let installed = fixture
        .service
        .install_from_document(document)
        .await
        .expect("installs");
    assert_eq!(
        installed.docker_images(),
        [
            "ghcr.io/pelican-eggs/yolks:java_25",
            "ghcr.io/pelican-eggs/yolks:java_21",
            "ghcr.io/pelican-eggs/yolks:java_11"
        ]
    );
}

#[tokio::test]
async fn refresh_parses_a_pelican_nests_index() {
    let fixture = fixture();
    fixture.source.set_index(
        serde_json::json!({
            "panel_type": "Pelican",
            "nests": [{
                "nest_type": "Minecraft",
                "Eggs": [{
                    "egg": {
                        "name": "Paper",
                        "meta": { "version": "PLCN_v3" },
                        "description": "Paper server"
                    },
                    "download_url": "https://raw.example/paper.yaml"
                }]
            }]
        })
        .to_string(),
    );

    let entries = fixture.service.refresh().await.expect("refreshes");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].identifier, "paper");
    assert_eq!(entries[0].url, "https://raw.example/paper.yaml");
    assert_eq!(entries[0].tags, ["Minecraft"]);
}

#[tokio::test]
async fn setting_a_github_repository_discovers_egg_documents() {
    let fixture = fixture();
    let repo = "https://github.com/pelican-eggs/generic";
    fixture.source.set_repository_documents(
        repo,
        vec![
            domain_eggs::RepositoryDocument {
                url: "https://raw.githubusercontent.com/pelican-eggs/generic/main/bun/egg-bun.yaml"
                    .to_owned(),
                document: pelican_yaml_document(),
            },
            domain_eggs::RepositoryDocument {
                url: "https://raw.githubusercontent.com/pelican-eggs/generic/main/paper/egg-paper.json"
                    .to_owned(),
                document: pelican_egg_document(),
            },
            domain_eggs::RepositoryDocument {
                url: "https://raw.githubusercontent.com/pelican-eggs/generic/main/README.yaml"
                    .to_owned(),
                document: "name: not an egg\n".to_owned(),
            },
        ],
    );

    let entries = fixture
        .service
        .set_source_url(repo)
        .await
        .expect("discovers");
    assert_eq_identifiers(&entries, &["bun", "paper"]);
    assert_eq!(
        entries[0].url,
        "https://raw.githubusercontent.com/pelican-eggs/generic/main/bun/egg-bun.yaml"
    );
    assert_eq!(entries[0].version, "PLCN_v3");
    assert_eq!(entries[1].version, "PLCN_v2");
    assert_eq!(
        fixture.service.source_url().await.expect("source url"),
        Some(repo.to_owned())
    );

    fixture.source.set_index(standard_index());
    let refreshed = fixture.service.refresh().await.expect("refresh");
    assert_eq_identifiers(&refreshed, &["bun", "paper"]);
}

#[tokio::test]
async fn repository_discovery_prefers_pelican_eggs_over_pterodactyl_duplicates() {
    let fixture = fixture();
    let repo = "https://github.com/pelican-eggs/chatbots";
    let mut ptdl: serde_json::Value =
        serde_json::from_str(&pelican_egg_document()).expect("document");
    ptdl["meta"]["version"] = "PTDL_v2".into();
    fixture.source.set_repository_documents(
        repo,
        vec![
            domain_eggs::RepositoryDocument {
                url: "https://raw.example/paper/egg-pterodactyl-paper.json".to_owned(),
                document: ptdl.to_string(),
            },
            domain_eggs::RepositoryDocument {
                url: "https://raw.example/paper/egg-paper.json".to_owned(),
                document: pelican_egg_document(),
            },
        ],
    );

    let entries = fixture
        .service
        .set_source_url(repo)
        .await
        .expect("discovers");
    assert_eq_identifiers(&entries, &["paper"]);
    assert_eq!(entries[0].version, "PLCN_v2");
    assert_eq!(entries[0].url, "https://raw.example/paper/egg-paper.json");
}

#[tokio::test]
async fn setting_a_github_organization_discovers_egg_documents() {
    let fixture = fixture();
    let org = "https://github.com/pelican-eggs";
    fixture.source.set_repository_documents(
        org,
        vec![domain_eggs::RepositoryDocument {
            url: "https://raw.githubusercontent.com/pelican-eggs/generic/main/bun/egg-bun.yaml"
                .to_owned(),
            document: pelican_yaml_document(),
        }],
    );

    let entries = fixture
        .service
        .set_source_url(org)
        .await
        .expect("discovers");
    assert_eq_identifiers(&entries, &["bun"]);
    assert_eq!(
        fixture.service.source_url().await.expect("source url"),
        Some(org.to_owned())
    );
}

#[tokio::test]
async fn a_repository_without_eggs_leaves_the_catalog_unchanged() {
    let fixture = fixture();
    fixture.source.set_index(standard_index());
    fixture.service.refresh().await.expect("refresh");

    let repo = "https://github.com/example/not-eggs";
    fixture.source.set_repository_documents(
        repo,
        vec![domain_eggs::RepositoryDocument {
            url: "https://raw.githubusercontent.com/example/not-eggs/main/README.yaml".to_owned(),
            document: "name: readme\n".to_owned(),
        }],
    );
    let error = fixture
        .service
        .set_source_url(repo)
        .await
        .expect_err("no eggs");
    assert!(matches!(
        error,
        DomainError::Validation {
            field: "repository",
            ..
        }
    ));
    assert_eq_identifiers(
        &fixture.service.search("").await.expect("search"),
        &["paper", "vanilla"],
    );
    assert_eq!(fixture.service.source_url().await.expect("url"), None);
}
