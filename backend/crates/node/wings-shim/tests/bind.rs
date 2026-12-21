//! The Wings shim listens only on loopback or a Unix socket.

use std::os::unix::fs::PermissionsExt;

use wings_shim::{Credentials, Shim, ShimBind, ShimBindError, ShimListener, ShimServeError};

const NODE: &str = "node-1";
const SECRET: &str = "node-local-credential-0123456789abcdef";

fn shim() -> Shim {
    Shim::new(Credentials::new(NODE, SECRET).expect("valid credentials"))
}

#[test]
fn loopback_and_unix_binds_are_accepted() {
    assert_eq!(
        ShimBind::parse("127.0.0.1:8081")
            .expect("loopback")
            .to_string(),
        "127.0.0.1:8081"
    );
    assert_eq!(
        ShimBind::parse("[::1]:8081")
            .expect("loopback v6")
            .to_string(),
        "[::1]:8081"
    );
    assert_eq!(
        ShimBind::parse("localhost:8081")
            .expect("localhost")
            .to_string(),
        "127.0.0.1:8081"
    );
    assert_eq!(
        ShimBind::parse("unix:///run/leaf/shim.sock")
            .expect("unix")
            .to_string(),
        "unix:///run/leaf/shim.sock"
    );
    assert_eq!(
        ShimBind::parse("/run/leaf/shim.sock")
            .expect("unix path")
            .to_string(),
        "unix:///run/leaf/shim.sock"
    );
}

#[test]
fn non_loopback_binds_are_refused() {
    for address in [
        "0.0.0.0:8081",
        "[::]:8081",
        "192.0.2.10:8081",
        "shim.example.com:8081",
        "",
        "127.0.0.1",
        "unix:relative.sock",
    ] {
        let error = ShimBind::parse(address).expect_err("a public bind is refused");
        assert!(
            matches!(error, ShimBindError::NotLocal(_)),
            "{address}: {error}"
        );
    }
}

#[tokio::test]
async fn serving_refuses_a_non_loopback_bind_without_listening() {
    let error = wings_shim::serve(shim(), "0.0.0.0:0")
        .await
        .expect_err("a public bind is refused");
    assert!(matches!(error, ShimServeError::Bind(_)), "{error}");
}
#[tokio::test]
async fn a_unix_socket_serves_the_shim_with_private_permissions() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let directory = tempfile::tempdir().expect("tempdir");
    let path = directory.path().join("shim.sock");
    let bind = ShimBind::Unix(path.clone());
    let listener = ShimListener::bind(&bind).await.expect("binds");
    let mode = std::fs::metadata(&path)
        .expect("socket metadata")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600, "the shim socket is private to the node user");

    let server = tokio::spawn(async move { listener.serve(shim()).await });
    let mut stream = tokio::net::UnixStream::connect(&path)
        .await
        .expect("connects to the shim");
    let request = format!(
        "GET /api/remote/servers?page=0&per_page=50 HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {NODE}.{SECRET}\r\nConnection: close\r\n\r\n"
    );
    stream
        .write_all(request.as_bytes())
        .await
        .expect("writes the request");
    let mut response = Vec::new();
    stream
        .read_to_end(&mut response)
        .await
        .expect("reads the response");
    let text = String::from_utf8_lossy(&response);
    assert!(text.starts_with("HTTP/1.1 200"), "{text}");
    server.abort();
}
