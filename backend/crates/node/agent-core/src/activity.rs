//! The node-side client that reports daemon activity to the panel.

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// One activity event a node reports to the panel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActivityReport {
    /// The event name, such as `server:sftp.deny`.
    pub event: String,
    /// The server the event concerns.
    pub server: String,
    /// The reported timestamp, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<String>,
    /// The account that performed the action, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor_id: Option<String>,
    /// The client address, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ip: Option<String>,
    /// The optional description.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Event-specific properties.
    #[serde(default)]
    pub properties: serde_json::Value,
}

#[derive(Serialize)]
struct ActivityBatch<'a> {
    events: &'a [ActivityReport],
}

#[derive(Deserialize)]
struct ActivityReceipt {
    stored: usize,
}

/// Reports daemon activity batches to the panel over HTTP.
///
/// The panel authenticates the request with the node's own credential, sent as
/// a bearer token; the node id in the path must be the node that owns it.
pub struct ActivityClient {
    client: reqwest::Client,
    base_url: String,
    node_id: String,
    credential: String,
}

impl ActivityClient {
    /// Build a client for `node_id` against the panel's base URL.
    #[must_use]
    pub fn new(
        base_url: impl Into<String>,
        node_id: impl Into<String>,
        credential: impl Into<String>,
    ) -> Self {
        Self {
            client: reqwest::Client::new(),
            base_url: base_url.into().trim_end_matches('/').to_owned(),
            node_id: node_id.into(),
            credential: credential.into(),
        }
    }

    /// Report a batch of events, returning how many the panel stored.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the panel refuses the node
    /// credential, and [`DomainError::Unavailable`] when the panel cannot be
    /// reached or answers with an unexpected response.
    pub async fn report(&self, events: &[ActivityReport]) -> Result<usize, DomainError> {
        if events.is_empty() {
            return Ok(0);
        }
        let url = format!("{}/api/v1/nodes/{}/activity", self.base_url, self.node_id);
        let response = self
            .client
            .post(url)
            .bearer_auth(&self.credential)
            .json(&ActivityBatch { events })
            .send()
            .await
            .map_err(|error| {
                DomainError::unavailable(format!(
                    "reporting node activity: {}",
                    error.without_url()
                ))
            })?;
        if response.status() == reqwest::StatusCode::FORBIDDEN {
            return Err(DomainError::Forbidden);
        }
        if !response.status().is_success() {
            return Err(DomainError::unavailable(format!(
                "reporting node activity: status {}",
                response.status()
            )));
        }
        let receipt: ActivityReceipt = response.json().await.map_err(|error| {
            DomainError::unavailable(format!("reading the activity receipt: {error}"))
        })?;
        Ok(receipt.stored)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    async fn read_request(stream: &mut TcpStream) -> String {
        let mut buffer = Vec::new();
        let mut chunk = [0u8; 1024];
        let header_end = loop {
            let read = stream.read(&mut chunk).await.expect("reads");
            if read == 0 {
                break buffer.len();
            }
            buffer.extend_from_slice(&chunk[..read]);
            if let Some(position) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
                break position + 4;
            }
        };
        let headers = String::from_utf8_lossy(&buffer[..header_end]).into_owned();
        let content_length = headers
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.eq_ignore_ascii_case("content-length")
                    .then(|| value.trim().parse::<usize>().ok())
                    .flatten()
            })
            .unwrap_or(0);
        while buffer.len() < header_end + content_length {
            let read = stream.read(&mut chunk).await.expect("reads");
            if read == 0 {
                break;
            }
            buffer.extend_from_slice(&chunk[..read]);
        }
        String::from_utf8_lossy(&buffer).into_owned()
    }

    fn sample_report() -> ActivityReport {
        ActivityReport {
            event: "server:sftp.deny".to_owned(),
            server: "srv-1".to_owned(),
            timestamp: Some("2026-12-17T12:00:00Z".to_owned()),
            actor_id: Some("user-1".to_owned()),
            ip: Some("10.0.0.7".to_owned()),
            description: None,
            properties: json!({ "reason": "denied" }),
        }
    }

    #[tokio::test]
    async fn reports_the_batch_with_the_node_credential() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("binds");
        let address = listener.local_addr().expect("address");
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("accepts");
            let request = read_request(&mut stream).await;
            let body = r#"{"stored":1}"#;
            let response = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).await.expect("writes");
            request
        });

        let client = ActivityClient::new(
            format!("http://{address}/"),
            "node-1",
            "leafnode_read_secret",
        );
        let stored = client.report(&[sample_report()]).await.expect("reported");

        assert_eq!(stored, 1);
        let request = server.await.expect("server completes");
        let lower = request.to_ascii_lowercase();
        assert!(request.starts_with("POST /api/v1/nodes/node-1/activity HTTP/1.1"));
        assert!(lower.contains("authorization: bearer leafnode_read_secret"));
        assert!(request.contains("\"events\""));
        assert!(request.contains("\"server\":\"srv-1\""));
        assert!(request.contains("\"actor_id\":\"user-1\""));
        assert!(request.contains("\"reason\":\"denied\""));
    }

    #[tokio::test]
    async fn forbidden_response_is_reported_as_forbidden() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("binds");
        let address = listener.local_addr().expect("address");
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("accepts");
            let _ = read_request(&mut stream).await;
            stream
                .write_all(
                    b"HTTP/1.1 403 Forbidden\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
                )
                .await
                .expect("writes");
        });

        let client = ActivityClient::new(format!("http://{address}"), "node-1", "wrong");
        let error = client
            .report(&[sample_report()])
            .await
            .expect_err("refused");

        assert_eq!(error, DomainError::Forbidden);
    }
}
