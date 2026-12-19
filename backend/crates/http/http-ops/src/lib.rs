//! Panel health and log endpoints: the administrator health page, the
//! secret-protected monitoring endpoint, and the log viewer.

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete as route_delete, get as route_get, post as route_post};
use axum::{Json, Router};
use domain_access::Permission;
use domain_ops::{HealthCheck, HealthReport, HealthStatus, PanelLogFile};
use http_core::{
    Actor, ApiError, AppState, Page, SearchPageQuery, SortDirection, resolve_sort, sort_strings,
    text_filter, text_matches,
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

/// One health check as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct HealthCheckView {
    /// The stable check identifier.
    pub id: String,
    /// The check title.
    pub title: String,
    /// `ok`, `warning`, `failed`, or `skipped`.
    pub status: String,
    /// The explanation shown beside the check.
    pub message: String,
}

/// The complete health report as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct HealthReportView {
    /// The overall status: `ok`, `warning`, or `failed`.
    pub status: String,
    /// Every check result.
    pub checks: Vec<HealthCheckView>,
    /// When the checks ran.
    pub checked_at: String,
}

/// The query parameters the monitoring endpoint accepts.
#[derive(Debug, Clone, Deserialize)]
pub struct HealthQuery {
    /// The configured secret, when the monitor cannot send an Authorization
    /// header.
    pub token: Option<String>,
}

fn health_view(report: &HealthReport) -> HealthReportView {
    HealthReportView {
        status: report.status().as_str().to_owned(),
        checks: report.checks().iter().map(check_view).collect(),
        checked_at: report.checked_at().to_string(),
    }
}

fn check_view(check: &HealthCheck) -> HealthCheckView {
    HealthCheckView {
        id: check.kind().as_str().to_owned(),
        title: check.kind().title().to_owned(),
        status: check.status().as_str().to_owned(),
        message: check.message().to_owned(),
    }
}

/// `GET /panel/health`: run every check for the administrator health page.
///
/// # Errors
///
/// Returns `403` when the caller lacks the health view permission.
#[utoipa::path(get, path = "/api/v1/panel/health", operation_id = "getPanelHealth", responses((status = 200, body = HealthReportView), (status = 401, description = "no session"), (status = 403, description = "refused")))]
pub async fn get_health(
    actor: Actor,
    State(state): State<AppState>,
) -> Result<Json<HealthReportView>, ApiError> {
    actor.require(Permission::HealthView)?;
    Ok(Json(health_view(&state.health.run().await)))
}

/// `POST /panel/health/refresh`: rerun every check and return the new report.
///
/// # Errors
///
/// Returns `403` when the caller lacks the health view permission.
#[utoipa::path(post, path = "/api/v1/panel/health/refresh", operation_id = "refreshPanelHealth", responses((status = 200, body = HealthReportView), (status = 401, description = "no session"), (status = 403, description = "refused")))]
pub async fn refresh_health(
    actor: Actor,
    State(state): State<AppState>,
) -> Result<Json<HealthReportView>, ApiError> {
    actor.require(Permission::HealthView)?;
    Ok(Json(health_view(&state.health.run().await)))
}

/// `GET /health`: report overall health to an external monitor.
///
/// When a health secret is configured, the caller must send it as an
/// `Authorization: Bearer` header or a `token` query parameter.
///
/// # Errors
///
/// Returns `403` when the secret is configured and missing or wrong.
#[utoipa::path(get, path = "/health", operation_id = "publicHealth", params(("token" = Option<String>, Query, description = "The configured health endpoint secret")), responses((status = 200, body = HealthReportView), (status = 403, description = "missing or wrong secret"), (status = 503, body = HealthReportView, description = "a check failed")))]
pub async fn public_health(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<HealthQuery>,
) -> Result<Response, ApiError> {
    if let Some(expected) = state.health_secret.as_deref() {
        let provided = provided_secret(&headers, query.token.as_deref());
        if !provided.is_some_and(|provided| secret_matches(expected, &provided)) {
            return Err(ApiError::forbidden());
        }
    }

    let report = state.health.run().await;
    let status = if report.status() == HealthStatus::Failed {
        StatusCode::SERVICE_UNAVAILABLE
    } else {
        StatusCode::OK
    };
    Ok((status, Json(health_view(&report))).into_response())
}

fn provided_secret(headers: &HeaderMap, token: Option<&str>) -> Option<String> {
    if let Some(authorization) = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        && let Some(secret) = authorization.strip_prefix("Bearer ")
    {
        return Some(secret.to_owned());
    }
    token.map(ToOwned::to_owned)
}

fn secret_matches(expected: &str, provided: &str) -> bool {
    let expected = expected.as_bytes();
    let provided = provided.as_bytes();
    if expected.len() != provided.len() {
        return false;
    }
    expected
        .iter()
        .zip(provided)
        .fold(0u8, |acc, (left, right)| acc | (left ^ right))
        == 0
}

/// One panel log file's level counts as the API renders them.
#[derive(Debug, Clone, Copy, Serialize, ToSchema)]
pub struct LogLevelsView {
    /// Lines logged at trace level.
    pub trace: u64,
    /// Lines logged at debug level.
    pub debug: u64,
    /// Lines logged at info level.
    pub info: u64,
    /// Lines logged at warning level.
    pub warning: u64,
    /// Lines logged at error level.
    pub error: u64,
}

/// One panel log file as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PanelLogView {
    /// The file name.
    pub name: String,
    /// The file size in bytes.
    pub size_bytes: u64,
    /// The level counts across the file.
    pub levels: LogLevelsView,
}
/// The filters, sort, and page of `GET /panel/logs`.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PanelLogListQuery {
    /// Only files whose name contains this text, ignoring case.
    pub name: Option<String>,
    /// Sort key: `name` or `size_bytes`; defaults to `name`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the log file name.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The tail of one panel log file as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct LogTailView {
    /// The file name.
    pub name: String,
    /// The most recent lines, oldest first.
    pub lines: Vec<String>,
}

/// The query parameters of the log tail endpoint.
#[derive(Debug, Clone, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct LogTailQuery {
    /// How many recent lines to return, at most 1000.
    pub lines: Option<usize>,
}

/// What an administrator posts to delete selected log files.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct DeleteLogsRequest {
    /// The file names to delete.
    pub files: Vec<String>,
}

/// How many log files a bulk deletion removed.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DeleteLogsView {
    /// The number of files removed.
    pub deleted: u32,
}

/// The link returned after uploading a panel log.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct LogUploadView {
    /// The uploaded file name.
    pub name: String,
    /// The link the support endpoint returned.
    pub url: String,
}

fn log_view(file: &PanelLogFile) -> PanelLogView {
    let counts = file.level_counts();
    PanelLogView {
        name: file.name().as_str().to_owned(),
        size_bytes: file.size_bytes(),
        levels: LogLevelsView {
            trace: counts.trace,
            debug: counts.debug,
            info: counts.info,
            warning: counts.warning,
            error: counts.error,
        },
    }
}

/// `GET /panel/logs`: list panel log files with level counts.
///
/// # Errors
///
/// Returns `403` without log list permission and `503` when the log directory
/// cannot be read.
#[utoipa::path(
    get,
    path = "/api/v1/panel/logs",
    operation_id = "listPanelLogs",
    params(PanelLogListQuery),
    responses(
        (status = 200, body = http_core::PageOf<PanelLogView>),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 503, description = "logs unavailable")
    )
)]
pub async fn list_logs(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<PanelLogListQuery>,
) -> Result<Json<Page<PanelLogView>>, ApiError> {
    actor.require(Permission::LogList)?;
    let filter = text_filter(query.name.as_deref());
    let sort = resolve_sort(query.sort.as_deref(), "name", &["name", "size_bytes"])?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let files = state.logs.list().await.map_err(ApiError::from)?;
    let mut views: Vec<PanelLogView> = files
        .iter()
        .map(log_view)
        .filter(|view| text_matches(&view.name, filter.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "size_bytes" => format!("{:020}", view.size_bytes),
        _ => view.name.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(
        search.filter_and_paginate(views, |view| view.name.clone()),
    ))
}

/// `GET /panel/logs/{name}/tail`: the most recent lines of one log file.
///
/// # Errors
///
/// Returns `403` without log view permission, `404` for a missing file, and
/// `422` for a bad file name or line count.
#[utoipa::path(
    get,
    path = "/api/v1/panel/logs/{name}/tail",
    operation_id = "tailPanelLog",
    params(("name" = String, description = "The log file name"), LogTailQuery),
    responses(
        (status = 200, body = LogTailView),
        (status = 403, description = "refused"),
        (status = 404, description = "not found"),
        (status = 422, description = "validation")
    )
)]
pub async fn tail_log(
    actor: Actor,
    State(state): State<AppState>,
    Path(name): Path<String>,
    Query(query): Query<LogTailQuery>,
) -> Result<Json<LogTailView>, ApiError> {
    actor.require(Permission::LogView)?;
    let tail = state
        .logs
        .tail(&name, query.lines)
        .await
        .map_err(ApiError::from)?;
    let (name, lines) = tail.into_parts();
    Ok(Json(LogTailView {
        name: name.as_str().to_owned(),
        lines,
    }))
}

/// `GET /panel/logs/{name}/download`: download one log file's contents.
///
/// # Errors
///
/// Returns `403` without log view permission, `404` for a missing file, and
/// `422` for a bad file name.
#[utoipa::path(
    get,
    path = "/api/v1/panel/logs/{name}/download",
    operation_id = "downloadPanelLog",
    params(("name" = String, description = "The log file name")),
    responses(
        (status = 200, description = "the log file contents", body = String),
        (status = 403, description = "refused"),
        (status = 404, description = "not found"),
        (status = 422, description = "validation")
    )
)]
pub async fn download_log(
    actor: Actor,
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<Response, ApiError> {
    actor.require(Permission::LogView)?;
    let download = state.logs.download(&name).await.map_err(ApiError::from)?;
    let (name, contents) = download.into_parts();
    let disposition = format!("attachment; filename=\"{name}\"");
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&disposition)
            .map_err(|_| ApiError::bad_request("malformed log file name"))?,
    );
    Ok((headers, contents).into_response())
}

/// `DELETE /panel/logs/{name}`: delete one log file.
///
/// # Errors
///
/// Returns `403` without log delete permission and `422` for a bad file name.
#[utoipa::path(
    delete,
    path = "/api/v1/panel/logs/{name}",
    operation_id = "deletePanelLog",
    params(("name" = String, description = "The log file name")),
    responses(
        (status = 204, description = "deleted"),
        (status = 403, description = "refused"),
        (status = 422, description = "validation")
    )
)]
pub async fn delete_log(
    actor: Actor,
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::LogDelete)?;
    state
        .logs
        .delete(std::slice::from_ref(&name))
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /panel/logs/delete`: delete selected log files.
///
/// # Errors
///
/// Returns `403` without log delete permission and `422` for an empty
/// selection or a bad file name.
#[utoipa::path(
    post,
    path = "/api/v1/panel/logs/delete",
    operation_id = "deletePanelLogs",
    request_body = DeleteLogsRequest,
    responses(
        (status = 200, body = DeleteLogsView),
        (status = 403, description = "refused"),
        (status = 422, description = "validation")
    )
)]
pub async fn delete_logs(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<DeleteLogsRequest>,
) -> Result<Json<DeleteLogsView>, ApiError> {
    actor.require(Permission::LogDelete)?;
    let deleted = state
        .logs
        .delete(&request.files)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(DeleteLogsView { deleted }))
}

/// `POST /panel/logs/{name}/upload`: upload one log file to the support
/// endpoint and return its link.
///
/// # Errors
///
/// Returns `403` without log view permission, `404` for a missing file, `422`
/// for a bad file name, and `503` when the support endpoint fails.
#[utoipa::path(
    post,
    path = "/api/v1/panel/logs/{name}/upload",
    operation_id = "uploadPanelLog",
    params(("name" = String, description = "The log file name")),
    responses(
        (status = 200, body = LogUploadView),
        (status = 403, description = "refused"),
        (status = 404, description = "not found"),
        (status = 422, description = "validation"),
        (status = 503, description = "support endpoint unavailable")
    )
)]
pub async fn upload_log(
    actor: Actor,
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<LogUploadView>, ApiError> {
    actor.require(Permission::LogView)?;
    let upload = state.logs.upload(&name).await.map_err(ApiError::from)?;
    let (name, url) = upload.into_parts();
    Ok(Json(LogUploadView {
        name: name.as_str().to_owned(),
        url,
    }))
}

/// Build the administrator health subrouter.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/panel/health", route_get(get_health))
        .route("/api/v1/panel/health/refresh", route_post(refresh_health))
        .route("/api/v1/panel/logs", route_get(list_logs))
        .route("/api/v1/panel/logs/delete", route_post(delete_logs))
        .route("/api/v1/panel/logs/{name}", route_delete(delete_log))
        .route("/api/v1/panel/logs/{name}/tail", route_get(tail_log))
        .route(
            "/api/v1/panel/logs/{name}/download",
            route_get(download_log),
        )
        .route("/api/v1/panel/logs/{name}/upload", route_post(upload_log))
}

/// Build the monitoring health route, merged outside the session layer.
pub fn health_router() -> Router<AppState> {
    Router::new().route("/health", route_get(public_health))
}

/// The `OpenAPI` paths this crate owns.
#[must_use]
pub fn document() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(
        paths(
            get_health,
            refresh_health,
            public_health,
            list_logs,
            tail_log,
            download_log,
            delete_log,
            delete_logs,
            upload_log
        ),
        components(schemas(
            HealthCheckView,
            HealthReportView,
            LogLevelsView,
            PanelLogView,
            LogTailView,
            DeleteLogsRequest,
            DeleteLogsView,
            LogUploadView
        ))
    )]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
}
