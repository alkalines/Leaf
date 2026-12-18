//! Backup upload-part, completion, and restore remote routes.

use app_backups::{RemoteBackupReport, UploadParts};
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use domain_backups::BackupId;
use http_core::{ApiError, AppState};
use leaf_kernel::error::DomainError;
use serde::Deserialize;

use crate::auth::authenticate;
use crate::remote_error;

#[derive(Debug, Deserialize)]
pub(crate) struct BackupQuery {
    #[serde(default)]
    size: u64,
}

fn parse_backup(text: &str) -> Result<BackupId, ApiError> {
    text.parse::<BackupId>()
        .map_err(|_| ApiError::from(DomainError::not_found("backup")))
}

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

#[derive(Debug, Deserialize, Default)]
pub(crate) struct RestoreReport {
    #[serde(default)]
    successful: bool,
}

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
