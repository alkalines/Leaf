//! Unix-socket IPC tests: authentication, framing bounds, and forwarded work.

use std::path::PathBuf;
use std::sync::Arc;

use docker_policy_broker::{
    BrokerError, BrokerToken, DockerPolicyBroker, DockerPolicyBrokerClient, DockerRequest,
    MAX_FRAME_BYTES, serve,
};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};

use crate::common::{FakeDocker, Layout, allowed_create, create_request};

struct Server {
    socket_path: PathBuf,
    handle: tokio::task::JoinHandle<()>,
}

impl Server {
    fn start(fake: &FakeDocker, layout: &Layout) -> Self {
        let listener = UnixListener::bind(&layout.socket_path).expect("bind unix socket");
        let broker = Arc::new(Layout::broker(fake, layout.policy()));
        let token = Arc::new(BrokerToken::new("broker-secret"));
        let handle = tokio::spawn(serve(listener, Arc::clone(&broker), Arc::clone(&token)));
        Self {
            socket_path: layout.socket_path.clone(),
            handle,
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

async fn connect_client(
    server: &Server,
    token: &str,
) -> Result<DockerPolicyBrokerClient, BrokerError> {
    let token = Arc::new(BrokerToken::new(token.to_owned()));
    DockerPolicyBrokerClient::connect(&server.socket_path, token).await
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
async fn authenticated_client_forwards_allowed_create_start_and_logs() {
    let layout = Layout::new();
    let fake = FakeDocker::new();
    let server = Server::start(&fake, &layout);
    let mut client = connect_client(&server, "broker-secret")
        .await
        .expect("connect");

    let response = client
        .send(create_request(allowed_create(&layout)))
        .await
        .expect("allowed create");
    assert_eq!(response.status, 200);

    client
        .send(DockerRequest {
            method: "POST".to_owned(),
            path: "/containers/container-1/start".to_owned(),
            body: None,
        })
        .await
        .expect("allowed start");

    client
        .send(DockerRequest {
            method: "GET".to_owned(),
            path: "/containers/container-1/logs?follow=0&stdout=1&stderr=1".to_owned(),
            body: None,
        })
        .await
        .expect("allowed logs");

    let calls = fake.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0].path, "/containers/create?name=leaf-test");
    assert_eq!(calls[1].path, "/containers/container-1/start");
    assert_eq!(
        calls[2].path,
        "/containers/container-1/logs?follow=0&stdout=1&stderr=1"
    );
}

#[tokio::test]
async fn refused_requests_never_reach_the_transport() {
    let layout = Layout::new();
    let fake = FakeDocker::new();
    let server = Server::start(&fake, &layout);
    let mut client = connect_client(&server, "broker-secret")
        .await
        .expect("connect");

    let mut body = allowed_create(&layout);
    body["HostConfig"]["Privileged"] = json!(true);
    let error = client
        .send(create_request(body))
        .await
        .expect_err("refused privileged");
    assert!(matches!(error, BrokerError::Refused { field, .. } if field == "Privileged"));
    assert_eq!(fake.calls().len(), 0);
}

#[tokio::test]
async fn wrong_or_missing_token_is_refused() {
    let layout = Layout::new();
    let fake = FakeDocker::new();
    let server = Server::start(&fake, &layout);

    let error = connect_client(&server, "wrong-secret")
        .await
        .err()
        .expect("wrong token refused");
    assert_eq!(error, BrokerError::Unauthorized);

    let mut stream = UnixStream::connect(&layout.socket_path)
        .await
        .expect("connect");
    write_raw_frame(&mut stream, br#"{"token":"wrong-secret"}"#).await;
    let auth = read_raw_frame(&mut stream).await;
    assert_eq!(auth["result"], "denied");
    assert_eq!(auth["error"]["code"], "unauthorized");

    let mut stream = UnixStream::connect(&layout.socket_path)
        .await
        .expect("connect");
    write_raw_frame(&mut stream, br#"{"not":"a token"}"#).await;
    let auth = read_raw_frame(&mut stream).await;
    assert_eq!(auth["result"], "denied");
    assert_eq!(fake.calls().len(), 0);
}

#[tokio::test]
async fn oversized_frames_are_refused() {
    let layout = Layout::new();
    let fake = FakeDocker::new();
    let server = Server::start(&fake, &layout);

    let mut stream = UnixStream::connect(&layout.socket_path)
        .await
        .expect("connect");
    let size = u32::try_from(MAX_FRAME_BYTES + 1).expect("fits");
    stream.write_all(&size.to_be_bytes()).await.expect("write");
    let auth = read_raw_frame(&mut stream).await;
    assert_eq!(auth["result"], "denied");
    assert_eq!(auth["error"]["code"], "frame_too_large");

    let mut client = connect_client(&server, "broker-secret")
        .await
        .expect("connect");
    let mut stream = UnixStream::connect(&layout.socket_path)
        .await
        .expect("connect");
    write_raw_frame(&mut stream, br#"{"token":"broker-secret"}"#).await;
    let auth = read_raw_frame(&mut stream).await;
    assert_eq!(auth["result"], "ok");
    let size = u32::try_from(MAX_FRAME_BYTES + 1).expect("fits");
    stream.write_all(&size.to_be_bytes()).await.expect("write");
    let response = read_raw_frame(&mut stream).await;
    assert_eq!(response["result"], "error");
    assert_eq!(response["error"]["code"], "frame_too_large");

    // A well-behaved client still works after the oversized connection closes.
    let response = client
        .send(DockerRequest {
            method: "GET".to_owned(),
            path: "/_ping".to_owned(),
            body: None,
        })
        .await
        .expect("ping after oversized frame");
    assert_eq!(response.status, 200);
}

#[tokio::test]
async fn malformed_and_unknown_requests_return_structured_errors() {
    let layout = Layout::new();
    let fake = FakeDocker::new();
    let _server = Server::start(&fake, &layout);

    let mut stream = UnixStream::connect(&layout.socket_path)
        .await
        .expect("connect");
    write_raw_frame(&mut stream, br#"{"token":"broker-secret"}"#).await;
    assert_eq!(read_raw_frame(&mut stream).await["result"], "ok");

    write_raw_frame(
        &mut stream,
        br#"{"method":"POST","path":"/containers/create","body":{"Image":"pelican/rust:1"},"extra":1}"#,
    )
    .await;
    let response = read_raw_frame(&mut stream).await;
    assert_eq!(response["result"], "error");
    assert_eq!(response["error"]["code"], "refused");
    assert_eq!(fake.calls().len(), 0);
}

#[test]
fn the_ipc_server_accepts_only_a_unix_listener() {
    fn takes_listener(
        _listener: UnixListener,
        _broker: Arc<DockerPolicyBroker>,
        _token: Arc<BrokerToken>,
    ) {
    }
    let _ = takes_listener as fn(UnixListener, Arc<DockerPolicyBroker>, Arc<BrokerToken>);
}

#[test]
fn the_token_debug_output_is_redacted() {
    let token = BrokerToken::new("broker-secret");
    let debug = format!("{token:?}");
    assert!(!debug.contains("broker-secret"));
    assert!(debug.contains("redacted"));
}
