//! Node-facing E2EE: handshake, envelope authentication, and response sealing.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{FromRequestParts, Request, State};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use domain_nodes::NodeIdentityRepository;
use leaf_kernel::clock::Clock;
use leaf_kernel::id::NodeId;
use pq_envelope::{Envelope, Hello, IdentityKeypair, IdentityPublic, Reply, Session, SessionCache};

use crate::{ApiError, AppState};

/// The panel-side E2EE identity, node identity registry, and session cache.
pub struct NodeE2ee {
    panel: Arc<IdentityKeypair>,
    identities: Arc<dyn NodeIdentityRepository>,
    sessions: Arc<SessionCache>,
    clock: Arc<dyn Clock>,
}

impl NodeE2ee {
    /// Build the node-facing E2EE state.
    #[must_use]
    pub fn new(
        panel: Arc<IdentityKeypair>,
        identities: Arc<dyn NodeIdentityRepository>,
        sessions: Arc<SessionCache>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            panel,
            identities,
            sessions,
            clock,
        }
    }

    /// The panel's public identity and fingerprint.
    #[must_use]
    pub fn panel_public(&self) -> IdentityPublic {
        self.panel.public()
    }

    /// The shared panel-side session cache.
    #[must_use]
    pub fn sessions(&self) -> &Arc<SessionCache> {
        &self.sessions
    }

    /// Answer a node's handshake after verifying its registered identity.
    ///
    /// # Errors
    ///
    /// Returns `403` when the node is unknown, revoked, or the hello fails
    /// verification.
    pub async fn handshake(&self, hello: &Hello) -> Result<Reply, ApiError> {
        let node_id: NodeId = hello.node_id.parse().map_err(|_| ApiError::forbidden())?;
        let identity = self
            .identities
            .find_active(node_id)
            .await
            .map_err(ApiError::from)?
            .ok_or_else(ApiError::forbidden)?;
        let now_ms = self.clock.now().as_millisecond();
        let (reply, session) =
            pq_envelope::respond(&self.panel, identity.identity(), hello, now_ms)
                .map_err(|_| ApiError::forbidden())?;
        self.sessions.insert(Arc::new(session));
        Ok(reply)
    }

    /// Open a node's envelope against an active session and active identity.
    async fn open(
        &self,
        envelope: &Envelope,
    ) -> Result<(Arc<Session>, pq_envelope::envelope::OpenedEnvelope), ApiError> {
        let fields = envelope.validate().map_err(|_| ApiError::forbidden())?;
        let session = self
            .sessions
            .get(&fields.session_id)
            .ok_or_else(ApiError::forbidden)?;
        if session.role() != pq_envelope::Role::Responder {
            return Err(ApiError::forbidden());
        }
        let node_id: NodeId = session
            .node_id()
            .parse()
            .map_err(|_| ApiError::forbidden())?;
        let active = self
            .identities
            .find_active(node_id)
            .await
            .map_err(ApiError::from)?
            .ok_or_else(ApiError::forbidden)?;
        if active.fingerprint() != session.peer_fingerprint() {
            return Err(ApiError::forbidden());
        }
        let opened = session
            .open(envelope, self.clock.now().as_millisecond())
            .map_err(|_| ApiError::forbidden())?;
        Ok((session, opened))
    }

    /// Close every session bound to a revoked node.
    pub fn revoke_node(&self, node_id: NodeId) {
        let _ = self.sessions.revoke_node(&node_id.to_string());
    }
}

/// The authenticated node carried by a node-facing request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct E2eeNode {
    /// The node the session is bound to.
    pub node_id: NodeId,
    /// The node identity fingerprint that established the session.
    pub fingerprint: String,
}

impl<S> FromRequestParts<S> for E2eeNode
where
    S: Send + Sync,
{
    type Rejection = ApiError;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &S,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> {
        std::future::ready(
            parts
                .extensions
                .get::<Self>()
                .cloned()
                .ok_or_else(ApiError::forbidden),
        )
    }
}

/// `POST /api/v1/node-agent/handshake`: a node establishes an E2EE session.
///
/// # Errors
///
/// Returns `403` when the node identity is unknown or revoked, or the hello
/// fails verification.
#[utoipa::path(
    post,
    path = "/api/v1/node-agent/handshake",
    operation_id = "nodeHandshake",
    request_body = serde_json::Value,
    responses(
        (status = 200, description = "The session reply", body = serde_json::Value),
        (status = 403, description = "refused")
    )
)]
pub async fn handshake(
    State(state): State<AppState>,
    Json(hello): Json<Hello>,
) -> Result<Json<Reply>, ApiError> {
    let e2ee = state.e2ee.as_ref().ok_or_else(ApiError::forbidden)?;
    Ok(Json(e2ee.handshake(&hello).await?))
}

/// The handshake route shared by the panel and node-facing router tests.
pub fn router() -> Router<AppState> {
    Router::new().route("/api/v1/node-agent/handshake", post(handshake))
}

/// Authenticate a node-facing request, decrypt its body, and seal the response.
///
/// # Errors
///
/// Returns a `403` problem response when the request has no valid envelope,
/// session, or active node identity.
pub async fn authenticate(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let Some(e2ee) = state.e2ee.clone() else {
        return ApiError::forbidden().into_response();
    };
    let (parts, body) = request.into_parts();
    let Ok(bytes) = axum::body::to_bytes(body, 256 * 1024 * 1024).await else {
        return ApiError::forbidden().into_response();
    };
    authenticate_request(&e2ee, parts, bytes, next).await
}

/// Authenticate a route that accepts either an admin session or a node E2EE
/// envelope, refusing a token-only node request.
///
/// # Errors
///
/// Returns a `403` problem response for a token-only request or a bad
/// envelope.
pub async fn authenticate_optional(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let (parts, body) = request.into_parts();
    let Ok(bytes) = axum::body::to_bytes(body, 256 * 1024 * 1024).await else {
        return ApiError::forbidden().into_response();
    };
    if Envelope::from_json(&bytes).is_ok() {
        let Some(e2ee) = state.e2ee.clone() else {
            return ApiError::forbidden().into_response();
        };
        return authenticate_request(&e2ee, parts, bytes, next).await;
    }
    if parts
        .headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("Bearer "))
    {
        return ApiError::forbidden().into_response();
    }
    let request = Request::from_parts(parts, Body::from(bytes));
    next.run(request).await
}

async fn authenticate_request(
    e2ee: &NodeE2ee,
    mut parts: Parts,
    bytes: axum::body::Bytes,
    next: Next,
) -> Response {
    let Ok(envelope) = Envelope::from_json(&bytes) else {
        return ApiError::forbidden().into_response();
    };
    let (session, opened) = match e2ee.open(&envelope).await {
        Ok(opened) => opened,
        Err(error) => return error.into_response(),
    };
    let request_id = opened.request_id;
    let Ok(node_id) = session.node_id().parse::<NodeId>() else {
        return ApiError::forbidden().into_response();
    };
    parts.extensions.insert(E2eeNode {
        node_id,
        fingerprint: session.peer_fingerprint().to_owned(),
    });
    let request = Request::from_parts(parts, Body::from(opened.plaintext));
    let response = next.run(request).await;
    let status = response.status();
    let Ok(body) = axum::body::to_bytes(response.into_body(), 256 * 1024 * 1024).await else {
        return ApiError::from(leaf_kernel::error::DomainError::unavailable(
            "response body",
        ))
        .into_response();
    };
    let now_ms = e2ee.clock.now().as_millisecond();
    let Ok(sealed) = session.seal_response(&request_id, &body, now_ms) else {
        return ApiError::forbidden().into_response();
    };
    let Ok(json) = sealed.to_json() else {
        return ApiError::forbidden().into_response();
    };
    Response::builder()
        .status(status)
        .header(axum::http::header::CONTENT_TYPE, "application/json")
        .body(Body::from(json))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}
