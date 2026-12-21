//! Router tests for backup hosts and hosted backups: host configuration
//! visibility, node restriction, fallback selection, limits, throttles,
//! locking, rename, download, deletion, restore, and orphaned backups.

use std::collections::BTreeSet;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use domain_access::{Permission, Role, RoleRepository as _};
use domain_backups::BackupRepository as _;
use domain_servers::{
    FeatureLimits, Server, ServerKind, ServerOwner, ServerRepository as _, ServerSpec,
};
use http_core::testing::Harness;
use leaf_kernel::id::{NodeId, RoleId, ServerId, UserId};
use leaf_kernel::transfer::{TransferAction, TransferGrant};
use tower::ServiceExt;
use tower_sessions::SessionManagerLayer;

fn app(harness: &Harness) -> Router {
    Router::new()
        .merge(http_sessions::router())
        .merge(http_backups::router())
        .layer(SessionManagerLayer::new(harness.store.clone()))
        .with_state(harness.state.clone())
}

async fn send(app: &Router, request: Request<Body>) -> Response {
    app.clone()
        .oneshot(request)
        .await
        .expect("the router answers")
}

async fn run_jobs(harness: &Harness) {
    for job in harness.jobs.take() {
        match job {
            domain_servers::job::Job::Backup { backup_id } => harness
                .state
                .backups
                .run_backup(domain_backups::BackupId::from_uuid(backup_id))
                .await
                .expect("the backup job runs"),
            domain_servers::job::Job::RestoreHosted { restore_id, actor } => harness
                .state
                .backups
                .run_hosted_restore(domain_backups::RestoreId::from_uuid(restore_id), actor)
                .await
                .expect("the restore job runs"),
            _ => {}
        }
    }
}

async fn json(response: Response) -> serde_json::Value {
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("the body reads");
    serde_json::from_slice(&bytes).expect("a JSON body")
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
    cookie: &str,
    path: &str,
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

async fn set_rate_limit(
    harness: &Harness,
    action: domain_settings::RateLimitActionSetting,
    limit: u32,
) {
    let mut limits = std::collections::BTreeMap::new();
    limits.insert(
        action,
        domain_settings::RateLimitSetting::new(limit, 60).expect("valid"),
    );
    harness
        .state
        .settings
        .set_panel_settings(domain_settings::PanelSettingsUpdate {
            rate_limits: Some(limits),
            ..domain_settings::PanelSettingsUpdate::default()
        })
        .await
        .expect("settings saved");
    harness
        .state
        .apply_panel_settings(&harness.state.settings.current_panel_settings())
        .expect("applied");
}

fn spec() -> ServerSpec {
    ServerSpec::builder()
        .cores(1)
        .memory_mb(512)
        .disk_gb(10)
        .image("images:alpine/3.22")
        .build()
        .expect("a valid spec")
}

fn server(owner: UserId, node: NodeId, name: &str, limit: u32) -> Server {
    let mut server = Server::new(
        ServerId::new(),
        ServerOwner::User(owner),
        node,
        name.to_owned(),
        ServerKind::Container,
        spec(),
    )
    .expect("a valid server");
    server.set_provider_id(Some("fake-container".to_owned()));
    server.mark_running().expect("running");
    server.set_feature_limits(FeatureLimits::new(0, 0, limit));
    server
}

struct Fixture {
    harness: Harness,
    admin: String,
    owner: String,
    owner_id: UserId,
    node: NodeId,
}

async fn fixture() -> Fixture {
    let node = NodeId::new();
    let harness = Harness::new(node);
    let app = app(&harness);
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;
    let owner = harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    Fixture {
        admin: login(&app, "admin@example.com", "pw").await,
        owner: login(&app, "owner@example.com", "pw").await,
        owner_id: owner.id(),
        harness,
        node,
    }
}

async fn create_host(app: &Router, cookie: &str, nodes: &[NodeId]) -> serde_json::Value {
    let response = call(
        app,
        "POST",
        cookie,
        "/api/v1/backup-hosts",
        Some(serde_json::json!({
            "name": "offsite",
            "schema": "s3",
            "configuration": {
                "bucket": "leaf-backups",
                "secret_key": "shh"
            },
            "nodes": nodes.iter().map(ToString::to_string).collect::<Vec<_>>()
        })),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    json(response).await
}

#[tokio::test]
async fn host_configuration_is_hidden_without_update_permission_and_secret_is_omitted() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let host = create_host(&app, &fixture.admin, &[fixture.node]).await;
    let host_id = host["id"].as_str().expect("a host id");
    assert_eq!(host["configuration"]["bucket"], "leaf-backups");
    assert!(host["configuration"].get("secret_key").is_none());

    let viewer = fixture
        .harness
        .state
        .auth
        .register("viewer@example.com", "pw")
        .await
        .expect("registers");
    fixture
        .harness
        .grant(viewer.id(), Permission::BackupList)
        .await;
    fixture
        .harness
        .grant(viewer.id(), Permission::BackupView)
        .await;
    let viewer_cookie = login(&app, "viewer@example.com", "pw").await;

    let read = call(
        &app,
        "GET",
        &viewer_cookie,
        &format!("/api/v1/backup-hosts/{host_id}"),
        None,
    )
    .await;
    assert_eq!(read.status(), StatusCode::OK);
    let body = json(read).await;
    assert!(
        body.get("configuration")
            .is_none_or(serde_json::Value::is_null),
        "a caller without update permission sees no configuration"
    );

    let listed = call(&app, "GET", &viewer_cookie, "/api/v1/backup-hosts", None).await;
    assert_eq!(listed.status(), StatusCode::OK);
    let page = json(listed).await;
    assert!(
        page["data"][0]
            .get("configuration")
            .is_none_or(serde_json::Value::is_null)
    );

    let refused = call(
        &app,
        "POST",
        &viewer_cookie,
        "/api/v1/backup-hosts",
        Some(serde_json::json!({
            "name": "mine",
            "schema": "node_local",
            "configuration": {}
        })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn restricted_admin_only_associates_accessible_nodes() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let other_node = NodeId::new();
    let restricted = fixture
        .harness
        .state
        .auth
        .register("restricted@example.com", "pw")
        .await
        .expect("registers");
    let role = Role::new(
        RoleId::new(),
        "node-restricted backups",
        BTreeSet::from([Permission::BackupList, Permission::BackupCreate]),
        Some(BTreeSet::from([fixture.node])),
    )
    .expect("a valid role");
    fixture
        .harness
        .roles
        .create(&role)
        .await
        .expect("role stored");
    fixture
        .harness
        .roles
        .assign(restricted.id(), role.id())
        .await
        .expect("role assigned");
    let cookie = login(&app, "restricted@example.com", "pw").await;

    let refused = call(
        &app,
        "POST",
        &cookie,
        "/api/v1/backup-hosts",
        Some(serde_json::json!({
            "name": "outside",
            "schema": "node_local",
            "configuration": {},
            "nodes": [other_node.to_string()]
        })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let accepted = create_host(&app, &cookie, &[fixture.node]).await;
    assert_eq!(accepted["nodes"][0], fixture.node.to_string());
}

#[expect(
    clippy::too_many_lines,
    reason = "the hosted backup scenario covers create, duplicate completion, rename, lock, download, restore, and delete"
)]
#[tokio::test]
async fn hosted_backup_completes_locks_renames_downloads_restores_and_deletes() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let record = server(fixture.owner_id, fixture.node, "web", 5);
    let server_id = record.id().to_string();
    fixture
        .harness
        .servers
        .create(&record)
        .await
        .expect("stored");
    let host = create_host(&app, &fixture.admin, &[fixture.node]).await;
    let host_id = host["id"].as_str().expect("a host id");

    let created = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{server_id}/backups"),
        Some(serde_json::json!({
            "name": "nightly",
            "ignored_files": ["*.log"],
            "lock": false,
            "include_configuration": false
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let backup = json(created).await;
    let backup_id = backup["id"].as_str().expect("a backup id").to_owned();
    assert_eq!(backup["status"], "pending");
    run_jobs(&fixture.harness).await;
    let backup = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            &format!("/api/v1/backups/{backup_id}"),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(backup["status"], "successful");
    assert_eq!(backup["host_id"], host_id);
    assert_eq!(backup["name"], "nightly");
    assert_eq!(backup["checksum"], "fake-checksum");
    assert!(backup["size_bytes"].as_u64().expect("a size") >= 1024);
    assert_eq!(backup["server_name"], "web");

    let duplicate = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/backups/{backup_id}/complete"),
        Some(serde_json::json!({ "archive_path": "/x", "size_bytes": 1 })),
    )
    .await;
    assert_eq!(duplicate.status(), StatusCode::CONFLICT);

    let renamed = call(
        &app,
        "PATCH",
        &fixture.owner,
        &format!("/api/v1/backups/{backup_id}"),
        Some(serde_json::json!({ "name": "renamed", "locked": true })),
    )
    .await;
    assert_eq!(renamed.status(), StatusCode::OK);
    let renamed = json(renamed).await;
    assert_eq!(renamed["name"], "renamed");
    assert_eq!(renamed["locked"], true);

    let refused_delete = call(
        &app,
        "DELETE",
        &fixture.owner,
        &format!("/api/v1/backups/{backup_id}"),
        None,
    )
    .await;
    assert_eq!(refused_delete.status(), StatusCode::CONFLICT);

    fixture
        .harness
        .gateway
        .set_backup_archive(b"archive-bytes".to_vec());
    let mut stored = fixture
        .harness
        .backup_records
        .find_by_id(backup_id.parse().expect("a backup id"))
        .await
        .expect("lookup")
        .expect("present");
    stored.complete_success(
        stored.archive_path().expect("archive").to_owned(),
        13,
        "0c982986710a026635603031674053ca851fc0e3ea760094a34f59b84f7f6da6".to_owned(),
        "2026-12-15T10:00:00Z".parse().expect("an instant"),
    );
    fixture
        .harness
        .backup_records
        .update(&stored)
        .await
        .expect("updated");
    let link = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/backups/{backup_id}/download"),
        None,
    )
    .await;
    assert_eq!(link.status(), StatusCode::OK);
    let link = json(link).await;
    let url = link["url"].as_str().expect("a url").to_owned();
    assert!(url.starts_with("/api/v1/signed/backups/"));
    assert!(link["expires_at"].is_string());

    let downloaded = send(
        &app,
        Request::builder()
            .uri(&url)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(downloaded.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(downloaded.into_body(), 64 * 1024)
        .await
        .expect("readable");
    assert_eq!(&bytes[..], b"archive-bytes");

    let archive_path = backup["archive_path"].as_str().expect("an archive");
    let expired = TransferGrant::new(
        record.id(),
        backup_id.clone(),
        archive_path.to_owned(),
        TransferAction::Download,
        0,
    )
    .expect("valid grant")
    .mint(b"test-transfer-secret")
    .expect("minted");
    let expired_response = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/signed/backups/{expired}"))
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(expired_response.status(), StatusCode::FORBIDDEN);

    let unlocked = call(
        &app,
        "PATCH",
        &fixture.owner,
        &format!("/api/v1/backups/{backup_id}"),
        Some(serde_json::json!({ "locked": false })),
    )
    .await;
    assert_eq!(unlocked.status(), StatusCode::OK);
    assert_eq!(json(unlocked).await["locked"], false);

    let restored = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/backups/{backup_id}/restore"),
        Some(serde_json::json!({ "truncate": true })),
    )
    .await;
    assert_eq!(restored.status(), StatusCode::OK);
    run_jobs(&fixture.harness).await;
    let restored = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            &format!("/api/v1/backups/{backup_id}"),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(restored["status"], "restored");
    let stored = fixture
        .harness
        .servers
        .find_by_id(record.id())
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(stored.status(), domain_servers::ServerStatus::Running);
    assert!(
        fixture.harness.gateway.calls().iter().any(|call| call
            .contains("restore_backup_from_store")
            && call.contains("truncate=true"))
    );

    let deleted = call(
        &app,
        "DELETE",
        &fixture.owner,
        &format!("/api/v1/backups/{backup_id}"),
        None,
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn global_host_requires_random_selection_and_missing_host_is_conflict() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let record = server(fixture.owner_id, fixture.node, "web", 5);
    let server_id = record.id().to_string();
    fixture
        .harness
        .servers
        .create(&record)
        .await
        .expect("stored");

    let no_host = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{server_id}/backups"),
        Some(serde_json::json!({ "name": "nightly" })),
    )
    .await;
    assert_eq!(no_host.status(), StatusCode::CONFLICT);

    create_host(&app, &fixture.admin, &[]).await;
    let disabled = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{server_id}/backups"),
        Some(serde_json::json!({ "name": "nightly" })),
    )
    .await;
    assert_eq!(disabled.status(), StatusCode::CONFLICT);

    let saved = call(
        &app,
        "PUT",
        &fixture.admin,
        "/api/v1/backups/settings",
        Some(serde_json::json!({
            "random_host_selection": true,
            "throttle_limit": 0,
            "throttle_period_seconds": 0
        })),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);
    assert_eq!(json(saved).await["random_host_selection"], true);

    let fallback = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{server_id}/backups"),
        Some(serde_json::json!({ "name": "nightly" })),
    )
    .await;
    assert_eq!(fallback.status(), StatusCode::CREATED);
}

#[tokio::test]
async fn backup_limit_and_throttle_refuse_creates() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let _host = create_host(&app, &fixture.admin, &[fixture.node]).await;

    let limited = server(fixture.owner_id, fixture.node, "limited", 1);
    let limited_id = limited.id().to_string();
    fixture
        .harness
        .servers
        .create(&limited)
        .await
        .expect("stored");
    let first = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{limited_id}/backups"),
        Some(serde_json::json!({ "name": "one" })),
    )
    .await;
    assert_eq!(first.status(), StatusCode::CREATED);
    let second = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{limited_id}/backups"),
        Some(serde_json::json!({ "name": "two" })),
    )
    .await;
    assert_eq!(second.status(), StatusCode::CONFLICT);

    let zero = server(fixture.owner_id, fixture.node, "zero", 0);
    let zero_id = zero.id().to_string();
    fixture.harness.servers.create(&zero).await.expect("stored");
    let refused = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{zero_id}/backups"),
        Some(serde_json::json!({ "name": "none" })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::CONFLICT);

    let throttled = server(fixture.owner_id, fixture.node, "throttled", 5);
    let throttled_id = throttled.id().to_string();
    fixture
        .harness
        .servers
        .create(&throttled)
        .await
        .expect("stored");
    let saved = call(
        &app,
        "PUT",
        &fixture.admin,
        "/api/v1/backups/settings",
        Some(serde_json::json!({
            "random_host_selection": false,
            "throttle_limit": 1,
            "throttle_period_seconds": 60
        })),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);
    let first = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{throttled_id}/backups"),
        Some(serde_json::json!({ "name": "one" })),
    )
    .await;
    assert_eq!(first.status(), StatusCode::CREATED);
    let second = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{throttled_id}/backups"),
        Some(serde_json::json!({ "name": "two" })),
    )
    .await;
    assert_eq!(second.status(), StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn restore_refusals_and_orphaned_listing() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let _host = create_host(&app, &fixture.admin, &[fixture.node]).await;

    let record = server(fixture.owner_id, fixture.node, "web", 5);
    let server_id = record.id().to_string();
    fixture
        .harness
        .servers
        .create(&record)
        .await
        .expect("stored");
    let created = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{server_id}/backups"),
        Some(serde_json::json!({ "name": "nightly" })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let backup_id = json(created).await["id"].as_str().expect("id").to_owned();
    run_jobs(&fixture.harness).await;

    let mut suspended = record.clone();
    suspended.suspend().expect("suspended");
    fixture
        .harness
        .servers
        .update(&suspended)
        .await
        .expect("updated");
    let refused = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/backups/{backup_id}/restore"),
        Some(serde_json::json!({ "truncate": false })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::CONFLICT);

    let mut uninstalled = record.clone();
    uninstalled.set_installed(false, jiff::Timestamp::now());
    fixture
        .harness
        .servers
        .update(&uninstalled)
        .await
        .expect("updated");
    let refused = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/backups/{backup_id}/restore"),
        None,
    )
    .await;
    assert_eq!(refused.status(), StatusCode::CONFLICT);

    fixture
        .harness
        .servers
        .update(&record)
        .await
        .expect("updated");
    fixture
        .harness
        .state
        .backups
        .delete_for_server(record.id(), true, None)
        .await
        .expect("kept");
    fixture
        .harness
        .servers
        .delete(record.id())
        .await
        .expect("deleted");

    let orphaned = call(
        &app,
        "GET",
        &fixture.owner,
        "/api/v1/backups/orphaned",
        None,
    )
    .await;
    assert_eq!(orphaned.status(), StatusCode::OK);
    let list = json(orphaned).await;
    let entries = list["data"].as_array().expect("a list");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["server_name"], "web");
    assert_eq!(list["meta"]["total"], 1);
    assert_eq!(entries[0]["orphaned"], true);
}

#[tokio::test]
async fn backup_restore_is_rate_limited_per_server() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let record = server(fixture.owner_id, fixture.node, "web", 5);
    let server_id = record.id().to_string();
    fixture
        .harness
        .servers
        .create(&record)
        .await
        .expect("stored");
    let _host = create_host(&app, &fixture.admin, &[fixture.node]).await;
    let created = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{server_id}/backups"),
        Some(serde_json::json!({ "name": "nightly" })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let backup_id = json(created).await["id"].as_str().expect("id").to_owned();
    run_jobs(&fixture.harness).await;
    set_rate_limit(
        &fixture.harness,
        domain_settings::RateLimitActionSetting::BackupRestore,
        1,
    )
    .await;

    let path = format!("/api/v1/backups/{backup_id}/restore");
    let body = Some(serde_json::json!({ "truncate": false }));
    let first = call(&app, "POST", &fixture.owner, &path, body.clone()).await;
    assert_eq!(first.status(), StatusCode::OK);
    let limited = call(&app, "POST", &fixture.owner, &path, body.clone()).await;
    assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS);
    let problem = json(limited).await;
    assert!(
        problem["detail"]
            .as_str()
            .expect("a detail")
            .contains("retry in"),
        "{problem}"
    );

    run_jobs(&fixture.harness).await;
    fixture.harness.fixed_clock.advance(61);
    let again = call(&app, "POST", &fixture.owner, &path, body).await;
    assert_eq!(again.status(), StatusCode::OK);
}

#[tokio::test]
async fn server_restore_from_url_and_s3_are_rate_limited() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let host = create_host(&app, &fixture.admin, &[fixture.node]).await;
    let host_id = host["id"].as_str().expect("a host id");
    let record = server(fixture.owner_id, fixture.node, "web", 5);
    let server_id = record.id().to_string();
    fixture
        .harness
        .servers
        .create(&record)
        .await
        .expect("stored");
    set_rate_limit(
        &fixture.harness,
        domain_settings::RateLimitActionSetting::BackupRestore,
        1,
    )
    .await;

    let url = Some(serde_json::json!({
        "url": "https://93.184.216.34/a.tar.gz",
        "truncate": false
    }));
    let url_path = format!("/api/v1/servers/{server_id}/backups/restore-url");
    let first = call(&app, "POST", &fixture.admin, &url_path, url.clone()).await;
    assert_eq!(first.status(), StatusCode::OK);
    run_jobs(&fixture.harness).await;
    let limited = call(&app, "POST", &fixture.admin, &url_path, url).await;
    assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS);
    let problem = json(limited).await;
    assert!(
        problem["detail"]
            .as_str()
            .expect("a detail")
            .contains("retry in"),
        "{problem}"
    );

    fixture.harness.fixed_clock.advance(61);
    let key = Some(serde_json::json!({
        "host_id": host_id,
        "key": "keys/nightly.tar.gz",
        "truncate": false
    }));
    let s3_path = format!("/api/v1/servers/{server_id}/backups/restore-s3");
    let allowed = call(&app, "POST", &fixture.admin, &s3_path, key.clone()).await;
    assert_eq!(allowed.status(), StatusCode::OK);
    let limited_s3 = call(&app, "POST", &fixture.admin, &s3_path, key).await;
    assert_eq!(limited_s3.status(), StatusCode::TOO_MANY_REQUESTS);
}

#[expect(
    clippy::too_many_lines,
    reason = "the test covers export, import, restore status, and create-from-backup in one flow"
)]
#[tokio::test]
async fn configuration_export_import_create_from_backup_and_restore_status() {
    use domain_nodes::{Node, NodeRepository as _, NodeStatus};

    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let mut node = Node::new(
        fixture.node,
        "node-a".to_owned(),
        "10.0.0.5".to_owned(),
        7171,
        "rack-a".to_owned(),
        NodeStatus::Online,
    )
    .expect("a valid node");
    node.set_capacity_details(8, 8192, 100, 0, 0, 0)
        .expect("valid capacity");
    fixture
        .harness
        .nodes
        .create(&node)
        .await
        .expect("node stored");

    for port in [65500_u16, 65501] {
        let allocation = domain_servers::Allocation::new(
            leaf_kernel::id::AllocationId::new(),
            fixture.node,
            "10.0.0.5".parse().expect("an address"),
            port,
        );
        fixture
            .harness
            .servers
            .create_allocation(&allocation)
            .await
            .expect("allocation stored");
    }

    let egg = leaf_kernel::id::EggId::new();
    let mut record = server(fixture.owner_id, fixture.node, "web", 5);
    record.set_egg_id(Some(egg));
    record.set_startup(Some("java -jar server.jar".to_owned()));
    record.set_egg_variables(std::collections::BTreeMap::from([(
        "MEMORY".to_owned(),
        "1G".to_owned(),
    )]));
    let server_id = record.id().to_string();
    fixture
        .harness
        .servers
        .create(&record)
        .await
        .expect("stored");

    let refused = call(
        &app,
        "GET",
        &fixture.owner,
        &format!("/api/v1/servers/{server_id}/configuration"),
        None,
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let exported = call(
        &app,
        "GET",
        &fixture.admin,
        &format!("/api/v1/servers/{server_id}/configuration"),
        None,
    )
    .await;
    assert_eq!(exported.status(), StatusCode::OK);
    let configuration = json(exported).await;
    assert_eq!(configuration["kind"], "container");
    assert_eq!(configuration["cores"], 1);
    assert_eq!(configuration["startup"], "java -jar server.jar");
    assert_eq!(configuration["egg_id"], egg.to_string());
    assert_eq!(configuration["egg_variables"]["MEMORY"], "1G");

    let created = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/servers/from-configuration",
        Some(serde_json::json!({
            "node_id": fixture.node.to_string(),
            "name": "imported",
            "configuration": configuration,
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::ACCEPTED);
    let created = json(created).await;
    assert_eq!(created["name"], "imported");
    assert_eq!(created["kind"], "container");
    assert_eq!(created["cores"], 1);
    assert_eq!(created["startup"], "java -jar server.jar");
    assert_eq!(created["status"], "provisioning");

    let _host = create_host(&app, &fixture.admin, &[fixture.node]).await;
    let backup = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{server_id}/backups"),
        Some(serde_json::json!({
            "name": "nightly",
            "include_configuration": true,
        })),
    )
    .await;
    assert_eq!(backup.status(), StatusCode::CREATED);
    let backup_id = json(backup).await["id"]
        .as_str()
        .expect("a backup id")
        .to_owned();
    run_jobs(&fixture.harness).await;

    let restored = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/backups/{backup_id}/restore"),
        Some(serde_json::json!({ "truncate": true })),
    )
    .await;
    assert_eq!(restored.status(), StatusCode::OK);
    run_jobs(&fixture.harness).await;
    let restore_list = call(
        &app,
        "GET",
        &fixture.owner,
        &format!("/api/v1/servers/{server_id}/restores"),
        None,
    )
    .await;
    assert_eq!(restore_list.status(), StatusCode::OK);
    let listed = json(restore_list).await;
    let entries = listed["data"].as_array().expect("a list");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["status"], "completed");
    assert!(entries[0]["error"].is_null());
    let restore_id = entries[0]["id"].as_str().expect("a restore id");
    let one = call(
        &app,
        "GET",
        &fixture.owner,
        &format!("/api/v1/restores/{restore_id}"),
        None,
    )
    .await;
    assert_eq!(one.status(), StatusCode::OK);
    assert_eq!(json(one).await["status"], "completed");

    let from_backup = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/backups/{backup_id}/create-server"),
        Some(serde_json::json!({
            "node_id": fixture.node.to_string(),
            "name": "from-backup",
        })),
    )
    .await;
    assert_eq!(from_backup.status(), StatusCode::ACCEPTED);
    let from_backup = json(from_backup).await;
    assert_eq!(from_backup["name"], "from-backup");
    assert_eq!(from_backup["startup"], "java -jar server.jar");
    let new_server_id = from_backup["id"].as_str().expect("a server id");
    let pending = call(
        &app,
        "GET",
        &fixture.admin,
        &format!("/api/v1/servers/{new_server_id}/restores"),
        None,
    )
    .await;
    assert_eq!(pending.status(), StatusCode::OK);
    let pending = json(pending).await;
    let entries = pending["data"].as_array().expect("a list");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["status"], "pending");
    assert_eq!(entries[0]["backup_id"], backup_id);
}

#[tokio::test]
async fn extension_backup_adapter_appears_in_schemas_and_is_selectable() {
    let fixture = fixture().await;
    fixture
        .harness
        .state
        .extensions
        .register(
            "backup-plus",
            domain_extensions::ResolvedExtensionPoints {
                backup_adapters: vec![domain_extensions::BackupAdapterDefinition {
                    name: "backblaze-b2".into(),
                    label: "Backblaze B2".into(),
                }],
                ..domain_extensions::ResolvedExtensionPoints::default()
            },
        )
        .expect("register adapter");
    let app = app(&fixture.harness);

    let response = call(
        &app,
        "GET",
        &fixture.admin,
        "/api/v1/backup-hosts/schemas",
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let schemas = json(response).await;
    let schemas = schemas["data"].as_array().expect("a list");
    assert!(
        schemas
            .iter()
            .any(|schema| schema["name"] == "backblaze-b2" && schema["builtin"] == false)
    );
    assert!(
        schemas
            .iter()
            .any(|schema| schema["name"] == "s3" && schema["builtin"] == true)
    );

    let created = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/backup-hosts",
        Some(serde_json::json!({
            "name": "b2",
            "schema": "backblaze-b2",
            "configuration": {"bucket": "leaf-backups"}
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let created = json(created).await;
    assert_eq!(created["schema"], "backblaze-b2");

    let refused = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/backup-hosts",
        Some(serde_json::json!({
            "name": "unknown",
            "schema": "unregistered",
            "configuration": {}
        })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
}
#[expect(
    clippy::too_many_lines,
    reason = "the test covers settings validation, URL restores, S3 restores, and permission refusals"
)]
#[tokio::test]
async fn restore_from_url_and_s3_key_endpoints_and_prune_settings() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let host = create_host(&app, &fixture.admin, &[fixture.node]).await;
    let host_id = host["id"].as_str().expect("a host id");
    let record = server(fixture.owner_id, fixture.node, "web", 5);
    let server_id = record.id().to_string();
    fixture
        .harness
        .servers
        .create(&record)
        .await
        .expect("stored");

    let saved = call(
        &app,
        "PUT",
        &fixture.admin,
        "/api/v1/backups/settings",
        Some(serde_json::json!({
            "random_host_selection": false,
            "throttle_limit": 0,
            "throttle_period_seconds": 0,
            "prune_age_seconds": 120
        })),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);
    assert_eq!(json(saved).await["prune_age_seconds"], 120);
    let refused_age = call(
        &app,
        "PUT",
        &fixture.admin,
        "/api/v1/backups/settings",
        Some(serde_json::json!({
            "random_host_selection": false,
            "throttle_limit": 0,
            "throttle_period_seconds": 0,
            "prune_age_seconds": 0
        })),
    )
    .await;
    assert_eq!(refused_age.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let public = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/servers/{server_id}/backups/restore-url"),
        Some(serde_json::json!({
            "url": "https://93.184.216.34/a.tar.gz",
            "truncate": true
        })),
    )
    .await;
    assert_eq!(public.status(), StatusCode::OK);
    let public = json(public).await;
    assert_eq!(
        public["status"], "running",
        "the handler returns before the worker restores"
    );
    assert_eq!(public["source_url"], "https://93.184.216.34/a.tar.gz");
    let public_id = public["id"].as_str().expect("a restore id").to_owned();
    run_jobs(&fixture.harness).await;
    let completed = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            &format!("/api/v1/restores/{public_id}"),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(completed["status"], "completed");

    let private = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/servers/{server_id}/backups/restore-url"),
        Some(serde_json::json!({
            "url": "http://127.0.0.1/a.tar.gz",
            "truncate": false
        })),
    )
    .await;
    assert_eq!(private.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let refused = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/servers/{server_id}/backups/restore-url"),
        Some(serde_json::json!({
            "url": "https://93.184.216.34/a.tar.gz",
            "truncate": false
        })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let key = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/servers/{server_id}/backups/restore-s3"),
        Some(serde_json::json!({
            "host_id": host_id,
            "key": "keys/nightly.tar.gz",
            "truncate": true
        })),
    )
    .await;
    assert_eq!(key.status(), StatusCode::OK);
    let key = json(key).await;
    assert_eq!(key["status"], "running");
    assert_eq!(key["host_id"], host_id);
    assert_eq!(key["archive"], "keys/nightly.tar.gz");
    let key_id = key["id"].as_str().expect("a restore id").to_owned();
    run_jobs(&fixture.harness).await;
    let completed = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            &format!("/api/v1/restores/{key_id}"),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(completed["status"], "completed");
}

#[tokio::test]
async fn a_hosted_backup_with_an_api_key_records_the_access_token() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let record = server(fixture.owner_id, fixture.node, "web", 5);
    let server_id = record.id().to_string();
    fixture
        .harness
        .servers
        .create(&record)
        .await
        .expect("stored");
    let _host = create_host(&app, &fixture.admin, &[fixture.node]).await;
    let (key_id, secret) = fixture.harness.issue_api_key(fixture.owner_id, &[]).await;

    let created = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{server_id}/backups"))
            .header("authorization", format!("Bearer {secret}"))
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"name":"nightly","ignored_files":[],"lock":false,"include_configuration":false}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);

    let recorded = fixture
        .harness
        .activity_access_token("server:backup.create")
        .await;
    assert_eq!(recorded, Some(key_id));
}

#[tokio::test]
async fn panel_backup_throttle_returns_429_on_hosted_backup() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let record = server(fixture.owner_id, fixture.node, "web", 5);
    let server_id = record.id().to_string();
    fixture
        .harness
        .servers
        .create(&record)
        .await
        .expect("stored");
    let _host = create_host(&app, &fixture.admin, &[fixture.node]).await;
    fixture
        .harness
        .state
        .settings
        .set_panel_settings(domain_settings::PanelSettingsUpdate {
            backup_throttle_limit: Some(1),
            backup_throttle_period_minutes: Some(60),
            ..domain_settings::PanelSettingsUpdate::default()
        })
        .await
        .expect("settings saved");

    let path = format!("/api/v1/servers/{server_id}/backups");
    let create = || {
        call(
            &app,
            "POST",
            &fixture.owner,
            &path,
            Some(serde_json::json!({
                "name": "nightly",
                "ignored_files": [],
                "lock": false,
                "include_configuration": false
            })),
        )
    };
    let first = create().await;
    assert_eq!(first.status(), StatusCode::CREATED);
    let second = create().await;
    assert_eq!(second.status(), StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn the_backup_host_list_filters_sorts_and_paginates() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    for body in [
        serde_json::json!({
            "name": "zeta-host",
            "schema": "s3",
            "configuration": {
                "bucket": "leaf-backups",
                "secret_key": "shh"
            },
            "nodes": []
        }),
        serde_json::json!({
            "name": "alpha-host",
            "schema": "node_local",
            "configuration": {},
            "nodes": []
        }),
    ] {
        let created = call(
            &app,
            "POST",
            &fixture.admin,
            "/api/v1/backup-hosts",
            Some(body),
        )
        .await;
        assert_eq!(created.status(), StatusCode::CREATED);
    }
    let names = |page: &serde_json::Value| -> Vec<String> {
        page["data"]
            .as_array()
            .expect("a list")
            .iter()
            .map(|host| host["name"].as_str().expect("a name").to_owned())
            .collect()
    };

    let filtered = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            "/api/v1/backup-hosts?name=ALP",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(names(&filtered), ["alpha-host"]);
    assert_eq!(filtered["meta"]["total"], 1);

    let by_schema = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            "/api/v1/backup-hosts?schema=node_local",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(names(&by_schema), ["alpha-host"]);

    let sorted = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            "/api/v1/backup-hosts?sort=name",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(names(&sorted), ["alpha-host", "zeta-host"]);

    let descending = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            "/api/v1/backup-hosts?sort=schema&direction=desc&per_page=1&page=1",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(names(&descending), ["zeta-host"]);
    assert_eq!(descending["meta"]["total"], 2);

    let unknown = call(
        &app,
        "GET",
        &fixture.admin,
        "/api/v1/backup-hosts?sort=configuration",
        None,
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::UNPROCESSABLE_ENTITY);
}
