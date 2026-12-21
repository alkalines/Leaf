//! Unix-socket IPC: authenticated framing, bounds, and raw-script refusal.

use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::Arc;

use crate::common::{FakeNft, clock, desired, instance, rule, target};
use agent_core::firewall::PrivateNetwork;
use agent_core::kind::InstanceKind;
use firewall_executor::{
    EnforcementStatus, ExecutorClient, ExecutorError, ExecutorRequest, ExecutorToken,
    FirewallExecutor, MAX_FRAME_BYTES, RawScriptRequest, serve,
};
use nft_firewall::NftFirewallManager;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};

struct Server {
    socket_path: std::path::PathBuf,
    executor: Arc<FirewallExecutor>,
    token: Arc<ExecutorToken>,
    handle: tokio::task::JoinHandle<()>,
}

impl Server {
    fn start(fake: Arc<FakeNft>, dir: &Path) -> Self {
        let socket_path = dir.join("firewall.sock");
        let state_path = dir.join("firewall-state.json");
        let listener = UnixListener::bind(&socket_path).expect("bind unix socket");
        let manager = NftFirewallManager::new(fake, clock())
            .with_uplink("eth0")
            .with_state_path(&state_path);
        let executor = Arc::new(FirewallExecutor::new(Arc::new(manager), clock()));
        let token = Arc::new(ExecutorToken::new("node-local-secret"));
        let handle = tokio::spawn(serve(listener, Arc::clone(&executor), Arc::clone(&token)));
        Self {
            socket_path,
            executor,
            token,
            handle,
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

async fn write_raw_frame(stream: &mut UnixStream, body: &[u8]) {
    let size = u32::try_from(body.len()).expect("frame fits u32");
    stream.write_all(&size.to_be_bytes()).await.expect("write");
    stream.write_all(body).await.expect("write");
    stream.flush().await.expect("flush");
}

async fn read_raw_frame(stream: &mut UnixStream) -> serde_json::Value {
    let mut header = [0u8; 4];
    stream.read_exact(&mut header).await.expect("read");
    let size = usize::try_from(u32::from_be_bytes(header)).expect("fits");
    let mut body = vec![0u8; size];
    stream.read_exact(&mut body).await.expect("read");
    serde_json::from_slice(&body).expect("json")
}

#[tokio::test]
async fn authenticated_client_applies_desired_state_and_reads_status() {
    let dir = tempfile::tempdir().expect("tempdir");
    let fake = Arc::new(FakeNft::default());
    let server = Server::start(fake.clone(), dir.path());

    let mut client = ExecutorClient::connect(&server.socket_path, Arc::clone(&server.token))
        .await
        .expect("connect");

    let status = client
        .apply_desired(desired(
            "eth0",
            vec![instance(
                target("vm-1", InstanceKind::Vm, Ipv4Addr::new(203, 0, 113, 10)),
                vec![rule("allow", "tcp", "3389")],
            )],
        ))
        .await
        .expect("apply over ipc");
    assert_eq!(status.enforcement, EnforcementStatus::Enforced);
    assert_eq!(status.instances, 1);

    let status = client.status().await.expect("status over ipc");
    assert_eq!(status.enforcement, EnforcementStatus::Enforced);
    assert_eq!(status.uplink, "eth0");

    let state = client
        .get_state(target(
            "vm-1",
            InstanceKind::Vm,
            Ipv4Addr::new(203, 0, 113, 10),
        ))
        .await
        .expect("state over ipc");
    assert_eq!(state.provider_id, "vm-1");
    assert_eq!(state.rules.len(), 1);

    assert_eq!(
        server.executor.enforcement_status(),
        EnforcementStatus::Enforced
    );
}

#[tokio::test]
async fn wrong_or_missing_token_is_refused() {
    let dir = tempfile::tempdir().expect("tempdir");
    let fake = Arc::new(FakeNft::default());
    let server = Server::start(fake.clone(), dir.path());

    let wrong = Arc::new(ExecutorToken::new("not-the-secret"));
    let Err(error) = ExecutorClient::connect(&server.socket_path, wrong).await else {
        panic!("wrong token must be refused");
    };
    assert_eq!(error, ExecutorError::Unauthorized);

    let mut stream = UnixStream::connect(&server.socket_path)
        .await
        .expect("connect");
    write_raw_frame(&mut stream, br#"{"op":"status"}"#).await;
    let response = read_raw_frame(&mut stream).await;
    assert_eq!(response["result"], "denied");
    assert_eq!(response["error"]["code"], "unauthorized");

    assert_eq!(fake.calls(), Vec::new());
}

#[tokio::test]
async fn oversized_frames_are_refused() {
    let dir = tempfile::tempdir().expect("tempdir");
    let fake = Arc::new(FakeNft::default());
    let server = Server::start(fake.clone(), dir.path());

    let oversized = u32::try_from(MAX_FRAME_BYTES + 1).expect("fits");
    let mut stream = UnixStream::connect(&server.socket_path)
        .await
        .expect("connect");
    stream
        .write_all(&oversized.to_be_bytes())
        .await
        .expect("write");
    stream.flush().await.expect("flush");
    let response = read_raw_frame(&mut stream).await;
    assert_eq!(response["result"], "denied");
    assert_eq!(response["error"]["code"], "frame_too_large");

    let mut stream = UnixStream::connect(&server.socket_path)
        .await
        .expect("connect");
    write_raw_frame(&mut stream, br#"{"token":"node-local-secret"}"#).await;
    let auth = read_raw_frame(&mut stream).await;
    assert_eq!(auth["result"], "ok");

    stream
        .write_all(&oversized.to_be_bytes())
        .await
        .expect("write");
    stream.flush().await.expect("flush");
    let response = read_raw_frame(&mut stream).await;
    assert_eq!(response["outcome"], "error");
    assert_eq!(response["error"]["code"], "frame_too_large");

    assert_eq!(fake.calls(), Vec::new());
}

#[tokio::test]
async fn raw_script_requests_are_refused_over_ipc_and_the_runner_is_untouched() {
    let dir = tempfile::tempdir().expect("tempdir");
    let fake = Arc::new(FakeNft::default());
    let server = Server::start(fake.clone(), dir.path());

    let mut client = ExecutorClient::connect(&server.socket_path, Arc::clone(&server.token))
        .await
        .expect("connect");
    let error = client
        .send(ExecutorRequest::RawScript(RawScriptRequest {
            script: "flush ruleset".to_owned(),
        }))
        .await
        .expect_err("raw script refused");
    match error {
        ExecutorError::Validation { field, .. } => assert_eq!(field, "script"),
        other => panic!("expected validation error, got {other:?}"),
    }

    let mut stream = UnixStream::connect(&server.socket_path)
        .await
        .expect("connect");
    write_raw_frame(&mut stream, br#"{"token":"node-local-secret"}"#).await;
    let auth = read_raw_frame(&mut stream).await;
    assert_eq!(auth["result"], "ok");

    write_raw_frame(
        &mut stream,
        br#"{"op":"apply_desired","uplink":"eth0","instances":[],"script":"flush ruleset"}"#,
    )
    .await;
    let response = read_raw_frame(&mut stream).await;
    assert_eq!(response["outcome"], "error");
    assert_eq!(response["error"]["code"], "validation");
    assert_eq!(response["error"]["field"], "script");

    assert_eq!(fake.calls(), Vec::new());
}

#[tokio::test]
async fn find_instance_round_trips_over_ipc() {
    let dir = tempfile::tempdir().expect("tempdir");
    let fake = Arc::new(FakeNft::default());
    let server = Server::start(fake, dir.path());

    let mut client = ExecutorClient::connect(&server.socket_path, Arc::clone(&server.token))
        .await
        .expect("connect");
    client
        .apply_desired(desired(
            "eth0",
            vec![instance(
                target("vm-1", InstanceKind::Vm, Ipv4Addr::new(203, 0, 113, 10)),
                vec![rule("allow", "tcp", "3389")],
            )],
        ))
        .await
        .expect("apply over ipc");

    let vm = PrivateNetwork::for_instance(InstanceKind::Vm, "vm-1").expect("vm network");
    let found = client
        .find_instance(vm.address())
        .await
        .expect("lookup over ipc")
        .expect("instance found");
    assert_eq!(found.provider_id, "vm-1");

    let other = PrivateNetwork::for_instance(InstanceKind::Game, "game-1").expect("game network");
    let missing = client
        .find_instance(other.address())
        .await
        .expect("lookup over ipc");
    assert!(missing.is_none());
}

#[test]
fn the_ipc_server_accepts_only_a_unix_listener() {
    fn assert_signature<F, Fut>(_: F)
    where
        F: FnOnce(UnixListener, Arc<FirewallExecutor>, Arc<ExecutorToken>) -> Fut,
    {
    }
    assert_signature(serve);
}
