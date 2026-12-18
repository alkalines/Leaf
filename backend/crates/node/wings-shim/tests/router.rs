//! Router tests: every endpoint of `ENDPOINTS.md`, against the real router.

use agent_core::state::InstanceState;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use tower::ServiceExt;
use wings_shim::{Credentials, InstallScript, ServerRecord, Shim};

/// The credentials the dev config names.
fn credentials() -> Credentials {
    Credentials::new("leaf-dev-node", "leaf-dev-token")
}

/// A shim with one server, as the agent's data arrives.
fn shim_with_server() -> Shim {
    let shim = Shim::new(credentials());
    shim.put(ServerRecord {
        uuid: "6a1c1f1e-0000-4000-8000-0000000000b1".to_owned(),
        settings: serde_json::json!({ "image": "images:alpine/3.22" }),
        process_configuration: serde_json::json!({ "startup": { "command": "sh" } }),
        install: InstallScript {
            container_image: "ghcr.io/pelican/installers:alpine".to_owned(),
            entrypoint: "ash".to_owned(),
            script: "echo installing".to_owned(),
        },
        state: InstanceState::Stopped,
    });

    shim
}

/// The router as `bins/agent` serves it.
fn app(shim: Shim) -> axum::Router {
    shim.router()
}

/// Send one request, with the credentials the shim accepts.
async fn send(
    app: &axum::Router,
    method: &str,
    uri: &str,
    body: Option<&str>,
) -> axum::response::Response {
    let builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", "Bearer leaf-dev-node.leaf-dev-token");

    let request = match body {
        Some(body) => builder
            .header("content-type", "application/json")
            .body(Body::from(body.to_owned())),
        None => builder.body(Body::empty()),
    }
    .expect("a valid request");

    app.clone()
        .oneshot(request)
        .await
        .expect("the router answers")
}

#[tokio::test]
async fn the_boot_list_carries_the_servers_and_their_meta() {
    let app = app(shim_with_server());

    let response = send(&app, "GET", "/api/remote/servers?page=0&per_page=50", None).await;
    assert_eq!(response.status(), StatusCode::OK);

    let body = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("a readable body");
    let page: serde_json::Value = serde_json::from_slice(&body).expect("a page");
    assert_eq!(
        page["data"][0]["uuid"],
        "6a1c1f1e-0000-4000-8000-0000000000b1"
    );
    assert_eq!(page["data"][0]["settings"]["image"], "images:alpine/3.22");
    assert_eq!(page["meta"]["last_page"], 1);
    assert_eq!(page["meta"]["total"], 1);
}

#[tokio::test]
async fn an_empty_node_still_reports_one_page() {
    let app = app(Shim::new(credentials()));

    let response = send(&app, "GET", "/api/remote/servers?page=0&per_page=50", None).await;
    assert_eq!(response.status(), StatusCode::OK);

    let body = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("a readable body");
    let page: serde_json::Value = serde_json::from_slice(&body).expect("a page");
    assert_eq!(page["data"], serde_json::Value::Array(Vec::new()));
    assert_eq!(page["meta"]["last_page"], 1);
}

#[tokio::test]
async fn one_server_answers_its_configuration() {
    let app = app(shim_with_server());
    let uuid = "6a1c1f1e-0000-4000-8000-0000000000b1";

    let response = send(&app, "GET", &format!("/api/remote/servers/{uuid}"), None).await;
    assert_eq!(response.status(), StatusCode::OK);

    let body = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("a readable body");
    let config: serde_json::Value = serde_json::from_slice(&body).expect("a config");
    assert_eq!(config["settings"]["image"], "images:alpine/3.22");
    assert_eq!(config["process_configuration"]["startup"]["command"], "sh");
}

#[tokio::test]
async fn an_unknown_server_is_a_404() {
    let app = app(Shim::new(credentials()));

    let response = send(&app, "GET", "/api/remote/servers/nope", None).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_install_script_answers_and_the_outcome_is_recorded() {
    let shim = shim_with_server();
    let app = app(shim.clone());
    let uuid = "6a1c1f1e-0000-4000-8000-0000000000b1";

    let script = send(
        &app,
        "GET",
        &format!("/api/remote/servers/{uuid}/install"),
        None,
    )
    .await;
    assert_eq!(script.status(), StatusCode::OK);

    let report = send(
        &app,
        "POST",
        &format!("/api/remote/servers/{uuid}/install"),
        Some(r#"{ "successful": true, "reinstall": false }"#),
    )
    .await;
    assert_eq!(report.status(), StatusCode::NO_CONTENT);
    assert!(shim.reports().contains(&(
        "6a1c1f1e-0000-4000-8000-0000000000b1".to_owned(),
        "installed".to_owned()
    )));
}

#[tokio::test]
async fn a_state_change_is_recorded_and_read_back() {
    let shim = shim_with_server();
    let app = app(shim.clone());
    let uuid = "6a1c1f1e-0000-4000-8000-0000000000b1";

    let posted = send(
        &app,
        "POST",
        &format!("/api/remote/servers/{uuid}/container/status"),
        Some(r#"{ "data": { "previous_state": "offline", "new_state": "running" } }"#),
    )
    .await;
    assert_eq!(posted.status(), StatusCode::NO_CONTENT);

    assert_eq!(shim.state_of(uuid), Some(InstanceState::Running));
}

#[tokio::test]
async fn archive_transfer_reset_and_activity_are_recorded() {
    let shim = shim_with_server();
    let app = app(shim.clone());
    let uuid = "6a1c1f1e-0000-4000-8000-0000000000b1";

    let archive = send(
        &app,
        "POST",
        &format!("/api/remote/servers/{uuid}/archive"),
        Some(r#"{ "successful": true }"#),
    )
    .await;
    assert_eq!(archive.status(), StatusCode::NO_CONTENT);

    let transfer = send(
        &app,
        "POST",
        &format!("/api/remote/servers/{uuid}/transfer/success"),
        None,
    )
    .await;
    assert_eq!(transfer.status(), StatusCode::NO_CONTENT);

    let reset = send(&app, "POST", "/api/remote/servers/reset", None).await;
    assert_eq!(reset.status(), StatusCode::NO_CONTENT);

    let activity = send(
        &app,
        "POST",
        "/api/remote/activity",
        Some(
            r#"{
                "data": [{
                    "user": "6a1c1f1e-0000-4000-8000-0000000000c1",
                    "server": "6a1c1f1e-0000-4000-8000-0000000000b1",
                    "event": "server:file.write",
                    "metadata": { "path": "/srv/a.txt" },
                    "ip": "203.0.113.7",
                    "timestamp": "2026-12-15T10:00:00Z"
                }]
            }"#,
        ),
    )
    .await;
    assert_eq!(activity.status(), StatusCode::NO_CONTENT);
    let drained = shim.drain_activity();
    assert_eq!(drained.len(), 1);
    assert_eq!(drained[0].event, "server:file.write");
    assert_eq!(
        drained[0].server.as_deref(),
        Some("6a1c1f1e-0000-4000-8000-0000000000b1")
    );

    let reports = shim.reports();
    assert!(reports.iter().any(|(what, _)| what.contains("archive")));
    assert!(reports.iter().any(|(what, _)| what.contains("transfer")));
    assert!(reports.iter().any(|(what, _)| what == "reset"));
    assert!(reports.iter().any(|(what, _)| what == "activity"));
}

#[tokio::test]
async fn a_request_without_the_token_pair_is_refused_as_a_client_error() {
    let app = app(shim_with_server());

    let response = axum::Router::clone(&app)
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/remote/servers?page=0&per_page=50")
                .header("authorization", "Bearer leaf-dev-node.wrong")
                .body(Body::empty())
                .expect("a valid request"),
        )
        .await
        .expect("the router answers");

    // A 4xx is what stops Wings' backoff, so a refusal must never be a 5xx.
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn backup_upload_and_restore_are_recorded() {
    let shim = shim_with_server();
    let app = app(shim.clone());

    let parts = send(
        &app,
        "GET",
        "/api/remote/backups/some-backup?size=1024",
        None,
    )
    .await;
    assert_eq!(parts.status(), StatusCode::OK);
    let body = axum::body::to_bytes(parts.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let problem: serde_json::Value = serde_json::from_slice(&body).expect("a body");
    assert_eq!(problem["parts"][0]["part_number"], 1);

    let uploaded = send(&app, "POST", "/api/remote/backups/some-backup", Some("{}")).await;
    assert_eq!(uploaded.status(), StatusCode::NO_CONTENT);

    let restored = send(
        &app,
        "POST",
        "/api/remote/backups/some-backup/restore",
        Some("{}"),
    )
    .await;
    assert_eq!(restored.status(), StatusCode::NO_CONTENT);

    let reports = shim.reports();
    assert!(reports.iter().any(|(what, _)| what == "backup some-backup"));
    assert!(
        reports
            .iter()
            .any(|(what, _)| what == "restore some-backup")
    );
}

#[tokio::test]
async fn an_endpoint_outside_the_contract_answers_404_naming_the_path() {
    let app = app(Shim::new(credentials()));

    let response = send(&app, "GET", "/api/remote/unknown/path", None).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let problem: serde_json::Value = serde_json::from_slice(&body).expect("a problem");
    assert_eq!(problem["errors"][0]["code"], "NotImplemented");
    assert_eq!(
        problem["errors"][0]["detail"],
        "wings-shim does not implement /api/remote/unknown/path"
    );
}
