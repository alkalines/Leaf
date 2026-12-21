//! Unix-socket IPC: authenticated framing, bounds, and typed request refusal.

use std::sync::Arc;

use crate::common::{FakeIncus, Layout, Recorded, executor};
use incus_executor::{
    ExecutorError, ExecutorToken, IncusExecutor, IncusExecutorClient, InstanceCreateRequest,
    InstanceKind, InstanceLifecycle, InstanceStatus, MAX_FRAME_BYTES, PoolRequest, serve,
};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};

struct Server {
    socket_path: std::path::PathBuf,
    executor: Arc<IncusExecutor>,
    token: Arc<ExecutorToken>,
    handle: tokio::task::JoinHandle<()>,
}

impl Server {
    fn start(fake: &FakeIncus, layout: &Layout) -> Self {
        let socket_path = layout.socket_path.clone();
        let listener = UnixListener::bind(&socket_path).expect("bind unix socket");
        let executor = Arc::new(executor(fake, layout.settings()));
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

async fn authenticate(stream: &mut UnixStream) {
    write_raw_frame(stream, br#"{"token":"node-local-secret"}"#).await;
    let auth = read_raw_frame(stream).await;
    assert_eq!(auth["result"], "ok");
}

#[tokio::test]
async fn authenticated_client_performs_pool_and_instance_operations() {
    let layout = Layout::new();
    let fake = FakeIncus::default();
    fake.set_instances(vec![json!({ "name": "leaf-a", "status": "Running" })]);
    fake.set_pools(vec![json!({
        "name": "leaf-data",
        "driver": "dir",
        "config": { "source": "/data/leaf-data" },
    })]);
    fake.set_pool_source("leaf", &layout.source("pool"));
    let source_dir = layout.root.join("leaf-data");
    std::fs::create_dir_all(&source_dir).expect("pool source");
    let server = Server::start(&fake, &layout);

    let mut client = IncusExecutorClient::connect(&server.socket_path, Arc::clone(&server.token))
        .await
        .expect("connect");

    let pool = client
        .create_pool(PoolRequest {
            name: "leaf-data".to_owned(),
            driver: "dir".to_owned(),
            source: source_dir.display().to_string(),
        })
        .await
        .expect("create pool over ipc");
    assert_eq!(pool.name, "leaf-data");

    let pools = client.list_pools().await.expect("list pools over ipc");
    assert_eq!(pools.len(), 1);

    client
        .delete_pool("leaf-data")
        .await
        .expect("delete pool over ipc");

    client
        .create_instance(InstanceCreateRequest {
            name: "leaf-a".to_owned(),
            kind: InstanceKind::Container,
            image: "images:alpine/3.22".to_owned(),
            cores: 1,
            memory_mb: 256,
            disk_gb: 2,
            network: None,
            pool: None,
        })
        .await
        .expect("create instance over ipc");

    let instances = client
        .list_instances()
        .await
        .expect("list instances over ipc");
    assert_eq!(instances.len(), 1);
    assert_eq!(instances[0].status, InstanceLifecycle::Running);

    let status = client
        .instance_status("leaf-a")
        .await
        .expect("instance status over ipc");
    assert_eq!(
        status,
        InstanceStatus {
            name: "leaf-a".to_owned(),
            status: InstanceLifecycle::Running,
            memory_limit_mb: 512,
        }
    );

    client
        .start_instance("leaf-a")
        .await
        .expect("start over ipc");
    client.stop_instance("leaf-a").await.expect("stop over ipc");
    client
        .force_stop_instance("leaf-a")
        .await
        .expect("force stop over ipc");
    client
        .delete_instance("leaf-a")
        .await
        .expect("delete over ipc");

    let calls = fake.calls();
    assert!(calls.iter().any(|call| matches!(
        call,
        Recorded::Request { method, path, .. }
            if method == "POST" && path == "/storage-pools"
    )));
    assert!(calls.iter().any(|call| matches!(
        call,
        Recorded::Create(request) if request.name == "leaf-a"
    )));
    assert!(calls.iter().any(|call| matches!(
        call,
        Recorded::SetState { name, action }
            if name == "leaf-a" && action == "start"
    )));
    assert!(
        calls
            .iter()
            .any(|call| matches!(call, Recorded::Delete(name) if name == "leaf-a"))
    );
    assert_eq!(
        server.executor.allowed_roots(),
        layout.settings().allowed_roots()
    );
}

#[tokio::test]
async fn wrong_or_missing_token_is_refused() {
    let layout = Layout::new();
    let fake = FakeIncus::default();
    let server = Server::start(&fake, &layout);

    let wrong = Arc::new(ExecutorToken::new("not-the-secret"));
    let Err(error) = IncusExecutorClient::connect(&server.socket_path, wrong).await else {
        panic!("wrong token must be refused");
    };
    assert_eq!(error, ExecutorError::Unauthorized);

    let mut stream = UnixStream::connect(&server.socket_path)
        .await
        .expect("connect");
    write_raw_frame(&mut stream, br#"{"op":"list_pools"}"#).await;
    let response = read_raw_frame(&mut stream).await;
    assert_eq!(response["result"], "denied");
    assert_eq!(response["error"]["code"], "unauthorized");

    assert_eq!(fake.calls(), Vec::new());
}

#[tokio::test]
async fn oversized_frames_are_refused() {
    let layout = Layout::new();
    let fake = FakeIncus::default();
    let server = Server::start(&fake, &layout);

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
    authenticate(&mut stream).await;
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
async fn malformed_or_unknown_requests_are_refused_without_touching_the_daemon() {
    let layout = Layout::new();
    let fake = FakeIncus::default();
    let server = Server::start(&fake, &layout);

    let mut stream = UnixStream::connect(&server.socket_path)
        .await
        .expect("connect");
    authenticate(&mut stream).await;

    write_raw_frame(&mut stream, b"not json").await;
    let response = read_raw_frame(&mut stream).await;
    assert_eq!(response["outcome"], "error");
    assert_eq!(response["error"]["code"], "validation");
    assert_eq!(response["error"]["field"], "request");

    write_raw_frame(
        &mut stream,
        br#"{"op":"create_pool","name":"leaf-data","driver":"dir","source":"/data/leaf-data","script":"flush"}"#,
    )
    .await;
    let response = read_raw_frame(&mut stream).await;
    assert_eq!(response["outcome"], "error");
    assert_eq!(response["error"]["code"], "validation");
    assert_eq!(response["error"]["field"], "script");

    write_raw_frame(
        &mut stream,
        br#"{"op":"request","method":"GET","path":"/instances"}"#,
    )
    .await;
    let response = read_raw_frame(&mut stream).await;
    assert_eq!(response["outcome"], "error");
    assert_eq!(response["error"]["code"], "validation");
    assert_eq!(response["error"]["field"], "request");

    write_raw_frame(
        &mut stream,
        br#"{"op":"create_pool","name":"leaf-data","driver":"dir","source":"/etc/leaf-pool"}"#,
    )
    .await;
    let response = read_raw_frame(&mut stream).await;
    assert_eq!(response["outcome"], "error");
    assert_eq!(response["error"]["code"], "forbidden");
    assert_eq!(response["error"]["field"], "source");

    let mut client = IncusExecutorClient::connect(&server.socket_path, Arc::clone(&server.token))
        .await
        .expect("connect");
    let error = client
        .create_pool(PoolRequest {
            name: "leaf-data".to_owned(),
            driver: "dir".to_owned(),
            source: "/etc/leaf-pool".to_owned(),
        })
        .await
        .expect_err("outside allowed roots");
    assert!(matches!(error, ExecutorError::Forbidden { .. }));

    assert_eq!(fake.calls(), Vec::new());
}

#[test]
fn the_ipc_server_accepts_only_a_unix_listener() {
    fn assert_signature<F, Fut>(_: F)
    where
        F: FnOnce(UnixListener, Arc<IncusExecutor>, Arc<ExecutorToken>) -> Fut,
    {
    }
    assert_signature(serve);
}

#[test]
fn the_token_debug_output_is_redacted() {
    let token = ExecutorToken::new("node-local-secret");
    assert_eq!(format!("{token:?}"), "ExecutorToken([redacted])");
}
