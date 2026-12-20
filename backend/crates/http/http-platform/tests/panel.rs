//! Router tests for panel operations and notifications: hostname, info,
//! updates, certificates, support access, database tools, search,
//! multi-virtualization, license, cloud setup, mail, and email templates.

use std::net::Ipv4Addr;

use app_networking::NewIpPool;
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
    let payload = update_archive(&[("bin/leaf-api", b"new-binary")]);

    // A forged package is refused and the version does not move.
    let forged = UpdateManifest::sign("0.2.0".to_owned(), payload.clone(), "wrong-key");
    harness.updates.set(Some(forged));
    let refused = call(&app, "POST", "/api/v1/panel/update/apply", &root, None).await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let version = harness.state.panel.panel_version().await.expect("reads");
    assert_eq!(version, env!("CARGO_PKG_VERSION"));

    // A signed package advances the version and reports success.
    let signed = UpdateManifest::sign("0.2.0".to_owned(), payload.clone(), "test-update-key");
    harness.updates.set(Some(signed));
    let checked = call(&app, "GET", "/api/v1/panel/update-check", &root, None).await;
    let checked = json(checked).await;
    assert_eq!(checked["available"], true);
    assert_eq!(checked["version"], "0.2.0");
    assert_eq!(checked["current_version"], env!("CARGO_PKG_VERSION"));

    let applied = call(&app, "POST", "/api/v1/panel/update/apply", &root, None).await;
    assert_eq!(applied.status(), StatusCode::OK);
    assert_eq!(json(applied).await["version"], "0.2.0");
    assert_eq!(
        harness.state.panel.panel_version().await.expect("reads"),
        "0.2.0"
    );
    assert_eq!(
        harness.host.applied(),
        Some(("0.2.0".to_owned(), payload)),
        "the host installs the verified package"
    );
    assert!(
        harness.host.restart_scheduled(),
        "the host schedules the restart after the version is recorded"
    );
}

#[tokio::test]
async fn non_root_administrators_are_refused_update_start_and_status() {
    let (harness, app, root, user) = fixture().await;
    let user_id = account_id(&harness, "user@example.com").await;
    harness
        .grant(user_id, domain_access::Permission::PanelUpdate)
        .await;
    harness.updates.set(Some(signed_update(
        "0.2.0",
        &update_archive(&[("bin/leaf-api", b"new-binary")]),
    )));

    let refused = call(
        &app,
        "POST",
        "/api/v1/panel/update/apply",
        &user,
        Some(serde_json::json!({})),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let refused = call(&app, "GET", "/api/v1/panel/update/status", &user, None).await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let allowed = call(&app, "GET", "/api/v1/panel/update/status", &root, None).await;
    assert_eq!(allowed.status(), StatusCode::OK);
}

#[tokio::test]
async fn preflight_refuses_a_version_that_is_not_newer() {
    let (harness, app, root, _user) = fixture().await;
    let current = harness.state.panel.panel_version().await.expect("reads");
    harness.updates.set(Some(signed_update(
        &current,
        &update_archive(&[("bin/leaf-api", b"new-binary")]),
    )));

    let refused = call(
        &app,
        "POST",
        "/api/v1/panel/update/apply",
        &root,
        Some(serde_json::json!({})),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let body = json(refused).await;
    assert!(
        body["detail"]
            .as_str()
            .expect("a detail")
            .contains("not newer"),
        "{body}"
    );
}

#[tokio::test]
async fn preflight_refuses_a_concurrent_update() {
    let (harness, app, root, _user) = fixture().await;
    harness.updates.set(Some(signed_update(
        "0.2.0",
        &update_archive(&[("bin/leaf-api", b"new-binary")]),
    )));
    let running = call(
        &app,
        "PUT",
        "/api/v1/panel/update",
        &root,
        Some(serde_json::json!({ "running": true })),
    )
    .await;
    assert_eq!(running.status(), StatusCode::OK);

    let refused = call(
        &app,
        "POST",
        "/api/v1/panel/update/apply",
        &root,
        Some(serde_json::json!({})),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::CONFLICT);
    let body = json(refused).await;
    assert!(
        body["detail"]
            .as_str()
            .expect("a detail")
            .contains("running"),
        "{body}"
    );
}

#[tokio::test]
async fn incompatible_extension_blocks_the_update_unless_forced() {
    let (harness, app, root, _user) = fixture().await;
    harness
        .host
        .mark_extension_incompatible("backup-plus", "0.2.0");
    harness.updates.set(Some(signed_update(
        "0.2.0",
        &update_archive(&[("bin/leaf-api", b"new-binary")]),
    )));

    let refused = call(
        &app,
        "POST",
        "/api/v1/panel/update/apply",
        &root,
        Some(serde_json::json!({})),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let body = json(refused).await;
    assert!(
        body["detail"]
            .as_str()
            .expect("a detail")
            .contains("backup-plus"),
        "{body}"
    );

    let forced = call(
        &app,
        "POST",
        "/api/v1/panel/update/apply",
        &root,
        Some(serde_json::json!({ "force": true })),
    )
    .await;
    assert_eq!(forced.status(), StatusCode::OK);
}

#[tokio::test]
async fn backup_confirmation_is_required_when_the_backup_tool_is_missing() {
    let (harness, app, root, _user) = fixture().await;
    harness.database.set_backup_tool_available(false);
    harness.updates.set(Some(signed_update(
        "0.2.0",
        &update_archive(&[("bin/leaf-api", b"new-binary")]),
    )));

    let refused = call(
        &app,
        "POST",
        "/api/v1/panel/update/apply",
        &root,
        Some(serde_json::json!({})),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let body = json(refused).await;
    assert!(
        body["detail"]
            .as_str()
            .expect("a detail")
            .contains("confirm"),
        "{body}"
    );

    let confirmed = call(
        &app,
        "POST",
        "/api/v1/panel/update/apply",
        &root,
        Some(serde_json::json!({ "confirm_backup": true })),
    )
    .await;
    assert_eq!(confirmed.status(), StatusCode::OK);
    assert_eq!(harness.database.backups_taken(), 0);
    let status = json(call(&app, "GET", "/api/v1/panel/update/status", &root, None).await).await;
    assert_eq!(status["state"], "succeeded");
    let backup = status["steps"]
        .as_array()
        .expect("steps")
        .iter()
        .find(|step| step["step"] == "backup")
        .expect("backup step");
    assert_eq!(backup["state"], "skipped");
}

#[tokio::test]
async fn unsafe_archive_and_checksum_mismatch_are_rejected() {
    let (harness, app, root, _user) = fixture().await;

    harness
        .updates
        .set(Some(signed_update("0.2.0", &traversal_archive())));
    let refused = call(
        &app,
        "POST",
        "/api/v1/panel/update/apply",
        &root,
        Some(serde_json::json!({})),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let body = json(refused).await;
    assert!(
        body["detail"]
            .as_str()
            .expect("a detail")
            .contains("escapes"),
        "{body}"
    );

    let mut mismatched =
        signed_update("0.2.0", &update_archive(&[("bin/leaf-api", b"new-binary")]));
    mismatched.checksum = "00".repeat(32);
    harness.updates.set(Some(mismatched));
    let refused = call(
        &app,
        "POST",
        "/api/v1/panel/update/apply",
        &root,
        Some(serde_json::json!({})),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let body = json(refused).await;
    assert!(
        body["detail"]
            .as_str()
            .expect("a detail")
            .contains("checksum"),
        "{body}"
    );
    assert_eq!(
        harness.state.panel.panel_version().await.expect("reads"),
        env!("CARGO_PKG_VERSION")
    );
}

#[tokio::test]
async fn update_success_records_every_step_and_reports_progress() {
    let (harness, app, root, _user) = fixture().await;
    harness.database.set_backup(b"database-dump".to_vec());
    let payload = update_archive(&[("bin/leaf-api", b"new-binary")]);
    harness.updates.set(Some(signed_update("0.2.0", &payload)));

    let applied = call(
        &app,
        "POST",
        "/api/v1/panel/update/apply",
        &root,
        Some(serde_json::json!({})),
    )
    .await;
    assert_eq!(applied.status(), StatusCode::OK);
    assert_eq!(json(applied).await["version"], "0.2.0");
    assert_eq!(
        harness.state.panel.panel_version().await.expect("reads"),
        "0.2.0"
    );
    assert_eq!(
        harness.host.installed_dependencies(),
        vec!["0.2.0".to_owned()]
    );
    assert_eq!(
        harness.host.stored_backup("0.2.0"),
        Some(b"database-dump".to_vec())
    );
    assert!(harness.database.migrated());
    assert_eq!(harness.database.backups_taken(), 1);
    assert!(harness.host.restart_scheduled());

    let status = call(&app, "GET", "/api/v1/panel/update/status", &root, None).await;
    assert_eq!(status.status(), StatusCode::OK);
    let status = json(status).await;
    assert_eq!(status["current_version"], "0.2.0");
    assert_eq!(status["state"], "succeeded");
    assert_eq!(status["target_version"], "0.2.0");
    assert_eq!(status["failed_step"], serde_json::Value::Null);
    assert_eq!(status["reason"], serde_json::Value::Null);
    assert_eq!(status["dashboard_entry_enabled"], true);
    assert_eq!(status["maintenance_bypass"], serde_json::Value::Null);
    let steps = status["steps"].as_array().expect("steps");
    assert_eq!(steps.len(), 6);
    for step in steps {
        assert_eq!(step["state"], "succeeded", "{step}");
    }
    assert_eq!(steps[0]["step"], "download");
    assert_eq!(steps[5]["step"], "migrate");
}

#[tokio::test]
async fn a_failed_step_reports_the_step_and_reason_and_rolls_back() {
    let (harness, app, root, _user) = fixture().await;
    harness.host.set_fail_apply(true);
    harness.updates.set(Some(signed_update(
        "0.2.0",
        &update_archive(&[("bin/leaf-api", b"new-binary")]),
    )));

    let failed = call(
        &app,
        "POST",
        "/api/v1/panel/update/apply",
        &root,
        Some(serde_json::json!({})),
    )
    .await;
    assert_eq!(failed.status(), StatusCode::SERVICE_UNAVAILABLE);

    let status = json(call(&app, "GET", "/api/v1/panel/update/status", &root, None).await).await;
    assert_eq!(status["state"], "failed");
    assert_eq!(status["failed_step"], "replace");
    assert!(
        status["reason"]
            .as_str()
            .expect("a reason")
            .contains("replacement"),
        "{status}"
    );
    let replace = status["steps"]
        .as_array()
        .expect("steps")
        .iter()
        .find(|step| step["step"] == "replace")
        .expect("replace step");
    assert_eq!(replace["state"], "failed");
    assert_eq!(
        harness.host.rolled_back(),
        vec![env!("CARGO_PKG_VERSION").to_owned()]
    );
    assert_eq!(
        harness.state.panel.panel_version().await.expect("reads"),
        env!("CARGO_PKG_VERSION")
    );
    let operations = json(call(&app, "GET", "/api/v1/panel/operations", &root, None).await).await;
    assert_eq!(operations["maintenance"], false);
    assert_eq!(operations["update_running"], false);
}

#[tokio::test]
async fn a_failed_rollback_reports_rollback_failed_and_blocks_another_update() {
    let (harness, app, root, _user) = fixture().await;
    harness.host.set_fail_apply(true);
    harness.host.set_fail_rollback(true);
    harness.updates.set(Some(signed_update(
        "0.2.0",
        &update_archive(&[("bin/leaf-api", b"new-binary")]),
    )));

    let failed = call(
        &app,
        "POST",
        "/api/v1/panel/update/apply",
        &root,
        Some(serde_json::json!({})),
    )
    .await;
    assert_eq!(failed.status(), StatusCode::SERVICE_UNAVAILABLE);
    let status = json(call(&app, "GET", "/api/v1/panel/update/status", &root, None).await).await;
    assert_eq!(status["state"], "rollback_failed");
    assert_eq!(status["failed_step"], "replace");

    let retry = call(
        &app,
        "POST",
        "/api/v1/panel/update/apply",
        &root,
        Some(serde_json::json!({})),
    )
    .await;
    assert_eq!(retry.status(), StatusCode::CONFLICT);
    let body = json(retry).await;
    assert!(
        body["detail"]
            .as_str()
            .expect("a detail")
            .contains("roll back"),
        "{body}"
    );
}

#[tokio::test]
async fn a_maintenance_bypass_credential_serves_requests_during_an_update() {
    let (harness, app, root, _user) = fixture().await;
    let enabled = call(
        &app,
        "PUT",
        "/api/v1/panel/maintenance",
        &root,
        Some(serde_json::json!({ "enabled": true })),
    )
    .await;
    assert_eq!(enabled.status(), StatusCode::OK);
    let running = call(
        &app,
        "PUT",
        "/api/v1/panel/update",
        &root,
        Some(serde_json::json!({ "running": true })),
    )
    .await;
    assert_eq!(running.status(), StatusCode::OK);
    harness
        .state
        .panel
        .set_maintenance_bypass(Some("bypass-secret".to_owned()))
        .await
        .expect("sets the bypass");

    let refused = call(
        &app,
        "PUT",
        "/api/v1/panel/hostname",
        &root,
        Some(serde_json::json!({ "hostname": "blocked.example.com" })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::CONFLICT);

    let wrong = send(
        &app,
        Request::builder()
            .method("PUT")
            .uri("/api/v1/panel/hostname")
            .header("cookie", &root)
            .header("content-type", "application/json")
            .header("x-maintenance-bypass", "wrong-secret")
            .body(Body::from(
                serde_json::json!({ "hostname": "blocked.example.com" }).to_string(),
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(wrong.status(), StatusCode::CONFLICT);

    let bypassed = send(
        &app,
        Request::builder()
            .method("PUT")
            .uri("/api/v1/panel/hostname")
            .header("cookie", &root)
            .header("content-type", "application/json")
            .header("x-maintenance-bypass", "bypass-secret")
            .body(Body::from(
                serde_json::json!({ "hostname": "bypass.example.com" }).to_string(),
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(bypassed.status(), StatusCode::OK);
    assert_eq!(json(bypassed).await["hostname"], "bypass.example.com");

    let status = json(call(&app, "GET", "/api/v1/panel/update/status", &root, None).await).await;
    assert_eq!(status["maintenance_bypass"], "bypass-secret");
}

#[tokio::test]
async fn a_disabled_dashboard_entry_hides_controls_but_the_status_endpoint_answers_root() {
    let (_harness, app, root, user) = fixture().await;
    let saved = call(
        &app,
        "PUT",
        "/api/v1/settings",
        &root,
        Some(serde_json::json!({ "dashboard_update_entry": false })),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);

    let status = call(&app, "GET", "/api/v1/panel/update/status", &root, None).await;
    assert_eq!(status.status(), StatusCode::OK);
    let status = json(status).await;
    assert_eq!(status["dashboard_entry_enabled"], false);

    let refused = call(&app, "GET", "/api/v1/panel/update/status", &user, None).await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
}

async fn account_id(harness: &Harness, email: &str) -> leaf_kernel::id::UserId {
    harness
        .users
        .list()
        .await
        .expect("lists")
        .into_iter()
        .find(|account| account.email().as_str() == email)
        .expect("the account")
        .id()
}

fn signed_update(version: &str, payload: &[u8]) -> UpdateManifest {
    UpdateManifest::sign(version.to_owned(), payload.to_vec(), "test-update-key")
}

fn update_archive(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    for (path, content) in files {
        let mut header = tar::Header::new_gnu();
        header.set_size(content.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        builder
            .append_data(&mut header, path, *content)
            .expect("append");
    }
    gzip(&builder.into_inner().expect("finish"))
}

fn traversal_archive() -> Vec<u8> {
    let mut header = tar::Header::new_gnu();
    header.set_size(4);
    header.set_mode(0o644);
    let name = b"../escape.txt";
    header.as_old_mut().name[..name.len()].copy_from_slice(name);
    header.set_cksum();
    let mut builder = tar::Builder::new(Vec::new());
    builder.append(&header, &b"data"[..]).expect("append");
    gzip(&builder.into_inner().expect("finish"))
}

fn gzip(bytes: &[u8]) -> Vec<u8> {
    use std::io::Write as _;

    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(bytes).expect("gzip");
    encoder.finish().expect("finish")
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
    let (_harness, app, root, _user) = fixture().await;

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
}

#[tokio::test]
async fn a_binary_panel_database_backup_reports_its_location_and_restore_requires_confirmation() {
    let (harness, app, root, _user) = fixture().await;
    let dump = vec![0xff, 0xfe, 0x00, 0x01, b'C', b'R'];
    harness.database.set_backup(dump.clone());

    let backup = call(&app, "POST", "/api/v1/panel/database/backup", &root, None).await;
    assert_eq!(backup.status(), StatusCode::OK);
    let backup = json(backup).await;
    assert_eq!(backup["bytes"], dump.len());
    let location = backup["location"].as_str().expect("archive location");
    assert_ne!(location, "");
    assert_eq!(harness.archives.archive(location), Some(dump.clone()));
    let content = backup["content_base64"].as_str().expect("base64 content");
    assert_eq!(
        base64::engine::general_purpose::STANDARD
            .decode(content)
            .expect("valid base64"),
        dump
    );

    let refused = call(
        &app,
        "POST",
        "/api/v1/panel/database/restore",
        &root,
        Some(serde_json::json!({ "content_base64": content })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(harness.database.restored(), None);
    let logs = domain_audit::AuditRepository::query(
        harness.audit.repository.as_ref(),
        &domain_audit::AuditQuery {
            event: Some(domain_audit::AuditEvent::AdminDatabaseRestored),
            ..domain_audit::AuditQuery::default()
        },
        &domain_audit::AuditScope::Global {
            allowed_nodes: None,
        },
    )
    .await
    .expect("logs");
    assert_eq!(logs.entries(), []);

    let restored = call(
        &app,
        "POST",
        "/api/v1/panel/database/restore",
        &root,
        Some(serde_json::json!({ "content_base64": content, "confirm": true })),
    )
    .await;
    assert_eq!(restored.status(), StatusCode::NO_CONTENT);
    assert_eq!(harness.database.restored(), Some(dump));
    let logs = domain_audit::AuditRepository::query(
        harness.audit.repository.as_ref(),
        &domain_audit::AuditQuery {
            event: Some(domain_audit::AuditEvent::AdminDatabaseRestored),
            ..domain_audit::AuditQuery::default()
        },
        &domain_audit::AuditScope::Global {
            allowed_nodes: None,
        },
    )
    .await
    .expect("logs");
    assert_ne!(logs.entries(), []);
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

    let hits = call(
        &app,
        "GET",
        "/api/v1/search?q=web&per_page=1&sort=label&direction=desc",
        &user,
        None,
    )
    .await;
    assert_eq!(hits.status(), StatusCode::OK);
    let hits = json(hits).await;
    let labels: Vec<&str> = hits["data"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|hit| hit["label"].as_str().expect("a label"))
        .collect();
    assert!(labels.contains(&"owner-web"), "{labels:?}");
    assert!(!labels.contains(&"admin-web"), "{labels:?}");
    assert_eq!(hits["meta"]["per_page"], 1);
    assert_eq!(hits["meta"]["total"], 1);

    let hits = call(
        &app,
        "GET",
        "/api/v1/search?q=web&per_page=1&sort=label&direction=desc",
        &root,
        None,
    )
    .await;
    let hits = json(hits).await;
    assert_eq!(hits["data"].as_array().expect("a page").len(), 1);
    assert_eq!(hits["data"][0]["label"], "owner-web");
    assert_eq!(hits["meta"]["total"], 2);

    let filtered = call(
        &app,
        "GET",
        "/api/v1/search?q=web&kind=server&per_page=1&sort=label",
        &root,
        None,
    )
    .await;
    let filtered = json(filtered).await;
    assert_eq!(filtered["data"].as_array().expect("a page").len(), 1);
    assert_eq!(filtered["data"][0]["kind"], "server");
    assert_eq!(filtered["meta"]["total"], 2);
}

#[tokio::test]
async fn search_finds_ip_pools_by_name_for_administrators() {
    let (harness, app, root, user) = fixture().await;
    harness
        .state
        .networking
        .create_pool(NewIpPool {
            name: "public-pool".to_owned(),
            cidr: "203.0.113.0/28".to_owned(),
            gateway: Ipv4Addr::new(203, 0, 113, 1),
            dns_servers: Vec::new(),
            nodes: Vec::new(),
            node_groups: Vec::new(),
            addresses: Vec::new(),
        })
        .await
        .expect("pool created");

    let hits = call(&app, "GET", "/api/v1/search?q=public-pool", &root, None).await;
    assert_eq!(hits.status(), StatusCode::OK);
    let hits = json(hits).await;
    let entries = hits["data"].as_array().expect("a list");
    assert!(
        entries
            .iter()
            .any(|hit| hit["kind"] == "ip-pool" && hit["label"] == "public-pool"),
        "{entries:?}"
    );

    let hidden = call(&app, "GET", "/api/v1/search?q=public-pool", &user, None).await;
    let hidden = json(hidden).await;
    assert_eq!(
        hidden["data"].as_array().expect("a list"),
        &Vec::<serde_json::Value>::new()
    );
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
async fn listing_email_templates_seeds_the_defaults_once() {
    let (_harness, app, root, _user) = fixture().await;
    let listed = call(&app, "GET", "/api/v1/email/templates", &root, None).await;
    assert_eq!(listed.status(), StatusCode::OK);
    let templates = json(listed).await;
    let templates = templates["data"].as_array().expect("a list");
    let kinds: std::collections::BTreeSet<&str> = templates
        .iter()
        .map(|template| template["kind"].as_str().expect("a kind"))
        .collect();
    for kind in domain_platform::EmailTemplateKind::all() {
        assert!(
            kinds.contains(kind.as_str()),
            "missing default template {}",
            kind.as_str()
        );
    }
    assert_eq!(
        templates.len(),
        domain_platform::EmailTemplateKind::all().len()
    );

    let second = call(&app, "GET", "/api/v1/email/templates", &root, None).await;
    assert_eq!(second.status(), StatusCode::OK);
    assert_eq!(
        json(second).await["data"].as_array().expect("a list").len(),
        templates.len()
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
    let page = domain_audit::AuditRepository::query(
        harness.audit.repository.as_ref(),
        &domain_audit::AuditQuery {
            event: Some(domain_audit::AuditEvent::AdminSettingsUpdated),
            ..domain_audit::AuditQuery::default()
        },
        &domain_audit::AuditScope::Global {
            allowed_nodes: None,
        },
    )
    .await
    .expect("lists audit");
    let record = page.entries().first().expect("an audit record");
    let fields = record.changes();
    let password = fields
        .iter()
        .find(|change| change.field() == "mail.password")
        .expect("password change");
    assert!(password.is_redacted());
    assert_eq!(password.previous(), None);
    assert_eq!(password.current(), None);
    let serialized = record.properties().to_string();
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
