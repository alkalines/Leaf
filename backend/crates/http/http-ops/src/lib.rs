//! Panel health endpoints: the administrator health page and the optional
//! secret-protected monitoring endpoint.

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get as route_get, post as route_post};
use axum::{Json, Router};
use domain_access::Permission;
use domain_ops::{HealthCheck, HealthReport, HealthStatus};
use http_core::{Actor, ApiError, AppState};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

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

/// Build the administrator health subrouter.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/panel/health", route_get(get_health))
        .route("/api/v1/panel/health/refresh", route_post(refresh_health))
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
        paths(get_health, refresh_health, public_health),
        components(schemas(HealthCheckView, HealthReportView))
    )]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
}
