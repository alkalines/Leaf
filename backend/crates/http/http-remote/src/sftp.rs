//! The daemon-facing SFTP authentication route.

use app_access::{SftpLoginOutcome, SftpLoginRequest};
use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use domain_audit::{ActivityDraft, AuditEvent, AuditOutcome};
use http_core::{ApiError, AppState};
use leaf_kernel::id::NodeId;
use serde::Deserialize;
use serde_json::{Value, json};
use utoipa::ToSchema;

use crate::auth::authenticate;

#[derive(Debug, Deserialize, ToSchema)]
pub(crate) struct SftpRequest {
    #[serde(rename = "type", default = "default_kind")]
    kind: String,
    username: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    ip: Option<String>,
}

fn default_kind() -> String {
    "password".to_owned()
}

/// `POST /api/remote/sftp/auth`: authenticate an SFTP login.
///
/// # Errors
///
/// Returns `401` for invalid credentials, `403` for a denied login, and `429`
/// when throttled.
#[utoipa::path(post, path = "/api/remote/sftp/auth", operation_id = "remotePostSftpAuth", request_body = SftpRequest, responses((status = 200, body = serde_json::Value), (status = 401, description = "invalid credentials"), (status = 403, description = "refused"), (status = 429, description = "throttled")))]
pub(crate) async fn post_sftp_auth(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<SftpRequest>,
) -> Result<Json<Value>, ApiError> {
    let node = authenticate(&state, &headers).await?;
    let outcome = state
        .subusers
        .authenticate_sftp(
            node,
            &SftpLoginRequest {
                kind: request.kind.clone(),
                username: request.username.clone(),
                password: request.password.clone(),
                ip: request.ip.clone(),
            },
        )
        .await
        .map_err(ApiError::from)?;
    match outcome {
        SftpLoginOutcome::Accepted {
            server,
            user,
            permissions,
        } => Ok(Json(json!({
            "server": server.to_string(),
            "user": user,
            "permissions": permissions,
        }))),
        SftpLoginOutcome::InvalidCredentials => {
            record_refusal(&state, node, &request, "invalid credentials").await?;
            Err(ApiError::unauthorized())
        }
        SftpLoginOutcome::Denied => Err(ApiError::forbidden()),
        SftpLoginOutcome::Throttled => {
            record_refusal(&state, node, &request, "throttled").await?;
            Err(ApiError::from(
                leaf_kernel::error::DomainError::rate_limited(60),
            ))
        }
    }
}

/// Record a refusal the panel answered itself, with the node and login name.
async fn record_refusal(
    state: &AppState,
    node: NodeId,
    request: &SftpRequest,
    reason: &str,
) -> Result<(), ApiError> {
    let draft = ActivityDraft::new(AuditEvent::ServerSftpDenied, None, state.clock.now())
        .with_ip(request.ip.clone())
        .with_node(node)
        .with_outcome(AuditOutcome::Denied)
        .with_properties(json!({
            "username": request.username,
            "reason": reason,
        }));
    state
        .audit
        .record_activity(&draft)
        .await
        .map_err(ApiError::from)?;
    Ok(())
}
