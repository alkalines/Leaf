//! Catalog index parsing and search matching.

use domain_eggs::{
    CatalogEntry, GithubSource, parse_catalog_index, parse_github_repository, parse_github_source,
};
use leaf_kernel::error::DomainError;

fn entry(identifier: &str, name: &str) -> serde_json::Value {
    serde_json::json!({
        "identifier": identifier,
        "name": name,
        "author": "support",
        "description": "A game server template",
        "version": "1.0.0",
        "url": format!("https://example.com/{identifier}.json"),
        "tags": ["minecraft"]
    })
}

#[test]
fn an_index_object_and_a_bare_array_parse_alike() {
    let object = serde_json::json!({ "entries": [entry("paper", "Paper")] }).to_string();
    let eggs = serde_json::json!({ "eggs": [entry("paper", "Paper")] }).to_string();
    let array = serde_json::json!([entry("paper", "Paper")]).to_string();

    for document in [object, eggs, array] {
        let entries = parse_catalog_index(&document).expect("parses");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].identifier, "paper");
        assert_eq!(entries[0].url, "https://example.com/paper.json");
    }
}

#[test]
fn a_document_url_alias_is_accepted() {
    let document = serde_json::json!({
        "entries": [{
            "identifier": "paper",
            "name": "Paper",
            "document_url": "https://example.com/paper.json"
        }]
    })
    .to_string();

    let entries = parse_catalog_index(&document).expect("parses");
    assert_eq!(entries[0].url, "https://example.com/paper.json");
}

#[test]
fn malformed_indexes_are_rejected() {
    assert!(matches!(
        parse_catalog_index("not json").expect_err("not JSON"),
        DomainError::Validation {
            field: "catalog",
            ..
        }
    ));

    let blank_identifier = serde_json::json!({
        "entries": [{
            "identifier": " ",
            "name": "Paper",
            "url": "https://example.com/paper.json"
        }]
    })
    .to_string();
    assert!(matches!(
        parse_catalog_index(&blank_identifier).expect_err("blank identifier"),
        DomainError::Validation {
            field: "catalog",
            ..
        }
    ));

    let blank_url = serde_json::json!({
        "entries": [{
            "identifier": "paper",
            "name": "Paper",
            "url": ""
        }]
    })
    .to_string();
    assert!(matches!(
        parse_catalog_index(&blank_url).expect_err("blank url"),
        DomainError::Validation {
            field: "catalog",
            ..
        }
    ));

    let duplicate = serde_json::json!({
        "entries": [entry("paper", "Paper"), entry("paper", "Paper Again")]
    })
    .to_string();
    assert!(matches!(
        parse_catalog_index(&duplicate).expect_err("duplicate"),
        DomainError::Validation {
            field: "catalog",
            ..
        }
    ));
}

#[test]
fn a_pelican_index_parses_nests_into_entries() {
    let document = serde_json::json!({
        "panel_type": "Pelican",
        "nests": [{
            "nest_type": "Minecraft",
            "Eggs": [
                {
                    "egg": {
                        "name": "Paper",
                        "meta": { "version": "PLCN_v3" },
                        "description": "Paper Minecraft server"
                    },
                    "download_url": "https://raw.example/paper.yaml",
                    "readme": ""
                },
                {
                    "egg": {
                        "name": "Paper",
                        "meta": { "version": "PLCN_v3" },
                        "description": "A second Paper"
                    },
                    "download_url": "https://raw.example/paper-2.yaml",
                    "readme": ""
                }
            ]
        }]
    })
    .to_string();

    let entries = parse_catalog_index(&document).expect("parses");
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].identifier, "paper");
    assert_eq!(entries[0].name, "Paper");
    assert_eq!(entries[0].description, "Paper Minecraft server");
    assert_eq!(entries[0].version, "PLCN_v3");
    assert_eq!(entries[0].url, "https://raw.example/paper.yaml");
    assert_eq!(entries[0].tags, ["Minecraft"]);
    assert_eq!(entries[1].identifier, "paper-2");
    assert_eq!(entries[1].url, "https://raw.example/paper-2.yaml");
}

#[test]
fn github_repository_urls_parse() {
    let repo =
        parse_github_repository("https://github.com/pelican-eggs/generic").expect("a repository");
    assert_eq!(repo.owner, "pelican-eggs");
    assert_eq!(repo.name, "generic");
    assert_eq!(repo.branch, None);
    assert_eq!(repo.path, None);

    let tree = parse_github_repository("https://github.com/pelican-eggs/generic/tree/main/nodejs")
        .expect("a repository subtree");
    assert_eq!(tree.branch.as_deref(), Some("main"));
    assert_eq!(tree.path.as_deref(), Some("nodejs"));

    assert!(
        parse_github_repository(
            "https://raw.githubusercontent.com/pelican-eggs/generic/refs/heads/main/content/pelican.json"
        )
        .is_none()
    );
    assert!(parse_github_repository("https://example.com/index.json").is_none());
}

#[test]
fn github_organization_urls_parse_as_owners() {
    assert_eq!(
        parse_github_source("https://github.com/pelican-eggs"),
        Some(GithubSource::Owner {
            owner: "pelican-eggs".to_owned()
        })
    );
    assert!(matches!(
        parse_github_source("https://github.com/pelican-eggs/generic"),
        Some(GithubSource::Repository(_))
    ));
    assert!(
        parse_github_source("https://github.com/pelican-eggs/generic/blob/main/egg.yaml").is_none()
    );
    assert!(parse_github_repository("https://github.com/pelican-eggs").is_none());
}

#[test]
fn entries_match_case_insensitively_across_their_fields() {
    let entry = CatalogEntry {
        identifier: "vanilla-minecraft".to_owned(),
        name: "Vanilla Minecraft".to_owned(),
        author: "Pelican".to_owned(),
        description: "Plain survival".to_owned(),
        version: "1.0.0".to_owned(),
        url: "https://example.com/vanilla.json".to_owned(),
        icon: None,
        tags: vec!["Survival".to_owned()],
        features: Vec::new(),
    };

    assert!(entry.matches(""));
    assert!(entry.matches("  "));
    assert!(entry.matches("VANILLA"));
    assert!(entry.matches("minecraft"));
    assert!(entry.matches("pelican"));
    assert!(entry.matches("survival"));
    assert!(!entry.matches("paper"));
}
