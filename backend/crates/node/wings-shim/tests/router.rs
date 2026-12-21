//! Router tests: every endpoint of `ENDPOINTS.md`, against the real router.

use std::sync::{Arc, Mutex};

use agent_core::state::InstanceState;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use jiff::Timestamp;
use leaf_kernel::clock::{Clock, FixedClock};
use leaf_kernel::error::DomainError;
use tower::ServiceExt;
use wings_shim::{
    BackupPart, BackupRecord, BackupStorageAccess, Credentials, InstallScript,
    MAX_CONCURRENT_UPLOADS, MIN_PART_SIZE, RestoreRecord, STATUS_FRESHNESS_SECS, ServerRecord,
    ServerState, Shim, TransferRecord, TransferStatus, UploadParts,
};

const OTHER_UUID: &str = "6a1c1f1e-0000-4000-8000-0000000000b2";
const UUID: &str = "6a1c1f1e-0000-4000-8000-0000000000b1";
const NODE: &str = "node-1";
const NODE_B: &str = "node-2";
const SECRET: &str = "node-local-credential-0123456789abcdef";
const SECRET_B: &str = "node-local-credential-b-0123456789ab";
const NODE_B_TOKEN: &str = "Bearer node-2.node-local-credential-b-0123456789ab";

fn at(text: &str) -> Timestamp {
    text.parse().expect("a timestamp")
}

fn fixed_clock(text: &str) -> (FixedClock, Arc<dyn Clock>) {
    let clock = FixedClock::new(at(text));
    (clock.clone(), Arc::new(clock))
}

/// The node-local credentials the shim accepts.
fn credentials() -> Credentials {
    Credentials::new(NODE, SECRET).expect("valid credentials")
}

fn node_b_credentials() -> Credentials {
    Credentials::new(NODE_B, SECRET_B).expect("valid credentials")
}

fn record_with_state(uuid: &str, state: InstanceState) -> ServerRecord {
    ServerRecord {
        uuid: uuid.to_owned(),
        settings: serde_json::json!({ "image": "images:alpine/3.22" }),
        process_configuration: serde_json::json!({ "startup": { "command": "sh" } }),
        install: InstallScript {
            container_image: "ghcr.io/pelican/installers:alpine".to_owned(),
            entrypoint: "ash".to_owned(),
            script: "echo installing".to_owned(),
        },
        state,
    }
}

/// A shim with one server, as the agent's data arrives.
fn shim_with_server() -> Shim {
    let shim = Shim::new(credentials());
    shim.put(record_with_state(UUID, InstanceState::Stopped));
    shim
}

/// The router as `bins/agent` serves it.
fn app(shim: Shim) -> axum::Router {
    shim.router()
}

/// Send one request with an explicit bearer token.
async fn send_as(
    app: &axum::Router,
    authorization: &str,
    method: &str,
    uri: &str,
    body: Option<&str>,
) -> axum::response::Response {
    let builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization);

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

/// Send one request, with the credentials the shim accepts.
async fn send(
    app: &axum::Router,
    method: &str,
    uri: &str,
    body: Option<&str>,
) -> axum::response::Response {
    send_as(
        app,
        "Bearer node-1.node-local-credential-0123456789abcdef",
        method,
        uri,
        body,
    )
    .await
}

async fn body_json(response: axum::response::Response) -> serde_json::Value {
    let body = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("a readable body");
    serde_json::from_slice(&body).expect("a JSON body")
}

fn transfer_to_node_b(allocations: Vec<String>, backups: Vec<String>) -> TransferRecord {
    TransferRecord {
        uuid: UUID.to_owned(),
        source_node: NODE.to_owned(),
        target_node: NODE_B.to_owned(),
        allocations,
        backups,
    }
}

#[tokio::test]
async fn the_boot_list_carries_the_servers_and_their_meta() {
    let app = app(shim_with_server());

    let response = send(&app, "GET", "/api/remote/servers?page=0&per_page=50", None).await;
    assert_eq!(response.status(), StatusCode::OK);

    let page = body_json(response).await;
    assert_eq!(page["data"][0]["uuid"], UUID);
    assert_eq!(page["data"][0]["settings"]["image"], "images:alpine/3.22");
    assert_eq!(page["meta"]["last_page"], 1);
    assert_eq!(page["meta"]["total"], 1);
}

#[tokio::test]
async fn the_boot_list_only_carries_the_calling_nodes_servers() {
    let shim = shim_with_server();
    shim.put_on(
        "node-other",
        record_with_state(OTHER_UUID, InstanceState::Running),
    );
    let app = app(shim);

    let response = send(&app, "GET", "/api/remote/servers?page=0&per_page=50", None).await;
    assert_eq!(response.status(), StatusCode::OK);

    let page = body_json(response).await;
    let data = page["data"].as_array().expect("a list");
    assert_eq!(data.len(), 1);
    assert_eq!(data[0]["uuid"], UUID);
    assert_eq!(page["meta"]["total"], 1);
}

#[tokio::test]
async fn an_empty_node_still_reports_one_page() {
    let app = app(Shim::new(credentials()));

    let response = send(&app, "GET", "/api/remote/servers?page=0&per_page=50", None).await;
    assert_eq!(response.status(), StatusCode::OK);

    let page = body_json(response).await;
    assert_eq!(page["data"], serde_json::Value::Array(Vec::new()));
    assert_eq!(page["meta"]["last_page"], 1);
}

#[tokio::test]
async fn one_server_answers_its_configuration() {
    let app = app(shim_with_server());

    let response = send(&app, "GET", &format!("/api/remote/servers/{UUID}"), None).await;
    assert_eq!(response.status(), StatusCode::OK);

    let config = body_json(response).await;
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
async fn a_foreign_node_is_refused_with_403() {
    let shim = shim_with_server().with_node(node_b_credentials());
    let app = app(shim);

    let response = send_as(
        &app,
        NODE_B_TOKEN,
        "GET",
        &format!("/api/remote/servers/{UUID}"),
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn an_expired_credential_is_refused_with_403() {
    let (_, clock) = fixed_clock("2026-12-17T12:00:00Z");
    let expired =
        Credentials::expiring(NODE, SECRET, at("2026-12-17T11:00:00Z")).expect("valid credentials");
    let app = app(Shim::new(expired).with_clock(clock));

    let response = send(&app, "GET", "/api/remote/servers?page=0&per_page=50", None).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn the_old_and_new_nodes_read_details_during_a_transfer() {
    let shim = shim_with_server().with_node(node_b_credentials());
    shim.begin_transfer(transfer_to_node_b(vec!["alloc-b".to_owned()], Vec::new()));
    let app = app(shim);

    let old = send(&app, "GET", &format!("/api/remote/servers/{UUID}"), None).await;
    assert_eq!(old.status(), StatusCode::OK);

    let new = send_as(
        &app,
        NODE_B_TOKEN,
        "GET",
        &format!("/api/remote/servers/{UUID}"),
        None,
    )
    .await;
    assert_eq!(new.status(), StatusCode::OK);
}

#[tokio::test]
async fn an_interrupted_install_is_reset_by_a_node_restart() {
    let shim = Shim::new(credentials());
    shim.put(record_with_state(UUID, InstanceState::Provisioning));
    assert!(shim.begin_install(UUID));
    assert_eq!(shim.daemon_state_of(UUID), Some(ServerState::Installing));
    let app = app(shim.clone());

    let reset = send(&app, "POST", "/api/remote/servers/reset", None).await;
    assert_eq!(reset.status(), StatusCode::NO_CONTENT);
    assert_eq!(shim.daemon_state_of(UUID), Some(ServerState::Running));
}

#[tokio::test]
async fn an_interrupted_restore_is_marked_failed_by_a_node_restart() {
    let shim = shim_with_server();
    assert!(shim.begin_restore(UUID));
    assert_eq!(
        shim.daemon_state_of(UUID),
        Some(ServerState::RestoringBackup)
    );
    let app = app(shim.clone());

    let reset = send(&app, "POST", "/api/remote/servers/reset", None).await;
    assert_eq!(reset.status(), StatusCode::NO_CONTENT);
    assert_eq!(shim.daemon_state_of(UUID), Some(ServerState::Stopped));
    assert!(shim.reports().iter().any(|(what, outcome)| {
        what == &format!("restore {UUID}") && outcome.contains("node restarted")
    }));
}

#[tokio::test]
async fn an_interrupted_transfer_is_marked_failed_by_a_node_restart() {
    let shim = shim_with_server();
    shim.begin_transfer(transfer_to_node_b(vec!["alloc-b".to_owned()], Vec::new()));
    assert_eq!(shim.reserved_allocations(), vec!["alloc-b".to_owned()]);
    let app = app(shim.clone());

    let reset = send(&app, "POST", "/api/remote/servers/reset", None).await;
    assert_eq!(reset.status(), StatusCode::NO_CONTENT);
    assert!(matches!(
        shim.transfer_status(UUID),
        Some(TransferStatus::Failed(reason)) if reason.contains("node restarted")
    ));
    assert_eq!(shim.reserved_allocations(), Vec::<String>::new());
}
#[tokio::test]
async fn the_install_script_answers_and_the_outcome_is_recorded() {
    let shim = shim_with_server();
    let app = app(shim.clone());

    let script = send(
        &app,
        "GET",
        &format!("/api/remote/servers/{UUID}/install"),
        None,
    )
    .await;
    assert_eq!(script.status(), StatusCode::OK);
    let script = body_json(script).await;
    assert_eq!(
        script["container_image"],
        "ghcr.io/pelican/installers:alpine"
    );
    assert_eq!(script["entrypoint"], "ash");
    assert_eq!(script["script"], "echo installing");

    let report = send(
        &app,
        "POST",
        &format!("/api/remote/servers/{UUID}/install"),
        Some(r#"{ "successful": true, "reinstall": false }"#),
    )
    .await;
    assert_eq!(report.status(), StatusCode::NO_CONTENT);
    assert!(
        shim.reports()
            .contains(&(UUID.to_owned(), "installed".to_owned()))
    );
}

#[tokio::test]
async fn install_success_leaves_installing_and_records_install_time() {
    let (clock, shared) = fixed_clock("2026-12-17T12:00:00Z");
    let shim = Shim::new(credentials()).with_clock(shared);
    shim.put(record_with_state(UUID, InstanceState::Provisioning));
    assert!(shim.begin_install(UUID));
    let app = app(shim.clone());

    let report = send(
        &app,
        "POST",
        &format!("/api/remote/servers/{UUID}/install"),
        Some(r#"{ "successful": true, "reinstall": false }"#),
    )
    .await;
    assert_eq!(report.status(), StatusCode::NO_CONTENT);
    assert_eq!(shim.daemon_state_of(UUID), Some(ServerState::Running));
    assert_eq!(shim.install_time_of(UUID), Some(clock.now()));
}

#[tokio::test]
async fn reinstall_failure_becomes_reinstall_failed() {
    let shim = shim_with_server();
    assert!(shim.begin_install(UUID));
    let app = app(shim.clone());

    let report = send(
        &app,
        "POST",
        &format!("/api/remote/servers/{UUID}/install"),
        Some(r#"{ "successful": false, "reinstall": true }"#),
    )
    .await;
    assert_eq!(report.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        shim.daemon_state_of(UUID),
        Some(ServerState::ReinstallFailed)
    );
}

#[tokio::test]
async fn a_suspended_server_stays_suspended_after_install() {
    let shim = shim_with_server();
    assert!(shim.suspend(UUID));
    assert!(shim.begin_install(UUID));
    let app = app(shim.clone());

    let report = send(
        &app,
        "POST",
        &format!("/api/remote/servers/{UUID}/install"),
        Some(r#"{ "successful": true, "reinstall": false }"#),
    )
    .await;
    assert_eq!(report.status(), StatusCode::NO_CONTENT);
    assert!(shim.is_suspended(UUID));
}

#[tokio::test]
async fn a_server_created_from_backup_starts_its_restore_after_install() {
    let shim = Shim::new(credentials());
    shim.put(record_with_state(UUID, InstanceState::Provisioning));
    assert!(shim.schedule_restore(UUID, "backup-1"));
    assert!(shim.begin_install(UUID));
    let app = app(shim.clone());

    let report = send(
        &app,
        "POST",
        &format!("/api/remote/servers/{UUID}/install"),
        Some(r#"{ "successful": true, "reinstall": false }"#),
    )
    .await;
    assert_eq!(report.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        shim.daemon_state_of(UUID),
        Some(ServerState::RestoringBackup)
    );
    assert!(shim.reports().iter().any(|(what, outcome)| {
        what == &format!("restore {UUID}") && outcome.contains("backup-1")
    }));
}

#[tokio::test]
async fn the_new_node_reports_transfer_success_and_the_server_and_backups_move() {
    let shim = shim_with_server().with_node(node_b_credentials());
    shim.put_backup(UUID, "backup-listed", NODE);
    shim.put_backup(UUID, "backup-unlisted", NODE);
    shim.put_backup("other-server", "backup-other", "other-node");
    shim.begin_transfer(transfer_to_node_b(
        vec!["alloc-b".to_owned()],
        vec!["backup-listed".to_owned()],
    ));
    let app = app(shim.clone());

    let response = send_as(
        &app,
        NODE_B_TOKEN,
        "POST",
        &format!("/api/remote/servers/{UUID}/transfer/success"),
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(shim.server_node(UUID).as_deref(), Some(NODE_B));
    assert_eq!(shim.server_allocations(UUID), vec!["alloc-b".to_owned()]);
    assert_eq!(shim.backup_node("backup-listed").as_deref(), Some(NODE_B));
    assert_eq!(shim.backup_node("backup-unlisted"), None);
    assert_eq!(
        shim.backup_node("backup-other").as_deref(),
        Some("other-node")
    );
    assert_eq!(shim.transfer_status(UUID), Some(TransferStatus::Succeeded));
    assert!(
        shim.reports()
            .iter()
            .any(|(what, outcome)| { what == &format!("delete copy {UUID}") && outcome == NODE })
    );
}

#[tokio::test]
async fn the_old_node_success_report_is_refused_with_403() {
    let shim = shim_with_server().with_node(node_b_credentials());
    shim.begin_transfer(transfer_to_node_b(vec!["alloc-b".to_owned()], Vec::new()));
    let app = app(shim.clone());

    let response = send(
        &app,
        "POST",
        &format!("/api/remote/servers/{UUID}/transfer/success"),
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(shim.transfer_status(UUID), Some(TransferStatus::Active));
}

#[tokio::test]
async fn a_transfer_failure_from_either_node_fails_and_releases_allocations() {
    for token in [
        "Bearer node-1.node-local-credential-0123456789abcdef",
        NODE_B_TOKEN,
    ] {
        let shim = shim_with_server().with_node(node_b_credentials());
        shim.begin_transfer(transfer_to_node_b(vec!["alloc-b".to_owned()], Vec::new()));
        let app = app(shim.clone());

        let response = send_as(
            &app,
            token,
            "POST",
            &format!("/api/remote/servers/{UUID}/transfer/failure"),
            None,
        )
        .await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        assert!(matches!(
            shim.transfer_status(UUID),
            Some(TransferStatus::Failed(_))
        ));
        assert_eq!(shim.reserved_allocations(), Vec::<String>::new());
        assert_eq!(shim.server_node(UUID).as_deref(), Some(NODE));
    }
}

#[tokio::test]
async fn a_transfer_report_without_an_active_transfer_is_a_409() {
    let app = app(shim_with_server());

    for state in ["success", "failure"] {
        let response = send(
            &app,
            "POST",
            &format!("/api/remote/servers/{UUID}/transfer/{state}"),
            None,
        )
        .await;
        assert_eq!(response.status(), StatusCode::CONFLICT);
    }
}

#[tokio::test]
async fn a_state_change_is_recorded_and_read_back() {
    let shim = shim_with_server();
    let app = app(shim.clone());

    let posted = send(
        &app,
        "POST",
        &format!("/api/remote/servers/{UUID}/container/status"),
        Some(r#"{ "data": { "previous_state": "offline", "new_state": "running" } }"#),
    )
    .await;
    assert_eq!(posted.status(), StatusCode::NO_CONTENT);

    assert_eq!(shim.state_of(UUID), Some(InstanceState::Running));
}

#[tokio::test]
async fn container_status_is_used_while_fresh_and_discarded_when_stale() {
    let (clock, shared) = fixed_clock("2026-12-17T12:00:00Z");
    let shim = shim_with_server().with_clock(shared);
    let app = app(shim.clone());

    let posted = send(
        &app,
        "POST",
        &format!("/api/remote/servers/{UUID}/container/status"),
        Some(r#"{ "data": { "previous_state": "offline", "new_state": "running" } }"#),
    )
    .await;
    assert_eq!(posted.status(), StatusCode::NO_CONTENT);
    assert_eq!(shim.state_of(UUID), Some(InstanceState::Running));

    clock.advance(STATUS_FRESHNESS_SECS + 1);
    assert_eq!(shim.state_of(UUID), Some(InstanceState::Stopped));
}

#[tokio::test]
async fn archive_transfer_reset_and_activity_are_recorded() {
    let shim = shim_with_server().with_node(node_b_credentials());
    let app = app(shim.clone());

    let archive = send(
        &app,
        "POST",
        &format!("/api/remote/servers/{UUID}/archive"),
        Some(r#"{ "successful": true }"#),
    )
    .await;
    assert_eq!(archive.status(), StatusCode::NO_CONTENT);

    shim.begin_transfer(transfer_to_node_b(Vec::new(), Vec::new()));
    let transfer = send_as(
        &app,
        NODE_B_TOKEN,
        "POST",
        &format!("/api/remote/servers/{UUID}/transfer/success"),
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
            r#"{ "data": [{ "user": "user-1", "server": "srv-1", "event": "server:file.delete", "metadata": { "path": "/world" }, "ip": "10.0.0.7" }] }"#,
        ),
    )
    .await;
    assert_eq!(activity.status(), StatusCode::NO_CONTENT);

    let reports = shim.reports();
    assert!(reports.iter().any(|(what, _)| what.contains("archive")));
    assert!(reports.iter().any(|(what, _)| what.contains("transfer")));
    assert!(reports.iter().any(|(what, _)| what == "reset"));
    assert!(reports.iter().any(|(what, _)| what == "activity"));
}

#[tokio::test]
async fn a_request_without_the_token_pair_is_refused_with_403() {
    let app = app(shim_with_server());

    let response = axum::Router::clone(&app)
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/remote/servers?page=0&per_page=50")
                .header("authorization", "Bearer node-1.wrong")
                .body(Body::empty())
                .expect("a valid request"),
        )
        .await
        .expect("the router answers");

    // A 4xx is what stops Wings' backoff, so a refusal must never be a 5xx.
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

/// A fake panel storage access that returns object-scoped upload parts.
#[derive(Default)]
struct FakeAccess {
    requests: Mutex<Vec<(String, String, u64)>>,
}

impl FakeAccess {
    fn requests(&self) -> Vec<(String, String, u64)> {
        self.requests.lock().expect("no test panics").clone()
    }
}

#[async_trait::async_trait]
impl BackupStorageAccess for FakeAccess {
    async fn upload_parts(
        &self,
        backup_id: &str,
        location: &str,
        size: u64,
    ) -> Result<UploadParts, DomainError> {
        self.requests.lock().expect("no test panics").push((
            backup_id.to_owned(),
            location.to_owned(),
            size,
        ));
        let part_size = size.max(1).div_ceil(10_000).max(MIN_PART_SIZE);
        let count = size.max(1).div_ceil(part_size);
        let parts = (1..=count)
            .map(|part| {
                format!(
                    "https://s3.example/{location}?uploadId=upload-42&partNumber={part}&X-Amz-Expires=900&X-Amz-Signature=panel"
                )
            })
            .collect();
        Ok(UploadParts {
            parts,
            part_size,
            max_concurrent_uploads: MAX_CONCURRENT_UPLOADS,
        })
    }
}

fn backup_record(shim: &Shim, backup_id: &str, schema: &str) -> BackupRecord {
    BackupRecord {
        backup_id: backup_id.to_owned(),
        server_uuid: "6a1c1f1e-0000-4000-8000-0000000000b1".to_owned(),
        node_id: shim.node_id().to_owned(),
        schema: schema.to_owned(),
        location: format!("backups/{backup_id}.tar.gz"),
    }
}

fn shim_with_access() -> (Shim, Arc<FakeAccess>) {
    let fake = Arc::new(FakeAccess::default());
    let shim = Shim::new(credentials()).with_backup_storage_access(fake.clone());
    (shim, fake)
}

async fn json_body(response: axum::response::Response) -> serde_json::Value {
    let body = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("a readable body");
    serde_json::from_slice(&body).expect("a JSON body")
}

#[tokio::test]
async fn panel_issued_presigned_upload_parts_are_returned_for_an_in_progress_s3_backup() {
    let (shim, fake) = shim_with_access();
    let _subscription = shim
        .track_backup(backup_record(&shim, "backup-1", "s3"))
        .await;
    let app = app(shim.clone());

    // 12 MiB needs three 5 MiB parts.
    let response = send(
        &app,
        "GET",
        "/api/remote/backups/backup-1?size=12582912",
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    let parts = body["parts"].as_array().expect("a parts array");
    assert_eq!(parts.len(), 3);
    assert_eq!(body["part_size"].as_u64(), Some(MIN_PART_SIZE));
    let concurrent = body["max_concurrent_uploads"]
        .as_u64()
        .expect("a concurrency cap");
    assert!(concurrent >= 1 && concurrent <= u64::from(MAX_CONCURRENT_UPLOADS));
    for part in parts {
        let url = part.as_str().expect("a URL string");
        assert!(url.contains("X-Amz-Signature=panel"), "{url}");
        assert!(url.contains("uploadId=upload-42"));
        assert!(url.contains("partNumber="));
    }
    assert_eq!(
        fake.requests(),
        vec![(
            "backup-1".to_owned(),
            "backups/backup-1.tar.gz".to_owned(),
            12_582_912
        )]
    );
}

#[tokio::test]
async fn upload_parts_without_panel_storage_access_are_refused() {
    let shim = Shim::new(credentials());
    let _subscription = shim
        .track_backup(backup_record(&shim, "backup-1", "s3"))
        .await;
    let app = app(shim);

    let response = send(&app, "GET", "/api/remote/backups/backup-1?size=1024", None).await;
    assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
}

#[tokio::test]
async fn upload_parts_for_a_completed_backup_are_refused() {
    let (shim, _fake) = shim_with_access();
    let _subscription = shim
        .track_backup(backup_record(&shim, "backup-1", "s3"))
        .await;
    let app = app(shim.clone());

    let parts = send(&app, "GET", "/api/remote/backups/backup-1?size=1024", None).await;
    assert_eq!(parts.status(), StatusCode::OK);

    let report = send(
        &app,
        "POST",
        "/api/remote/backups/backup-1",
        Some(
            r#"{"checksum":"abc","checksum_type":"sha1","size":1024,"successful":true,"parts":[{"etag":"\"e1\"","part_number":1}]}"#,
        ),
    )
    .await;
    assert_eq!(report.status(), StatusCode::NO_CONTENT);

    let again = send(&app, "GET", "/api/remote/backups/backup-1?size=1024", None).await;
    assert_eq!(again.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn upload_parts_for_a_foreign_backup_are_refused() {
    let (shim, _fake) = shim_with_access();
    let mut record = backup_record(&shim, "backup-1", "s3");
    record.node_id = "another-node".to_owned();
    let _subscription = shim.track_backup(record).await;
    let app = app(shim.clone());

    let response = send(&app, "GET", "/api/remote/backups/backup-1?size=1024", None).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn upload_parts_for_a_non_s3_backup_are_refused() {
    let (shim, _fake) = shim_with_access();
    let _subscription = shim
        .track_backup(backup_record(&shim, "backup-1", "node_local"))
        .await;
    let app = app(shim.clone());

    let response = send(&app, "GET", "/api/remote/backups/backup-1?size=1024", None).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn an_unknown_backup_is_a_404() {
    let (shim, _fake) = shim_with_access();
    let app = app(shim);

    let response = send(&app, "GET", "/api/remote/backups/unknown?size=1024", None).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn backup_completion_report_is_forwarded_without_node_side_completion() {
    let (shim, fake) = shim_with_access();
    let subscription = shim
        .track_backup(backup_record(&shim, "backup-1", "s3"))
        .await;
    let app = app(shim.clone());

    let parts = send(&app, "GET", "/api/remote/backups/backup-1?size=1024", None).await;
    assert_eq!(parts.status(), StatusCode::OK);

    let response = send(
        &app,
        "POST",
        "/api/remote/backups/backup-1",
        Some(
            r#"{"checksum":"abc123","checksum_type":"sha1","size":4096,"successful":true,"parts":[{"etag":"\"etag-1\"","part_number":1}]}"#,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    let report = subscription.wait().await.expect("the report is forwarded");
    assert!(report.successful);
    assert_eq!(report.size, 4096);
    assert_eq!(report.checksum, "abc123");
    assert_eq!(report.checksum_type, "sha1");
    assert_eq!(
        report.parts,
        vec![BackupPart {
            etag: "\"etag-1\"".to_owned(),
            part_number: 1,
        }]
    );
    assert_eq!(
        fake.requests().len(),
        1,
        "the node asks the panel only for parts; the panel completes the upload"
    );
}

#[tokio::test]
async fn failed_backup_report_is_forwarded_without_node_side_abort() {
    let (shim, fake) = shim_with_access();
    let subscription = shim
        .track_backup(backup_record(&shim, "backup-1", "s3"))
        .await;
    let app = app(shim.clone());

    let parts = send(&app, "GET", "/api/remote/backups/backup-1?size=1024", None).await;
    assert_eq!(parts.status(), StatusCode::OK);

    let response = send(
        &app,
        "POST",
        "/api/remote/backups/backup-1",
        Some(r#"{"successful":false}"#),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    let report = subscription.wait().await.expect("the failure is forwarded");
    assert!(!report.successful);
    assert_eq!(
        fake.requests().len(),
        1,
        "the node asks the panel only for parts; the panel aborts the upload"
    );

    let again = send(&app, "GET", "/api/remote/backups/backup-1?size=1024", None).await;
    assert_eq!(again.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn a_foreign_backup_report_is_refused() {
    let (shim, _fake) = shim_with_access();
    let mut record = backup_record(&shim, "backup-1", "s3");
    record.node_id = "another-node".to_owned();
    let _subscription = shim.track_backup(record).await;
    let app = app(shim.clone());

    let response = send(
        &app,
        "POST",
        "/api/remote/backups/backup-1",
        Some(r#"{"successful":true}"#),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn restore_reports_are_forwarded_to_the_agent() {
    let (shim, _fake) = shim_with_access();
    let subscription = shim
        .track_restore(RestoreRecord {
            backup_id: "backup-1".to_owned(),
            server_uuid: "6a1c1f1e-0000-4000-8000-0000000000b1".to_owned(),
            node_id: shim.node_id().to_owned(),
        })
        .await;
    let app = app(shim.clone());

    let response = send(
        &app,
        "POST",
        "/api/remote/backups/backup-1/restore",
        Some(r#"{"successful":true}"#),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(subscription.wait().await, Some(true));

    let failed = shim
        .track_restore(RestoreRecord {
            backup_id: "backup-2".to_owned(),
            server_uuid: "6a1c1f1e-0000-4000-8000-0000000000b1".to_owned(),
            node_id: shim.node_id().to_owned(),
        })
        .await;
    let response = send(
        &app,
        "POST",
        "/api/remote/backups/backup-2/restore",
        Some(r#"{"successful":false}"#),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(failed.wait().await, Some(false));
}

#[tokio::test]
async fn a_foreign_restore_report_is_refused() {
    let (shim, _fake) = shim_with_access();
    let _subscription = shim
        .track_restore(RestoreRecord {
            backup_id: "backup-1".to_owned(),
            server_uuid: "6a1c1f1e-0000-4000-8000-0000000000b1".to_owned(),
            node_id: "another-node".to_owned(),
        })
        .await;
    let app = app(shim.clone());

    let response = send(
        &app,
        "POST",
        "/api/remote/backups/backup-1/restore",
        Some(r#"{"successful":true}"#),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn an_endpoint_outside_the_contract_answers_404_naming_the_path() {
    let app = app(Shim::new(credentials()));

    let response = send(&app, "GET", "/api/remote/unknown/path", None).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    let problem = body_json(response).await;
    assert_eq!(problem["errors"][0]["code"], "NotImplemented");
    assert_eq!(
        problem["errors"][0]["detail"],
        "wings-shim does not implement /api/remote/unknown/path"
    );
}

#[tokio::test]
async fn the_retired_sftp_auth_route_answers_not_found() {
    let app = app(shim_with_server());
    let body = r#"{"type":"password","username":"owner.6a1c1f1e","password":"secret"}"#;

    let response = send(&app, "POST", "/api/remote/sftp/auth", Some(body)).await;

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}
