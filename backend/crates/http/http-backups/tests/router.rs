//! Router tests for backups: destinations, plans, records, restore, history,
//! and panel database backups.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use domain_backups::{BackupId, BackupPlanId, BackupServerId};
use domain_nodes::NodeRepository as _;
use domain_servers::{
    FeatureLimits, Server, ServerKind, ServerOwner, ServerRepository, ServerSpec,
};
use http_core::testing::Harness;
use leaf_kernel::id::{NodeId, ServerId, UserId};
use tower::ServiceExt;
use tower_sessions::SessionManagerLayer;

fn app(harness: &Harness) -> Router {
    Router::new()
        .merge(http_sessions::router())
        .merge(http_backups::router(&harness.state))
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

fn server(owner: UserId, node: NodeId, name: &str) -> Server {
    let mut server = Server::new(
        ServerId::new(),
        ServerOwner::User(owner),
        node,
        name.to_owned(),
        ServerKind::Container,
        ServerSpec::builder()
            .cores(1)
            .memory_mb(512)
            .disk_gb(10)
            .image("images:alpine/3.22")
            .build()
            .expect("a valid spec"),
    )
    .expect("a valid server");
    server.set_provider_id(Some("fake-container".to_owned()));
    server.set_feature_limits(FeatureLimits::new(0, 0, 5));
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

async fn create_destination(app: &Router, cookie: &str) -> serde_json::Value {
    let response = call(
        app,
        "POST",
        cookie,
        "/api/v1/backups/servers",
        Some(serde_json::json!({
            "name": "offsite",
            "kind": "s3",
            "bucket": "leaf-backups",
            "directory": "prod",
            "endpoint": "127.0.0.1:9000",
            "credentials": "enc:v1:secret",
            "nodes": []
        })),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    json(response).await
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the destination scenario covers creation, listing, connectivity, validation, and deletion"
)]
async fn destinations_hide_credentials_and_test_connectivity() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a local listener");
    let address = listener.local_addr().expect("an address");

    let destination = json(
        call(
            &app,
            "POST",
            &fixture.admin,
            "/api/v1/backups/servers",
            Some(serde_json::json!({
                "name": "offsite",
                "kind": "s3",
                "bucket": "leaf-backups",
                "directory": "prod",
                "endpoint": address.to_string(),
                "credentials": "enc:v1:secret",
                "nodes": []
            })),
        )
        .await,
    )
    .await;
    assert_eq!(destination["kind"], "s3");
    assert_eq!(destination["has_credentials"], true);
    assert!(destination.get("credentials").is_none());
    let id = destination["id"].as_str().expect("an id");

    let listed =
        json(call(&app, "GET", &fixture.admin, "/api/v1/backups/servers", None).await).await;
    let entries = listed["data"].as_array().expect("a page");
    assert_eq!(entries.len(), 1);
    assert!(entries[0].get("credentials").is_none());

    let reachable = json(
        call(
            &app,
            "POST",
            &fixture.admin,
            &format!("/api/v1/backups/servers/{id}/test"),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(reachable["reachable"], true);

    let without_credentials = json(
        call(
            &app,
            "POST",
            &fixture.admin,
            "/api/v1/backups/servers",
            Some(serde_json::json!({
                "name": "no-creds",
                "kind": "s3",
                "bucket": "leaf-backups",
                "directory": "prod"
            })),
        )
        .await,
    )
    .await;
    let no_creds_id = without_credentials["id"].as_str().expect("an id");
    let failed = json(
        call(
            &app,
            "POST",
            &fixture.admin,
            &format!("/api/v1/backups/servers/{no_creds_id}/test"),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(failed["reachable"], false);
    assert!(failed["reason"].is_string());

    let missing_bucket = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/backups/servers",
        Some(serde_json::json!({
            "name": "broken",
            "kind": "s3",
            "bucket": " ",
            "directory": "prod"
        })),
    )
    .await;
    assert_eq!(missing_bucket.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let bad_kind = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/backups/servers",
        Some(serde_json::json!({
            "name": "broken",
            "kind": "carrier-pigeon",
            "directory": "prod"
        })),
    )
    .await;
    assert_eq!(bad_kind.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let refused = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/backups/servers",
        Some(serde_json::json!({
            "name": "mine",
            "kind": "local",
            "directory": "/backups"
        })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let deleted = call(
        &app,
        "DELETE",
        &fixture.admin,
        &format!("/api/v1/backups/servers/{id}"),
        None,
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);

    let unknown = call(
        &app,
        "DELETE",
        &fixture.admin,
        &format!("/api/v1/backups/servers/{}", BackupServerId::new()),
        None,
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn destination_credentials_are_encrypted_at_rest_and_omitted_from_reads() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let created = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/backups/servers",
        Some(serde_json::json!({
            "name": "offsite",
            "kind": "s3",
            "bucket": "leaf-backups",
            "directory": "prod",
            "credentials": "s3-secret",
            "nodes": []
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let view = json(created).await;
    assert_eq!(view["has_credentials"], true);
    assert!(view.get("credentials").is_none());

    let stored = fixture
        .harness
        .state
        .backups
        .list_destinations()
        .await
        .expect("destinations");
    assert_eq!(stored.len(), 1);
    let ciphertext = stored[0]
        .credentials_ciphertext()
        .expect("stored credentials");
    assert_ne!(ciphertext, "s3-secret");
    assert_eq!(
        fixture
            .harness
            .state
            .cipher
            .decrypt(ciphertext)
            .expect("decrypts"),
        "s3-secret"
    );

    let listed =
        json(call(&app, "GET", &fixture.admin, "/api/v1/backups/servers", None).await).await;
    let entries = listed["data"].as_array().expect("a page");
    assert_eq!(entries.len(), 1);
    assert!(entries[0].get("credentials").is_none());
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the plan scenario covers creation, validation, listing, and deletion"
)]
async fn plans_require_a_scheme_target_and_a_five_part_cron() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let destination = create_destination(&app, &fixture.admin).await;
    let destination_id = destination["id"].as_str().expect("an id");

    let created = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/backups/plans",
        Some(serde_json::json!({
            "name": "nightly",
            "backup_type": "full",
            "scheme": "custom_cron",
            "frequency_cron": "0 2 * * *",
            "run_time": "02:00",
            "rotation": 7,
            "chain_rotation": 2,
            "incremental_rotation": 4,
            "compression": true,
            "process_priority": "high",
            "io_priority": "low",
            "io_speed_limit": 512,
            "target": destination_id
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let plan = json(created).await;
    assert_eq!(plan["backup_type"], "full");
    assert_eq!(plan["scheme"], "custom_cron");
    assert_eq!(plan["rotation"], 7);
    assert_eq!(plan["chain_rotation"], 2);
    assert_eq!(plan["incremental_rotation"], 4);
    assert_eq!(plan["process_priority"], "high");
    assert_eq!(plan["io_priority"], "low");
    assert_eq!(plan["io_speed_limit"], 512);
    assert_eq!(plan["target"], destination_id);
    let plan_id = plan["id"].as_str().expect("an id");

    let missing_scheme = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/backups/plans",
        Some(serde_json::json!({
            "name": "broken",
            "backup_type": "full",
            "frequency_cron": "0 2 * * *",
            "run_time": "02:00",
            "rotation": 7,
            "target": destination_id
        })),
    )
    .await;
    assert_eq!(missing_scheme.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let invalid_scheme = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/backups/plans",
        Some(serde_json::json!({
            "name": "broken",
            "backup_type": "full",
            "scheme": "never",
            "frequency_cron": "0 2 * * *",
            "run_time": "02:00",
            "rotation": 7,
            "target": destination_id
        })),
    )
    .await;
    assert_eq!(invalid_scheme.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let invalid_cron = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/backups/plans",
        Some(serde_json::json!({
            "name": "broken",
            "backup_type": "full",
            "scheme": "always_full",
            "frequency_cron": "0 25 * * *",
            "run_time": "02:00",
            "rotation": 7,
            "target": destination_id
        })),
    )
    .await;
    assert_eq!(invalid_cron.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let short_cron = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/backups/plans",
        Some(serde_json::json!({
            "name": "broken",
            "backup_type": "full",
            "scheme": "always_full",
            "frequency_cron": "daily",
            "run_time": "02:00",
            "rotation": 7,
            "target": destination_id
        })),
    )
    .await;
    assert_eq!(short_cron.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let zero_rotation = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/backups/plans",
        Some(serde_json::json!({
            "name": "broken",
            "backup_type": "full",
            "scheme": "always_full",
            "frequency_cron": "0 2 * * *",
            "run_time": "02:00",
            "rotation": 0,
            "target": destination_id
        })),
    )
    .await;
    assert_eq!(zero_rotation.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let bad_type = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/backups/plans",
        Some(serde_json::json!({
            "name": "broken",
            "backup_type": "snapshot",
            "scheme": "always_full",
            "frequency_cron": "0 2 * * *",
            "run_time": "02:00",
            "rotation": 7,
            "target": destination_id
        })),
    )
    .await;
    assert_eq!(bad_type.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let unknown_destination = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/backups/plans",
        Some(serde_json::json!({
            "name": "broken",
            "backup_type": "full",
            "scheme": "always_full",
            "frequency_cron": "0 2 * * *",
            "run_time": "02:00",
            "rotation": 7,
            "target": BackupServerId::new().to_string()
        })),
    )
    .await;
    assert_eq!(unknown_destination.status(), StatusCode::NOT_FOUND);

    let refused = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/backups/plans",
        Some(serde_json::json!({
            "name": "mine",
            "backup_type": "full",
            "scheme": "always_full",
            "frequency_cron": "0 2 * * *",
            "run_time": "02:00",
            "rotation": 7,
            "target": destination_id
        })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let listed = json(call(&app, "GET", &fixture.admin, "/api/v1/backups/plans", None).await).await;
    assert_eq!(listed["data"].as_array().expect("a page").len(), 1);

    let deleted = call(
        &app,
        "DELETE",
        &fixture.admin,
        &format!("/api/v1/backups/plans/{plan_id}"),
        None,
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);

    let unknown = call(
        &app,
        "DELETE",
        &fixture.admin,
        &format!("/api/v1/backups/plans/{}", BackupPlanId::new()),
        None,
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the backup scenario covers creation, completion, restore, failure, and history"
)]
async fn a_manual_backup_completes_rotates_and_restores_only_after_success() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let destination = create_destination(&app, &fixture.admin).await;
    let destination_id = destination["id"].as_str().expect("an id");

    let mut record = server(fixture.owner_id, fixture.node, "web");
    record.mark_running().expect("a running server");
    fixture
        .harness
        .servers
        .create(&record)
        .await
        .expect("stored");
    let server_id = record.id().to_string();

    let created = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/backups",
        Some(serde_json::json!({
            "server_id": server_id,
            "destination_id": destination_id,
            "backup_type": "full"
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let backup = json(created).await;
    assert_eq!(backup["status"], "pending");
    let backup_id = backup["id"].as_str().expect("an id");
    assert!(
        fixture
            .harness
            .jobs
            .enqueued()
            .iter()
            .any(|job| matches!(job, domain_servers::job::Job::Backup { .. })),
        "the manual backup is queued for the worker"
    );

    let early_restore = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/backups/{backup_id}/restore"),
        None,
    )
    .await;
    assert_eq!(early_restore.status(), StatusCode::CONFLICT);

    let backup_job = fixture
        .harness
        .jobs
        .take()
        .into_iter()
        .find_map(|job| match job {
            domain_servers::job::Job::Backup { backup_id } => {
                Some(domain_backups::BackupId::from_uuid(backup_id))
            }
            _ => None,
        })
        .expect("a backup job was queued");
    fixture
        .harness
        .state
        .backups
        .run_backup(backup_job)
        .await
        .expect("the backup job runs");
    let completed = call(
        &app,
        "GET",
        &fixture.admin,
        &format!("/api/v1/backups/{backup_id}"),
        None,
    )
    .await;
    assert_eq!(completed.status(), StatusCode::OK);
    let completed = json(completed).await;
    assert_eq!(completed["status"], "successful");
    assert_eq!(completed["size_bytes"], 1024);
    assert_eq!(completed["checksum"], "fake-checksum");
    assert!(
        fixture
            .harness
            .gateway
            .calls()
            .iter()
            .any(|call| call.starts_with("create_backup fake-container") && call.contains("s3")),
        "the node received the backup request: {:?}",
        fixture.harness.gateway.calls()
    );

    let history = json(
        call(
            &app,
            "GET",
            &fixture.owner,
            &format!("/api/v1/servers/{server_id}/backups?status=successful&per_page=1&sort=created_at&direction=desc"),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(history["data"].as_array().expect("a list").len(), 1);
    assert_eq!(history["meta"]["total"], 1);

    let master =
        json(call(&app, "GET", &fixture.admin, "/api/v1/backups/history", None).await).await;
    let entries = master["data"].as_array().expect("a page");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["server_name"], "web");

    let refused_history = call(&app, "GET", &fixture.owner, "/api/v1/backups/history", None).await;
    assert_eq!(refused_history.status(), StatusCode::FORBIDDEN);

    let restored = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/backups/{backup_id}/restore"),
        None,
    )
    .await;
    assert_eq!(restored.status(), StatusCode::OK);
    assert_eq!(
        json(restored).await["status"],
        "successful",
        "the backup is marked restored when the worker completes"
    );
    assert!(
        fixture
            .harness
            .jobs
            .enqueued()
            .iter()
            .any(|job| matches!(job, domain_servers::job::Job::Restore { .. })),
        "the restore job is queued"
    );

    let second = json(
        call(
            &app,
            "POST",
            &fixture.owner,
            "/api/v1/backups",
            Some(serde_json::json!({
                "server_id": server_id,
                "destination_id": destination_id,
                "backup_type": "incremental"
            })),
        )
        .await,
    )
    .await;
    let second_id = second["id"].as_str().expect("an id");

    let failed = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/backups/{second_id}/fail"),
        Some(serde_json::json!({ "reason": "disk full" })),
    )
    .await;
    assert_eq!(failed.status(), StatusCode::OK);
    assert_eq!(json(failed).await["status"], "failed: disk full");

    let refused_complete = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/backups/{second_id}/complete"),
        Some(serde_json::json!({
            "archive_path": "/backups/web2.tar.zst",
            "size_bytes": 10
        })),
    )
    .await;
    assert_eq!(refused_complete.status(), StatusCode::FORBIDDEN);

    let unknown = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/backups/{}/fail", BackupId::new()),
        Some(serde_json::json!({ "reason": "nope" })),
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_destination_restricted_to_other_nodes_refuses_the_backup() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let destination = json(
        call(
            &app,
            "POST",
            &fixture.admin,
            "/api/v1/backups/servers",
            Some(serde_json::json!({
                "name": "other-node",
                "kind": "local",
                "directory": "/backups",
                "nodes": [NodeId::new().to_string()]
            })),
        )
        .await,
    )
    .await;
    let destination_id = destination["id"].as_str().expect("an id");

    let record = server(fixture.owner_id, fixture.node, "web");
    fixture
        .harness
        .servers
        .create(&record)
        .await
        .expect("stored");

    let refused = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/backups",
        Some(serde_json::json!({
            "server_id": record.id().to_string(),
            "destination_id": destination_id,
            "backup_type": "full"
        })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::CONFLICT);

    let invisible = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/backups",
        Some(serde_json::json!({
            "server_id": ServerId::new().to_string(),
            "destination_id": destination_id,
            "backup_type": "full"
        })),
    )
    .await;
    assert_eq!(invisible.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn panel_backups_are_recorded_and_reject_blank_locations() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let created = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/backups/panel",
        Some(serde_json::json!({
            "location": "/backups/panel.sql.zst",
            "size_bytes": 2048
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    assert_eq!(json(created).await["size_bytes"], 2048);

    let blank = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/backups/panel",
        Some(serde_json::json!({
            "location": " ",
            "size_bytes": 2048
        })),
    )
    .await;
    assert_eq!(blank.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let listed = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            "/api/v1/backups/panel?location=panel&per_page=1&sort=size_bytes&direction=desc",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(listed["data"].as_array().expect("a list").len(), 1);
    assert_eq!(listed["meta"]["total"], 1);

    let refused = call(&app, "GET", &fixture.owner, "/api/v1/backups/panel", None).await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_list_permission_reads_destinations_but_cannot_create_them() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let viewer = fixture
        .harness
        .state
        .auth
        .register("viewer@example.com", "pw")
        .await
        .expect("registers");
    fixture
        .harness
        .grant(viewer.id(), domain_access::Permission::BackupList)
        .await;
    let cookie = login(&app, "viewer@example.com", "pw").await;

    let listed = call(&app, "GET", &cookie, "/api/v1/backups/servers", None).await;
    assert_eq!(listed.status(), StatusCode::OK);

    let refused = call(
        &app,
        "POST",
        &cookie,
        "/api/v1/backups/servers",
        Some(serde_json::json!({
            "name": "mine",
            "kind": "local",
            "directory": "/backups"
        })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn backup_throttle_refuses_creations_beyond_the_limit_in_the_period() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let destination = create_destination(&app, &fixture.admin).await;
    let destination_id = destination["id"].as_str().expect("an id");
    let mut record = server(fixture.owner_id, fixture.node, "web");
    record.mark_running().expect("a running server");
    fixture
        .harness
        .servers
        .create(&record)
        .await
        .expect("stored");
    let server_id = record.id().to_string();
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

    let create = || {
        call(
            &app,
            "POST",
            &fixture.owner,
            "/api/v1/backups",
            Some(serde_json::json!({
                "server_id": server_id,
                "destination_id": destination_id,
                "backup_type": "full"
            })),
        )
    };
    let first = create().await;
    assert_eq!(first.status(), StatusCode::CREATED);
    let second = create().await;
    assert_eq!(second.status(), StatusCode::TOO_MANY_REQUESTS);

    fixture.harness.fixed_clock.advance(61 * 60);
    let third = create().await;
    assert_eq!(third.status(), StatusCode::CREATED);
}

#[expect(
    clippy::too_many_lines,
    reason = "the scenario covers two nodes, foreign and valid credentials, completion, and failure"
)]
#[tokio::test]
async fn a_node_credential_reports_backup_completion_and_failure() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let node = domain_nodes::Node::new(
        fixture.node,
        "node-a".to_owned(),
        "10.0.0.5".to_owned(),
        7171,
        "rack-a".to_owned(),
        domain_nodes::NodeStatus::Online,
    )
    .expect("a valid node");
    fixture.harness.nodes.create(&node).await.expect("stored");
    let credential = fixture
        .harness
        .state
        .nodes
        .rotate_credential(fixture.node)
        .await
        .expect("a credential");
    let other_node = domain_nodes::Node::new(
        NodeId::new(),
        "node-b".to_owned(),
        "10.0.0.6".to_owned(),
        7171,
        "rack-b".to_owned(),
        domain_nodes::NodeStatus::Online,
    )
    .expect("a valid node");
    fixture
        .harness
        .nodes
        .create(&other_node)
        .await
        .expect("stored");
    let other_credential = fixture
        .harness
        .state
        .nodes
        .rotate_credential(other_node.id())
        .await
        .expect("a credential");
    let record = server(fixture.owner_id, fixture.node, "web");
    let server_id = record.id().to_string();
    fixture
        .harness
        .servers
        .create(&record)
        .await
        .expect("stored");
    let destination = create_destination(&app, &fixture.admin).await;
    let destination_id = destination["id"].as_str().expect("an id");

    let create = || {
        call(
            &app,
            "POST",
            &fixture.owner,
            "/api/v1/backups",
            Some(serde_json::json!({
                "server_id": server_id,
                "destination_id": destination_id,
                "backup_type": "full"
            })),
        )
    };
    let first = create().await;
    assert_eq!(first.status(), StatusCode::CREATED);
    let first_id = json(first).await["id"].as_str().expect("an id").to_owned();

    let token_only = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/backups/{first_id}/complete"))
            .header("authorization", format!("Bearer {}", credential.token))
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"archive_path":"/backups/web.tar.gz","size_bytes":10}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(token_only.status(), StatusCode::FORBIDDEN);

    let (request, session, request_id) = fixture
        .harness
        .sealed_node_request(
            "POST",
            &format!("/api/v1/backups/{first_id}/complete"),
            other_node.id(),
            &other_credential.token,
            Some(serde_json::json!({
                "archive_path": "/backups/web.tar.gz",
                "size_bytes": 10,
            })),
        )
        .await
        .expect("a sealed foreign report");
    let response = send(&app, request).await;
    let foreign = fixture
        .harness
        .open_node_response(&session, &request_id, response)
        .await;
    assert_eq!(foreign.status(), StatusCode::FORBIDDEN);

    let (request, session, request_id) = fixture
        .harness
        .sealed_node_request(
            "POST",
            &format!("/api/v1/backups/{first_id}/complete"),
            fixture.node,
            &credential.token,
            Some(serde_json::json!({
                "archive_path": "/backups/web.tar.gz",
                "size_bytes": 10,
            })),
        )
        .await
        .expect("a sealed completion report");
    let response = send(&app, request).await;
    let completed = fixture
        .harness
        .open_node_response(&session, &request_id, response)
        .await;
    assert_eq!(completed.status(), StatusCode::OK);
    assert_eq!(json(completed).await["status"], "successful");

    let second = create().await;
    assert_eq!(second.status(), StatusCode::CREATED);
    let second_id = json(second).await["id"].as_str().expect("an id").to_owned();
    let (request, session, request_id) = fixture
        .harness
        .sealed_node_request(
            "POST",
            &format!("/api/v1/backups/{second_id}/fail"),
            fixture.node,
            &credential.token,
            Some(serde_json::json!({ "reason": "disk full" })),
        )
        .await
        .expect("a sealed failure report");
    let response = send(&app, request).await;
    let failed = fixture
        .harness
        .open_node_response(&session, &request_id, response)
        .await;
    assert_eq!(failed.status(), StatusCode::OK);
    assert_eq!(json(failed).await["status"], "failed: disk full");
}

fn page_names(page: &serde_json::Value) -> Vec<String> {
    page["data"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|item| item["name"].as_str().expect("a name").to_owned())
        .collect()
}

#[tokio::test]
async fn the_backup_destination_list_filters_sorts_and_paginates() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    for body in [
        serde_json::json!({
            "name": "zeta",
            "kind": "s3",
            "bucket": "leaf-backups",
            "directory": "prod"
        }),
        serde_json::json!({
            "name": "alpha",
            "kind": "local",
            "directory": "/backups"
        }),
    ] {
        let created = call(
            &app,
            "POST",
            &fixture.admin,
            "/api/v1/backups/servers",
            Some(body),
        )
        .await;
        assert_eq!(created.status(), StatusCode::CREATED);
    }

    let filtered = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            "/api/v1/backups/servers?name=ALP",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(page_names(&filtered), ["alpha"]);
    assert_eq!(filtered["meta"]["total"], 1);

    let by_kind = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            "/api/v1/backups/servers?kind=local",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(page_names(&by_kind), ["alpha"]);

    let sorted = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            "/api/v1/backups/servers?sort=name",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(page_names(&sorted), ["alpha", "zeta"]);

    let descending = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            "/api/v1/backups/servers?sort=kind&direction=desc",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(page_names(&descending), ["zeta", "alpha"]);

    let paged = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            "/api/v1/backups/servers?sort=name&per_page=1&page=2",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(page_names(&paged), ["zeta"]);
    assert_eq!(paged["meta"]["total"], 2);

    let unknown = call(
        &app,
        "GET",
        &fixture.admin,
        "/api/v1/backups/servers?sort=bucket",
        None,
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn the_backup_plan_list_filters_sorts_and_paginates() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let destination = create_destination(&app, &fixture.admin).await;
    let destination_id = destination["id"].as_str().expect("an id");
    for (name, backup_type) in [("zeta-plan", "full"), ("alpha-plan", "differential")] {
        let created = call(
            &app,
            "POST",
            &fixture.admin,
            "/api/v1/backups/plans",
            Some(serde_json::json!({
                "name": name,
                "backup_type": backup_type,
                "scheme": "always_full",
                "frequency_cron": "0 2 * * *",
                "run_time": "02:00",
                "rotation": 7,
                "target": destination_id
            })),
        )
        .await;
        assert_eq!(created.status(), StatusCode::CREATED, "{name}");
    }

    let filtered = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            "/api/v1/backups/plans?name=ALP",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(page_names(&filtered), ["alpha-plan"]);
    assert_eq!(filtered["meta"]["total"], 1);

    let by_type = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            "/api/v1/backups/plans?backup_type=differ",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(page_names(&by_type), ["alpha-plan"]);

    let sorted = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            "/api/v1/backups/plans?sort=backup_type",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(page_names(&sorted), ["alpha-plan", "zeta-plan"]);

    let descending = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            "/api/v1/backups/plans?sort=name&direction=desc&per_page=1&page=1",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(page_names(&descending), ["zeta-plan"]);
    assert_eq!(descending["meta"]["total"], 2);

    let unknown = call(
        &app,
        "GET",
        &fixture.admin,
        "/api/v1/backups/plans?sort=rotation",
        None,
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

async fn get_page(app: &Router, cookie: &str, path: &str) -> serde_json::Value {
    json(call(app, "GET", cookie, path, None).await).await
}

#[tokio::test]
async fn the_backup_history_list_filters_sorts_and_paginates() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let host = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/backup-hosts",
        Some(serde_json::json!({
            "name": "history-host",
            "schema": "s3",
            "configuration": {
                "bucket": "leaf-backups",
                "secret_key": "shh"
            },
            "nodes": [fixture.node.to_string()]
        })),
    )
    .await;
    assert_eq!(host.status(), StatusCode::CREATED);
    for (server_name, backup_name) in [("web", "alpha-nightly"), ("db", "zeta-nightly")] {
        let mut record = server(fixture.owner_id, fixture.node, server_name);
        record.set_feature_limits(domain_servers::FeatureLimits::new(0, 0, 5));
        record.mark_running().expect("a running server");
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
            Some(serde_json::json!({ "name": backup_name })),
        )
        .await;
        assert_eq!(created.status(), StatusCode::CREATED, "{server_name}");
    }
    let backup_names = |page: &serde_json::Value| -> Vec<String> {
        page["data"]
            .as_array()
            .expect("a list")
            .iter()
            .map(|entry| entry["backup"]["name"].as_str().expect("a name").to_owned())
            .collect()
    };

    let by_server = get_page(
        &app,
        &fixture.admin,
        "/api/v1/backups/history?server_name=web",
    )
    .await;
    assert_eq!(backup_names(&by_server), ["alpha-nightly"]);
    assert_eq!(by_server["data"][0]["server_name"], "web");
    assert_eq!(by_server["meta"]["total"], 1);

    let by_name = get_page(&app, &fixture.admin, "/api/v1/backups/history?name=zeta").await;
    assert_eq!(backup_names(&by_name), ["zeta-nightly"]);

    let by_status = get_page(
        &app,
        &fixture.admin,
        "/api/v1/backups/history?status=pending",
    )
    .await;
    assert_eq!(by_status["meta"]["total"], 2);

    let sorted = get_page(&app, &fixture.admin, "/api/v1/backups/history?sort=name").await;
    assert_eq!(backup_names(&sorted), ["alpha-nightly", "zeta-nightly"]);

    let descending = get_page(
        &app,
        &fixture.admin,
        "/api/v1/backups/history?sort=name&direction=desc&per_page=1&page=2",
    )
    .await;
    assert_eq!(backup_names(&descending), ["alpha-nightly"]);
    assert_eq!(descending["meta"]["total"], 2);

    let unknown = call(
        &app,
        "GET",
        &fixture.admin,
        "/api/v1/backups/history?sort=scheme",
        None,
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn a_server_at_its_backup_limit_refuses_another_legacy_backup() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let destination = create_destination(&app, &fixture.admin).await;
    let destination_id = destination["id"].as_str().expect("an id");
    let mut record = server(fixture.owner_id, fixture.node, "limited");
    record.set_feature_limits(FeatureLimits::new(0, 0, 1));
    fixture
        .harness
        .servers
        .create(&record)
        .await
        .expect("stored");
    let body = serde_json::json!({
        "server_id": record.id().to_string(),
        "destination_id": destination_id,
        "backup_type": "full"
    });

    let first = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/backups",
        Some(body.clone()),
    )
    .await;
    assert_eq!(first.status(), StatusCode::CREATED);
    let second = call(&app, "POST", &fixture.owner, "/api/v1/backups", Some(body)).await;
    assert_eq!(second.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn concurrent_legacy_backups_are_serialized_by_the_limit() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let destination = create_destination(&app, &fixture.admin).await;
    let destination_id = destination["id"].as_str().expect("an id");
    let mut record = server(fixture.owner_id, fixture.node, "limited");
    record.set_feature_limits(FeatureLimits::new(0, 0, 1));
    fixture
        .harness
        .servers
        .create(&record)
        .await
        .expect("stored");
    let body = serde_json::json!({
        "server_id": record.id().to_string(),
        "destination_id": destination_id,
        "backup_type": "full"
    });

    let (first, second) = tokio::join!(
        call(
            &app,
            "POST",
            &fixture.owner,
            "/api/v1/backups",
            Some(body.clone())
        ),
        call(&app, "POST", &fixture.owner, "/api/v1/backups", Some(body)),
    );
    let statuses = [first.status(), second.status()];
    assert_eq!(
        statuses
            .iter()
            .filter(|status| **status == StatusCode::CREATED)
            .count(),
        1,
        "{statuses:?}"
    );
    assert_eq!(
        statuses
            .iter()
            .filter(|status| **status == StatusCode::CONFLICT)
            .count(),
        1,
        "{statuses:?}"
    );
}
