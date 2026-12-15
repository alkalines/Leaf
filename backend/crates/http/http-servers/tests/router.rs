//! Router tests: owner-only visibility, refused strangers, power actions, and a
//! real WebSocket round trip for the stats stream and the console.

use std::net::SocketAddr;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use domain_nodes::NodeRepository;
use domain_servers::{Server, ServerKind, ServerRepository, ServerSpec};
use futures::{SinkExt, StreamExt};
use http_core::testing::Harness;
use leaf_kernel::id::{NodeId, ServerId, UserId};
use tokio_tungstenite::tungstenite::Message;
use tower::ServiceExt;
use tower_sessions::SessionManagerLayer;

/// The app as `bins/api` assembles it.
fn app(harness: &Harness) -> Router {
    Router::new()
        .merge(http_sessions::router())
        .merge(http_users::router())
        .merge(http_servers::router())
        .layer(SessionManagerLayer::new(harness.store.clone()))
        .with_state(harness.state.clone())
}

async fn send(app: &Router, request: Request<Body>) -> Response {
    app.clone()
        .oneshot(request)
        .await
        .expect("the router answers")
}

async fn login(app: &Router, email: &str, password: &str) -> String {
    let body = format!(r#"{{"email":"{email}","password":"{password}"}}"#);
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

fn spec() -> ServerSpec {
    ServerSpec::builder()
        .cores(2)
        .memory_mb(1024)
        .disk_gb(10)
        .image("images:alpine/3.22")
        .build()
        .expect("a valid spec")
}

/// A running server with a provider id, as provisioning leaves it.
fn provisioned(owner: UserId, node: NodeId, name: &str) -> Server {
    let mut server = Server::new(
        ServerId::new(),
        owner,
        node,
        name.to_owned(),
        ServerKind::Container,
        spec(),
    )
    .expect("a valid server");
    server.set_provider_id(Some("fake-container".to_owned()));
    server.mark_running().expect("a provisioning server runs");

    server
}

/// Two accounts, one node, and one server owned by the first account.
struct Fixture {
    harness: Harness,
    node: NodeId,
    owner: String,
    stranger: String,
    server: ServerId,
}

async fn fixture() -> Fixture {
    // The fake gateway answers for exactly one node, so the node the test
    // registers is the one the harness was built for.
    let node_id = NodeId::new();
    let harness = Harness::new(node_id);
    let app = app(&harness);

    harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    let owner = harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    harness
        .state
        .auth
        .register("stranger@example.com", "pw")
        .await
        .expect("registers");

    let node = domain_nodes::Node::new(
        node_id,
        "node-a".to_owned(),
        "10.0.0.5".to_owned(),
        7171,
        "rack-a".to_owned(),
        domain_nodes::NodeStatus::Online,
    )
    .expect("a valid node");
    harness.nodes.create(&node).await.expect("stored");

    let server = provisioned(owner.id(), node.id(), "mine");
    harness.servers.create(&server).await.expect("stored");

    Fixture {
        node: node.id(),
        owner: login(&app, "owner@example.com", "pw").await,
        stranger: login(&app, "stranger@example.com", "pw").await,
        server: server.id(),
        harness,
    }
}

/// Serve the router on a free port, for the WebSocket tests that need a real
/// connection: an upgrade handler never runs under `oneshot`.
async fn serve(harness: &Harness) -> SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a free port");
    let address = listener.local_addr().expect("a bound address");
    let app = app(harness);

    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    address
}

async fn connect(
    address: SocketAddr,
    path: &str,
    cookie: &str,
) -> tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>> {
    let request = tokio_tungstenite::tungstenite::client::IntoClientRequest::into_client_request(
        format!("ws://{address}{path}"),
    )
    .expect("a websocket request");
    let mut request = request;
    request
        .headers_mut()
        .insert("cookie", cookie.parse().expect("a valid cookie header"));

    tokio_tungstenite::connect_async(request)
        .await
        .expect("the upgrade succeeds")
        .0
}

#[tokio::test]
async fn the_owner_lists_only_their_servers() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .uri("/api/v1/servers")
            .header("cookie", &fixture.owner)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);

    let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let page: serde_json::Value = serde_json::from_slice(&body).expect("a page document");
    let items = page["data"].as_array().expect("a list");

    assert_eq!(items.len(), 1, "{page}");
    assert_eq!(items[0]["name"], "mine");
}

#[tokio::test]
async fn a_stranger_reading_a_server_gets_404() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/servers/{}", fixture.server))
            .header("cookie", &fixture.stranger)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_power_action_is_accepted_and_appears_in_the_history() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/power-actions", fixture.server))
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"action":"stop"}"#))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::ACCEPTED);

    let history = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/servers/{}/power-actions", fixture.server))
            .header("cookie", &fixture.owner)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(history.status(), StatusCode::OK);

    let body = axum::body::to_bytes(history.into_body(), 64 * 1024)
        .await
        .expect("a readable body");
    let records: serde_json::Value = serde_json::from_slice(&body).expect("a history document");

    assert_eq!(records[0]["action"], "stop", "{records}");
    assert_eq!(records[0]["status"], "requested", "{records}");
}

#[tokio::test]
async fn an_action_outside_the_set_is_422() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri(format!("/api/v1/servers/{}/power-actions", fixture.server))
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"action":"explode"}"#))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        response
            .headers()
            .get("content-type")
            .expect("a problem document"),
        "application/problem+json"
    );
}

#[tokio::test]
async fn creating_a_server_returns_202_and_enqueues_provisioning() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let body = format!(
        r#"{{"node_id":"{}","name":"second","kind":"container","cores":1,"memory_mb":512,"disk_gb":5,"image":"images:alpine/3.22"}}"#,
        fixture.node
    );
    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/servers")
            .header("cookie", &fixture.owner)
            .header("content-type", "application/json")
            .body(Body::from(body))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::ACCEPTED);

    let enqueued = fixture.harness.jobs.enqueued();
    assert_eq!(enqueued.len(), 1, "{enqueued:?}");
    assert!(matches!(
        enqueued[0],
        domain_servers::job::Job::Provision { .. }
    ));
}

#[tokio::test]
async fn the_owner_receives_stats_frames() {
    let fixture = fixture().await;
    let address = serve(&fixture.harness).await;

    let mut socket = connect(
        address,
        &format!("/api/v1/servers/{}/stats/stream", fixture.server),
        &fixture.owner,
    )
    .await;

    let frame = tokio::time::timeout(Duration::from_secs(5), socket.next())
        .await
        .expect("a frame arrives")
        .expect("the stream stays open")
        .expect("a websocket frame");

    let Message::Text(text) = frame else {
        panic!("expected text, got {frame:?}");
    };
    let stats: serde_json::Value = serde_json::from_str(&text).expect("a stats document");

    assert_eq!(stats["memory_limit_mb"], 1024, "{stats}");
    assert_eq!(stats["cpu_centi"], 25, "{stats}");
}

#[tokio::test]
async fn the_console_echoes_what_the_owner_types() {
    let fixture = fixture().await;
    let address = serve(&fixture.harness).await;

    let mut socket = connect(
        address,
        &format!("/api/v1/servers/{}/console", fixture.server),
        &fixture.owner,
    )
    .await;
    socket
        .send(Message::Text("echo me".into()))
        .await
        .expect("the frame is sent");

    let frame = tokio::time::timeout(Duration::from_secs(5), socket.next())
        .await
        .expect("an echo arrives")
        .expect("the stream stays open")
        .expect("a websocket frame");

    assert_eq!(frame, Message::Binary(b"echo me".to_vec().into()));
}

#[tokio::test]
async fn a_stranger_cannot_open_the_console() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let response = send(
        &app,
        Request::builder()
            .uri(format!("/api/v1/servers/{}/console", fixture.server))
            .header("cookie", &fixture.stranger)
            .header("connection", "upgrade")
            .header("upgrade", "websocket")
            .header("sec-websocket-version", "13")
            .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==")
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}
