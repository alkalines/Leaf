//! Firewall executor backend tests: typed mapping IPC and failure reporting.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use agent_core::firewall::{DynamicMapping, InstanceFirewallState};
use firewall_executor::{ExecutorError, ExecutorRequest, ExecutorResponse, ExecutorToken};
use leaf_kernel::error::DomainError;
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};
use tokio::task::JoinHandle;
use upnp_service::{FirewallExecutorBackend, MappingBackend};

use crate::common::{instance_state, mapping_request};

async fn read_frame<T: DeserializeOwned>(stream: &mut UnixStream) -> Result<T, String> {
    let mut header = [0u8; 4];
    stream
        .read_exact(&mut header)
        .await
        .map_err(|error| error.to_string())?;
    let size = usize::try_from(u32::from_be_bytes(header)).map_err(|error| error.to_string())?;
    let mut body = vec![0u8; size];
    stream
        .read_exact(&mut body)
        .await
        .map_err(|error| error.to_string())?;
    serde_json::from_slice(&body).map_err(|error| error.to_string())
}

async fn write_frame<T: Serialize>(stream: &mut UnixStream, value: &T) -> Result<(), String> {
    let body = serde_json::to_vec(value).map_err(|error| error.to_string())?;
    let size = u32::try_from(body.len()).map_err(|error| error.to_string())?;
    stream
        .write_all(&size.to_be_bytes())
        .await
        .map_err(|error| error.to_string())?;
    stream
        .write_all(&body)
        .await
        .map_err(|error| error.to_string())?;
    stream.flush().await.map_err(|error| error.to_string())
}

/// A fake firewall executor socket that records the typed requests it gets.
struct FakeExecutor {
    socket_path: PathBuf,
    requests: Arc<Mutex<Vec<ExecutorRequest>>>,
    handle: JoinHandle<()>,
}

impl FakeExecutor {
    fn start(dir: &Path, token: &str, instance: Option<InstanceFirewallState>) -> Self {
        let socket_path = dir.join("firewall.sock");
        let listener = UnixListener::bind(&socket_path).expect("bind unix socket");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&requests);
        let expected_token = token.to_owned();
        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let recorded = Arc::clone(&recorded);
                let expected_token = expected_token.clone();
                let instance = instance.clone();
                tokio::spawn(async move {
                    let Ok(auth) = read_frame::<serde_json::Value>(&mut stream).await else {
                        return;
                    };
                    if auth["token"] != serde_json::Value::String(expected_token) {
                        let _ = write_frame(
                            &mut stream,
                            &serde_json::json!({
                                "result": "denied",
                                "error": { "code": "unauthorized" },
                            }),
                        )
                        .await;
                        return;
                    }
                    if write_frame(&mut stream, &serde_json::json!({ "result": "ok" }))
                        .await
                        .is_err()
                    {
                        return;
                    }
                    while let Ok(request) = read_frame::<ExecutorRequest>(&mut stream).await {
                        let response = match &request {
                            ExecutorRequest::AddMapping(add) => ExecutorResponse::Mapping {
                                mapping: DynamicMapping {
                                    protocol: add.mapping.protocol.clone(),
                                    public_port: add.mapping.public_port,
                                    private_port: add.mapping.private_port,
                                    description: add.mapping.description.clone(),
                                    expires_at_unix_ms: 1_700_000_000_000,
                                },
                            },
                            ExecutorRequest::RemoveMapping(_) => ExecutorResponse::Done,
                            ExecutorRequest::FindInstance(_) => ExecutorResponse::Instance {
                                instance: instance.clone(),
                            },
                            _ => ExecutorResponse::Error {
                                error: ExecutorError::Rejected {
                                    message: "unexpected request".to_owned(),
                                },
                            },
                        };
                        recorded.lock().expect("not poisoned").push(request);
                        if write_frame(&mut stream, &response).await.is_err() {
                            return;
                        }
                    }
                });
            }
        });
        Self {
            socket_path,
            requests,
            handle,
        }
    }

    fn requests(&self) -> Vec<ExecutorRequest> {
        self.requests.lock().expect("not poisoned").clone()
    }
}

impl Drop for FakeExecutor {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

#[tokio::test]
async fn typed_add_and_remove_mapping_requests_reach_the_executor() {
    let dir = tempfile::tempdir().expect("tempdir");
    let executor = FakeExecutor::start(dir.path(), "node-local-secret", None);
    let backend = FirewallExecutorBackend::new(
        executor.socket_path.clone(),
        Arc::new(ExecutorToken::new("node-local-secret")),
    );

    let mapping = backend
        .add_mapping("vm-1", &mapping_request())
        .await
        .expect("mapping added");
    assert_eq!(mapping.protocol, "tcp");
    assert_eq!(mapping.public_port, 25565);
    assert_eq!(mapping.private_port, 25565);
    assert_eq!(mapping.expires_at_unix_ms, 1_700_000_000_000);

    backend
        .remove_mapping("vm-1", "tcp", 25565)
        .await
        .expect("mapping removed");

    let requests = executor.requests();
    assert_eq!(requests.len(), 2, "{requests:?}");
    match &requests[0] {
        ExecutorRequest::AddMapping(add) => {
            assert_eq!(add.provider_id, "vm-1");
            assert_eq!(add.mapping.protocol, "tcp");
            assert_eq!(add.mapping.public_port, 25565);
            assert_eq!(add.mapping.private_port, 25565);
            assert_eq!(add.mapping.ttl_seconds, 60);
            assert_eq!(add.mapping.description, "minecraft");
        }
        other => panic!("expected a typed add mapping request, got {other:?}"),
    }
    match &requests[1] {
        ExecutorRequest::RemoveMapping(remove) => {
            assert_eq!(remove.provider_id, "vm-1");
            assert_eq!(remove.protocol, "tcp");
            assert_eq!(remove.public_port, 25565);
        }
        other => panic!("expected a typed remove mapping request, got {other:?}"),
    }
}

#[tokio::test]
async fn find_instance_uses_the_typed_request_and_returns_the_instance() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = instance_state();
    let private_ip = state.network.address();
    let executor = FakeExecutor::start(dir.path(), "node-local-secret", Some(state.clone()));
    let backend = FirewallExecutorBackend::new(
        executor.socket_path.clone(),
        Arc::new(ExecutorToken::new("node-local-secret")),
    );

    let found = backend
        .find_instance(private_ip)
        .await
        .expect("lookup succeeds")
        .expect("instance found");
    assert_eq!(found, state);

    let requests = executor.requests();
    assert_eq!(requests.len(), 1);
    match &requests[0] {
        ExecutorRequest::FindInstance(find) => assert_eq!(find.private_ip, private_ip),
        other => panic!("expected a typed find instance request, got {other:?}"),
    }
}

#[tokio::test]
async fn an_unreachable_executor_reports_unavailable_with_socket_and_reason() {
    let dir = tempfile::tempdir().expect("tempdir");
    let socket_path = dir.path().join("missing.sock");
    let backend = FirewallExecutorBackend::new(
        socket_path.clone(),
        Arc::new(ExecutorToken::new("node-local-secret")),
    );

    let error = backend
        .add_mapping("vm-1", &mapping_request())
        .await
        .expect_err("unreachable executor surfaces");

    match error {
        DomainError::Unavailable(reason) => {
            assert!(reason.contains("firewall executor"), "{reason}");
            assert!(
                reason.contains(&socket_path.display().to_string()),
                "{reason}"
            );
        }
        other => panic!("expected an unavailable error, got {other:?}"),
    }
}

#[tokio::test]
async fn a_wrong_executor_token_reports_unavailable_with_the_reason() {
    let dir = tempfile::tempdir().expect("tempdir");
    let executor = FakeExecutor::start(dir.path(), "node-local-secret", None);
    let backend = FirewallExecutorBackend::new(
        executor.socket_path.clone(),
        Arc::new(ExecutorToken::new("wrong-secret")),
    );

    let error = backend
        .remove_mapping("vm-1", "tcp", 25565)
        .await
        .expect_err("wrong token surfaces");

    match error {
        DomainError::Unavailable(reason) => {
            assert!(reason.contains("firewall executor"), "{reason}");
            assert!(reason.contains("authentication failed"), "{reason}");
        }
        other => panic!("expected an unavailable error, got {other:?}"),
    }
    assert_eq!(executor.requests(), []);
}
