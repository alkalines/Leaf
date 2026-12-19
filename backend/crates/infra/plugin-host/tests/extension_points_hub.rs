//! Integration scenarios for extension points and the extension hub.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use domain_extensions::{
    ExtensionHubClient, HubCredentials, HubExtension, HubQuery, RenderHookPosition,
};
use leaf_kernel::error::DomainError;
use plugin_host::archive::sha256_hex;
use plugin_host::{
    ExtensionCategory, ExtensionError, ExtensionHost, ExtensionHub, ExtensionId, HostConfig,
    HostPorts, RegistryRegistrationHook,
};
use semver::Version;
use serde_json::{Value, json};
use tempfile::TempDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const OK_WAT: &str = r#"(module (func (export "_start")))"#;

fn extension_id(raw: &str) -> ExtensionId {
    ExtensionId::parse(raw).expect("valid extension identifier")
}

fn base_manifest(id: &str, version: &str) -> Value {
    json!({
        "id": id,
        "name": "Audit",
        "author": "Leaf",
        "version": version,
        "description": "Audit extension",
        "category": "extension",
        "panel_version": ">=0.1.0",
        "api_version": "^1.0.0"
    })
}

fn archive(manifest: &Value, extra_files: &[(&str, &[u8])]) -> Vec<u8> {
    let manifest_bytes = serde_json::to_vec_pretty(manifest).expect("manifest JSON");
    let mut files: Vec<(&str, &[u8])> = vec![
        ("manifest.json", manifest_bytes.as_slice()),
        ("extension.wasm", OK_WAT.as_bytes()),
    ];
    files.extend_from_slice(extra_files);
    let mut writer = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (path, bytes) in files {
        writer.start_file(path, options).expect("starts entry");
        std::io::Write::write_all(&mut writer, bytes).expect("writes entry");
    }
    writer.finish().expect("finishes archive").into_inner()
}

fn open_host(
    root: &Path,
    registry: Arc<domain_extensions::ExtensionPointRegistry>,
) -> ExtensionHost {
    let ports = HostPorts {
        registration_hook: Arc::new(RegistryRegistrationHook::new(registry)),
        ..HostPorts::default()
    };
    ExtensionHost::open(HostConfig::new(root), ports).expect("host opens")
}

fn full_extension_manifest(id: &str) -> Value {
    let mut manifest = base_manifest(id, "1.0.0");
    manifest["capabilities"] = json!({
        "admin_screens": true,
        "permissions": true,
        "webhook_types": true,
        "task_types": true,
        "language_packs": true,
        "render_hooks": true,
        "background_tasks": true,
        "captcha_providers": true,
        "oauth_providers": true,
        "avatar_providers": true,
        "backup_adapters": true,
        "egg_features": true
    });
    manifest["extension_points"] = json!({
        "admin_screens": [{
            "id": "audit",
            "title": "Audit",
            "route": "/extensions/audit",
            "asset_bundle": "assets/audit.js",
            "required_permission": "audit view"
        }],
        "permissions": [
            {"name": "audit view", "description": "Read the audit screen", "scope": "role"},
            {"name": "audit.read", "description": "Read server audit entries", "scope": "subuser"}
        ],
        "webhook_types": [{
            "name": "slack",
            "payload_template": "{\"text\":\"{{event}}\"}",
            "max_retries": 2
        }],
        "task_types": [{"action": "audit_flush", "permission": "settings.rename"}],
        "language_packs": [{"locale": "es-ES", "path": "lang/es-ES.json"}],
        "render_hooks": RenderHookPosition::ALL.iter().map(|position| {
            json!({
                "position": position.as_str(),
                "content": format!("<p>{}</p>", position.as_str())
            })
        }).collect::<Vec<_>>(),
        "background_tasks": [{"name": "audit_prune", "interval_seconds": 60}],
        "captcha_providers": [{"name": "turnstile", "label": "Cloudflare Turnstile"}],
        "oauth_providers": [{"name": "github", "label": "GitHub"}],
        "avatar_providers": [{"name": "boring-avatars", "label": "Boring Avatars"}],
        "backup_adapters": [{"name": "backblaze-b2", "label": "Backblaze B2"}],
        "egg_features": [{
            "name": "custom_env",
            "label": "Custom environment",
            "environment": {"CUSTOM_FEATURE": "on"}
        }]
    });
    manifest
}

#[test]
fn enabled_extension_registers_every_extension_point() {
    let temp = TempDir::new().expect("temp dir");
    let registry = Arc::new(domain_extensions::ExtensionPointRegistry::new());
    let mut host = open_host(temp.path(), Arc::clone(&registry));
    let manifest = full_extension_manifest("audit");
    let archive = archive(
        &manifest,
        &[
            ("lang/es-ES.json", br#"{"hello":"Hola"}"#),
            ("assets/audit.js", b"export default 1"),
        ],
    );
    let id = host
        .import_archive(&archive, None)
        .expect("archive imports");
    host.enable(&id).expect("extension enables");
    let report = host.start();
    assert!(report.loaded.iter().any(|loaded| loaded.id == id));

    assert!(registry.contains("audit"));
    assert_eq!(registry.role_permissions().len(), 1);
    assert_eq!(registry.role_permissions()[0].name, "audit view");
    assert_eq!(registry.subuser_permissions().len(), 1);
    assert_eq!(registry.subuser_permissions()[0].name, "audit.read");
    assert_eq!(registry.webhook_types()[0].name, "slack");
    assert_eq!(registry.task_types()[0].action, "audit_flush");
    assert_eq!(registry.language_packs()[0].locale, "es-ES");
    assert_eq!(
        registry.language_packs()[0]
            .keys
            .get("hello")
            .map(String::as_str),
        Some("Hola")
    );
    assert_eq!(registry.admin_screens()[0].route, "/extensions/audit");
    assert_eq!(registry.background_tasks()[0].name, "audit_prune");
    for position in RenderHookPosition::ALL {
        assert_eq!(
            registry.render_hook_content(*position),
            vec![format!("<p>{}</p>", position.as_str())]
        );
    }
    assert_eq!(registry.captcha_providers()[0].name, "turnstile");
    assert_eq!(
        registry.captcha_providers()[0].label,
        "Cloudflare Turnstile"
    );
    assert_eq!(registry.oauth_providers()[0].name, "github");
    assert_eq!(registry.avatar_providers()[0].name, "boring-avatars");
    assert_eq!(registry.backup_adapters()[0].name, "backblaze-b2");
    assert_eq!(registry.egg_features()[0].name, "custom_env");
    assert_eq!(
        registry.egg_features()[0]
            .environment
            .get("CUSTOM_FEATURE")
            .map(String::as_str),
        Some("on")
    );

    host.disable(&id).expect("extension disables");
    assert!(!registry.contains("audit"));

    host.enable(&id).expect("extension re-enables");
    let report = host.start();
    assert!(report.loaded.iter().any(|loaded| loaded.id == id));
    assert!(registry.contains("audit"));
    host.uninstall(&id).expect("extension uninstalls");
    assert!(!registry.contains("audit"));
}

#[test]
fn extension_points_require_declared_capabilities_and_valid_names() {
    let temp = TempDir::new().expect("temp dir");
    let registry = Arc::new(domain_extensions::ExtensionPointRegistry::new());
    let mut host = open_host(temp.path(), Arc::clone(&registry));

    let mut undeclared = base_manifest("undeclared", "1.0.0");
    undeclared["extension_points"] = json!({
        "permissions": [{"name": "audit view", "description": "Read", "scope": "role"}]
    });
    let error = host
        .import_archive(&archive(&undeclared, &[]), None)
        .expect_err("capability required");
    assert!(matches!(error, ExtensionError::Validation(_)));

    let mut collision = full_extension_manifest("collision");
    collision["extension_points"]["permissions"][0]["name"] = json!("node list");
    let error = host
        .import_archive(&archive(&collision, &[]), None)
        .expect_err("core permission collision rejected");
    assert!(matches!(error, ExtensionError::Validation(_)));

    let mut missing_pack = full_extension_manifest("missing-pack");
    missing_pack["extension_points"]["language_packs"] =
        json!([{"locale": "es-ES", "path": "lang/missing.json"}]);
    let error = host
        .import_archive(&archive(&missing_pack, &[]), None)
        .expect_err("missing language pack rejected");
    assert!(matches!(error, ExtensionError::Archive(_)));

    let mut undeclared_provider = base_manifest("undeclared-provider", "1.0.0");
    undeclared_provider["extension_points"] = json!({
        "captcha_providers": [{"name": "turnstile", "label": "Turnstile"}]
    });
    let error = host
        .import_archive(&archive(&undeclared_provider, &[]), None)
        .expect_err("provider capability required");
    assert!(matches!(error, ExtensionError::Validation(_)));
    assert_eq!(host.list().len(), 0);
}

#[derive(Default)]
struct FakeHubClient {
    entries: Mutex<Vec<HubExtension>>,
    archives: Mutex<BTreeMap<String, Vec<u8>>>,
    searches: Mutex<Vec<(String, HubQuery, Option<HubCredentials>)>>,
    downloads: Mutex<Vec<(String, Option<HubCredentials>)>>,
    unreachable: Mutex<bool>,
}

#[async_trait]
impl ExtensionHubClient for FakeHubClient {
    async fn search(
        &self,
        hub_url: &str,
        query: &HubQuery,
        credentials: Option<&HubCredentials>,
    ) -> Result<Vec<HubExtension>, DomainError> {
        if *self.unreachable.lock().expect("lock") {
            return Err(DomainError::unavailable("connection refused"));
        }
        self.searches.lock().expect("lock").push((
            hub_url.to_owned(),
            query.clone(),
            credentials.cloned(),
        ));
        Ok(self.entries.lock().expect("lock").clone())
    }

    async fn download(
        &self,
        url: &str,
        credentials: Option<&HubCredentials>,
    ) -> Result<Vec<u8>, DomainError> {
        if *self.unreachable.lock().expect("lock") {
            return Err(DomainError::unavailable("connection refused"));
        }
        self.downloads
            .lock()
            .expect("lock")
            .push((url.to_owned(), credentials.cloned()));
        self.archives
            .lock()
            .expect("lock")
            .get(url)
            .cloned()
            .ok_or_else(|| DomainError::unavailable("archive missing"))
    }
}

fn hub_entry(id: &str, version: &str, archive: &[u8]) -> HubExtension {
    HubExtension {
        id: id.to_owned(),
        name: "Audit".to_owned(),
        author: "Leaf".to_owned(),
        version: Version::parse(version).expect("version"),
        description: "Audit extension".to_owned(),
        category: ExtensionCategory::Extension,
        tags: vec!["audit".to_owned(), "security".to_owned()],
        download_url: format!("https://hub.example.test/{id}-{version}.zip"),
        checksum: sha256_hex(archive),
    }
}

fn hub_with(
    client: &Arc<FakeHubClient>,
    entries: Vec<HubExtension>,
    archives: BTreeMap<String, Vec<u8>>,
) -> ExtensionHub {
    *client.entries.lock().expect("lock") = entries;
    *client.archives.lock().expect("lock") = archives;
    ExtensionHub::new(
        "https://hub.example.test/",
        "leaf",
        Some("secret-token".into()),
        Arc::clone(client) as Arc<dyn ExtensionHubClient>,
    )
}

#[tokio::test]
async fn hub_search_returns_matching_metadata_and_passes_credentials() {
    let client = Arc::new(FakeHubClient::default());
    let audit_manifest = full_extension_manifest("audit");
    let audit_archive = archive(
        &audit_manifest,
        &[
            ("lang/es-ES.json", br#"{"hello":"Hola"}"#),
            ("assets/audit.js", b"export default 1"),
        ],
    );
    let audit = hub_entry("audit", "1.0.0", &audit_archive);
    let mut language = hub_entry("pirate", "1.0.0", b"archive");
    language.category = ExtensionCategory::Language;
    language.tags = vec!["language".into()];
    let hub = hub_with(
        &client,
        vec![audit.clone(), language],
        BTreeMap::from([(audit.download_url.clone(), audit_archive)]),
    );

    let query = HubQuery {
        search: Some("audit".into()),
        category: Some(ExtensionCategory::Extension),
        tag: Some("security".into()),
    };
    let results = hub.browse(&query).await.expect("search succeeds");
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].id, "audit");
    assert_eq!(results[0].version, Version::new(1, 0, 0));
    assert_eq!(results[0].author, "Leaf");

    let seen = client.searches.lock().expect("lock");
    assert_eq!(seen[0].0, "https://hub.example.test");
    assert_eq!(seen[0].1, query);
    let credentials = seen[0].2.as_ref().expect("credentials sent");
    assert_eq!(credentials.username, "leaf");
    assert_eq!(credentials.token, "secret-token");
}

#[tokio::test]
async fn hub_install_verifies_checksum_before_installing() {
    let temp = TempDir::new().expect("temp dir");
    let registry = Arc::new(domain_extensions::ExtensionPointRegistry::new());
    let mut host = open_host(temp.path(), registry);
    let client = Arc::new(FakeHubClient::default());
    let manifest = full_extension_manifest("audit");
    let good = archive(
        &manifest,
        &[
            ("lang/es-ES.json", br#"{"hello":"Hola"}"#),
            ("assets/audit.js", b"export default 1"),
        ],
    );
    let mut bad = hub_entry("tampered", "1.0.0", &good);
    let mut tampered_manifest = full_extension_manifest("tampered");
    tampered_manifest["capabilities"] = json!({});
    tampered_manifest["extension_points"] = json!({});
    let tampered = archive(&tampered_manifest, &[]);
    bad.download_url = "https://hub.example.test/tampered.zip".into();
    bad.checksum = sha256_hex(b"different archive");
    let hub = hub_with(
        &client,
        vec![hub_entry("audit", "1.0.0", &good), bad],
        BTreeMap::from([
            (
                "https://hub.example.test/audit-1.0.0.zip".to_owned(),
                good.clone(),
            ),
            ("https://hub.example.test/tampered.zip".to_owned(), tampered),
        ]),
    );

    let installed = hub
        .install(&mut host, &extension_id("audit"))
        .await
        .expect("checksum matches and installs");
    assert_eq!(installed, extension_id("audit"));
    assert!(host.get(&extension_id("audit")).is_some());
    {
        let seen = client.downloads.lock().expect("lock");
        assert_eq!(
            seen[0].1.as_ref().expect("credentials").token,
            "secret-token"
        );
    }

    let error = hub
        .install(&mut host, &extension_id("tampered"))
        .await
        .expect_err("checksum mismatch rejected");
    assert!(matches!(error, ExtensionError::ChecksumMismatch));
    assert!(host.get(&extension_id("tampered")).is_none());
}

#[tokio::test]
async fn hub_update_applies_newer_archive_and_rejects_bad_checksum() {
    let temp = TempDir::new().expect("temp dir");
    let registry = Arc::new(domain_extensions::ExtensionPointRegistry::new());
    let mut host = open_host(temp.path(), registry);
    let client = Arc::new(FakeHubClient::default());
    let mut manifest = full_extension_manifest("audit");
    manifest["capabilities"] = json!({});
    manifest["extension_points"] = json!({});
    let v1 = archive(&manifest, &[]);
    let mut manifest_v2 = manifest.clone();
    manifest_v2["version"] = json!("1.1.0");
    let v2 = archive(&manifest_v2, &[]);
    let mut entry = hub_entry("audit", "1.1.0", &v2);
    entry.download_url = "https://hub.example.test/audit-1.1.0.zip".into();
    let hub = hub_with(
        &client,
        vec![entry],
        BTreeMap::from([("https://hub.example.test/audit-1.1.0.zip".to_owned(), v2)]),
    );

    host.import_archive(&v1, None).expect("v1 imports");
    hub.update(&mut host, &extension_id("audit"))
        .await
        .expect("v2 applies");
    assert_eq!(
        host.get(&extension_id("audit"))
            .expect("installed")
            .manifest
            .as_ref()
            .expect("manifest")
            .version,
        Version::new(1, 1, 0)
    );

    // A bad checksum leaves the installed version untouched.
    let mut manifest_v3 = manifest;
    manifest_v3["version"] = json!("1.2.0");
    let v3 = archive(&manifest_v3, &[]);
    let mut bad_entry = hub_entry("audit", "1.2.0", &v3);
    bad_entry.download_url = "https://hub.example.test/audit-1.2.0.zip".into();
    bad_entry.checksum = sha256_hex(b"not the archive");
    let bad_hub = hub_with(
        &client,
        vec![bad_entry],
        BTreeMap::from([("https://hub.example.test/audit-1.2.0.zip".to_owned(), v3)]),
    );
    let error = bad_hub
        .update(&mut host, &extension_id("audit"))
        .await
        .expect_err("checksum mismatch rejected");
    assert!(matches!(error, ExtensionError::ChecksumMismatch));
    assert_eq!(
        host.get(&extension_id("audit"))
            .expect("installed")
            .manifest
            .as_ref()
            .expect("manifest")
            .version,
        Version::new(1, 1, 0)
    );
}

#[tokio::test]
async fn hub_failures_leave_installed_extensions_unchanged() {
    let temp = TempDir::new().expect("temp dir");
    let registry = Arc::new(domain_extensions::ExtensionPointRegistry::new());
    let mut host = open_host(temp.path(), registry);
    let mut manifest = full_extension_manifest("audit");
    manifest["capabilities"] = json!({});
    manifest["extension_points"] = json!({});
    let v1 = archive(&manifest, &[]);
    host.import_archive(&v1, None).expect("v1 imports");
    let client = Arc::new(FakeHubClient::default());
    *client.unreachable.lock().expect("lock") = true;
    let hub = ExtensionHub::new(
        "https://hub.example.test",
        "",
        Some("token".into()),
        Arc::clone(&client) as Arc<dyn ExtensionHubClient>,
    );

    let error = hub
        .browse(&HubQuery::default())
        .await
        .expect_err("unreachable hub reports failure");
    assert!(matches!(error, ExtensionError::Unavailable(_)));

    let error = hub
        .install(&mut host, &extension_id("other"))
        .await
        .expect_err("unreachable hub refuses install");
    assert!(matches!(error, ExtensionError::Unavailable(_)));
    assert!(host.get(&extension_id("other")).is_none());

    let error = hub
        .update(&mut host, &extension_id("audit"))
        .await
        .expect_err("unreachable hub refuses update");
    assert!(matches!(error, ExtensionError::Unavailable(_)));
    let installed = host.get(&extension_id("audit")).expect("still installed");
    assert_eq!(
        installed.manifest.as_ref().expect("manifest").version,
        Version::new(1, 0, 0)
    );

    let unconfigured = ExtensionHub::new(
        "",
        "",
        None,
        Arc::clone(&client) as Arc<dyn ExtensionHubClient>,
    );
    assert!(!unconfigured.is_configured());
    assert!(matches!(
        unconfigured.browse(&HubQuery::default()).await,
        Err(ExtensionError::Unavailable(_))
    ));
}
