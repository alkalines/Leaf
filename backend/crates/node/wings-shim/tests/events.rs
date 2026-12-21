//! Shim reports travel to the node-channel event sink with unique event ids.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use agent_core::state::InstanceState;
use agent_core::{ShimEvent, ShimEventError, ShimEventKind, ShimEventSink};
use async_trait::async_trait;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use tower::ServiceExt;
use wings_shim::{
    BackupRecord, Credentials, InstallScript, RestoreRecord, ServerRecord, Shim, TransferRecord,
};

const NODE: &str = "node-1";
const NODE_B: &str = "node-2";
const SECRET: &str = "node-local-credential-0123456789abcdef";
const SECRET_B: &str = "node-local-credential-b-0123456789ab";
const UUID: &str = "6a1c1f1e-0000-4000-8000-0000000000b1";

#[derive(Default)]
struct FakeEventSink {
    events: Mutex<Vec<ShimEvent>>,
}

impl FakeEventSink {
    fn events(&self) -> Vec<ShimEvent> {
        self.events
            .lock()
            .expect("the test lock is not poisoned")
            .clone()
    }
}

#[async_trait]
impl ShimEventSink for FakeEventSink {
    async fn publish(&self, event: ShimEvent) -> Result<(), ShimEventError> {
        self.events
            .lock()
            .expect("the test lock is not poisoned")
            .push(event);
        Ok(())
    }
}

fn credentials() -> Credentials {
    Credentials::new(NODE, SECRET).expect("valid credentials")
}

fn node_b_credentials() -> Credentials {
    Credentials::new(NODE_B, SECRET_B).expect("valid credentials")
}

fn shim_with_sink() -> (Shim, Arc<FakeEventSink>) {
    let sink = Arc::new(FakeEventSink::default());
    let shim = Shim::new(credentials()).with_event_sink(sink.clone());
    shim.put(ServerRecord {
        uuid: UUID.to_owned(),
        settings: serde_json::json!({ "image": "images:alpine/3.22" }),
        process_configuration: serde_json::json!({ "startup": { "command": "sh" } }),
        install: InstallScript {
            container_image: "ghcr.io/pelican/installers:alpine".to_owned(),
            entrypoint: "ash".to_owned(),
            script: "echo installing".to_owned(),
        },
        state: InstanceState::Stopped,
    });
    (shim, sink)
}

async fn send_as(
    app: &axum::Router,
    authorization: &str,
    method: &str,
    uri: &str,
    body: Option<&str>,
) -> StatusCode {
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
        .status()
}

async fn send(app: &axum::Router, method: &str, uri: &str, body: Option<&str>) -> StatusCode {
    send_as(app, &format!("Bearer {NODE}.{SECRET}"), method, uri, body).await
}

fn assert_unique_event_ids(events: &[ShimEvent]) {
    let ids: BTreeSet<&str> = events
        .iter()
        .map(|event| event.event_id().as_str())
        .collect();
    assert_eq!(ids.len(), events.len(), "event ids must be unique");
    assert!(
        events
            .iter()
            .all(|event| !event.event_id().as_str().is_empty())
    );
}

#[tokio::test]
async fn activity_reports_are_emitted_with_unique_event_ids() {
    let (shim, sink) = shim_with_sink();
    let app = shim.router();

    let status = send(
        &app,
        "POST",
        "/api/remote/activity",
        Some(
            r#"{"data":[
                {"user":"user-1","server":"srv-1","event":"server:file.delete","metadata":{"path":"/world"},"ip":"10.0.0.7"},
                {"server":"srv-1","event":"server:power.start"}
            ]}"#,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let events = sink.events();
    assert_eq!(events.len(), 2);
    assert_unique_event_ids(&events);
    let first = events
        .iter()
        .find(|event| event.payload()["event"] == "server:file.delete")
        .expect("the file delete event is emitted");
    assert_eq!(first.kind(), ShimEventKind::Activity);
    assert_eq!(first.payload()["server"], "srv-1");
    assert_eq!(first.payload()["actor_id"], "user-1");
    assert_eq!(first.payload()["ip"], "10.0.0.7");
    assert_eq!(first.payload()["properties"]["path"], "/world");
}

#[tokio::test]
async fn install_status_archive_and_transfer_reports_reach_the_sink() {
    let (shim, sink) = shim_with_sink();
    let shim = shim.with_node(node_b_credentials());
    let app = shim.clone().router();

    let install = send(
        &app,
        "POST",
        &format!("/api/remote/servers/{UUID}/install"),
        Some(r#"{"successful":true,"reinstall":false}"#),
    )
    .await;
    assert_eq!(install, StatusCode::NO_CONTENT);

    let status = send(
        &app,
        "POST",
        &format!("/api/remote/servers/{UUID}/container/status"),
        Some(r#"{"data":{"previous_state":"starting","new_state":"running"}}"#),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let archive = send(
        &app,
        "POST",
        &format!("/api/remote/servers/{UUID}/archive"),
        Some(r#"{"successful":true}"#),
    )
    .await;
    assert_eq!(archive, StatusCode::NO_CONTENT);

    shim.begin_transfer(TransferRecord {
        uuid: UUID.to_owned(),
        source_node: NODE.to_owned(),
        target_node: NODE_B.to_owned(),
        allocations: Vec::new(),
        backups: Vec::new(),
    });
    let transfer = send_as(
        &app,
        &format!("Bearer {NODE_B}.{SECRET_B}"),
        "POST",
        &format!("/api/remote/servers/{UUID}/transfer/success"),
        None,
    )
    .await;
    assert_eq!(transfer, StatusCode::NO_CONTENT);

    let events = sink.events();
    assert_unique_event_ids(&events);
    assert!(events.iter().any(|event| {
        event.kind() == ShimEventKind::InstallLog
            && event.payload()["server"] == UUID
            && event.payload()["successful"] == true
    }));
    assert!(events.iter().any(|event| {
        event.kind() == ShimEventKind::ContainerStatus
            && event.payload()["server"] == UUID
            && event.payload()["new_state"] == "running"
    }));
    assert!(events.iter().any(|event| {
        event.kind() == ShimEventKind::ArchiveCallback
            && event.payload()["server"] == UUID
            && event.payload()["successful"] == true
    }));
    assert!(events.iter().any(|event| {
        event.kind() == ShimEventKind::TransferCallback
            && event.payload()["server"] == UUID
            && event.payload()["state"] == "success"
    }));
}

#[tokio::test]
async fn backup_and_restore_callbacks_reach_the_sink() {
    let (shim, sink) = shim_with_sink();
    let _backup = shim
        .track_backup(BackupRecord {
            backup_id: "backup-1".to_owned(),
            server_uuid: UUID.to_owned(),
            node_id: shim.node_id().to_owned(),
            schema: "node_local".to_owned(),
            location: "backups/backup-1.tar".to_owned(),
        })
        .await;
    let _restore = shim
        .track_restore(RestoreRecord {
            backup_id: "backup-1".to_owned(),
            server_uuid: UUID.to_owned(),
            node_id: shim.node_id().to_owned(),
        })
        .await;
    let app = shim.router();

    let backup = send(
        &app,
        "POST",
        "/api/remote/backups/backup-1",
        Some(r#"{"successful":true}"#),
    )
    .await;
    assert_eq!(backup, StatusCode::NO_CONTENT);

    let restore = send(
        &app,
        "POST",
        "/api/remote/backups/backup-1/restore",
        Some(r#"{"successful":true}"#),
    )
    .await;
    assert_eq!(restore, StatusCode::NO_CONTENT);

    let events = sink.events();
    assert_unique_event_ids(&events);
    assert!(events.iter().any(|event| {
        event.kind() == ShimEventKind::BackupCallback
            && event.payload()["backup_id"] == "backup-1"
            && event.payload()["successful"] == true
    }));
    assert!(events.iter().any(|event| {
        event.kind() == ShimEventKind::RestoreCallback
            && event.payload()["backup_id"] == "backup-1"
            && event.payload()["successful"] == true
    }));
}

#[tokio::test]
async fn the_shim_exposes_no_panel_facing_activity_route() {
    let (shim, _sink) = shim_with_sink();
    let app = shim.router();

    let status = send_as(
        &app,
        "Bearer node-1.leafnode_read_panelcredential0123456789",
        "POST",
        "/api/v1/nodes/node-1/activity",
        Some(r#"{"events":[]}"#),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
