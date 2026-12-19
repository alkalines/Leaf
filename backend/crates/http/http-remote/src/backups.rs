//! Backup upload-part, completion, and restore remote routes.

use app_backups::{RemoteBackupReport, UploadParts};
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use domain_backups::BackupId;
use http_core::{ApiError, AppState};
use leaf_kernel::error::DomainError;
use serde::Deserialize;
use utoipa::{IntoParams, ToSchema};

use crate::auth::authenticate;
use crate::remote_error;

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct BackupQuery {
    #[serde(default)]
    size: u64,
}

fn parse_backup(text: &str) -> Result<BackupId, ApiError> {
    text.parse::<BackupId>()
        .map_err(|_| ApiError::from(DomainError::not_found("backup")))
}

/// `GET /api/remote/backups/{backup}`: presigned upload parts for a backup.
///
/// # Errors
///
/// Returns `403` for a backup on another node and `404` when absent.
#[utoipa::path(get, path = "/api/remote/backups/{backup}", operation_id = "remoteGetBackup", params(("backup" = String, description = "The backup id"), BackupQuery), responses((status = 200, body = serde_json::Value), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub(crate) async fn get_backup(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(backup): Path<String>,
    Query(query): Query<BackupQuery>,
) -> Result<Json<UploadParts>, ApiError> {
    let node = authenticate(&state, &headers).await?;
    let id = parse_backup(&backup)?;
    let parts = state
        .backups
        .remote_upload_parts(node, id, query.size)
        .await
        .map_err(remote_error)?;
    Ok(Json(parts))
}

/// `POST /api/remote/backups/{backup}`: report a backup outcome.
///
/// # Errors
///
/// Returns `403` for a backup on another node and `404` when absent.
#[utoipa::path(post, path = "/api/remote/backups/{backup}", operation_id = "remotePostBackup", request_body = serde_json::Value, params(("backup" = String, description = "The backup id")), responses((status = 204, description = "recorded"), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub(crate) async fn post_backup(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(backup): Path<String>,
    Json(report): Json<RemoteBackupReport>,
) -> Result<StatusCode, ApiError> {
    let node = authenticate(&state, &headers).await?;
    let id = parse_backup(&backup)?;
    state
        .backups
        .remote_report_backup(node, id, report)
        .await
        .map_err(remote_error)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize, Default, ToSchema)]
pub(crate) struct RestoreReport {
    #[serde(default)]
    successful: bool,
}

/// `POST /api/remote/backups/{backup}/restore`: report a restore outcome.
///
/// # Errors
///
/// Returns `403` for a backup on another node and `404` when absent.
#[utoipa::path(post, path = "/api/remote/backups/{backup}/restore", operation_id = "remotePostRestore", request_body = RestoreReport, params(("backup" = String, description = "The backup id")), responses((status = 204, description = "recorded"), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub(crate) async fn post_restore(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(backup): Path<String>,
    Json(report): Json<RestoreReport>,
) -> Result<StatusCode, ApiError> {
    let node = authenticate(&state, &headers).await?;
    let id = parse_backup(&backup)?;
    state
        .backups
        .remote_report_restore(node, id, report.successful)
        .await
        .map_err(remote_error)?;
    Ok(StatusCode::NO_CONTENT)
}
