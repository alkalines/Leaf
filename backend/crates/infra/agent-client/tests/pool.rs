//! The action client: dispatch, answer decoding, error mapping, reconnection,
//! and the operation handles long-running actions answer.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use agent_api::{ActionError, ActionRequest, ActionResponse, ErrorCode, Operation};
use agent_client::{AgentPool, NodeAddress, PkiMaterial};
use domain_nodes::gateway::{NodeGateway, NodeGatewayParity, ProgressObserver};
use leaf_kernel::clock::{Clock as _, SystemClock};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use pki::CertificateAuthority;
use pq_envelope::{Envelope, Hello, IdentityKeypair, IdentityPublic, Session};
use rustls::RootCertStore;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::server::WebPkiClientVerifier;
use serde_json::json;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

type Handler = Arc<dyn Fn(ActionRequest) -> ActionResponse + Send + Sync>;

/// The certificate material and a temporary directory for one test.
struct Fixture {
    pki: TempDir,
    node_identity: Arc<IdentityKeypair>,
}

impl Fixture {
    fn new() -> Self {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let pki = TempDir::new().expect("a temporary PKI directory");
        let ca = CertificateAuthority::init(pki.path()).expect("a new CA");
        ca.issue_node_cert("node-1").expect("a node certificate");
        ca.issue_panel_client_cert("panel")
            .expect("a client certificate");
        pki::PanelIdentity::init(pki.path()).expect("a panel identity");
        Self {
            pki,
            node_identity: Arc::new(IdentityKeypair::generate().expect("a node identity")),
        }
    }

    fn material(&self) -> PkiMaterial {
        PkiMaterial::load(self.pki.path()).expect("the panel material")
    }

    fn server_config(&self) -> Arc<rustls::ServerConfig> {
        let cert_path = self.pki.path().join("node-1.pem");
        let key_path = self.pki.path().join("node-1-key.pem");
        let certs: Vec<CertificateDer<'static>> = CertificateDer::pem_file_iter(&cert_path)
            .expect("the node certificate")
            .map(Result::unwrap)
            .collect();
        let key = PrivateKeyDer::from_pem_file(&key_path).expect("the node key");

        let mut roots = RootCertStore::empty();
        roots.add_parsable_certificates(
            CertificateDer::pem_file_iter(self.pki.path().join("ca.pem"))
                .expect("the CA certificate")
                .map(Result::unwrap),
        );
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let verifier =
            WebPkiClientVerifier::builder_with_provider(Arc::new(roots), provider.clone())
                .build()
                .expect("client verification");
        let config = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("default protocol versions")
            .with_client_cert_verifier(verifier)
            .with_single_cert(certs, key)
            .expect("the server certificate");
        Arc::new(config)
    }
}

/// A running action server on one port.
struct Agent {
    port: u16,
    identity: IdentityPublic,
    handle: tokio::task::JoinHandle<()>,
}

impl Agent {
    fn address(&self) -> NodeAddress {
        NodeAddress {
            host: "127.0.0.1".to_owned(),
            port: self.port,
            server_name: "node-1".to_owned(),
            data_base_url: String::new(),
            data_listen_address: None,
            data_tls_mode: domain_nodes::DataTlsMode::External,
            identity: Some(self.identity.clone()),
        }
    }
}

fn pool(fixture: &Fixture, agent: &Agent, node: NodeId) -> AgentPool {
    let address = agent.address();
    AgentPool::new(
        fixture.material(),
        Arc::new(move |id| {
            let address = address.clone();
            Box::pin(async move { Ok((id == node).then_some(address)) })
        }),
    )
}

async fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
    listener.local_addr().expect("an address").port()
}

async fn bind(port: u16) -> TcpListener {
    for _ in 0..100 {
        if let Ok(listener) = TcpListener::bind(("127.0.0.1", port)).await {
            return listener;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("port {port} never became free");
}

fn start_agent_on(fixture: &Fixture, listener: TcpListener, handler: Handler) -> Agent {
    let port = listener.local_addr().expect("an address").port();
    let acceptor = TlsAcceptor::from(fixture.server_config());
    let node_identity = Arc::clone(&fixture.node_identity);
    let panel = fixture.material().panel_identity().public();
    let identity = node_identity.public();
    let handle = tokio::spawn(async move {
        let sessions: Arc<Mutex<HashMap<[u8; 16], Arc<Session>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                break;
            };
            let acceptor = acceptor.clone();
            let handler = Arc::clone(&handler);
            let node_identity = Arc::clone(&node_identity);
            let panel = panel.clone();
            let sessions = Arc::clone(&sessions);
            tokio::spawn(async move {
                let Ok(mut stream) = acceptor.accept(stream).await else {
                    return;
                };
                let Ok((headers, body)) = tokio::time::timeout(
                    std::time::Duration::from_secs(2),
                    read_request(&mut stream),
                )
                .await
                .unwrap_or_else(|_| Err(std::io::ErrorKind::TimedOut.into())) else {
                    return;
                };
                let answer = if headers.starts_with("POST /v1/session") {
                    let hello: Hello = serde_json::from_slice(&body).expect("a hello");
                    let now_ms = SystemClock.now().as_millisecond();
                    let (reply, session) =
                        pq_envelope::respond(&node_identity, &panel, &hello, now_ms)
                            .expect("a reply");
                    sessions
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .insert(session.session_id(), Arc::new(session));
                    serde_json::to_vec(&reply).expect("a reply")
                } else {
                    let envelope = Envelope::from_json(&body).expect("an envelope");
                    let fields = envelope.validate().expect("valid envelope");
                    let Some(session) = sessions
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .get(&fields.session_id)
                        .cloned()
                    else {
                        let head = "HTTP/1.1 403 Forbidden\r\ncontent-type: application/json\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";
                        let _ = stream.write_all(head.as_bytes()).await;
                        let _ = stream.shutdown().await;
                        return;
                    };
                    let now_ms = SystemClock.now().as_millisecond();
                    let opened = session.open(&envelope, now_ms).expect("an opened envelope");
                    let request =
                        ActionRequest::from_json(&opened.plaintext).expect("a request envelope");
                    let response = handler(request).to_json().expect("an encoded answer");
                    session
                        .seal_response(&opened.request_id, &response, now_ms)
                        .expect("a sealed answer")
                        .to_json()
                        .expect("an answer envelope")
                };
                let head = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    answer.len()
                );
                let _ = stream.write_all(head.as_bytes()).await;
                let _ = stream.write_all(&answer).await;
                let _ = stream.shutdown().await;
            });
        }
    });
    Agent {
        port,
        identity,
        handle,
    }
}

async fn start_agent(fixture: &Fixture, handler: Handler) -> Agent {
    let port = free_port().await;
    let listener = bind(port).await;
    start_agent_on(fixture, listener, handler)
}
async fn read_request<S: AsyncReadExt + Unpin>(
    stream: &mut S,
) -> std::io::Result<(String, Vec<u8>)> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        let read = stream.read(&mut chunk).await?;
        if read == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(position) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            break position + 4;
        }
    };
    let headers = String::from_utf8_lossy(&buffer[..header_end]).into_owned();
    let lower = headers.to_ascii_lowercase();
    let length = lower
        .lines()
        .find_map(|line| {
            line.strip_prefix("content-length:")
                .and_then(|value| value.trim().parse::<usize>().ok())
        })
        .unwrap_or(0);
    while buffer.len() < header_end + length {
        let read = stream.read(&mut chunk).await?;
        if read == 0 {
            break;
        }
        buffer.extend_from_slice(&chunk[..read]);
    }
    Ok((headers, buffer[header_end..header_end + length].to_vec()))
}

fn answer(handler: impl Fn(ActionRequest) -> ActionResponse + Send + Sync + 'static) -> Handler {
    Arc::new(handler)
}

#[tokio::test]
async fn dispatches_an_action_and_decodes_the_answer() {
    let fixture = Fixture::new();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let handler = answer({
        let seen = Arc::clone(&seen);
        move |request: ActionRequest| {
            seen.lock()
                .expect("not poisoned")
                .push(request.action().to_owned());
            assert_eq!(request.action(), "node.info");
            assert_eq!(request.data(), &json!({}));
            ActionResponse::success(json!({
                "node_id": "node-1",
                "kinds": ["container", "vm"],
                "software_versions": { "agent": "1.2.3", "incus": "6.0" },
                "capabilities": []
            }))
        }
    });
    let agent = start_agent(&fixture, handler).await;
    let node = NodeId::new();
    let gateway = pool(&fixture, &agent, node);

    let info = gateway.info(node).await.expect("the action answers");

    assert_eq!(info.version, "1.2.3");
    assert_eq!(
        info.supported_kinds,
        vec!["container".to_owned(), "vm".to_owned()]
    );
    assert_eq!(
        info.software_versions.get("incus").map(String::as_str),
        Some("6.0")
    );
    assert_eq!(*seen.lock().expect("not poisoned"), vec!["node.info"]);
    agent.handle.abort();
}

#[tokio::test]
async fn maps_every_error_code_to_its_domain_error() {
    let fixture = Fixture::new();
    let code = Arc::new(Mutex::new(ErrorCode::Validation));
    let handler = answer({
        let code = Arc::clone(&code);
        move |_request: ActionRequest| {
            ActionResponse::failure(*code.lock().expect("not poisoned"), "the node refused")
        }
    });
    let agent = start_agent(&fixture, handler).await;
    let node = NodeId::new();
    let gateway = pool(&fixture, &agent, node);

    let cases = [
        (ErrorCode::Validation, "validation"),
        (ErrorCode::NotFound, "not-found"),
        (ErrorCode::Conflict, "conflict"),
        (ErrorCode::Forbidden, "forbidden"),
        (ErrorCode::Unavailable, "unavailable"),
        (ErrorCode::Unsupported, "unsupported"),
        (ErrorCode::NotAcceptable, "not-acceptable"),
        (ErrorCode::RateLimited, "rate-limited"),
        (ErrorCode::TooManyRequests, "too-many"),
        (ErrorCode::Internal, "internal"),
        (ErrorCode::UnknownAction, "unknown-action"),
    ];
    for (error_code, name) in cases {
        *code.lock().expect("not poisoned") = error_code;
        let error = gateway
            .info(node)
            .await
            .expect_err("the node answered a failure");
        let matches = match name {
            "validation" => matches!(error, DomainError::Validation { .. }),
            "not-found" => matches!(error, DomainError::NotFound { .. }),
            "conflict" => {
                matches!(&error, DomainError::Conflict(message) if message == "the node refused")
            }
            "forbidden" => matches!(error, DomainError::Forbidden),
            "unavailable" => {
                matches!(&error, DomainError::Unavailable(message) if message == "the node refused")
            }
            "unsupported" | "unknown-action" => {
                matches!(error, DomainError::Unsupported(_))
            }
            "not-acceptable" => {
                matches!(&error, DomainError::NotAcceptable(message) if message == "the node refused")
            }
            "rate-limited" => matches!(error, DomainError::RateLimited { .. }),
            "too-many" => {
                matches!(&error, DomainError::TooManyRequests(message) if message == "the node refused")
            }
            "internal" => matches!(error, DomainError::Unavailable(_)),
            other => panic!("unhandled case {other}"),
        };
        assert!(
            matches,
            "{error_code:?} mapped to the wrong domain error: {error}"
        );
    }
    agent.handle.abort();
}

#[tokio::test]
async fn rejects_an_invalid_answer_payload() {
    let fixture = Fixture::new();
    let handler = answer(|_request| ActionResponse::success(json!({ "unexpected": true })));
    let agent = start_agent(&fixture, handler).await;
    let node = NodeId::new();
    let gateway = pool(&fixture, &agent, node);

    let error = gateway
        .info(node)
        .await
        .expect_err("a missing field is not a valid answer");

    assert!(matches!(error, DomainError::Unavailable(_)), "{error}");
    assert!(error.to_string().contains("invalid payload"), "{error}");
    agent.handle.abort();
}

#[tokio::test]
async fn a_call_after_the_agent_restarts_succeeds() {
    let fixture = Fixture::new();
    let handler = answer(|_request| {
        ActionResponse::success(json!({
            "node_id": "node-1",
            "kinds": ["container"],
            "software_versions": { "agent": "1.2.3" },
            "capabilities": []
        }))
    });
    let agent = start_agent(&fixture, handler.clone()).await;
    let node = NodeId::new();
    let gateway = pool(&fixture, &agent, node);

    gateway.info(node).await.expect("the first call connects");
    assert_eq!(gateway.connected().await, 1);

    agent.handle.abort();
    let _ = tokio::time::timeout(std::time::Duration::from_secs(5), agent.handle).await;
    let listener = bind(agent.port).await;
    let restarted = start_agent_on(&fixture, listener, handler);

    let info = gateway
        .info(node)
        .await
        .expect("the pool reconnects and the call succeeds");
    assert_eq!(info.version, "1.2.3");
    assert_eq!(gateway.connected().await, 1);
    restarted.handle.abort();
}

#[tokio::test]
async fn parity_operations_dispatch_actions() {
    let fixture = Fixture::new();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let handler = answer({
        let seen = Arc::clone(&seen);
        move |request: ActionRequest| {
            seen.lock()
                .expect("not poisoned")
                .push(request.action().to_owned());
            match request.action() {
                "media.list" => ActionResponse::success(json!({
                    "entries": [{
                        "id": "tpl-1",
                        "name": "alpine",
                        "kind": "template",
                        "available": true,
                        "size_bytes": 1024
                    }]
                })),
                other => ActionResponse::unknown_action(other),
            }
        }
    });
    let agent = start_agent(&fixture, handler).await;
    let node = NodeId::new();
    let gateway = pool(&fixture, &agent, node);

    let media = gateway
        .list_media(node, "template")
        .await
        .expect("media list answers");
    assert_eq!(media.len(), 1);
    assert_eq!(media[0].id, "tpl-1");
    assert_eq!(media[0].kind, "template");
    assert_eq!(*seen.lock().expect("not poisoned"), vec!["media.list"]);
    agent.handle.abort();
}

#[derive(Default)]
struct Recorded {
    steps: Mutex<Vec<(String, Option<u32>)>>,
}

impl ProgressObserver for Recorded {
    fn step(&self, message: &str, percent: Option<u32>) {
        self.steps
            .lock()
            .expect("not poisoned")
            .push((message.to_owned(), percent));
    }
}

fn game_request() -> domain_nodes::gateway::InstanceRequest {
    domain_nodes::gateway::InstanceRequest {
        kind: "game".to_owned(),
        cores: 1,
        memory_mb: 512,
        disk_gb: 5,
        image: "alpine".to_owned(),
        template_id: None,
        iso_id: None,
        skip_install_scripts: false,
        extras: std::collections::BTreeMap::new(),
        pool: None,
        location: None,
    }
}
#[tokio::test]
async fn long_running_actions_forward_the_operation_progress() {
    let fixture = Fixture::new();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let handler = answer({
        let seen = Arc::clone(&seen);
        move |request: ActionRequest| {
            seen.lock()
                .expect("not poisoned")
                .push(request.action().to_owned());
            match request.action() {
                "instance.create" => ActionResponse::success(json!({ "operation_id": "op-1" })),
                "node.operation" => {
                    let mut operation = Operation::new("op-1", "instance.create");
                    operation.push_step("pulling image", Some(10));
                    operation.push_step("starting", Some(90));
                    operation.succeed(json!({ "provider_id": "leaf-1" }));
                    ActionResponse::success(serde_json::to_value(operation).expect("an operation"))
                }
                other => ActionResponse::unknown_action(other),
            }
        }
    });
    let agent = start_agent(&fixture, handler).await;
    let node = NodeId::new();
    let gateway = pool(&fixture, &agent, node);
    let progress = Recorded::default();

    let provider_id = gateway
        .create_instance_with_progress(node, &game_request(), Some(&progress))
        .await
        .expect("the operation succeeds");

    assert_eq!(provider_id, "leaf-1");
    assert_eq!(
        *progress.steps.lock().expect("not poisoned"),
        vec![
            ("pulling image".to_owned(), Some(10)),
            ("starting".to_owned(), Some(90)),
        ]
    );
    assert_eq!(
        *seen.lock().expect("not poisoned"),
        vec!["instance.create", "node.operation"]
    );
    agent.handle.abort();
}

#[tokio::test]
async fn a_failed_operation_reports_the_provider_reason() {
    let fixture = Fixture::new();
    let handler = answer(|request: ActionRequest| match request.action() {
        "instance.create" => ActionResponse::success(json!({ "operation_id": "op-1" })),
        "node.operation" => {
            let mut operation = Operation::new("op-1", "instance.create");
            operation.fail(ActionError::new(
                ErrorCode::Conflict,
                "incus refused the create",
            ));
            ActionResponse::success(serde_json::to_value(operation).expect("an operation"))
        }
        other => ActionResponse::unknown_action(other),
    });
    let agent = start_agent(&fixture, handler).await;
    let node = NodeId::new();
    let gateway = pool(&fixture, &agent, node);

    let error = gateway
        .create_instance_with_progress(node, &game_request(), None)
        .await
        .expect_err("the operation failed");

    assert!(
        matches!(&error, DomainError::Conflict(message) if message == "incus refused the create"),
        "{error}"
    );
    agent.handle.abort();
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the test exercises every long-running parity action against one mock server"
)]
async fn every_long_running_parity_action_follows_its_operation() {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;
    use domain_nodes::gateway::{BackupStore, CloneSpec, CreateBackupSpec, MigrateSpec};

    let fixture = Fixture::new();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let archive = STANDARD.encode(b"archive-bytes");
    let handler = answer({
        let seen = Arc::clone(&seen);
        move |request: ActionRequest| {
            seen.lock()
                .expect("not poisoned")
                .push(request.action().to_owned());
            match request.action() {
                "media.download" => {
                    ActionResponse::success(json!({ "operation_id": "op-download" }))
                }
                "media.create_template" => {
                    ActionResponse::success(json!({ "operation_id": "op-template" }))
                }
                "instance.rebuild" => {
                    ActionResponse::success(json!({ "operation_id": "op-rebuild" }))
                }
                "instance.clone" => ActionResponse::success(json!({ "operation_id": "op-clone" })),
                "instance.resize" => {
                    ActionResponse::success(json!({ "operation_id": "op-resize" }))
                }
                "instance.migrate" => {
                    ActionResponse::success(json!({ "operation_id": "op-migrate" }))
                }
                "instance.run_install_script" => {
                    ActionResponse::success(json!({ "operation_id": "op-install" }))
                }
                "instance.export" => {
                    ActionResponse::success(json!({ "operation_id": "op-export" }))
                }
                "instance.import" => {
                    ActionResponse::success(json!({ "operation_id": "op-import" }))
                }
                "instance.create_backup" => {
                    ActionResponse::success(json!({ "operation_id": "op-backup" }))
                }
                "node.operation" => {
                    let operation_id = request.data()["operation_id"]
                        .as_str()
                        .expect("an operation id");
                    let mut operation = Operation::new(operation_id, "test");
                    let data = match operation_id {
                        "op-clone" => json!({ "provider_id": "clone-1" }),
                        "op-export" => json!({ "archive": archive }),
                        "op-backup" => json!({
                            "backup_id": "backup-1",
                            "status": "successful",
                            "size_bytes": 12,
                            "checksum": "abc",
                            "location": "backups/backup-1.tar",
                            "completed_at_unix_ms": 1_700_000_000_000_i64
                        }),
                        _ => json!({}),
                    };
                    operation.succeed(data);
                    ActionResponse::success(serde_json::to_value(operation).expect("an operation"))
                }
                other => ActionResponse::unknown_action(other),
            }
        }
    });
    let agent = start_agent(&fixture, handler).await;
    let node = NodeId::new();
    let target = NodeId::new();
    let address = agent.address();
    let gateway = AgentPool::new(
        fixture.material(),
        Arc::new(move |id| {
            let address = address.clone();
            Box::pin(async move { Ok((id == node || id == target).then_some(address)) })
        }),
    );

    gateway
        .download_media(
            node,
            "template",
            "tpl-1",
            "alpine",
            "alpine/3.22",
            "incus",
            "container",
        )
        .await
        .expect("media download follows its operation");
    gateway
        .create_template(node, "leaf-1", "golden", "a template")
        .await
        .expect("template creation follows its operation");
    gateway
        .rebuild(node, "leaf-1", "alpine", "pw", Some("host"))
        .await
        .expect("rebuild follows its operation");
    let clone = gateway
        .clone(
            node,
            "leaf-1",
            &CloneSpec {
                name: "leaf-2".to_owned(),
                snapshot: false,
                include_disks: true,
                target_node: None,
            },
        )
        .await
        .expect("clone follows its operation");
    assert_eq!(clone, "clone-1");
    gateway
        .resize(node, "leaf-1", 2, 1024, 10, true)
        .await
        .expect("resize follows its operation");
    gateway
        .migrate(
            node,
            "leaf-1",
            &MigrateSpec {
                target_node: target.to_string(),
                live: true,
                disk_only: false,
                pool: None,
                format: None,
            },
        )
        .await
        .expect("migration follows its operation");
    gateway
        .run_install_script(node, "leaf-1")
        .await
        .expect("install follows its operation");
    gateway
        .transfer_instance(node, "leaf-1", target, &[], "credential")
        .await
        .expect("transfer follows its operations");
    let backup = gateway
        .create_backup(
            node,
            "leaf-1",
            &CreateBackupSpec {
                backup_id: "backup-1".to_owned(),
                name: "nightly".to_owned(),
                ignored_files: Vec::new(),
                include_configuration: false,
                configuration: Vec::new(),
                store: BackupStore {
                    schema: "node_local".to_owned(),
                    configuration: std::collections::BTreeMap::new(),
                    location: String::new(),
                },
            },
        )
        .await
        .expect("backup creation follows its operation");
    assert_eq!(backup.status, "successful");
    assert_eq!(backup.location, "backups/backup-1.tar");

    let actions = seen.lock().expect("not poisoned").clone();
    for expected in [
        "media.download",
        "media.create_template",
        "instance.rebuild",
        "instance.clone",
        "instance.resize",
        "instance.migrate",
        "instance.run_install_script",
        "instance.export",
        "instance.import",
        "instance.create_backup",
    ] {
        assert!(
            actions.iter().any(|action| action == expected),
            "missing {expected} in {actions:?}"
        );
    }
    assert!(
        actions
            .iter()
            .filter(|action| *action == "node.operation")
            .count()
            >= 10
    );
    agent.handle.abort();
}
