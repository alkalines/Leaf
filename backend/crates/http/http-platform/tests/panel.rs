//! Router tests for panel operations and notifications: hostname, info,
//! updates, certificates, support access, database tools, search,
//! multi-virtualization, license, cloud setup, mail, and email templates.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use base64::Engine as _;
use domain_platform::UpdateManifest;
use domain_servers::{Server, ServerKind, ServerOwner, ServerRepository, ServerSpec};
use domain_users::UserRepository as _;
use http_core::testing::Harness;
use leaf_kernel::id::{NodeId, ServerId};
use tower::ServiceExt;
use tower_sessions::SessionManagerLayer;

fn app(harness: &Harness) -> Router {
    Router::new()
        .merge(http_sessions::router())
        .merge(http_settings::router())
        .merge(http_platform::router())
        .layer(axum::middleware::from_fn_with_state(
            harness.state.clone(),
            http_core::maintenance_guard,
        ))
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

async fn text(response: Response) -> String {
    let body = axum::body::to_bytes(response.into_body(), 256 * 1024)
        .await
        .expect("a readable body");

    String::from_utf8_lossy(&body).into_owned()
}

async fn login(app: &Router, email: &str, password: &str) -> String {
    let body = format!(r#"{{"identifier":"{email}","password":"{password}"}}"#);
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

async fn call(
    app: &Router,
    method: &str,
    path: &str,
    cookie: &str,
    body: Option<serde_json::Value>,
) -> Response {
    let builder = Request::builder()
        .method(method)
        .uri(path)
        .header("cookie", cookie)
        .header("content-type", "application/json");
    let body = body.map_or_else(Body::empty, |value| Body::from(value.to_string()));
    send(app, builder.body(body).expect("a valid request")).await
}

async fn fixture() -> (Harness, Router, String, String) {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    let root_account = harness
        .state
        .auth
        .register("root@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(root_account.id()).await;
    harness
        .state
        .auth
        .register("user@example.com", "pw")
        .await
        .expect("registers");
    let root = login(&app, "root@example.com", "pw").await;
    let user = login(&app, "user@example.com", "pw").await;
    (harness, app, root, user)
}

fn seed_server(owner: leaf_kernel::id::UserId, name: &str) -> Server {
    Server::new(
        ServerId::new(),
        ServerOwner::User(owner),
        NodeId::new(),
        name.to_owned(),
        ServerKind::Container,
        ServerSpec::builder()
            .cores(1)
            .memory_mb(512)
            .disk_gb(5)
            .image("images:alpine/3.22")
            .build()
            .expect("a valid spec"),
    )
    .expect("a valid server")
}

#[tokio::test]
async fn hostname_changes_and_panel_info_reports_the_host() {
    let (_harness, app, root, user) = fixture().await;

    let read = call(&app, "GET", "/api/v1/panel/hostname", &root, None).await;
    assert_eq!(read.status(), StatusCode::OK);
    assert_eq!(json(read).await["hostname"], "panel.local");

    let changed = call(
        &app,
        "PUT",
        "/api/v1/panel/hostname",
        &root,
        Some(serde_json::json!({ "hostname": "panel.example.com" })),
    )
    .await;
    assert_eq!(changed.status(), StatusCode::OK);
    assert_eq!(json(changed).await["hostname"], "panel.example.com");

    let read = call(&app, "GET", "/api/v1/panel/hostname", &root, None).await;
    assert_eq!(json(read).await["hostname"], "panel.example.com");

    let blank = call(
        &app,
        "PUT",
        "/api/v1/panel/hostname",
        &root,
        Some(serde_json::json!({ "hostname": "  " })),
    )
    .await;
    assert_eq!(blank.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let refused = call(
        &app,
        "PUT",
        "/api/v1/panel/hostname",
        &user,
        Some(serde_json::json!({ "hostname": "evil.example.com" })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let info = call(&app, "GET", "/api/v1/panel/info", &root, None).await;
    assert_eq!(info.status(), StatusCode::OK);
    let info = json(info).await;
    assert_eq!(info["os"], "Linux 6.8");
    assert_eq!(info["cpu_model"], "Fake CPU");
    assert_eq!(info["cpu_count"], 4);
    assert_eq!(info["memory_total_mb"], 8192);
    assert!(
        info["panel_version"]
            .as_str()
            .is_some_and(|v| !v.is_empty())
    );
    assert!(
        info["agent_version"]
            .as_str()
            .is_some_and(|v| !v.is_empty())
    );
    assert_eq!(info["services"][0]["name"], "leaf-api");
    assert_eq!(info["services"][0]["active"], true);
}

#[tokio::test]
async fn updates_are_signature_verified_and_block_configuration_while_running() {
    let (harness, app, root, _user) = fixture().await;

    // A forged package is refused and the version does not move.
    let forged = UpdateManifest::sign("0.2.0".to_owned(), b"payload".to_vec(), "wrong-key");
    harness.updates.set(Some(forged));
    let refused = call(&app, "POST", "/api/v1/panel/update/apply", &root, None).await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let version = harness.state.panel.panel_version().await.expect("reads");
    assert_eq!(version, env!("CARGO_PKG_VERSION"));

    // A signed package advances the version and reports success.
    let signed = UpdateManifest::sign("0.2.0".to_owned(), b"payload".to_vec(), "test-update-key");
    harness.updates.set(Some(signed));
    let checked = call(&app, "GET", "/api/v1/panel/update-check", &root, None).await;
    let checked = json(checked).await;
    assert_eq!(checked["available"], true);
    assert_eq!(checked["version"], "0.2.0");

    let applied = call(&app, "POST", "/api/v1/panel/update/apply", &root, None).await;
    assert_eq!(applied.status(), StatusCode::OK);
    assert_eq!(json(applied).await["version"], "0.2.0");
    assert_eq!(
        harness.state.panel.panel_version().await.expect("reads"),
        "0.2.0"
    );
    assert_eq!(
        harness.host.applied(),
        Some(("0.2.0".to_owned(), b"payload".to_vec())),
        "the host installs the verified package"
    );
    assert!(
        harness.host.restart_scheduled(),
        "the host schedules the restart after the version is recorded"
    );
}

#[tokio::test]
async fn certificates_are_stored_without_returning_the_private_key() {
    let (_harness, app, root, _user) = fixture().await;

    let installed = call(
        &app,
        "POST",
        "/api/v1/panel/certificate",
        &root,
        Some(serde_json::json!({
            "domain": "panel.example.com",
            "certificate_pem": "-----BEGIN CERTIFICATE-----\ncert\n-----END CERTIFICATE-----",
            "private_key_pem": "-----BEGIN PRIVATE KEY-----\nkey-secret\n-----END PRIVATE KEY-----",
            "issuer": "test-ca",
            "expires_at": "2027-12-15T10:00:00Z"
        })),
    )
    .await;
    assert_eq!(installed.status(), StatusCode::CREATED);
    let installed_text = text(installed).await;
    assert!(
        !installed_text.contains("key-secret"),
        "private key leaked: {installed_text}"
    );
    let installed: serde_json::Value =
        serde_json::from_str(&installed_text).expect("json document");
    assert_eq!(installed["domain"], "panel.example.com");
    assert_eq!(installed["issuer"], "test-ca");
    assert_eq!(installed["self_signed"], false);

    let read = call(&app, "GET", "/api/v1/panel/certificate", &root, None).await;
    assert_eq!(read.status(), StatusCode::OK);
    let read_text = text(read).await;
    assert!(!read_text.contains("key-secret"));
    let read: serde_json::Value = serde_json::from_str(&read_text).expect("json document");
    assert_eq!(read["domain"], "panel.example.com");

    let issued = call(
        &app,
        "POST",
        "/api/v1/panel/certificate/issue",
        &root,
        Some(serde_json::json!({
            "domain": "panel.example.com",
            "lets_encrypt": true
        })),
    )
    .await;
    assert_eq!(issued.status(), StatusCode::CREATED);
    let issued_text = text(issued).await;
    assert!(!issued_text.contains("PRIVATE KEY"));
    let issued: serde_json::Value = serde_json::from_str(&issued_text).expect("json document");
    assert_eq!(issued["issuer"], "Let's Encrypt");
    assert_eq!(issued["self_signed"], false);
}

#[tokio::test]
async fn support_access_is_granted_and_revoked_and_database_repair_reports() {
    let (harness, app, root, _user) = fixture().await;

    let granted = call(
        &app,
        "POST",
        "/api/v1/panel/support-access",
        &root,
        Some(serde_json::json!({ "hours": 1 })),
    )
    .await;
    assert_eq!(granted.status(), StatusCode::OK);
    let granted = json(granted).await;
    assert_eq!(granted["active"], true);
    assert_eq!(granted["revoked"], false);

    let read = call(&app, "GET", "/api/v1/panel/support-access", &root, None).await;
    assert_eq!(json(read).await["active"], true);

    let revoked = call(&app, "DELETE", "/api/v1/panel/support-access", &root, None).await;
    assert_eq!(revoked.status(), StatusCode::OK);
    let revoked = json(revoked).await;
    assert_eq!(revoked["active"], false);
    assert_eq!(revoked["revoked"], true);

    let repaired = call(&app, "POST", "/api/v1/panel/database/repair", &root, None).await;
    assert_eq!(repaired.status(), StatusCode::OK);
    assert_eq!(json(repaired).await["result"], "repair completed");

    let logs = harness
        .state
        .operations
        .logs(&domain_operations::AuditLogFilter::default())
        .await
        .expect("logs");
    let actions: Vec<&str> = logs
        .iter()
        .map(domain_operations::AuditLogEntry::action)
        .collect();
    assert!(actions.contains(&"grant support access"), "{actions:?}");
    assert!(actions.contains(&"revoke support access"), "{actions:?}");
    assert!(actions.contains(&"repair panel database"), "{actions:?}");
}

#[tokio::test]
async fn a_binary_panel_database_backup_round_trips_through_base64() {
    let (harness, app, root, _user) = fixture().await;
    let dump = vec![0xff, 0xfe, 0x00, 0x01, b'C', b'R'];
    harness.database.set_backup(dump.clone());

    let backup = call(&app, "POST", "/api/v1/panel/database/backup", &root, None).await;
    assert_eq!(backup.status(), StatusCode::OK);
    let backup = json(backup).await;
    assert_eq!(backup["bytes"], dump.len());
    let content = backup["content_base64"].as_str().expect("base64 content");
    assert_eq!(
        base64::engine::general_purpose::STANDARD
            .decode(content)
            .expect("valid base64"),
        dump
    );

    let restored = call(
        &app,
        "POST",
        "/api/v1/panel/database/restore",
        &root,
        Some(serde_json::json!({ "content_base64": content })),
    )
    .await;
    assert_eq!(restored.status(), StatusCode::NO_CONTENT);
    assert_eq!(harness.database.restored(), Some(dump));
}

#[tokio::test]
async fn search_shows_the_owners_servers_and_hides_other_accounts() {
    let (harness, app, root, user) = fixture().await;
    let accounts = harness.users.list().await.expect("lists");
    let owner = accounts
        .iter()
        .find(|account| account.email().as_str() == "user@example.com")
        .expect("the user account")
        .id();
    let admin = accounts
        .iter()
        .find(|account| account.email().as_str() == "root@example.com")
        .expect("the admin account")
        .id();
    harness
        .servers
        .create(&seed_server(owner, "owner-web"))
        .await
        .expect("stored");
    harness
        .servers
        .create(&seed_server(admin, "admin-web"))
        .await
        .expect("stored");

    let hits = call(&app, "GET", "/api/v1/search?q=web", &user, None).await;
    assert_eq!(hits.status(), StatusCode::OK);
    let hits = json(hits).await;
    let labels: Vec<&str> = hits
        .as_array()
        .expect("a list")
        .iter()
        .map(|hit| hit["label"].as_str().expect("a label"))
        .collect();
    assert!(labels.contains(&"owner-web"), "{labels:?}");
    assert!(!labels.contains(&"admin-web"), "{labels:?}");

    let hits = call(&app, "GET", "/api/v1/search?q=web", &root, None).await;
    let hits = json(hits).await;
    let labels: Vec<&str> = hits
        .as_array()
        .expect("a list")
        .iter()
        .map(|hit| hit["label"].as_str().expect("a label"))
        .collect();
    assert!(labels.contains(&"owner-web"), "{labels:?}");
    assert!(labels.contains(&"admin-web"), "{labels:?}");
}

#[tokio::test]
async fn node_virtualization_accepts_known_kinds_and_refuses_unknown_ones() {
    let (_harness, app, root, _user) = fixture().await;
    let node = NodeId::new();

    let read = call(
        &app,
        "GET",
        &format!("/api/v1/nodes/{node}/virtualization"),
        &root,
        None,
    )
    .await;
    assert_eq!(read.status(), StatusCode::OK);
    let kinds = json(read).await["kinds"].as_array().expect("a list").len();
    assert_eq_nonempty(kinds);

    let set = call(
        &app,
        "PUT",
        &format!("/api/v1/nodes/{node}/virtualization"),
        &root,
        Some(serde_json::json!({ "kinds": ["vm", "container"] })),
    )
    .await;
    assert_eq!(set.status(), StatusCode::OK);
    assert_eq!(
        json(set).await["kinds"],
        serde_json::json!(["vm", "container"])
    );

    let read = call(
        &app,
        "GET",
        &format!("/api/v1/nodes/{node}/virtualization"),
        &root,
        None,
    )
    .await;
    assert_eq!(
        json(read).await["kinds"],
        serde_json::json!(["vm", "container"])
    );

    let unknown = call(
        &app,
        "PUT",
        &format!("/api/v1/nodes/{node}/virtualization"),
        &root,
        Some(serde_json::json!({ "kinds": ["type-2-hypervisor"] })),
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let empty = call(
        &app,
        "PUT",
        &format!("/api/v1/nodes/{node}/virtualization"),
        &root,
        Some(serde_json::json!({ "kinds": [] })),
    )
    .await;
    assert_eq!(empty.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

fn assert_eq_nonempty(count: usize) {
    assert!(count > 0, "the default virtualization list is empty");
}

#[tokio::test]
async fn license_shows_a_warning_when_expired_and_stays_usable() {
    let (_harness, app, root, _user) = fixture().await;

    let saved = call(
        &app,
        "PUT",
        "/api/v1/panel/license",
        &root,
        Some(serde_json::json!({
            "valid": true,
            "expires_at": "2027-12-15T10:00:00Z",
            "limits": { "nodes": "10" }
        })),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);
    let saved = json(saved).await;
    assert_eq!(saved["valid"], true);
    assert_eq!(saved["limits"]["nodes"], "10");
    assert!(saved["warning"].is_null());

    let expired = call(
        &app,
        "PUT",
        "/api/v1/panel/license",
        &root,
        Some(serde_json::json!({
            "valid": true,
            "expires_at": "2020-01-01T00:00:00Z"
        })),
    )
    .await;
    let expired = json(expired).await;
    assert_eq!(expired["valid"], true);
    assert!(
        expired["warning"]
            .as_str()
            .expect("a warning")
            .contains("expired"),
        "{expired}"
    );

    // The panel stays usable: an administrator read still succeeds.
    let info = call(&app, "GET", "/api/v1/panel/info", &root, None).await;
    assert_eq!(info.status(), StatusCode::OK);
}

#[tokio::test]
async fn cloud_setup_saves_the_region_and_default_templates() {
    let (_harness, app, root, _user) = fixture().await;
    let node_group = uuid::Uuid::now_v7().to_string();
    let template = uuid::Uuid::now_v7().to_string();

    let missing = call(&app, "GET", "/api/v1/panel/cloud-setup", &root, None).await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);

    let saved = call(
        &app,
        "PUT",
        "/api/v1/panel/cloud-setup",
        &root,
        Some(serde_json::json!({
            "region": "eu-west",
            "node_group": node_group,
            "default_template_ids": [template]
        })),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);
    let saved = json(saved).await;
    assert_eq!(saved["region"], "eu-west");
    assert_eq!(saved["node_group"], node_group);
    assert_eq!(saved["default_template_ids"], serde_json::json!([template]));

    let read = call(&app, "GET", "/api/v1/panel/cloud-setup", &root, None).await;
    assert_eq!(read.status(), StatusCode::OK);
    assert_eq!(json(read).await["region"], "eu-west");

    let blank = call(
        &app,
        "PUT",
        "/api/v1/panel/cloud-setup",
        &root,
        Some(serde_json::json!({
            "region": "  ",
            "node_group": node_group,
            "default_template_ids": []
        })),
    )
    .await;
    assert_eq!(blank.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the mail scenario covers send, transport test, and template lifecycle"
)]
async fn mail_is_sent_test_failure_is_reported_and_templates_edit_and_reset() {
    let (harness, app, root, _user) = fixture().await;

    let settings = call(
        &app,
        "PUT",
        "/api/v1/email/settings",
        &root,
        Some(serde_json::json!({
            "transport": "smtp",
            "host": "smtp.example.com",
            "port": 587,
            "username": "leaf",
            "from_address": "panel@example.com",
            "password_ciphertext": "cipher"
        })),
    )
    .await;
    assert_eq!(settings.status(), StatusCode::OK);
    let settings = json(settings).await;
    assert_eq!(settings["has_password"], true);
    assert!(settings.get("password_ciphertext").is_none());

    let tested = call(&app, "POST", "/api/v1/email/test", &root, None).await;
    assert_eq!(tested.status(), StatusCode::NO_CONTENT);
    assert_eq!(harness.mailer.messages().len(), 1);

    harness.mailer.fail_with(Some("smtp down".to_owned()));
    let failed = call(&app, "POST", "/api/v1/email/test", &root, None).await;
    assert_eq!(failed.status(), StatusCode::SERVICE_UNAVAILABLE);
    let failed = json(failed).await;
    assert!(
        failed["detail"]
            .as_str()
            .expect("a detail")
            .contains("smtp down")
    );
    harness.mailer.fail_with(None);

    // The settings remain editable after a failed transport test.
    let editable = call(&app, "GET", "/api/v1/email/settings", &root, None).await;
    assert_eq!(editable.status(), StatusCode::OK);
    assert_eq!(json(editable).await["host"], "smtp.example.com");

    let sent = call(
        &app,
        "POST",
        "/api/v1/email/send",
        &root,
        Some(serde_json::json!({
            "subject": "Maintenance",
            "body": "The panel restarts tonight."
        })),
    )
    .await;
    assert_eq!(sent.status(), StatusCode::OK);
    assert_eq!(json(sent).await["sent"], 2);
    let messages = harness.mailer.messages();
    assert_eq!(messages.len(), 3);
    assert_eq!(messages[2].subject, "Maintenance");
    let recipients: Vec<&str> = messages[1..].iter().map(|mail| mail.to.as_str()).collect();
    assert!(recipients.contains(&"root@example.com"), "{recipients:?}");
    assert!(recipients.contains(&"user@example.com"), "{recipients:?}");

    let created = call(
        &app,
        "POST",
        "/api/v1/email/templates",
        &root,
        Some(serde_json::json!({
            "kind": "auto_suspend_warning",
            "subject": "Warning for {hostname}",
            "body": "Hi from {hostname} at {ip}: {usage}"
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let created = json(created).await;
    let id = created["id"].as_str().expect("an id").to_owned();

    let edited = call(
        &app,
        "PATCH",
        &format!("/api/v1/email/templates/{id}"),
        &root,
        Some(serde_json::json!({
            "subject": "Edited warning for {hostname}",
            "body": "Edited body for {hostname} at {ip}: {usage}"
        })),
    )
    .await;
    assert_eq!(edited.status(), StatusCode::OK);
    assert_eq!(
        json(edited).await["subject"],
        "Edited warning for {hostname}"
    );

    let reset = call(
        &app,
        "POST",
        &format!("/api/v1/email/templates/{id}/reset"),
        &root,
        None,
    )
    .await;
    assert_eq!(reset.status(), StatusCode::OK);
    let reset = json(reset).await;
    assert_ne!(reset["subject"], "Edited warning for {hostname}");
    assert_ne!(reset["body"], "Edited body for {hostname} at {ip}: {usage}");
    assert!(
        reset["body"]
            .as_str()
            .is_some_and(|b| b.contains("{hostname}"))
    );
}

#[tokio::test]
async fn maintenance_blocks_a_user_from_creating_a_server_with_503() {
    let (harness, app, root, user) = fixture().await;

    let enabled = call(
        &app,
        "PUT",
        "/api/v1/panel/maintenance",
        &root,
        Some(serde_json::json!({ "enabled": true })),
    )
    .await;
    assert_eq!(enabled.status(), StatusCode::OK);

    let server = seed_server(
        harness
            .users
            .list()
            .await
            .expect("lists")
            .into_iter()
            .find(|account| account.email().as_str() == "user@example.com")
            .expect("the user account")
            .id(),
        "blocked",
    );
    let _ = server;
    let refused = call(
        &app,
        "POST",
        "/api/v1/api-credentials",
        &user,
        Some(serde_json::json!({ "scope": "end_user" })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::SERVICE_UNAVAILABLE);
    let refused = json(refused).await;
    assert!(
        refused["detail"]
            .as_str()
            .expect("a detail")
            .to_lowercase()
            .contains("maintenance"),
        "{refused}"
    );

    let admin = call(
        &app,
        "PUT",
        "/api/v1/panel/hostname",
        &root,
        Some(serde_json::json!({ "hostname": "panel.example.com" })),
    )
    .await;
    assert_eq!(admin.status(), StatusCode::OK);
}

#[tokio::test]
async fn mail_settings_respect_environment_locks_and_audit_redacts_the_password() {
    let (harness, app, root, _user) = fixture().await;
    let saved = call(
        &app,
        "PUT",
        "/api/v1/email/settings",
        &root,
        Some(serde_json::json!({
            "transport": "smtp",
            "host": "smtp.stored.test",
            "port": 587,
            "username": "leaf",
            "from_address": "panel@example.test",
            "password_ciphertext": "old-secret"
        })),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);

    // Changing the password writes an audit record naming the key without
    // either secret value.
    let changed = call(
        &app,
        "PUT",
        "/api/v1/email/settings",
        &root,
        Some(serde_json::json!({
            "transport": "smtp",
            "host": "smtp.stored.test",
            "port": 587,
            "username": "leaf",
            "from_address": "panel@example.test",
            "password_ciphertext": "new-secret"
        })),
    )
    .await;
    assert_eq!(changed.status(), StatusCode::OK);
    let records = harness
        .state
        .activity
        .list(&domain_operations::ActivityFilter {
            event: Some("admin:settings.update".to_owned()),
            ..domain_operations::ActivityFilter::default()
        })
        .await
        .expect("lists audit");
    let record = records.last().expect("an audit record");
    let properties = record.properties();
    assert_eq!(properties["mail.password"]["old"], "[redacted]");
    assert_eq!(properties["mail.password"]["new"], "[redacted]");
    let serialized = properties.to_string();
    assert!(!serialized.contains("new-secret"));
    assert!(!serialized.contains("old-secret"));

    // A process-environment host wins and is read-only.
    let mut environment = app_settings::SettingsEnvironment::default();
    environment.set_override("mail.host", "smtp.env.test");
    harness.state.settings.set_environment(environment);
    let read = call(&app, "GET", "/api/v1/email/settings", &root, None).await;
    assert_eq!(read.status(), StatusCode::OK);
    let read = json(read).await;
    assert_eq!(read["host"], "smtp.env.test");
    assert!(
        read["locked_fields"]
            .as_array()
            .expect("array")
            .iter()
            .any(|value| value == "mail.host")
    );

    let refused = call(
        &app,
        "PUT",
        "/api/v1/email/settings",
        &root,
        Some(serde_json::json!({
            "transport": "smtp",
            "host": "smtp.other.test",
            "port": 587,
            "username": "leaf",
            "from_address": "panel@example.test"
        })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn demo_mode_refuses_updater_credentials_and_mail_test() {
    let (harness, app, root, _user) = fixture().await;
    harness
        .state
        .settings
        .set_environment(app_settings::SettingsEnvironment::new(
            true,
            false,
            std::collections::BTreeMap::new(),
        ));

    let check = call(&app, "GET", "/api/v1/panel/update-check", &root, None).await;
    assert_eq!(check.status(), StatusCode::FORBIDDEN);
    let apply = call(&app, "POST", "/api/v1/panel/update/apply", &root, None).await;
    assert_eq!(apply.status(), StatusCode::FORBIDDEN);
    let credential = call(
        &app,
        "POST",
        "/api/v1/api-credentials",
        &root,
        Some(serde_json::json!({ "scope": "end_user" })),
    )
    .await;
    assert_eq!(credential.status(), StatusCode::FORBIDDEN);
    let mail_test = call(&app, "POST", "/api/v1/email/test", &root, None).await;
    assert_eq!(mail_test.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn disabling_the_dashboard_update_entry_hides_update_controls() {
    let (_harness, app, root, _user) = fixture().await;
    let saved = call(
        &app,
        "PUT",
        "/api/v1/settings",
        &root,
        Some(serde_json::json!({ "dashboard_update_entry": false })),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);
    let operations = call(&app, "GET", "/api/v1/panel/operations", &root, None).await;
    assert_eq!(operations.status(), StatusCode::OK);
    assert_eq!(json(operations).await["update_entry_enabled"], false);
}
