//! Catalog index parsing and search matching.

use domain_eggs::{CatalogEntry, parse_catalog_index};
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
