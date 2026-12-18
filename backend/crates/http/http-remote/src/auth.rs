//! Node credential authentication for the daemon-facing routes.

use axum::http::HeaderMap;
use domain_nodes::NODE_READ_SCOPE;
use http_core::{ApiError, AppState};
use leaf_kernel::id::NodeId;

/// Resolve the calling node from the bearer credential.
///
/// Wings sends `Bearer <token_id>.<credential>`, where the token id names the
/// node by id or name. A bare node credential is also accepted, matched against
/// each node. Any missing, malformed, mismatched, or expired credential is a
/// `403`, which Wings does not retry.
///
/// # Errors
///
/// Returns `403` for every credential failure and propagates storage failures.
pub(crate) async fn authenticate(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<NodeId, ApiError> {
    let token = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .ok_or_else(ApiError::forbidden)?;

    if let Some((token_id, secret)) = token.split_once('.') {
        let node = match token_id.parse::<NodeId>() {
            Ok(id) => state
                .nodes
                .nodes()
                .find_by_id(id)
                .await
                .map_err(ApiError::from)?,
            Err(_) => state
                .nodes
                .nodes()
                .find_by_name(token_id)
                .await
                .map_err(ApiError::from)?,
        }
        .ok_or_else(ApiError::forbidden)?;
        let grant = state
            .nodes
            .verify_credential(node.id(), secret)
            .await
            .map_err(|_| ApiError::forbidden())?;
        if !grant.allows(NODE_READ_SCOPE) {
            return Err(ApiError::forbidden());
        }
        return Ok(node.id());
    }

    for node in state.nodes.list().await.map_err(ApiError::from)? {
        if let Ok(grant) = state.nodes.verify_credential(node.id(), token).await
            && grant.allows(NODE_READ_SCOPE)
        {
            return Ok(node.id());
        }
    }
    Err(ApiError::forbidden())
}
