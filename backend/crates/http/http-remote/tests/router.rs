//! The retired `/api/remote/*` daemon bearer routes answer not found.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use domain_nodes::{Node, NodeRepository as _, NodeStatus};
use http_core::testing::Harness;
use leaf_kernel::id::NodeId;
use tower::ServiceExt;
use tower_sessions::SessionManagerLayer;

fn app(harness: &Harness) -> Router {
    Router::new()
        .merge(http_sessions::router())
        .merge(http_users::router())
        .merge(http_servers::router())
        .merge(http_remote::router())
        .layer(SessionManagerLayer::new(harness.store.clone()))
        .with_state(harness.state.clone())
}

#[tokio::test]
async fn the_retired_daemon_bearer_routes_answer_not_found() {
    let known = NodeId::new();
    let harness = Harness::new(known);
    let node = Node::new(
        known,
        "node-a".to_owned(),
        "10.0.0.5".to_owned(),
        7171,
        "rack".to_owned(),
        NodeStatus::Online,
    )
    .expect("a valid node");
    harness.nodes.create(&node).await.expect("stored");
    let credential = harness
        .state
        .nodes
        .rotate_credential(known)
        .await
        .expect("a credential");
    let authorization = format!("Bearer node-a.{}", credential.token);
    let app = app(&harness);
    let uuid = "6a1c1f1e-0000-4000-8000-0000000000b1";

    for (method, uri) in [
        ("GET", "/api/remote/servers".to_owned()),
        ("POST", "/api/remote/servers/reset".to_owned()),
        ("GET", format!("/api/remote/servers/{uuid}")),
        ("GET", format!("/api/remote/servers/{uuid}/install")),
        ("POST", format!("/api/remote/servers/{uuid}/install")),
        ("POST", format!("/api/remote/servers/{uuid}/archive")),
        ("POST", format!("/api/remote/servers/{uuid}/transfer/start")),
        (
            "POST",
            format!("/api/remote/servers/{uuid}/container/status"),
        ),
        ("POST", "/api/remote/activity".to_owned()),
        ("POST", "/api/remote/sftp/auth".to_owned()),
        ("GET", format!("/api/remote/backups/{uuid}")),
        ("POST", format!("/api/remote/backups/{uuid}")),
        ("POST", format!("/api/remote/backups/{uuid}/restore")),
    ] {
        let request = Request::builder()
            .method(method)
            .uri(&uri)
            .header("authorization", &authorization)
            .header("content-type", "application/json")
            .body(Body::from("{}"))
            .expect("a valid request");
        let response = app
            .clone()
            .oneshot(request)
            .await
            .expect("the router answers");
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{method} {uri}");
    }
}

#[test]
fn the_document_exposes_no_remote_paths() {
    let document = serde_json::to_value(http_remote::document()).expect("serializes");
    let paths = document["paths"].as_object().expect("paths");
    assert!(
        paths.keys().all(|path| !path.starts_with("/api/remote")),
        "retired remote paths remain in the document: {paths:?}"
    );
}
