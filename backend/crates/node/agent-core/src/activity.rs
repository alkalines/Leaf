//! The node-side client that reports daemon activity to the panel.

use std::sync::Arc;

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

use crate::e2ee::NodeE2eeClient;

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

/// Reports daemon activity batches to the panel over the node E2EE transport.
pub struct ActivityClient {
    e2ee: Arc<NodeE2eeClient>,
}

impl ActivityClient {
    /// Build a client that sends batches through `e2ee`.
    #[must_use]
    pub fn new(e2ee: Arc<NodeE2eeClient>) -> Self {
        Self { e2ee }
    }

    /// Report a batch of events, returning how many the panel stored.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the panel refuses the node
    /// identity, and [`DomainError::Unavailable`] when the panel cannot be
    /// reached or answers with an unexpected response.
    pub async fn report(&self, events: &[ActivityReport]) -> Result<usize, DomainError> {
        if events.is_empty() {
            return Ok(0);
        }
        let path = format!("/api/v1/nodes/{}/activity", self.e2ee.node_id());
        let answer = self
            .e2ee
            .post_json(&path, &ActivityBatch { events })
            .await?;
        if answer.status == reqwest::StatusCode::FORBIDDEN {
            return Err(DomainError::Forbidden);
        }
        if !answer.is_success() {
            return Err(DomainError::unavailable(format!(
                "reporting node activity: status {}",
                answer.status
            )));
        }
        let receipt: ActivityReceipt = serde_json::from_slice(&answer.body).map_err(|error| {
            DomainError::unavailable(format!("reading the activity receipt: {error}"))
        })?;
        Ok(receipt.stored)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use leaf_kernel::clock::{Clock, SystemClock};
    use pq_envelope::{Envelope, Hello, IdentityKeypair, Reply, Session};

    use super::*;

    async fn read_request(stream: &mut tokio::net::TcpStream) -> (String, Vec<u8>) {
        use tokio::io::AsyncReadExt;
        let mut buffer = Vec::new();
        let mut chunk = [0u8; 4096];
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

    async fn write_response(stream: &mut tokio::net::TcpStream, status: u16, body: &[u8]) {
        use tokio::io::AsyncWriteExt;
        let head = format!(
            "HTTP/1.1 {status} OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(head.as_bytes()).await;
        let _ = stream.write_all(body).await;
        let _ = stream.shutdown().await;
    }

    #[tokio::test]
    async fn reports_activity_inside_a_sealed_request() {
        let panel = IdentityKeypair::generate().expect("panel identity");
        let node = Arc::new(IdentityKeypair::generate().expect("node identity"));
        let node_public = node.public();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("listener");
        let address = listener.local_addr().expect("address");
        let panel_for_server = Arc::new(panel);
        let server_panel = Arc::clone(&panel_for_server);
        let server_node = node_public.clone();
        let server = tokio::spawn(async move {
            let mut session: Option<Session> = None;
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let (headers, body) = read_request(&mut stream).await;
                if headers.starts_with("POST /api/v1/node-agent/handshake") {
                    let hello: Hello = serde_json::from_slice(&body).expect("hello");
                    let (reply, established) = pq_envelope::respond(
                        &server_panel,
                        &server_node,
                        &hello,
                        SystemClock.now().as_millisecond(),
                    )
                    .expect("reply");
                    session = Some(established);
                    let reply = serde_json::to_vec(&reply).expect("reply json");
                    write_response(&mut stream, 200, &reply).await;
                    continue;
                }
                let envelope: Envelope = serde_json::from_slice(&body).expect("envelope");
                let established = session.as_ref().expect("handshake first");
                let opened = established
                    .open(&envelope, SystemClock.now().as_millisecond())
                    .expect("opened");
                assert!(opened.plaintext.windows(6).any(|w| w == b"events"));
                let response = established
                    .seal_response(
                        &opened.request_id,
                        br#"{"stored":2}"#,
                        SystemClock.now().as_millisecond(),
                    )
                    .expect("sealed response");
                let response = response.to_json().expect("response json");
                write_response(&mut stream, 200, &response).await;
                break;
            }
        });

        let client = Arc::new(NodeE2eeClient::new(
            format!("http://{address}"),
            "node-1",
            node,
            panel_for_server.public(),
            Arc::new(SystemClock),
        ));
        let activity = ActivityClient::new(client);
        let events = vec![
            ActivityReport {
                event: "server:sftp.deny".to_owned(),
                server: "srv-1".to_owned(),
                timestamp: None,
                actor_id: None,
                ip: None,
                description: None,
                properties: serde_json::json!({}),
            },
            ActivityReport {
                event: "server:sftp.allow".to_owned(),
                server: "srv-1".to_owned(),
                timestamp: None,
                actor_id: None,
                ip: None,
                description: None,
                properties: serde_json::json!({}),
            },
        ];
        let stored = activity.report(&events).await.expect("reported");
        assert_eq!(stored, 2);
        server.abort();
    }

    #[tokio::test]
    async fn a_token_only_panel_answer_is_not_accepted() {
        let panel = IdentityKeypair::generate().expect("panel identity");
        let node = Arc::new(IdentityKeypair::generate().expect("node identity"));
        let node_public = node.public();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("listener");
        let address = listener.local_addr().expect("address");
        let panel_public = panel.public();
        let server = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let (headers, body) = read_request(&mut stream).await;
                if headers.starts_with("POST /api/v1/node-agent/handshake") {
                    let hello: Hello = serde_json::from_slice(&body).expect("hello");
                    let (reply, _) = pq_envelope::respond(
                        &panel,
                        &node_public,
                        &hello,
                        SystemClock.now().as_millisecond(),
                    )
                    .expect("reply");
                    let reply: Reply = reply;
                    write_response(&mut stream, 200, &serde_json::to_vec(&reply).expect("json"))
                        .await;
                    continue;
                }
                // A plaintext/token-only answer is not an envelope.
                write_response(&mut stream, 200, br#"{"stored":2}"#).await;
            }
        });

        let client = Arc::new(NodeE2eeClient::new(
            format!("http://{address}"),
            "node-1",
            node,
            panel_public,
            Arc::new(SystemClock),
        ));
        let activity = ActivityClient::new(client);
        let error = activity
            .report(&[ActivityReport {
                event: "server:sftp.deny".to_owned(),
                server: "srv-1".to_owned(),
                timestamp: None,
                actor_id: None,
                ip: None,
                description: None,
                properties: serde_json::json!({}),
            }])
            .await
            .expect_err("plaintext answer refused");
        assert!(matches!(error, DomainError::Unavailable(_)), "{error:?}");
        server.abort();
    }
}
