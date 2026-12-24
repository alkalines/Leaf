//! The daemon-facing `/api/remote/*` endpoints the Wings fork calls on the
//! panel.
//!
//! Every route authenticates the calling node with its node credential, routes
//! the operation through the owning panel service, and keeps the panel database
//! as the source of truth.

mod auth;
mod backups;
mod servers;
mod sftp;

use axum::Router;
use axum::http::{StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use http_core::{ApiError, AppState};
use leaf_kernel::error::DomainError;

/// Build the daemon-facing router.
pub fn router(state: &AppState) -> Router<AppState> {
    Router::new()
        .route("/api/remote/servers", get(servers::list_servers))
        .route("/api/remote/servers/reset", post(servers::reset))
        .route("/api/remote/servers/{uuid}", get(servers::get_server))
        .route(
            "/api/remote/servers/{uuid}/install",
            get(servers::get_install).post(servers::post_install),
        )
        .route(
            "/api/remote/servers/{uuid}/archive",
            post(servers::post_archive),
        )
        .route(
            "/api/remote/servers/{uuid}/transfer/{state}",
            post(servers::post_transfer),
        )
        .route(
            "/api/remote/servers/{uuid}/container/status",
            post(servers::post_status),
        )
        .route("/api/remote/activity", post(servers::post_activity))
        .route("/api/remote/sftp/auth", post(sftp::post_sftp_auth))
        .route(
            "/api/remote/backups/{backup}",
            get(backups::get_backup).post(backups::post_backup),
        )
        .route(
            "/api/remote/backups/{backup}/restore",
            post(backups::post_restore),
        )
        .fallback(not_implemented)
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            http_core::e2ee::authenticate,
        ))
}

/// The `OpenAPI` paths this crate owns.
#[must_use]
pub fn document() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(
        paths(
            servers::list_servers,
            servers::get_server,
            servers::get_install,
            servers::post_install,
            servers::post_archive,
            servers::post_transfer,
            servers::post_status,
            servers::reset,
            servers::post_activity,
            backups::get_backup,
            backups::post_backup,
            backups::post_restore,
            sftp::post_sftp_auth
        ),
        components(schemas(
            servers::InstallReport,
            servers::SuccessFlag,
            servers::StateChange,
            servers::StateChangeBody,
            servers::ActivityEnvelope,
            servers::RemoteActivityItem,
            backups::RestoreReport,
            sftp::SftpRequest
        ))
    )]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
}

async fn not_implemented(uri: Uri) -> Response {
    let path = uri.path();
    (
        StatusCode::NOT_FOUND,
        axum::Json(serde_json::json!({
            "errors": [{
                "code": "NotImplemented",
                "status": "404",
                "detail": format!("the panel does not implement {path}"),
            }]
        })),
    )
        .into_response()
}

/// Map a domain error from a remote operation onto the daemon-facing status.
pub(crate) fn remote_error(error: DomainError) -> ApiError {
    match error {
        DomainError::Validation { field, reason } => {
            ApiError::bad_request(format!("{field}: {reason}"))
        }
        DomainError::Unavailable(reason) => ApiError::bad_gateway(reason),
        other => ApiError::from(other),
    }
}
