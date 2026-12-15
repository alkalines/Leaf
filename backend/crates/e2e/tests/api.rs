//! The API flow end to end, against a stack `just e2e` brought up from scratch.
//!
//! Every step is the one a user performs, through real HTTP and real
//! WebSockets: register, log in, read the session, register a node, wait for it
//! to come online, create a server, wait for the worker to provision it, read
//! the stats stream, type into the console, stop and start it, then delete it.
//!
//! The suite talks only to the panel. Nothing here knows that the node behind it
//! is the mock agent, which is what lets the same suite run against real
//! providers later.

use std::time::Duration;

use futures::{SinkExt, StreamExt};
use reqwest::StatusCode;
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

/// How long a step may take before the test names it and fails.
const STEP_TIMEOUT: Duration = Duration::from_secs(60);

/// The base URL the recipe exports.
fn base_url() -> String {
    std::env::var("E2E_API_URL").unwrap_or_else(|_| "http://127.0.0.1:8080".to_owned())
}

/// The WebSocket form of the same URL.
fn ws_url(path: &str) -> String {
    base_url()
        .replacen("http://", "ws://", 1)
        .replacen("https://", "wss://", 1)
        + path
}

/// A panel client: the base URL, the transport, and the session cookie once
/// there is one.
///
/// The cookie travels in an explicit header rather than a cookie jar because the
/// WebSocket requests cannot use a jar, and one mechanism for both keeps the
/// suite honest about what the panel actually receives.
struct Panel {
    http: reqwest::Client,
    cookie: Option<String>,
}

impl Panel {
    fn new() -> Self {
        Self {
            http: reqwest::Client::builder()
                .timeout(STEP_TIMEOUT)
                .build()
                .expect("a client"),
            cookie: None,
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", base_url())
    }

    /// A request with the session attached, when there is one.
    fn request(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        let request = self.http.request(method, self.url(path));

        match &self.cookie {
            Some(cookie) => request.header("cookie", cookie),
            None => request,
        }
    }

    async fn get_json(&self, path: &str) -> Value {
        self.request(reqwest::Method::GET, path)
            .send()
            .await
            .expect("the request reaches the API")
            .json()
            .await
            .expect("a json document")
    }

    async fn post_json(&self, path: &str, body: Value) -> reqwest::Response {
        self.request(reqwest::Method::POST, path)
            .json(&body)
            .send()
            .await
            .expect("the request reaches the API")
    }

    async fn delete(&self, path: &str) -> reqwest::Response {
        self.request(reqwest::Method::DELETE, path)
            .send()
            .await
            .expect("the request reaches the API")
    }

    /// Log in and keep the cookie for every later request.
    async fn login(&mut self, email: &str, password: &str) {
        let response = self
            .post_json(
                "/api/v1/sessions",
                json!({ "email": email, "password": password }),
            )
            .await;

        if response.status() != StatusCode::OK {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            panic!("login failed: {status}: {body}");
        }

        let cookie = response
            .headers()
            .get("set-cookie")
            .expect("a session cookie")
            .to_str()
            .expect("an ascii cookie");

        self.cookie = Some(
            cookie
                .split(';')
                .next()
                .expect("the name=value pair")
                .to_owned(),
        );
    }

    fn cookie(&self) -> &str {
        self.cookie.as_deref().expect("logged in")
    }
}

/// Poll `check` until it answers `Some`, naming `what` when it never does.
async fn wait_for<T, F, Fut>(what: &str, mut check: F) -> T
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Option<T>>,
{
    let deadline = tokio::time::Instant::now() + STEP_TIMEOUT;

    loop {
        if let Some(value) = check().await {
            return value;
        }

        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for {what}"
        );

        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

#[tokio::test]
async fn the_whole_api_flow_works_against_a_fresh_stack() {
    let mut panel = Panel::new();

    // Health first: the recipe already waited for it, but a suite that starts by
    // proving the process answers fails with a clear message instead of a
    // connection error inside a later step.
    wait_for("the API health endpoint", || {
        let http = panel.http.clone();

        async move {
            let response = http
                .get(format!("{}/api/v1/health", base_url()))
                .send()
                .await
                .ok()?;

            response.status().is_success().then_some(())
        }
    })
    .await;

    // Registration: the first account of a clean database administers the panel,
    // which the node step needs.
    let email = "owner@example.com";
    let password = "correct horse battery staple";
    let registered = panel
        .post_json(
            "/api/v1/users",
            json!({ "email": email, "password": password }),
        )
        .await;

    assert_eq!(
        registered.status(),
        StatusCode::CREATED,
        "registration succeeds"
    );
    let account: Value = registered.json().await.expect("an account document");
    assert_eq!(account["email"], email);
    assert_eq!(account["is_admin"], true, "the first account administers");

    panel.login(email, password).await;

    // The session round trip.
    let me = panel.get_json("/api/v1/users/me").await;
    assert_eq!(me["email"], email);

    // A node, which the worker's heartbeat is what turns online.
    let node = panel
        .post_json(
            "/api/v1/nodes",
            json!({
                // The name is the certificate the agent serves; the hostname is
                // where the panel dials it. Both stack pieces share a container,
                // so the address is loopback.
                "name": "agent",
                "hostname": "127.0.0.1",
                "port": 7171,
                "location": "e2e",
            }),
        )
        .await;
    assert_eq!(node.status(), StatusCode::CREATED, "the node is registered");
    let node: Value = node.json().await.expect("a node document");
    let node_id = node["id"].as_str().expect("a node id").to_owned();

    wait_for("the node to come online", || {
        let panel = &panel;
        let path = format!("/api/v1/nodes/{node_id}");

        async move {
            let response = panel
                .request(reqwest::Method::GET, &path)
                .send()
                .await
                .ok()?;
            let node: Value = response.json().await.ok()?;

            (node["status"] == "online").then_some(node)
        }
    })
    .await;

    // A server on that node, which the worker provisions against the agent.
    let created = panel
        .post_json(
            "/api/v1/servers",
            json!({
                "node_id": node_id,
                "name": "e2e-server",
                "kind": "container",
                "cores": 2,
                "memory_mb": 1024,
                "disk_gb": 10,
                "image": "images:alpine/3.22",
            }),
        )
        .await;

    assert_eq!(
        created.status(),
        StatusCode::ACCEPTED,
        "creation is accepted, not completed"
    );
    let server: Value = created.json().await.expect("a server document");
    let server_id = server["id"].as_str().expect("a server id").to_owned();
    assert_eq!(server["status"], "provisioning");

    wait_for("the server to be running", || {
        let panel = &panel;
        let path = format!("/api/v1/servers/{server_id}");

        async move {
            let response = panel
                .request(reqwest::Method::GET, &path)
                .send()
                .await
                .ok()?;
            let server: Value = response.json().await.ok()?;

            (server["status"] == "running").then_some(server)
        }
    })
    .await;

    // The stats stream: the owner receives readings while it is open.
    let mut stats = connect(
        &format!("/api/v1/servers/{server_id}/stats/stream"),
        panel.cookie(),
    )
    .await;
    let frame = tokio::time::timeout(STEP_TIMEOUT, stats.next())
        .await
        .expect("a stats frame arrives")
        .expect("the stream stays open")
        .expect("a websocket frame");
    let Message::Text(text) = frame else {
        panic!("expected a stats frame, got {frame:?}");
    };
    let reading: Value = serde_json::from_str(&text).expect("a stats document");
    assert_eq!(reading["memory_limit_mb"], 1024, "{reading}");
    drop(stats);

    // The console: what the owner types comes back.
    let mut console = connect(
        &format!("/api/v1/servers/{server_id}/console"),
        panel.cookie(),
    )
    .await;
    console
        .send(Message::Text("hello from e2e".into()))
        .await
        .expect("the console frame is sent");
    let echoed = tokio::time::timeout(STEP_TIMEOUT, console.next())
        .await
        .expect("the echo arrives")
        .expect("the stream stays open")
        .expect("a websocket frame");
    assert_eq!(
        echoed,
        Message::Binary(b"hello from e2e".to_vec().into()),
        "the console echoes the input"
    );
    drop(console);

    // Power: stop, then start again, and each appears in the history.
    for (action, expected) in [("stop", "stopped"), ("start", "running")] {
        let response = panel
            .post_json(
                &format!("/api/v1/servers/{server_id}/power-actions"),
                json!({ "action": action }),
            )
            .await;

        assert_eq!(
            response.status(),
            StatusCode::ACCEPTED,
            "{action} is accepted"
        );

        wait_for(&format!("the server to be {expected}"), || {
            let panel = &panel;
            let path = format!("/api/v1/servers/{server_id}");

            async move {
                let response = panel
                    .request(reqwest::Method::GET, &path)
                    .send()
                    .await
                    .ok()?;
                let server: Value = response.json().await.ok()?;

                (server["status"] == expected).then_some(())
            }
        })
        .await;
    }

    let history = panel
        .get_json(&format!("/api/v1/servers/{server_id}/power-actions"))
        .await;
    let actions: Vec<&str> = history
        .as_array()
        .expect("a history list")
        .iter()
        .filter_map(|record| record["action"].as_str())
        .collect();
    assert_eq!(actions, ["stop", "start"], "{history}");

    // Deletion: accepted, then the record is gone.
    let deleted = panel.delete(&format!("/api/v1/servers/{server_id}")).await;
    assert_eq!(deleted.status(), StatusCode::ACCEPTED);

    wait_for("the server to be gone", || {
        let panel = &panel;
        let path = format!("/api/v1/servers/{server_id}");

        async move {
            let response = panel
                .request(reqwest::Method::GET, &path)
                .send()
                .await
                .ok()?;

            (response.status() == StatusCode::NOT_FOUND).then_some(())
        }
    })
    .await;

    // The node can go now that nothing hosts it.
    let removed = panel.delete(&format!("/api/v1/nodes/{node_id}")).await;
    assert_eq!(
        removed.status(),
        StatusCode::NO_CONTENT,
        "the node is removable once its servers are gone"
    );
}

/// Open a WebSocket with the session cookie the panel issued.
async fn connect(
    path: &str,
    cookie: &str,
) -> tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>> {
    let mut request =
        tokio_tungstenite::tungstenite::client::IntoClientRequest::into_client_request(ws_url(
            path,
        ))
        .expect("a websocket request");
    request
        .headers_mut()
        .insert("cookie", cookie.parse().expect("a valid cookie header"));

    let (stream, response) = tokio_tungstenite::connect_async(request)
        .await
        .expect("the upgrade succeeds");
    assert_eq!(
        response.status(),
        StatusCode::SWITCHING_PROTOCOLS,
        "the server upgrades the connection"
    );

    stream
}
