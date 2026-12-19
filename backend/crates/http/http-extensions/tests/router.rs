//! Router tests: extension management, hub browsing, and extension point
//! contributions.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::sync::{Arc, Mutex};

use app_extensions::ExtensionService;
use async_trait::async_trait;
use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use domain_extensions::{
    ExtensionCategory, ExtensionHostPort, ExtensionHubConfig, ExtensionManifestSummary,
    ExtensionSettingsForm, ExtensionSummary, HubExtension, HubQuery,
};
use http_core::testing::Harness;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use plugin_host::{
    ExtensionArchiveFetcher, ExtensionError, ExtensionHostAdapter, ExtensionUpdate,
    ExtensionUpdateSource, FetchedArchive, HostConfig, HostPorts,
};
use tower::ServiceExt;
use tower_sessions::SessionManagerLayer;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const OK_WAT: &str = r#"(module (func (export "_start")))"#;

fn app(harness: &Harness) -> Router {
    Router::new()
        .merge(http_sessions::router())
        .merge(http_users::router())
        .merge(http_settings::router())
        .merge(http_access::router())
        .merge(http_extensions::router())
        .layer(SessionManagerLayer::new(harness.store.clone()))
        .with_state(harness.state.clone())
}

async fn send(app: &Router, request: Request<Body>) -> Response {
    app.clone()
        .oneshot(request)
        .await
        .expect("the router answers")
}

async fn json(response: Response) -> serde_json::Value {
    let body = axum::body::to_bytes(response.into_body(), 256 * 1024)
        .await
        .expect("a readable body");
    serde_json::from_slice(&body).expect("a json document")
}

async fn login(app: &Router, identifier: &str, password: &str) -> String {
    let body = format!(r#"{{"identifier":"{identifier}","password":"{password}"}}"#);
    let response = send(
        app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/sessions")
            .header("content-type", "application/json")
            .body(Body::from(body))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK, "login succeeds");
    response
        .headers()
        .get("set-cookie")
        .expect("a session cookie")
        .to_str()
        .expect("an ascii cookie")
        .split(';')
        .next()
        .expect("the name=value pair")
        .to_owned()
}

async fn seeded_harness() -> Harness {
    let harness = Harness::new(NodeId::new());
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;
    harness
}

fn real_extension_service(harness: &mut Harness, directory: &std::path::Path, safe_mode: bool) {
    let registry = Arc::clone(&harness.state.extensions);
    let config = HostConfig::new(directory).with_safe_mode(safe_mode);
    let host = ExtensionHostAdapter::open(config, registry).expect("host opens");
    harness.state.extension_service = Arc::new(ExtensionService::new(Arc::new(host)));
}

fn source_archive(id: &str, version: &str, update_source: Option<&str>) -> Vec<u8> {
    let mut manifest = base_manifest(id, version);
    if let Some(source) = update_source {
        manifest["update_source"] = serde_json::json!(source);
    }
    archive(&manifest, &[])
}

#[derive(Default)]
struct FakeUpdateSource {
    updates: Mutex<BTreeMap<String, ExtensionUpdate>>,
    failures: Mutex<BTreeMap<String, String>>,
}

impl FakeUpdateSource {
    fn advertise(&self, source: &str, version: &str, archive_url: &str, checksum: Option<&str>) {
        self.updates.lock().expect("lock").insert(
            source.to_owned(),
            ExtensionUpdate {
                version: semver::Version::parse(version).expect("version"),
                archive_url: archive_url.to_owned(),
                checksum: checksum.map(ToOwned::to_owned),
            },
        );
    }

    fn fail(&self, source: &str, message: &str) {
        self.failures
            .lock()
            .expect("lock")
            .insert(source.to_owned(), message.to_owned());
    }
}

#[async_trait]
impl ExtensionUpdateSource for FakeUpdateSource {
    async fn latest_update(&self, source: &str) -> Result<Option<ExtensionUpdate>, ExtensionError> {
        if let Some(message) = self.failures.lock().expect("lock").get(source).cloned() {
            return Err(ExtensionError::Unavailable(message));
        }
        Ok(self.updates.lock().expect("lock").get(source).cloned())
    }
}

#[derive(Default)]
struct FakeArchiveFetcher {
    archives: Mutex<BTreeMap<String, FetchedArchive>>,
}

impl FakeArchiveFetcher {
    fn serve(&self, url: &str, bytes: Vec<u8>, checksum: Option<String>) {
        self.archives
            .lock()
            .expect("lock")
            .insert(url.to_owned(), FetchedArchive { bytes, checksum });
    }
}

#[async_trait]
impl ExtensionArchiveFetcher for FakeArchiveFetcher {
    async fn fetch(&self, url: &str) -> Result<FetchedArchive, ExtensionError> {
        self.archives
            .lock()
            .expect("lock")
            .get(url)
            .cloned()
            .ok_or_else(|| ExtensionError::Unavailable(format!("no archive for `{url}`")))
    }
}

fn real_extension_service_with_ports(
    harness: &mut Harness,
    directory: &std::path::Path,
    ports: HostPorts,
) {
    let registry = Arc::clone(&harness.state.extensions);
    let host = ExtensionHostAdapter::open_with_ports(HostConfig::new(directory), ports, registry)
        .expect("host opens");
    harness.state.extension_service = Arc::new(ExtensionService::new(Arc::new(host)));
}

fn base_manifest(id: &str, version: &str) -> serde_json::Value {
    serde_json::json!({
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

fn full_manifest(id: &str, version: &str) -> serde_json::Value {
    let mut manifest = base_manifest(id, version);
    manifest["capabilities"] = serde_json::json!({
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
    manifest["settings"] = serde_json::json!([
        {"key": "greeting", "label": "Greeting", "default": "hello"}
    ]);
    manifest["extension_points"] = serde_json::json!({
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
        "render_hooks": [
            {"position": "footer_start", "content": "<p>footer_start</p>"}
        ],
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

fn archive(manifest: &serde_json::Value, extra_files: &[(&str, &[u8])]) -> Vec<u8> {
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
        writer.write_all(bytes).expect("writes entry");
    }
    writer.finish().expect("finishes archive").into_inner()
}

fn audit_archive(id: &str, version: &str) -> Vec<u8> {
    archive(
        &full_manifest(id, version),
        &[
            ("lang/es-ES.json", br#"{"hello":"Hola"}"#),
            ("assets/audit.js", b"export default 1"),
            ("README.md", b"# Audit\n"),
        ],
    )
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the scenario covers the full extension lifecycle in one flow"
)]
async fn enabled_extension_contributes_points_and_lifecycle_routes_work() {
    let temp = tempfile::tempdir().expect("temp dir");
    let mut harness = seeded_harness().await;
    real_extension_service(&mut harness, temp.path(), false);
    let app = app(&harness);
    let cookie = login(&app, "admin@example.com", "pw").await;

    let empty = send(
        &app,
        Request::builder()
            .uri("/api/v1/extensions")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(empty.status(), StatusCode::OK);
    assert_eq_array(&json(empty).await, 0);

    let v1 = audit_archive("audit", "1.0.0");
    let checksum = plugin_host::archive::sha256_hex(&v1);
    let imported = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/extensions/import?checksum={checksum}"))
            .header("cookie", &cookie)
            .header("content-type", "application/octet-stream")
            .body(Body::from(v1))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(
        imported.status(),
        StatusCode::CREATED,
        "{:?}",
        imported.status()
    );
    let view = json(imported).await;
    assert_eq!(view["id"], "audit");
    assert_eq!(view["name"], "Audit");
    assert_eq!(view["version"], "1.0.0");
    assert_eq!(view["status"]["state"], "disabled");
    assert_eq!(view["readme"], "# Audit\n");

    let enabled = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/extensions/audit/enable")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(enabled.status(), StatusCode::OK);
    let view = json(enabled).await;
    assert_eq!(view["status"]["state"], "enabled");
    assert_eq!(view["enabled"], true);

    let registry = &harness.state.extensions;
    assert!(
        registry
            .permissions()
            .iter()
            .any(|permission| permission.name == "audit view")
    );
    assert!(
        registry
            .subuser_permissions()
            .iter()
            .any(|p| p.name == "audit.read")
    );
    assert!(
        registry
            .webhook_types()
            .iter()
            .any(|kind| kind.name == "slack")
    );
    assert!(
        registry
            .task_types()
            .iter()
            .any(|task| task.action == "audit_flush")
    );
    assert!(
        registry
            .language_packs()
            .iter()
            .any(|pack| pack.locale == "es-ES")
    );
    assert!(
        !registry.render_hooks().is_empty(),
        "render hooks registered"
    );
    assert!(
        registry
            .captcha_providers()
            .iter()
            .any(|p| p.name == "turnstile")
    );
    assert!(
        registry
            .avatar_providers()
            .iter()
            .any(|p| p.name == "boring-avatars")
    );
    assert!(
        registry
            .backup_adapters()
            .iter()
            .any(|a| a.name == "backblaze-b2")
    );
    assert!(
        registry
            .egg_features()
            .iter()
            .any(|f| f.name == "custom_env")
    );

    let points = send(
        &app,
        Request::builder()
            .uri("/api/v1/extensions/points")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(points.status(), StatusCode::OK);
    let points = json(points).await;
    assert_eq!(points["language_packs"][0]["locale"], "es-ES");
    assert_eq!(points["language_packs"][0]["keys"]["hello"], "Hola");
    assert_eq!(points["render_hooks"][0]["position"], "footer_start");
    assert_eq!(points["render_hooks"][0]["content"], "<p>footer_start</p>");
    assert_eq!(points["admin_screens"][0]["route"], "/extensions/audit");

    let catalog = send(
        &app,
        Request::builder()
            .uri("/api/v1/permissions")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(catalog.status(), StatusCode::OK);
    let catalog = json(catalog).await;
    assert!(
        catalog["groups"]
            .as_array()
            .expect("groups")
            .iter()
            .any(|group| group["resource"] == "audit"
                && group["permissions"]
                    .as_array()
                    .expect("permissions")
                    .iter()
                    .any(|permission| permission == "audit view"))
    );

    let settings = send(
        &app,
        Request::builder()
            .uri("/api/v1/extensions/audit/settings")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(settings.status(), StatusCode::OK);
    let settings = json(settings).await;
    assert_eq!(settings["fields"][0]["key"], "greeting");
    assert_eq!(settings["fields"][0]["value"], "hello");

    let saved = send(
        &app,
        Request::builder()
            .method("PUT")
            .uri("/api/v1/extensions/audit/settings")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"values":{"greeting":"hi"}}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);
    let saved = json(saved).await;
    assert_eq!(saved["fields"][0]["value"], "hi");

    let disabled = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/extensions/audit/disable")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(disabled.status(), StatusCode::OK);
    assert_eq!(json(disabled).await["status"]["state"], "disabled");
    assert!(
        registry.permissions().is_empty(),
        "disable unregisters points"
    );

    let enabled = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/extensions/audit/enable")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(enabled.status(), StatusCode::OK);

    let v2 = audit_archive("audit", "1.1.0");
    let updated = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/extensions/audit/update")
            .header("cookie", &cookie)
            .header("content-type", "application/octet-stream")
            .body(Body::from(v2))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(updated.status(), StatusCode::OK);
    let updated = json(updated).await;
    assert_eq!(updated["version"], "1.1.0");
    assert_eq!(updated["status"]["state"], "enabled");

    let beta = archive(&base_manifest("beta", "1.0.0"), &[]);
    let imported = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/extensions/import")
            .header("cookie", &cookie)
            .header("content-type", "application/octet-stream")
            .body(Body::from(beta))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(imported.status(), StatusCode::CREATED);

    let reordered = send(
        &app,
        Request::builder()
            .method("PUT")
            .uri("/api/v1/extensions/order")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"ids":["beta","audit"]}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(reordered.status(), StatusCode::OK);
    let reordered = json(reordered).await;
    assert_eq!(reordered[0]["id"], "beta");
    assert_eq!(reordered[0]["load_order"], 0);
    assert_eq!(reordered[1]["id"], "audit");
    assert_eq!(reordered[1]["load_order"], 1);

    let language = send(
        &app,
        Request::builder()
            .uri("/api/v1/extensions?category=language")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(
        json(language).await["data"]
            .as_array()
            .expect("array")
            .len(),
        0
    );

    let removed = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri("/api/v1/extensions/audit")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(removed.status(), StatusCode::NO_CONTENT);
    assert!(!temp.path().join("audit").exists());
    assert!(
        registry.permissions().is_empty(),
        "disable unregisters points"
    );

    let missing = send(
        &app,
        Request::builder()
            .uri("/api/v1/extensions/audit")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);

    let entries = domain_audit::AuditRepository::query(
        harness.audit.repository.as_ref(),
        &domain_audit::AuditQuery {
            event: Some(domain_audit::AuditEvent::AdminExtensionImported),
            ..domain_audit::AuditQuery::default()
        },
        &domain_audit::AuditScope::Global {
            allowed_nodes: None,
        },
    )
    .await
    .expect("lists audit");
    assert!(!entries.entries().is_empty(), "import audit recorded");
}

fn assert_eq_array(value: &serde_json::Value, len: usize) {
    assert_eq!(value["data"].as_array().expect("array").len(), len);
}

#[tokio::test]
async fn non_administrators_are_refused_and_invalid_inputs_are_rejected() {
    let temp = tempfile::tempdir().expect("temp dir");
    let mut harness = seeded_harness().await;
    real_extension_service(&mut harness, temp.path(), false);
    let app = app(&harness);
    let plain = harness
        .state
        .auth
        .register("plain@example.com", "pw")
        .await
        .expect("registers");
    assert!(!plain.is_admin());
    let cookie = login(&app, "plain@example.com", "pw").await;

    let refused = send(
        &app,
        Request::builder()
            .uri("/api/v1/extensions")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let anonymous = send(
        &app,
        Request::builder()
            .uri("/api/v1/extensions")
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);

    let admin = login(&app, "admin@example.com", "pw").await;
    let bad_archive = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/extensions/import")
            .header("cookie", &admin)
            .header("content-type", "application/octet-stream")
            .body(Body::from("not a zip"))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(bad_archive.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let missing = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/extensions/missing/enable")
            .header("cookie", &admin)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);

    let malformed = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/extensions/Bad!/enable")
            .header("cookie", &admin)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(malformed.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn enabling_is_refused_in_safe_mode() {
    let temp = tempfile::tempdir().expect("temp dir");
    let mut harness = seeded_harness().await;
    real_extension_service(&mut harness, temp.path(), true);
    let app = app(&harness);
    let cookie = login(&app, "admin@example.com", "pw").await;
    let archive = audit_archive("audit", "1.0.0");
    let imported = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/extensions/import")
            .header("cookie", &cookie)
            .header("content-type", "application/octet-stream")
            .body(Body::from(archive))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(imported.status(), StatusCode::CREATED);
    let enabled = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/extensions/audit/enable")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(enabled.status(), StatusCode::CONFLICT);
}

#[derive(Default)]
struct FakeHostState {
    hub_configs: Vec<ExtensionHubConfig>,
    queries: Vec<HubQuery>,
    installed_hub: Vec<String>,
    updated_hub: Vec<String>,
    installed_urls: Vec<(String, Option<String>)>,
}

struct FakeHost {
    state: Mutex<FakeHostState>,
}

impl FakeHost {
    fn new() -> Self {
        Self {
            state: Mutex::new(FakeHostState::default()),
        }
    }
}

fn summary(id: &str, version: &str) -> ExtensionSummary {
    ExtensionSummary {
        id: id.to_owned(),
        manifest: Some(ExtensionManifestSummary {
            name: "Audit".to_owned(),
            author: "Leaf".to_owned(),
            version: semver::Version::parse(version).expect("version"),
            description: "Audit extension".to_owned(),
            category: ExtensionCategory::Extension,
            panels: Vec::new(),
            update_source: None,
        }),
        status: domain_extensions::ExtensionStatus::Disabled,
        enabled: false,
        load_order: 0,
        settings: BTreeMap::new(),
        readme: None,
        update_available: None,
    }
}

#[async_trait]
impl ExtensionHostPort for FakeHost {
    fn list(
        &self,
        _category: Option<ExtensionCategory>,
    ) -> Result<Vec<ExtensionSummary>, DomainError> {
        Ok(Vec::new())
    }

    fn get(&self, _id: &str) -> Result<ExtensionSummary, DomainError> {
        Err(DomainError::not_found("extension"))
    }

    fn import_archive(
        &self,
        _archive: Vec<u8>,
        _checksum: Option<String>,
    ) -> Result<ExtensionSummary, DomainError> {
        Err(DomainError::not_found("extension"))
    }

    async fn install_from_url(
        &self,
        url: &str,
        checksum: Option<String>,
    ) -> Result<ExtensionSummary, DomainError> {
        self.state
            .lock()
            .expect("lock")
            .installed_urls
            .push((url.to_owned(), checksum));
        Ok(summary("remote", "1.0.0"))
    }

    fn enable(&self, _id: &str) -> Result<ExtensionSummary, DomainError> {
        Err(DomainError::not_found("extension"))
    }

    fn disable(&self, _id: &str) -> Result<ExtensionSummary, DomainError> {
        Err(DomainError::not_found("extension"))
    }

    fn update(
        &self,
        _id: &str,
        _archive: Vec<u8>,
        _checksum: Option<String>,
    ) -> Result<ExtensionSummary, DomainError> {
        Err(DomainError::not_found("extension"))
    }

    fn uninstall(&self, _id: &str) -> Result<(), DomainError> {
        Err(DomainError::not_found("extension"))
    }

    fn reorder(&self, _ids: &[String]) -> Result<(), DomainError> {
        Ok(())
    }

    fn settings_form(&self, _id: &str) -> Result<ExtensionSettingsForm, DomainError> {
        Err(DomainError::not_found("extension"))
    }

    fn save_settings(
        &self,
        _id: &str,
        _values: BTreeMap<String, String>,
    ) -> Result<ExtensionSettingsForm, DomainError> {
        Err(DomainError::not_found("extension"))
    }

    async fn browse_hub(
        &self,
        config: &ExtensionHubConfig,
        query: &HubQuery,
    ) -> Result<Vec<HubExtension>, DomainError> {
        if config.base_url.is_empty() {
            return Err(DomainError::unavailable("extension hub is not configured"));
        }
        let mut state = self.state.lock().expect("lock");
        state.hub_configs.push(config.clone());
        state.queries.push(query.clone());
        Ok(vec![HubExtension {
            id: "audit".to_owned(),
            name: "Audit".to_owned(),
            author: "Leaf".to_owned(),
            version: semver::Version::new(1, 0, 0),
            description: "Audit extension".to_owned(),
            category: ExtensionCategory::Extension,
            tags: vec!["security".to_owned()],
            download_url: "https://hub.example.test/audit-1.0.0.zip".to_owned(),
            checksum: "abc".to_owned(),
        }])
    }

    async fn install_from_hub(
        &self,
        config: &ExtensionHubConfig,
        id: &str,
    ) -> Result<ExtensionSummary, DomainError> {
        let mut state = self.state.lock().expect("lock");
        state.hub_configs.push(config.clone());
        state.installed_hub.push(id.to_owned());
        Ok(summary(id, "1.0.0"))
    }

    async fn update_from_hub(
        &self,
        config: &ExtensionHubConfig,
        id: &str,
    ) -> Result<ExtensionSummary, DomainError> {
        let mut state = self.state.lock().expect("lock");
        state.hub_configs.push(config.clone());
        state.updated_hub.push(id.to_owned());
        Ok(summary(id, "1.1.0"))
    }

    async fn check_updates(&self) -> Result<Vec<ExtensionSummary>, DomainError> {
        Ok(Vec::new())
    }

    async fn check_update(&self, _id: &str) -> Result<ExtensionSummary, DomainError> {
        Err(DomainError::not_found("extension"))
    }

    async fn update_from_source(&self, _id: &str) -> Result<ExtensionSummary, DomainError> {
        Err(DomainError::not_found("extension"))
    }

    fn apply_settings(
        &self,
        _safe_mode: bool,
        _development_mode: bool,
        _import_size_limit_bytes: u64,
    ) -> Result<(), DomainError> {
        Ok(())
    }
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the scenario covers URL install and every hub route in one flow"
)]
async fn url_install_and_hub_routes_use_configured_hub_and_credentials() {
    let mut harness = seeded_harness().await;
    let fake = Arc::new(FakeHost::new());
    let port: Arc<dyn ExtensionHostPort> = fake.clone();
    harness.state.extension_service = Arc::new(ExtensionService::new(port));
    let app = app(&harness);
    let cookie = login(&app, "admin@example.com", "pw").await;

    let unconfigured = send(
        &app,
        Request::builder()
            .uri("/api/v1/extensions/hub")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(unconfigured.status(), StatusCode::SERVICE_UNAVAILABLE);

    let configured = send(
        &app,
        Request::builder()
            .method("PUT")
            .uri("/api/v1/settings")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"extension_hub_url":"https://hub.example.test","extension_hub_username":"leaf","extension_hub_token":"secret-token"}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(configured.status(), StatusCode::OK);

    let browse = send(
        &app,
        Request::builder()
            .uri("/api/v1/extensions/hub?search=audit&category=extension&tag=security&per_page=1&sort=name")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(browse.status(), StatusCode::OK);
    let entries = json(browse).await;
    assert_eq!(entries["data"][0]["id"], "audit");
    assert_eq!(entries["data"][0]["category"], "extension");
    assert_eq!(entries["meta"]["per_page"], 1);
    assert_eq!(entries["meta"]["total"], 1);
    {
        let state = fake.state.lock().expect("lock");
        let config = &state.hub_configs[0];
        assert_eq!(config.base_url, "https://hub.example.test");
        assert_eq!(config.username, "leaf");
        assert_eq!(config.token.as_deref(), Some("secret-token"));
        let query = &state.queries[0];
        assert_eq!(query.search.as_deref(), Some("audit"));
        assert_eq!(query.category, Some(ExtensionCategory::Extension));
        assert_eq!(query.tag.as_deref(), Some("security"));
    }

    let search = send(
        &app,
        Request::builder()
            .uri("/api/v1/extensions/hub/search?search=audit")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(search.status(), StatusCode::OK);
    let search = json(search).await;
    assert_eq!(search["data"][0]["id"], "audit");
    assert!(search["meta"]["total"].as_u64().expect("a total") >= 1);

    let blank = send(
        &app,
        Request::builder()
            .uri("/api/v1/extensions/hub/search")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(blank.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let installed = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/extensions/hub/audit/install")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(installed.status(), StatusCode::CREATED);
    assert_eq!(json(installed).await["id"], "audit");

    let updated = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/extensions/hub/audit/update")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(updated.status(), StatusCode::OK);
    assert_eq!(json(updated).await["version"], "1.1.0");

    let url_installed = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/extensions/install")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"url":"https://ext.example/audit.zip","checksum":"sha256:abc"}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(url_installed.status(), StatusCode::CREATED);
    assert_eq!(json(url_installed).await["id"], "remote");

    {
        let state = fake.state.lock().expect("lock");
        assert_eq!(state.installed_hub, vec!["audit".to_owned()]);
        assert_eq!(state.updated_hub, vec!["audit".to_owned()]);
        assert_eq!(
            state.installed_urls,
            vec![(
                "https://ext.example/audit.zip".to_owned(),
                Some("sha256:abc".to_owned())
            )]
        );
    }

    for event in [
        domain_audit::AuditEvent::AdminExtensionHubInstalled,
        domain_audit::AuditEvent::AdminExtensionHubUpdated,
        domain_audit::AuditEvent::AdminExtensionInstalled,
    ] {
        let records = domain_audit::AuditRepository::query(
            harness.audit.repository.as_ref(),
            &domain_audit::AuditQuery {
                event: Some(event),
                ..domain_audit::AuditQuery::default()
            },
            &domain_audit::AuditScope::Global {
                allowed_nodes: None,
            },
        )
        .await
        .expect("lists audit");
        assert!(!records.entries().is_empty(), "missing {event:?}");
    }
}

#[tokio::test]
async fn update_source_reports_available_updates_and_updates_without_upload() {
    let temp = tempfile::tempdir().expect("temp dir");
    let mut harness = seeded_harness().await;
    let source = "https://updates.example.test/audit.json";
    let archive_url = "https://updates.example.test/audit-1.1.0.zip";
    let newer = source_archive("audit", "1.1.0", Some(source));
    let checksum = format!("sha256:{}", plugin_host::archive::sha256_hex(&newer));
    let feed = Arc::new(FakeUpdateSource::default());
    feed.advertise(source, "1.1.0", archive_url, Some(&checksum));
    let fetcher = Arc::new(FakeArchiveFetcher::default());
    fetcher.serve(archive_url, newer, None);
    real_extension_service_with_ports(
        &mut harness,
        temp.path(),
        HostPorts {
            update_source: feed,
            archive_fetcher: fetcher,
            ..HostPorts::default()
        },
    );
    let app = app(&harness);
    let cookie = login(&app, "admin@example.com", "pw").await;

    let imported = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/extensions/import")
            .header("cookie", &cookie)
            .header("content-type", "application/octet-stream")
            .body(Body::from(source_archive("audit", "1.0.0", Some(source))))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(imported.status(), StatusCode::CREATED);

    let listed = send(
        &app,
        Request::builder()
            .uri("/api/v1/extensions")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(listed.status(), StatusCode::OK);
    let listed = json(listed).await;
    assert_eq!(listed["data"][0]["update_available"], "1.1.0");

    let shown = send(
        &app,
        Request::builder()
            .uri("/api/v1/extensions/audit")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(shown.status(), StatusCode::OK);
    assert_eq!(json(shown).await["update_available"], "1.1.0");

    let applied = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/extensions/audit/update-from-source")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(applied.status(), StatusCode::OK);
    let applied = json(applied).await;
    assert_eq!(applied["version"], "1.1.0");
    assert!(applied["update_available"].is_null());

    let entries = domain_audit::AuditRepository::query(
        harness.audit.repository.as_ref(),
        &domain_audit::AuditQuery {
            event: Some(domain_audit::AuditEvent::AdminExtensionUpdated),
            ..domain_audit::AuditQuery::default()
        },
        &domain_audit::AuditScope::Global {
            allowed_nodes: None,
        },
    )
    .await
    .expect("lists audit");
    assert!(!entries.entries().is_empty(), "update audit recorded");
}

#[tokio::test]
async fn extension_list_survives_an_unreachable_update_source() {
    let temp = tempfile::tempdir().expect("temp dir");
    let mut harness = seeded_harness().await;
    let source = "https://updates.example.test/offline.json";
    let updates = Arc::new(FakeUpdateSource::default());
    updates.fail(source, "connection refused");
    let fetcher = Arc::new(FakeArchiveFetcher::default());
    real_extension_service_with_ports(
        &mut harness,
        temp.path(),
        HostPorts {
            update_source: updates,
            archive_fetcher: fetcher,
            ..HostPorts::default()
        },
    );
    let app = app(&harness);
    let cookie = login(&app, "admin@example.com", "pw").await;

    let imported = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/extensions/import")
            .header("cookie", &cookie)
            .header("content-type", "application/octet-stream")
            .body(Body::from(source_archive("audit", "1.0.0", Some(source))))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(imported.status(), StatusCode::CREATED);

    let listed = send(
        &app,
        Request::builder()
            .uri("/api/v1/extensions")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(listed.status(), StatusCode::OK);
    let listed = json(listed).await;
    assert_eq_array(&listed, 1);
    assert!(listed["data"][0]["update_available"].is_null());

    let shown = send(
        &app,
        Request::builder()
            .uri("/api/v1/extensions/audit")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(shown.status(), StatusCode::OK);
    assert!(json(shown).await["update_available"].is_null());
}
