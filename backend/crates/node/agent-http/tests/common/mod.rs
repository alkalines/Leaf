#![allow(dead_code)]

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;

use agent_api::{ActionRequest, ActionResponse};
use agent_core::mock::MockProvider;
use agent_core::{NodeDiagnostics, NodeStats, NodeSystemInfo, ProviderRegistry};
use agent_http::{
    ActionServer, ControlTls, NodeE2ee, NodeIdentity, NodeSystemSource, serve_control,
};
use leaf_kernel::clock::{Clock as _, SystemClock};
use pki::CertificateAuthority;
use pq_envelope::{IdentityKeypair, Session, SessionCache};
use serde_json::Value;
use tempfile::TempDir;
use tokio::net::TcpListener;

/// A generated CA with a node certificate for `localhost` and a panel client
/// certificate.
pub struct TestPki {
    pub dir: TempDir,
    pub ca: CertificateAuthority,
}

impl TestPki {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().expect("a temporary pki directory");
        let ca = CertificateAuthority::init(dir.path()).expect("the test CA");
        ca.issue_panel_client_cert("panel").expect("the panel cert");
        ca.issue_node_cert("localhost").expect("the node cert");
        Self { dir, ca }
    }

    pub fn ca_pem(&self) -> String {
        self.ca.ca_pem().to_owned()
    }

    pub fn identity_pem(&self, name: &str) -> String {
        let cert = std::fs::read_to_string(self.dir.path().join(format!("{name}.pem")))
            .expect("the certificate");
        let key = std::fs::read_to_string(self.dir.path().join(format!("{name}-key.pem")))
            .expect("the key");
        format!("{cert}{key}")
    }

    pub fn control_tls(&self) -> ControlTls {
        ControlTls::from_paths(
            &self.dir.path().join("localhost.pem"),
            &self.dir.path().join("localhost-key.pem"),
            &self.dir.path().join("ca.pem"),
        )
        .expect("the control TLS material")
    }
}

/// A deterministic host system source for tests.
pub struct TestSystem;

impl NodeSystemSource for TestSystem {
    fn system_info(&self) -> NodeSystemInfo {
        NodeSystemInfo::default()
    }

    fn addresses(&self) -> Vec<String> {
        Vec::new()
    }

    fn diagnostics(&self) -> NodeDiagnostics {
        NodeDiagnostics::default()
    }
}

pub fn empty_stats() -> NodeStats {
    NodeStats {
        cpu_percent: 0.0,
        memory_used_mb: 0,
        memory_total_mb: 0,
        disk_used_gb: 0,
        disk_total_gb: 0,
        rx_bytes: 0,
        tx_bytes: 0,
        storage_pools: Vec::new(),
    }
}

pub fn mock_registry_with_provider() -> (Arc<ProviderRegistry>, Arc<MockProvider>) {
    let provider = Arc::new(MockProvider::every_kind());
    let mut registry = ProviderRegistry::new();
    registry
        .register_with_capabilities(Arc::clone(&provider))
        .expect("the mock provider registers");
    (Arc::new(registry), provider)
}

pub fn mock_registry() -> Arc<ProviderRegistry> {
    mock_registry_with_provider().0
}

pub fn identity() -> NodeIdentity {
    NodeIdentity {
        node_id: "localhost".to_owned(),
        software_versions: BTreeMap::from([("agent".to_owned(), "test".to_owned())]),
    }
}

pub fn mock_server() -> Arc<ActionServer> {
    Arc::new(ActionServer::new(
        mock_registry(),
        identity(),
        Arc::new(empty_stats),
        Arc::new(TestSystem),
    ))
}

/// One panel and node identity pair for an E2EE-enabled test server.
pub struct E2eeFixture {
    pub panel: IdentityKeypair,
    pub node: IdentityKeypair,
}

impl E2eeFixture {
    pub fn new() -> Self {
        Self {
            panel: IdentityKeypair::generate().expect("panel identity"),
            node: IdentityKeypair::generate().expect("node identity"),
        }
    }

    pub fn server(&self) -> Arc<ActionServer> {
        Arc::new(
            ActionServer::new(
                mock_registry(),
                identity(),
                Arc::new(empty_stats),
                Arc::new(TestSystem),
            )
            .with_e2ee(Arc::new(NodeE2ee::new(
                "localhost",
                Arc::new(self.node.clone()),
                self.panel.public(),
                Arc::new(SessionCache::default()),
                Arc::new(SystemClock),
            ))),
        )
    }
}

pub async fn handshake(client: &reqwest::Client, addr: SocketAddr, e2ee: &E2eeFixture) -> Session {
    let now_ms = SystemClock.now().as_millisecond();
    let (hello, pending) =
        pq_envelope::initiate(&e2ee.panel, &e2ee.node.public(), "localhost", now_ms)
            .expect("a hello");
    let response = client
        .post(format!("https://localhost:{}/v1/session", addr.port()))
        .json(&hello)
        .send()
        .await
        .expect("the handshake completes");
    assert_eq!(response.status(), 200, "the handshake is accepted");
    let reply: pq_envelope::Reply = response.json().await.expect("a reply");
    pending
        .finish(&reply, &e2ee.node.public(), now_ms)
        .expect("a session")
}

pub async fn sealed_action(
    client: &reqwest::Client,
    addr: SocketAddr,
    session: &Session,
    action: &str,
    data: Value,
) -> (u16, ActionResponse) {
    let now_ms = SystemClock.now().as_millisecond();
    let request_id = pq_envelope::new_request_id();
    let body = serde_json::to_vec(&ActionRequest::new(action, data)).expect("request json");
    let envelope = session
        .seal(&request_id, &body, now_ms)
        .expect("a sealed request");
    let response = client
        .post(format!("https://localhost:{}/v1/actions", addr.port()))
        .header("content-type", "application/json")
        .body(envelope.to_json().expect("envelope json"))
        .send()
        .await
        .expect("the request completes");
    let status = response.status().as_u16();
    let body = response.bytes().await.expect("body");
    let response_envelope = pq_envelope::Envelope::from_json(&body).expect("a response envelope");
    let opened = session
        .open_response(
            &response_envelope,
            &request_id,
            SystemClock.now().as_millisecond(),
        )
        .expect("an opened response");
    let answer = ActionResponse::from_json(&opened.plaintext).expect("an action envelope");
    (status, answer)
}

pub async fn call_action(server: &Arc<ActionServer>, action: &str, data: Value) -> ActionResponse {
    server.dispatch(&ActionRequest::new(action, data)).await
}

pub async fn start_control(server: Arc<ActionServer>, tls: ControlTls) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("local addr");
    let router = server.router();
    tokio::spawn(async move {
        let _ = serve_control(listener, router, tls).await;
    });
    addr
}

pub fn mtls_client(addr: SocketAddr, ca_pem: &str, identity_pem: Option<&str>) -> reqwest::Client {
    let mut builder = reqwest::Client::builder()
        .add_root_certificate(reqwest::Certificate::from_pem(ca_pem.as_bytes()).expect("CA"))
        .resolve("localhost", addr);
    if let Some(identity_pem) = identity_pem {
        builder = builder
            .identity(reqwest::Identity::from_pem(identity_pem.as_bytes()).expect("identity"));
    }
    builder.build().expect("the client")
}
