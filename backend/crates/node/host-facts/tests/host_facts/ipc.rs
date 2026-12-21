//! Unix-socket IPC: authenticated framing, bounds, malformed requests, and
//! failure reporting over the wire.

use std::path::PathBuf;
use std::sync::Arc;

use host_facts::{
    HostFactsClient, HostFactsError, HostFactsService, HostFactsToken, MAX_FRAME_BYTES, serve,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};

use crate::common::{FakeSource, sample_facts};

struct Server {
    socket_path: PathBuf,
    token: Arc<HostFactsToken>,
    handle: tokio::task::JoinHandle<()>,
}

impl Server {
    fn start(source: Arc<FakeSource>, dir: &std::path::Path) -> Self {
        let socket_path = dir.join("host-facts.sock");
        let listener = UnixListener::bind(&socket_path).expect("bind unix socket");
        let service = Arc::new(HostFactsService::new(source));
        let token = Arc::new(HostFactsToken::new("node-local-secret"));
        let handle = tokio::spawn(serve(listener, service, Arc::clone(&token)));
        Self {
            socket_path,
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
async fn facts_round_trip_over_ipc() {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = Arc::new(FakeSource::healthy(sample_facts()));
    let server = Server::start(source.clone(), dir.path());

    let mut client = HostFactsClient::connect(&server.socket_path, Arc::clone(&server.token))
        .await
        .expect("connect");
    let facts = client.facts().await.expect("facts over ipc");

    assert_eq!(facts, sample_facts());
    assert_eq!(facts.addresses(), ["127.0.0.1", "2001:db8::1"]);
    assert_eq!(source.calls(), 1);
}

#[tokio::test]
async fn source_failure_reports_unavailable_with_the_reason_over_ipc() {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = Arc::new(FakeSource::failing("sysinfo refresh failed"));
    let server = Server::start(source, dir.path());

    let mut client = HostFactsClient::connect(&server.socket_path, Arc::clone(&server.token))
        .await
        .expect("connect");
    let error = client.facts().await.expect_err("source failure surfaces");

    assert_eq!(
        error,
        HostFactsError::Unavailable {
            reason: "sysinfo refresh failed".to_owned(),
        }
    );
}

#[tokio::test]
async fn wrong_or_missing_token_is_refused() {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = Arc::new(FakeSource::healthy(sample_facts()));
    let server = Server::start(source.clone(), dir.path());

    let wrong = Arc::new(HostFactsToken::new("not-the-secret"));
    let Err(error) = HostFactsClient::connect(&server.socket_path, wrong).await else {
        panic!("wrong token must be refused");
    };
    assert_eq!(error, HostFactsError::Unauthorized);

    let mut stream = UnixStream::connect(&server.socket_path)
        .await
        .expect("connect");
    write_raw_frame(&mut stream, br#"{"op":"facts"}"#).await;
    let response = read_raw_frame(&mut stream).await;
    assert_eq!(response["result"], "denied");
    assert_eq!(response["error"]["code"], "unauthorized");
    assert_eq!(source.calls(), 0);
}

#[tokio::test]
async fn oversized_frames_are_refused() {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = Arc::new(FakeSource::healthy(sample_facts()));
    let server = Server::start(source.clone(), dir.path());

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
    assert_eq!(source.calls(), 0);
}

#[tokio::test]
async fn malformed_requests_are_refused() {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = Arc::new(FakeSource::healthy(sample_facts()));
    let server = Server::start(source.clone(), dir.path());

    let mut stream = UnixStream::connect(&server.socket_path)
        .await
        .expect("connect");
    write_raw_frame(&mut stream, br#"{"token":"node-local-secret"}"#).await;
    let auth = read_raw_frame(&mut stream).await;
    assert_eq!(auth["result"], "ok");

    write_raw_frame(&mut stream, br#"{"op":"facts","extra":true}"#).await;
    let response = read_raw_frame(&mut stream).await;
    assert_eq!(response["outcome"], "error");
    assert_eq!(response["error"]["code"], "protocol");

    write_raw_frame(&mut stream, br#"{"op":"reset"}"#).await;
    let response = read_raw_frame(&mut stream).await;
    assert_eq!(response["outcome"], "error");
    assert_eq!(response["error"]["code"], "protocol");
    assert_eq!(source.calls(), 0);
}

#[tokio::test]
async fn the_token_debug_output_is_redacted() {
    let token = HostFactsToken::new("super-secret-token");
    let debug = format!("{token:?}");
    assert!(!debug.contains("super-secret-token"), "{debug}");
    assert_eq!(debug, "HostFactsToken([redacted])");
}

#[test]
fn the_ipc_server_accepts_only_a_unix_listener() {
    fn assert_signature<F, Fut>(_: F)
    where
        F: FnOnce(UnixListener, Arc<HostFactsService>, Arc<HostFactsToken>) -> Fut,
    {
    }
    assert_signature(serve);
}
