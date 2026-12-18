//! The daemon-facing SFTP authentication route.

use app_access::{SftpLoginOutcome, SftpLoginRequest};
use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use http_core::{ApiError, AppState};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::authenticate;

#[derive(Debug, Deserialize)]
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
                kind: request.kind,
                username: request.username,
                password: request.password,
                ip: request.ip,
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
        SftpLoginOutcome::InvalidCredentials => Err(ApiError::unauthorized()),
        SftpLoginOutcome::Denied => Err(ApiError::forbidden()),
        SftpLoginOutcome::Throttled => Err(ApiError::from(
            leaf_kernel::error::DomainError::rate_limited(60),
        )),
    }
}
