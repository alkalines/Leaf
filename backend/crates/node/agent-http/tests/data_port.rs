mod common;

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use agent_api::{
    DataEndpoint, DataPortTicket, DataRoots, DataTlsMode, IncusConfig, NodeConfig, Operation,
    OperationOutcome, RelayPolicy, WingsConfig, WriteFileRequest,
};
use agent_core::backups::BackupProvider;
use agent_core::console::{ConsoleProvider, VncSession};
use agent_core::exec::ExecProvider;
use agent_core::files::FileProvider;
use agent_core::lifecycle::LifecycleProvider;
use agent_core::media::MediaProvider;
use agent_core::network::NetworkProvider;
use agent_core::passthrough::PassthroughProvider;
use agent_core::provider::{
    ConsoleSession, ExternalId, InstanceProvider, PowerAction, ProgressSink,
};
use agent_core::storage::StorageProvider;
use agent_core::transfer::TransferProvider;
use agent_core::{
    InstanceKind, InstanceSpec, InstanceState, InstanceStats, ProviderRegistry, TicketManager,
};
use agent_http::{ActionServer, NodeE2ee, RunningDataPort, start_data_port};
use async_trait::async_trait;
use axum::Router;
use futures::{SinkExt, StreamExt};
use leaf_kernel::clock::{Clock as _, SystemClock};
use leaf_kernel::error::DomainError;
use pq_envelope::{Envelope, SessionCache, new_request_id, open_stream};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::Message;

async fn next_text<S>(socket: &mut tokio_tungstenite::WebSocketStream<S>) -> String
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    loop {
        let message = socket.next().await.expect("a message").expect("ok");
        match message {
            Message::Text(text) => return text.as_str().to_owned(),
            Message::Binary(bytes) => return String::from_utf8_lossy(&bytes).into_owned(),
            _ => {}
        }
    }
}

struct Fixture {
    _root: TempDir,
    server: Arc<ActionServer>,
    data_port: RunningDataPort,
    addr: SocketAddr,
}

impl Fixture {
    async fn external() -> Self {
        let root = tempfile::tempdir().expect("a temp root");
        let server = Arc::new(
            ActionServer::new(
                common::mock_registry(),
                common::identity(),
                Arc::new(common::empty_stats),
                Arc::new(common::TestSystem),
            )
            .with_container_root(root.path().join("container-root"))
            .with_wings_config_path(root.path().join("etc/config.yml"))
            .with_ticket_manager(Arc::new(TicketManager::new(
                "node-secret",
                Arc::new(SystemClock),
            ))),
        );
        let endpoint = DataEndpoint {
            public_base_url: "http://127.0.0.1:0".to_owned(),
            console_url: None,
            files_url: None,
            listen_address: "127.0.0.1:0".to_owned(),
            tls: DataTlsMode::External,
            certificate_path: None,
            key_path: None,
            relay_policy: RelayPolicy::Fallback,
        };
        let data_port = start_data_port(Arc::clone(&server), &endpoint, None)
            .await
            .expect("the data port starts");
        let addr = data_port.addr;
        let mut config = node_config(&root, endpoint);
        config.data_endpoint.public_base_url = format!("http://127.0.0.1:{}", addr.port());
        configure(&server, &config).await;
        Self {
            _root: root,
            server,
            data_port,
            addr,
        }
    }
}

fn node_config(root: &TempDir, data_endpoint: DataEndpoint) -> NodeConfig {
    let base = root.path().join("base");
    NodeConfig {
        node_id: "node-1".to_owned(),
        name: "Node One".to_owned(),
        hostname: "node-1".to_owned(),
        port: 7171,
        scheme: "https".to_owned(),
        behind_proxy: false,
        daemon_listen_port: 8082,
        daemon_connect_port: 8082,
        daemon_sftp_port: 2022,
        sftp_alias: None,
        base_directory: base.to_string_lossy().into_owned(),
        data_roots: DataRoots {
            volumes: base.join("volumes").to_string_lossy().into_owned(),
            backups: base.join("backups").to_string_lossy().into_owned(),
            archives: base.join("archives").to_string_lossy().into_owned(),
            temp: base.join("tmp").to_string_lossy().into_owned(),
            media: base.join("media").to_string_lossy().into_owned(),
        },
        data_endpoint,
        allowed_storage_parents: Vec::new(),
        storage_locations: Vec::new(),
        upload_size_bytes: 0,
        public: false,
        description: None,
        tags: Vec::new(),
        incus: IncusConfig::default(),
        wings: WingsConfig {
            api_address: "127.0.0.1:8082".to_owned(),
            settings: BTreeMap::new(),
        },
    }
}

async fn configure(server: &Arc<ActionServer>, config: &NodeConfig) {
    common::call_action(
        server,
        "node.configure",
        serde_json::to_value(config).expect("serializes"),
    )
    .await
    .into_result()
    .expect("the node configures");
}

async fn create_mock_instance(server: &Arc<ActionServer>) -> String {
    let answer = common::call_action(
        server,
        "instance.create",
        json!({
            "server_id": "srv-1",
            "spec": {
                "kind": "game",
                "cores": 1,
                "memory_mb": 512,
                "disk_gb": 5,
                "image": "pelican:vanilla",
            },
        }),
    )
    .await;
    let data = answer.into_result().expect("an operation handle");
    let id = serde_json::from_value::<agent_api::OperationHandle>(data)
        .expect("a handle")
        .operation_id;
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let answer =
                common::call_action(server, "node.operation", json!({ "operation_id": id })).await;
            if let Ok(data) = answer.into_result() {
                let operation: Operation = serde_json::from_value(data).expect("an operation");
                if let Some(OperationOutcome::Succeeded { data }) = operation.outcome {
                    return data["provider_id"]
                        .as_str()
                        .expect("a provider id")
                        .to_owned();
                }
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the create finishes")
}

async fn ticket(server: &Arc<ActionServer>, action: &str, data: Value) -> DataPortTicket {
    let answer = common::call_action(server, action, data).await;
    let data = answer.into_result().expect("a ticket");
    serde_json::from_value(data).expect("a data port ticket")
}

#[tokio::test]
async fn a_console_session_echoes_over_the_data_port() {
    let fixture = Fixture::external().await;
    let provider_id = create_mock_instance(&fixture.server).await;
    let ticket = ticket(
        &fixture.server,
        "instance.console_ticket",
        json!({ "provider_id": provider_id, "vnc": false }),
    )
    .await;

    let (mut socket, _) = tokio_tungstenite::connect_async(&ticket.url)
        .await
        .expect("the console opens");
    socket
        .send(Message::text("hello\n"))
        .await
        .expect("the input is sent");
    let output = next_text(&mut socket).await;

    assert!(output.contains("hello"), "{output}");
    fixture.data_port.shutdown().await;
}

struct VncProvider {
    upstream_port: u16,
}

#[async_trait]
impl InstanceProvider for VncProvider {
    fn kinds(&self) -> &[InstanceKind] {
        &[InstanceKind::Vm]
    }

    async fn create(
        &self,
        _spec: InstanceSpec,
        _progress: Box<dyn ProgressSink>,
    ) -> Result<ExternalId, DomainError> {
        Err(DomainError::unsupported("create"))
    }
    async fn delete(&self, _id: &ExternalId) -> Result<(), DomainError> {
        Err(DomainError::not_found("instance"))
    }

    async fn power(&self, _id: &ExternalId, _action: PowerAction) -> Result<(), DomainError> {
        Err(DomainError::not_found("instance"))
    }

    async fn status(&self, _id: &ExternalId) -> Result<InstanceState, DomainError> {
        Ok(InstanceState::Running)
    }

    async fn stats(&self, _id: &ExternalId) -> Result<InstanceStats, DomainError> {
        Err(DomainError::unsupported("stats"))
    }

    async fn console(&self, _id: &ExternalId) -> Result<ConsoleSession, DomainError> {
        Err(DomainError::unsupported("console"))
    }
}

#[async_trait]
impl ConsoleProvider for VncProvider {
    fn supports_vnc(&self) -> bool {
        true
    }

    async fn open_vnc(&self, id: &ExternalId, keymap: &str) -> Result<VncSession, DomainError> {
        Ok(VncSession {
            provider_id: id.clone(),
            host: "127.0.0.1".to_owned(),
            port: self.upstream_port,
            password: "pw".to_owned(),
            keymap: keymap.to_owned(),
            websocket_path: Some("/".to_owned()),
        })
    }
}

impl MediaProvider for VncProvider {}
impl StorageProvider for VncProvider {}
impl LifecycleProvider for VncProvider {}
impl NetworkProvider for VncProvider {}
impl PassthroughProvider for VncProvider {}
impl ExecProvider for VncProvider {}
impl FileProvider for VncProvider {}
impl BackupProvider for VncProvider {}
impl TransferProvider for VncProvider {}

async fn echo_socket(mut socket: axum::extract::ws::WebSocket) {
    use axum::extract::ws::Message as WsMessage;
    while let Some(Ok(message)) = socket.recv().await {
        match message {
            WsMessage::Text(text) => {
                if socket.send(WsMessage::Text(text)).await.is_err() {
                    break;
                }
            }
            WsMessage::Binary(bytes) => {
                if socket.send(WsMessage::Binary(bytes)).await.is_err() {
                    break;
                }
            }
            WsMessage::Close(_) => break,
            _ => {}
        }
    }
}

#[tokio::test]
async fn a_vnc_session_proxies_through_the_data_port() {
    let upstream = Router::new().route(
        "/",
        axum::routing::get(|ws: axum::extract::WebSocketUpgrade| async move {
            ws.on_upgrade(echo_socket)
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let upstream_port = listener.local_addr().expect("addr").port();
    tokio::spawn(async move {
        let _ = axum::serve(listener, upstream).await;
    });

    let root = tempfile::tempdir().expect("a temp root");
    let mut registry = ProviderRegistry::new();
    registry
        .register_with_capabilities(Arc::new(VncProvider { upstream_port }))
        .expect("registers");
    let server = Arc::new(
        ActionServer::new(
            Arc::new(registry),
            common::identity(),
            Arc::new(common::empty_stats),
            Arc::new(common::TestSystem),
        )
        .with_container_root(root.path().join("container-root"))
        .with_wings_config_path(root.path().join("etc/config.yml"))
        .with_ticket_manager(Arc::new(TicketManager::new(
            "node-secret",
            Arc::new(SystemClock),
        ))),
    );
    let endpoint = DataEndpoint {
        public_base_url: "http://127.0.0.1:0".to_owned(),
        console_url: None,
        files_url: None,
        listen_address: "127.0.0.1:0".to_owned(),
        tls: DataTlsMode::External,
        certificate_path: None,
        key_path: None,
        relay_policy: RelayPolicy::Fallback,
    };
    let data_port = start_data_port(Arc::clone(&server), &endpoint, None)
        .await
        .expect("the data port starts");
    let addr = data_port.addr;
    let mut config = node_config(&root, endpoint);
    config.data_endpoint.public_base_url = format!("http://127.0.0.1:{}", addr.port());
    configure(&server, &config).await;

    let ticket = ticket(
        &server,
        "instance.console_ticket",
        json!({ "provider_id": "vm-1", "vnc": true }),
    )
    .await;
    let (mut socket, _) = tokio_tungstenite::connect_async(&ticket.url)
        .await
        .expect("the VNC socket opens");
    socket
        .send(Message::text("ping"))
        .await
        .expect("the frame is sent");
    let echoed = next_text(&mut socket).await;

    assert_eq!(echoed, "ping");
    data_port.shutdown().await;
}

#[tokio::test]
async fn a_file_round_trips_through_the_data_port() {
    let fixture = Fixture::external().await;
    let provider_id = create_mock_instance(&fixture.server).await;

    let upload = ticket(
        &fixture.server,
        "instance.file_ticket",
        json!({
            "provider_id": provider_id,
            "action": "upload",
            "path": "/hello.txt",
        }),
    )
    .await;
    let client = reqwest::Client::new();
    let response = client
        .post(&upload.url)
        .body("hello world")
        .send()
        .await
        .expect("the upload completes");
    assert_eq!(response.status(), 200);

    let download = ticket(
        &fixture.server,
        "instance.file_ticket",
        json!({
            "provider_id": provider_id,
            "action": "download",
            "path": "/hello.txt",
        }),
    )
    .await;
    let response = client
        .get(&download.url)
        .send()
        .await
        .expect("the download completes");
    assert_eq!(response.status(), 200);
    assert_eq!(
        response.bytes().await.expect("the body").as_ref(),
        b"hello world"
    );
    fixture.data_port.shutdown().await;
}

#[tokio::test]
async fn the_data_port_refuses_a_missing_ticket_and_actions() {
    let fixture = Fixture::external().await;
    let provider_id = create_mock_instance(&fixture.server).await;
    let client = reqwest::Client::new();

    let missing_file = client
        .get(format!(
            "http://127.0.0.1:{}/v1/files/{provider_id}/download?path=/hello.txt",
            fixture.addr.port()
        ))
        .send()
        .await
        .expect("the request completes");
    assert_eq!(missing_file.status(), 403);

    let missing_console = client
        .get(format!(
            "http://127.0.0.1:{}/v1/console/{provider_id}",
            fixture.addr.port()
        ))
        .send()
        .await
        .expect("the request completes");
    assert!(
        missing_console.status() == 400 || missing_console.status() == 403,
        "{}",
        missing_console.status()
    );

    let action = client
        .post(format!(
            "http://127.0.0.1:{}/v1/actions",
            fixture.addr.port()
        ))
        .json(&json!({ "action": "node.info", "data": {} }))
        .send()
        .await
        .expect("the request completes");
    assert_ne!(action.status(), 200);
    fixture.data_port.shutdown().await;
}

async fn direct_fixture() -> (
    TempDir,
    common::TestPki,
    common::E2eeFixture,
    Arc<ActionServer>,
    RunningDataPort,
    SocketAddr,
) {
    let pki = common::TestPki::new();
    let root = tempfile::tempdir().expect("a temp root");
    let e2ee = common::E2eeFixture::new();
    let server = Arc::new(
        ActionServer::new(
            common::mock_registry(),
            common::identity(),
            Arc::new(common::empty_stats),
            Arc::new(common::TestSystem),
        )
        .with_container_root(root.path().join("container-root"))
        .with_wings_config_path(root.path().join("etc/config.yml"))
        .with_ticket_manager(Arc::new(TicketManager::new(
            "node-secret",
            Arc::new(SystemClock),
        )))
        .with_e2ee(Arc::new(NodeE2ee::new(
            "localhost",
            Arc::new(e2ee.node.clone()),
            e2ee.panel.public(),
            Arc::new(SessionCache::default()),
            Arc::new(SystemClock),
        ))),
    );
    let endpoint = DataEndpoint {
        public_base_url: "https://localhost:0".to_owned(),
        console_url: None,
        files_url: None,
        listen_address: "127.0.0.1:0".to_owned(),
        tls: DataTlsMode::Certificate,
        certificate_path: Some(
            pki.dir
                .path()
                .join("localhost.pem")
                .to_string_lossy()
                .into_owned(),
        ),
        key_path: Some(
            pki.dir
                .path()
                .join("localhost-key.pem")
                .to_string_lossy()
                .into_owned(),
        ),
        relay_policy: RelayPolicy::Fallback,
    };
    let ca_pem = pki.ca_pem();
    let data_port = start_data_port(Arc::clone(&server), &endpoint, Some(&ca_pem))
        .await
        .expect("the direct data port starts");
    let addr = data_port.addr;
    let mut config = node_config(&root, endpoint);
    config.data_endpoint.public_base_url = format!("https://localhost:{}", addr.port());
    configure(&server, &config).await;
    (root, pki, e2ee, server, data_port, addr)
}

#[tokio::test]
async fn the_direct_data_port_refuses_plaintext() {
    let (_root, _pki, _e2ee, _server, data_port, addr) = direct_fixture().await;
    let mut stream = TcpStream::connect(addr).await.expect("connect");
    stream
        .write_all(b"GET /v1/console/x HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .await
        .expect("write");
    let mut buffer = vec![0u8; 256];
    let read = tokio::time::timeout(Duration::from_millis(500), stream.read(&mut buffer)).await;
    let refused = match read {
        Ok(Ok(0) | Err(_)) | Err(_) => true,
        Ok(Ok(bytes)) => !buffer[..bytes].starts_with(b"HTTP/"),
    };
    assert!(refused, "plaintext must not be served");
    data_port.shutdown().await;
}

#[tokio::test]
async fn the_panel_certificate_alone_is_refused_on_the_data_port() {
    let (_root, pki, _e2ee, server, data_port, addr) = direct_fixture().await;
    let provider_id = create_mock_instance(&server).await;
    let url = format!(
        "https://localhost:{}/v1/files/{provider_id}/download?path=/hello.txt",
        addr.port()
    );

    let panel = common::mtls_client(addr, &pki.ca_pem(), Some(&pki.identity_pem("panel")));
    let response = panel.get(&url).send().await.expect("the request completes");
    assert_eq!(response.status(), 403);

    let foreign = common::TestPki::new();
    let foreign_client =
        common::mtls_client(addr, &pki.ca_pem(), Some(&foreign.identity_pem("panel")));
    if let Ok(response) = foreign_client.get(&url).send().await {
        assert!(
            response.status() == 401 || response.status() == 403,
            "a foreign certificate was accepted: {}",
            response.status()
        );
    }

    let anonymous = common::mtls_client(addr, &pki.ca_pem(), None);
    let response = anonymous
        .get(&url)
        .send()
        .await
        .expect("the anonymous request completes");
    assert_eq!(response.status(), 403);
    data_port.shutdown().await;
}

#[tokio::test]
async fn a_panel_e2ee_session_opens_file_and_console_relay() {
    let (_root, pki, e2ee, server, data_port, addr) = direct_fixture().await;
    let provider_id = create_mock_instance(&server).await;
    let write = serde_json::to_value(WriteFileRequest {
        provider_id: provider_id.clone(),
        path: "/hello.txt".to_owned(),
        content: b"hello".to_vec(),
    })
    .expect("serializes");
    common::call_action(&server, "instance.write_file", write)
        .await
        .into_result()
        .expect("the file is written");

    let client = common::mtls_client(addr, &pki.ca_pem(), Some(&pki.identity_pem("panel")));
    let session = common::handshake(&client, addr, &e2ee).await;

    let now_ms = SystemClock.now().as_millisecond();
    let request = serde_json::to_vec(&json!({ "path": "/hello.txt" })).expect("request json");
    let envelope = session
        .seal(&new_request_id(), &request, now_ms)
        .expect("sealed download request");
    let mut url = url::Url::parse(&format!(
        "https://localhost:{}/v1/files/{provider_id}/download",
        addr.port()
    ))
    .expect("download url");
    url.query_pairs_mut()
        .append_pair("session_id", &session.session_id_b64());
    let response = client
        .request(reqwest::Method::GET, url)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(serde_json::to_vec(&envelope).expect("envelope json"))
        .send()
        .await
        .expect("the download completes");
    assert_eq!(response.status(), 200);
    let frames: Vec<Envelope> = response.json().await.expect("sealed frames");
    let bytes = open_stream(&session, &frames, SystemClock.now().as_millisecond())
        .expect("opened download frames");
    assert_eq!(bytes.as_slice(), b"hello");

    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let roots = agent_http::tls::root_store(&pki.ca_pem()).expect("roots");
    let chain = agent_http::tls::certificate_chain(&pki.identity_pem("panel")).expect("chain");
    let key = agent_http::tls::private_key(&pki.identity_pem("panel")).expect("key");
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("versions")
        .with_root_certificates(roots)
        .with_client_auth_cert(chain, key)
        .expect("client config");
    let tcp = TcpStream::connect(addr).await.expect("connect");
    let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
    let server_name = rustls::pki_types::ServerName::try_from("localhost").expect("name");
    let tls = connector.connect(server_name, tcp).await.expect("tls");
    let mut console_url = url::Url::parse(&format!(
        "wss://localhost:{}/v1/console/{provider_id}",
        addr.port()
    ))
    .expect("console url");
    console_url
        .query_pairs_mut()
        .append_pair("session_id", &session.session_id_b64());
    let (mut socket, _) = tokio_tungstenite::client_async(console_url.to_string(), tls)
        .await
        .expect("the relay console opens");
    let input = session
        .seal(
            &new_request_id(),
            b"hello\n",
            SystemClock.now().as_millisecond(),
        )
        .expect("sealed console input");
    socket
        .send(Message::text(
            serde_json::to_string(&input).expect("input json"),
        ))
        .await
        .expect("input");
    let output = next_text(&mut socket).await;
    let envelope = Envelope::from_json(output.as_bytes()).expect("sealed console output");
    let opened = session
        .open(&envelope, SystemClock.now().as_millisecond())
        .expect("opened console output");
    assert!(opened.plaintext.windows(5).any(|w| w == b"hello"));
    data_port.shutdown().await;
}

#[tokio::test]
async fn a_foreign_e2ee_identity_is_refused_on_the_data_port() {
    let (_root, pki, _e2ee, _server, data_port, addr) = direct_fixture().await;
    let foreign = common::E2eeFixture::new();
    let client = common::mtls_client(addr, &pki.ca_pem(), Some(&pki.identity_pem("panel")));
    let now_ms = SystemClock.now().as_millisecond();
    let (hello, _pending) =
        pq_envelope::initiate(&foreign.panel, &foreign.node.public(), "localhost", now_ms)
            .expect("a hello");
    let response = client
        .post(format!("https://localhost:{}/v1/session", addr.port()))
        .json(&hello)
        .send()
        .await
        .expect("the handshake request completes");
    assert_eq!(response.status(), 403);
    data_port.shutdown().await;
}
