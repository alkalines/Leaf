//! SFTP authentication forwarding to the panel.
//!
//! Wings posts the login to the shim; the shim forwards it to the panel's
//! `/api/remote/sftp/auth` with the node's own credential, so the node never
//! holds user records, passwords, or SSH keys.

use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Shim;

/// What Wings posts to validate SFTP credentials.
#[derive(Debug, Deserialize)]
pub(crate) struct SftpRequest {
    #[serde(rename = "type", default = "default_kind")]
    kind: String,
    username: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    ip: String,
}

fn default_kind() -> String {
    "password".to_owned()
}

/// One SFTP login forwarded to the panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SftpAuthRequest {
    /// `password` or `public_key`.
    #[serde(rename = "type")]
    pub kind: String,
    /// The `user.server` login name.
    pub username: String,
    /// The password or public key.
    pub password: String,
    /// The client address, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ip: Option<String>,
}

/// Why the panel refused or could not answer an SFTP login.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SftpPanelError {
    /// The username, server, password, or key did not match.
    InvalidCredentials,
    /// The login was authenticated but is not allowed SFTP access.
    Denied,
    /// Too many failed logins inside the window.
    Throttled,
    /// The panel could not be reached or answered unexpectedly.
    Unreachable(String),
}

/// The panel's SFTP authentication endpoint.
#[async_trait]
pub trait PanelSftp: Send + Sync {
    /// Forward one login and return the panel's answer.
    ///
    /// # Errors
    ///
    /// Returns the panel's refusal, or [`SftpPanelError::Unreachable`] when the
    /// panel cannot be reached or answers unexpectedly.
    async fn authenticate(&self, request: &SftpAuthRequest) -> Result<Value, SftpPanelError>;
}

/// Forwards SFTP logins to the panel's `/api/remote/sftp/auth` over the node's
/// E2EE transport.
#[derive(Debug, Clone)]
pub struct HttpPanelSftp {
    e2ee: Arc<agent_core::NodeE2eeClient>,
}

impl HttpPanelSftp {
    /// Build a forwarder over the node's E2EE client.
    #[must_use]
    pub fn new(e2ee: Arc<agent_core::NodeE2eeClient>) -> Self {
        Self { e2ee }
    }
}

#[async_trait]
impl PanelSftp for HttpPanelSftp {
    async fn authenticate(&self, request: &SftpAuthRequest) -> Result<Value, SftpPanelError> {
        let answer = self
            .e2ee
            .post_json("/api/remote/sftp/auth", request)
            .await
            .map_err(|error| match error {
                leaf_kernel::error::DomainError::Forbidden => SftpPanelError::Denied,
                other => SftpPanelError::Unreachable(other.to_string()),
            })?;
        if answer.status == reqwest::StatusCode::OK {
            return serde_json::from_slice(&answer.body)
                .map_err(|error| SftpPanelError::Unreachable(error.to_string()));
        }
        match answer.status.as_u16() {
            401 => Err(SftpPanelError::InvalidCredentials),
            403 => Err(SftpPanelError::Denied),
            429 => Err(SftpPanelError::Throttled),
            _ => Err(SftpPanelError::Unreachable(format!(
                "the panel answered HTTP {}",
                answer.status
            ))),
        }
    }
}

impl Shim {
    /// Forward one SFTP login to the panel.
    pub(crate) async fn authenticate_sftp(
        &self,
        request: &SftpRequest,
    ) -> Result<Value, SftpPanelError> {
        let Some(panel) = self.panel_sftp.as_ref() else {
            return Err(SftpPanelError::Unreachable(
                "the panel SFTP endpoint is not configured".to_owned(),
            ));
        };
        let forwarded = SftpAuthRequest {
            kind: request.kind.clone(),
            username: request.username.clone(),
            password: request.password.clone(),
            ip: (!request.ip.is_empty()).then(|| request.ip.clone()),
        };
        panel.authenticate(&forwarded).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use leaf_kernel::clock::{Clock as _, SystemClock};
    use pq_envelope::{Envelope, Hello, IdentityKeypair};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    async fn read_request(stream: &mut TcpStream) -> (String, Vec<u8>) {
        let mut buffer = Vec::new();
        let mut chunk = [0u8; 4096];
        let header_end = loop {
            let read = stream.read(&mut chunk).await.expect("reads");
            assert!(read > 0, "the client closed before the headers");
            buffer.extend_from_slice(&chunk[..read]);
            if let Some(position) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
                break position + 4;
            }
        };
        let headers = String::from_utf8_lossy(&buffer[..header_end]).into_owned();
        let length = headers
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.eq_ignore_ascii_case("content-length")
                    .then(|| value.trim().parse::<usize>().ok())?
            })
            .unwrap_or(0);
        while buffer.len() < header_end + length {
            let read = stream.read(&mut chunk).await.expect("reads");
            if read == 0 {
                break;
            }
            buffer.extend_from_slice(&chunk[..read]);
        }
        (headers, buffer[header_end..header_end + length].to_vec())
    }

    async fn write_response(stream: &mut TcpStream, status: u16, body: &[u8]) {
        let head = format!(
            "HTTP/1.1 {status} OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
            body.len()
        );
        stream.write_all(head.as_bytes()).await.expect("head");
        stream.write_all(body).await.expect("body");
        stream.shutdown().await.expect("shutdown");
    }

    #[tokio::test]
    async fn forwards_sftp_auth_as_a_sealed_node_envelope() {
        let panel = Arc::new(IdentityKeypair::generate().expect("panel identity"));
        let node = Arc::new(IdentityKeypair::generate().expect("node identity"));
        let node_public = node.public();
        let panel_public = panel.public();
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let address = listener.local_addr().expect("address");
        let server_panel = Arc::clone(&panel);
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("handshake accept");
            let (headers, body) = read_request(&mut stream).await;
            assert!(
                headers.starts_with("POST /api/v1/node-agent/handshake"),
                "{headers}"
            );
            let hello: Hello = serde_json::from_slice(&body).expect("hello");
            let (reply, session) = pq_envelope::respond(
                &server_panel,
                &node_public,
                &hello,
                SystemClock.now().as_millisecond(),
            )
            .expect("reply");
            write_response(
                &mut stream,
                200,
                &serde_json::to_vec(&reply).expect("reply json"),
            )
            .await;

            let (mut stream, _) = listener.accept().await.expect("request accept");
            let (headers, body) = read_request(&mut stream).await;
            assert!(
                headers.starts_with("POST /api/remote/sftp/auth"),
                "{headers}"
            );
            assert!(
                !headers.to_ascii_lowercase().contains("authorization"),
                "the local Wings token is not sent to the panel"
            );
            let envelope = Envelope::from_json(&body).expect("envelope");
            let opened = session
                .open(&envelope, SystemClock.now().as_millisecond())
                .expect("opened");
            let forwarded: SftpAuthRequest =
                serde_json::from_slice(&opened.plaintext).expect("forwarded login");
            assert_eq!(forwarded.username, "owner.srv");
            assert_eq!(forwarded.password, "pw");
            let answer = session
                .seal_response(
                    &opened.request_id,
                    br#"{"user":"owner"}"#,
                    SystemClock.now().as_millisecond(),
                )
                .expect("sealed answer");
            write_response(&mut stream, 200, &answer.to_json().expect("answer json")).await;
        });

        let client = Arc::new(agent_core::NodeE2eeClient::new(
            format!("http://{address}"),
            "node-1",
            node,
            panel_public,
            Arc::new(SystemClock),
        ));
        let panel_sftp = HttpPanelSftp::new(client);
        let answer = panel_sftp
            .authenticate(&SftpAuthRequest {
                kind: "password".to_owned(),
                username: "owner.srv".to_owned(),
                password: "pw".to_owned(),
                ip: Some("127.0.0.1".to_owned()),
            })
            .await
            .expect("authenticated");
        assert_eq!(answer["user"], "owner");
        server.await.expect("server task");
    }
}
