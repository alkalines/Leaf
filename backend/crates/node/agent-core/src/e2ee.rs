//! The node's E2EE HTTP client for every panel-facing call.

use std::sync::Arc;
use std::time::Duration;

use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use pq_envelope::{Envelope, IdentityKeypair, IdentityPublic, Reply, Session};
use reqwest::Method;
use serde::Serialize;
use tokio::sync::Mutex;

/// The panel's response after opening the encrypted envelope.
#[derive(Debug, Clone)]
pub struct E2eeAnswer {
    /// The HTTP status the panel answered.
    pub status: reqwest::StatusCode,
    /// The decrypted response body.
    pub body: Vec<u8>,
}

impl E2eeAnswer {
    /// Whether the panel answered with a success status.
    #[must_use]
    pub fn is_success(&self) -> bool {
        self.status.is_success()
    }
}

/// Sends requests to the panel inside an authenticated E2EE session.
pub struct NodeE2eeClient {
    client: reqwest::Client,
    base_url: String,
    node_id: String,
    identity: Arc<IdentityKeypair>,
    panel: IdentityPublic,
    clock: Arc<dyn Clock>,
    session: Mutex<Option<Arc<Session>>>,
}

impl std::fmt::Debug for NodeE2eeClient {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NodeE2eeClient")
            .field("base_url", &self.base_url)
            .field("node_id", &self.node_id)
            .field("panel_fingerprint", &self.panel.fingerprint())
            .finish_non_exhaustive()
    }
}

impl NodeE2eeClient {
    /// Build a client for one node and its pinned panel identity.
    #[must_use]
    pub fn new(
        base_url: impl Into<String>,
        node_id: impl Into<String>,
        identity: Arc<IdentityKeypair>,
        panel: IdentityPublic,
        clock: Arc<dyn Clock>,
    ) -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            client,
            base_url: base_url.into().trim_end_matches('/').to_owned(),
            node_id: node_id.into(),
            identity,
            panel,
            clock,
            session: Mutex::new(None),
        }
    }

    /// Use `client` for the underlying HTTP transport.
    #[must_use]
    pub fn with_http_client(mut self, client: reqwest::Client) -> Self {
        self.client = client;
        self
    }

    /// The panel identity this node pins.
    #[must_use]
    pub fn panel(&self) -> &IdentityPublic {
        &self.panel
    }

    /// The node id this client authenticates as.
    #[must_use]
    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    /// The node identity this client authenticates with.
    #[must_use]
    pub fn identity(&self) -> &IdentityKeypair {
        &self.identity
    }

    /// Forget the current session, forcing a fresh handshake on the next call.
    pub async fn reset_session(&self) {
        *self.session.lock().await = None;
    }

    async fn session(&self) -> Result<Arc<Session>, DomainError> {
        let now_ms = self.clock.now().as_millisecond();
        if let Some(session) = self.session.lock().await.clone()
            && !session.is_expired(now_ms)
        {
            return Ok(session);
        }
        let session = Arc::new(self.handshake().await?);
        *self.session.lock().await = Some(Arc::clone(&session));
        Ok(session)
    }

    async fn handshake(&self) -> Result<Session, DomainError> {
        let now_ms = self.clock.now().as_millisecond();
        let (hello, pending) =
            pq_envelope::initiate(&self.identity, &self.panel, &self.node_id, now_ms)
                .map_err(|error| DomainError::unavailable(error.to_string()))?;
        let response = self
            .client
            .post(format!("{}/api/v1/node-agent/handshake", self.base_url))
            .json(&hello)
            .send()
            .await
            .map_err(|error| {
                DomainError::unavailable(format!("panel E2EE handshake: {}", error.without_url()))
            })?;
        let status = response.status();
        if !status.is_success() {
            return Err(match status.as_u16() {
                401 | 403 => DomainError::Forbidden,
                _ => {
                    DomainError::unavailable(format!("panel E2EE handshake answered HTTP {status}"))
                }
            });
        }
        let reply: Reply = response.json().await.map_err(|error| {
            DomainError::unavailable(format!("reading the panel E2EE reply: {error}"))
        })?;
        pending
            .finish(&reply, &self.panel, self.clock.now().as_millisecond())
            .map_err(|error| DomainError::unavailable(error.to_string()))
    }

    /// Send a request inside the E2EE session, retrying once with a fresh
    /// session when the panel rejects or the session expired.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the panel refuses the node
    /// identity, and [`DomainError::Unavailable`] when the panel cannot be
    /// reached or the envelope fails verification.
    pub async fn request(
        &self,
        method: Method,
        path: &str,
        body: &[u8],
    ) -> Result<E2eeAnswer, DomainError> {
        let mut retried = false;
        loop {
            let session = self.session().await?;
            let request_id = pq_envelope::new_request_id();
            let now_ms = self.clock.now().as_millisecond();
            let envelope = session
                .seal(&request_id, body, now_ms)
                .map_err(|error| DomainError::unavailable(error.to_string()))?;
            let encoded = envelope
                .to_json()
                .map_err(|error| DomainError::unavailable(error.to_string()))?;
            let response = self
                .client
                .request(method.clone(), format!("{}{path}", self.base_url))
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(encoded)
                .send()
                .await
                .map_err(|error| {
                    DomainError::unavailable(format!("panel request: {}", error.without_url()))
                })?;
            let status = response.status();
            let bytes = response.bytes().await.map_err(|error| {
                DomainError::unavailable(format!("reading the panel answer: {error}"))
            })?;
            let opened = Envelope::from_json(&bytes).and_then(|envelope| {
                session.open_response(&envelope, &request_id, self.clock.now().as_millisecond())
            });
            match opened {
                Ok(opened) => {
                    return Ok(E2eeAnswer {
                        status,
                        body: opened.plaintext,
                    });
                }
                Err(error) => {
                    self.reset_session().await;
                    if !retried {
                        retried = true;
                        continue;
                    }
                    if status == reqwest::StatusCode::UNAUTHORIZED
                        || status == reqwest::StatusCode::FORBIDDEN
                    {
                        return Err(DomainError::Forbidden);
                    }
                    return Err(DomainError::unavailable(error.to_string()));
                }
            }
        }
    }

    /// Send a JSON body and return the decrypted answer.
    ///
    /// # Errors
    ///
    /// Propagates the transport, identity, or serialization failure.
    pub async fn post_json<T: Serialize>(
        &self,
        path: &str,
        payload: &T,
    ) -> Result<E2eeAnswer, DomainError> {
        let body = serde_json::to_vec(payload)
            .map_err(|error| DomainError::validation("body", error.to_string()))?;
        self.request(Method::POST, path, &body).await
    }

    /// Send a GET request and return the decrypted answer.
    ///
    /// # Errors
    ///
    /// Propagates the transport, identity, or envelope failure.
    pub async fn get(&self, path: &str) -> Result<E2eeAnswer, DomainError> {
        self.request(Method::GET, path, &[]).await
    }

    /// Report an agent restart to the panel inside an E2EE request.
    ///
    /// # Errors
    ///
    /// Propagates the transport, identity, or envelope failure.
    pub async fn report_reset(&self) -> Result<E2eeAnswer, DomainError> {
        let path = format!("/api/v1/node-agent/nodes/{}/reset", self.node_id);
        self.request(Method::POST, &path, &[]).await
    }
}
