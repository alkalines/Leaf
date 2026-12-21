//! Unix-socket Docker HTTP transport tests against a fake HTTP server.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use docker_policy_broker::{BrokerError, DockerTransport, UnixDockerTransport};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};

#[derive(Default)]
struct Recorded {
    requests: Vec<String>,
}

async fn read_request(stream: &mut UnixStream) -> String {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let read = stream.read(&mut chunk).await.expect("read");
        if read == 0 {
            break;
        }
        buffer.extend_from_slice(&chunk[..read]);
        let Some(header_end) = find_header_end(&buffer) else {
            continue;
        };
        let headers = String::from_utf8_lossy(&buffer[..header_end]).to_lowercase();
        let content_length = headers
            .lines()
            .find_map(|line| line.strip_prefix("content-length:"))
            .and_then(|value| value.trim().parse::<usize>().ok())
            .unwrap_or(0);
        let body_start = header_end + 4;
        if buffer.len() >= body_start + content_length {
            break;
        }
    }
    String::from_utf8(buffer).expect("utf8 request")
}

fn find_header_end(buffer: &[u8]) -> Option<usize> {
    buffer.windows(4).position(|window| window == b"\r\n\r\n")
}

fn serve_once(response: Vec<u8>, recorded: Arc<Mutex<Recorded>>) -> PathBuf {
    let temp = tempfile::tempdir().expect("tempdir");
    let socket_path = temp.keep().join("docker.sock");
    let listener = UnixListener::bind(&socket_path).expect("bind");
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.expect("accept");
        let request = read_request(&mut stream).await;
        recorded.lock().expect("lock").requests.push(request);
        stream.write_all(&response).await.expect("write");
        stream.shutdown().await.expect("shutdown");
    });
    socket_path
}

#[tokio::test]
async fn forwards_method_path_and_json_body_and_parses_content_length_response() {
    let body = json!({ "Image": "pelican/rust:1" }).to_string();
    let payload = r#"{"Id":"abc"}"#;
    let response = format!(
        "HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{payload}",
        payload.len()
    );
    let recorded = Arc::new(Mutex::new(Recorded::default()));
    let socket_path = serve_once(response.into_bytes(), Arc::clone(&recorded));
    let transport = UnixDockerTransport::new(&socket_path).expect("transport");

    let answer = transport
        .request(
            "POST",
            "/containers/create?name=leaf-test",
            Some(serde_json::from_str(&body).expect("json")),
        )
        .await
        .expect("request");

    assert_eq!(answer.status, 201);
    assert_eq!(answer.body, json!({ "Id": "abc" }));
    let requests = &recorded.lock().expect("lock").requests;
    assert_eq!(requests.len(), 1);
    assert!(requests[0].starts_with("POST /containers/create?name=leaf-test HTTP/1.1\r\n"));
    assert!(requests[0].to_lowercase().contains("host: docker\r\n"));
    assert!(requests[0].ends_with(&body));
}

#[tokio::test]
async fn decodes_chunked_responses() {
    let response = concat!(
        "HTTP/1.1 200 OK\r\n",
        "Transfer-Encoding: chunked\r\n",
        "\r\n",
        "5\r\n{\"a\":\r\n",
        "2\r\n1}\r\n",
        "0\r\n\r\n"
    );
    let recorded = Arc::new(Mutex::new(Recorded::default()));
    let socket_path = serve_once(response.as_bytes().to_vec(), recorded);
    let transport = UnixDockerTransport::new(&socket_path).expect("transport");

    let answer = transport
        .request("GET", "/containers/abc/json", None)
        .await
        .expect("request");
    assert_eq!(answer.status, 200);
    assert_eq!(answer.body, json!({ "a": 1 }));
}

#[tokio::test]
async fn plain_text_responses_are_returned_as_strings() {
    let response = "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\n\r\nOK";
    let recorded = Arc::new(Mutex::new(Recorded::default()));
    let socket_path = serve_once(response.as_bytes().to_vec(), recorded);
    let transport = UnixDockerTransport::new(&socket_path).expect("transport");

    let answer = transport
        .request("GET", "/_ping", None)
        .await
        .expect("ping");
    assert_eq!(answer.status, 200);
    assert_eq!(answer.body, json!("OK"));
}

#[tokio::test]
async fn unreachable_socket_is_reported_as_unavailable() {
    let temp = tempfile::tempdir().expect("tempdir");
    let transport = UnixDockerTransport::new(temp.path().join("missing.sock")).expect("transport");
    let error = transport
        .request("GET", "/_ping", None)
        .await
        .expect_err("unavailable");
    assert!(matches!(error, BrokerError::Unavailable { .. }));
}

#[test]
fn transport_rejects_relative_socket_paths() {
    let error = UnixDockerTransport::new("docker.sock").expect_err("relative socket");
    assert!(matches!(error, BrokerError::Malformed { .. }));
}
