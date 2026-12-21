//! The retired daemon-facing `/api/remote/*` HTTP surface.
//!
//! A node no longer calls the panel over HTTP with a bearer node credential:
//! daemon callbacks travel over the authenticated node channel. The router is
//! empty, so every former remote path answers `404` from the panel router, and
//! the document exposes no remote paths.

use axum::Router;
use http_core::AppState;

/// Build the retired daemon-facing router: no routes remain.
pub fn router() -> Router<AppState> {
    Router::new()
}

/// The `OpenAPI` paths this crate owns: none.
#[must_use]
pub fn document() -> utoipa::openapi::OpenApi {
    utoipa::openapi::OpenApi::default()
}
