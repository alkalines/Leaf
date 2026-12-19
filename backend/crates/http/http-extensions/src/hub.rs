//! Extension hub: browse, search, install, and update.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use domain_access::Permission;
use domain_extensions::{ExtensionCategory, HubExtension, HubQuery};
use http_core::{
    Actor, ApiError, AppState, Page, SearchPageQuery, SortDirection, resolve_sort, sort_strings,
};
use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use super::ExtensionView;
use super::extensions::extension_view;

/// One extension published by the hub as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct HubExtensionView {
    /// Extension identifier.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Author name.
    pub author: String,
    /// Published version.
    pub version: String,
    /// Short description.
    pub description: String,
    /// `extension` or `language`.
    pub category: String,
    /// Search tags.
    pub tags: Vec<String>,
    /// Absolute URL of the extension archive.
    pub download_url: String,
    /// SHA-256 hex digest of the archive.
    pub checksum: String,
}

impl From<HubExtension> for HubExtensionView {
    fn from(entry: HubExtension) -> Self {
        Self {
            id: entry.id,
            name: entry.name,
            author: entry.author,
            version: entry.version.to_string(),
            description: entry.description,
            category: entry.category.as_str().to_owned(),
            tags: entry.tags,
            download_url: entry.download_url,
            checksum: entry.checksum,
        }
    }
}

/// The hub browse and search query.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct HubQueryParams {
    /// Case-insensitive text matched against metadata and tags.
    pub search: Option<String>,
    /// Restrict to one category: `extension` or `language`.
    pub category: Option<String>,
    /// Restrict to one tag.
    pub tag: Option<String>,
    /// Sort key: `name`, `id`, or `version`; defaults to `name`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

fn hub_query(params: &HubQueryParams) -> Result<HubQuery, ApiError> {
    let category = match params.category.as_deref().map(str::trim) {
        None | Some("") => None,
        Some("extension") => Some(ExtensionCategory::Extension),
        Some("language") => Some(ExtensionCategory::Language),
        Some(other) => {
            return Err(
                DomainError::validation("category", format!("unknown category `{other}`")).into(),
            );
        }
    };
    Ok(HubQuery {
        search: params.search.clone(),
        category,
        tag: params.tag.clone(),
    })
}

async fn browse(
    state: &AppState,
    params: &HubQueryParams,
) -> Result<Json<Page<HubExtensionView>>, ApiError> {
    let query = hub_query(params)?;
    let sort = resolve_sort(params.sort.as_deref(), "name", &["name", "id", "version"])?;
    let direction = SortDirection::parse(params.direction.as_deref())?;
    let config = crate::hub_config(state)?;
    let entries = state
        .extension_service
        .browse_hub(&config, &query)
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<HubExtensionView> =
        entries.into_iter().map(HubExtensionView::from).collect();
    sort_strings(&mut views, direction, |view| match sort {
        "id" => view.id.clone(),
        "version" => view.version.clone(),
        _ => view.name.clone(),
    });
    let search =
        SearchPageQuery::from_parts(params.page, params.per_page, None, params.filter.as_deref());
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!("{} {}", view.id, view.name)
    })))
}

/// `GET /extensions/hub`: browse and filter the configured extension hub.
///
/// # Errors
///
/// Returns `403` without settings read permission, `422` for an unknown
/// category, and `503` when the hub is not configured or cannot be reached.
#[utoipa::path(
    get,
    path = "/api/v1/extensions/hub",
    operation_id = "browseExtensionHub",
    params(HubQueryParams),
    responses(
        (status = 200, body = http_core::PageOf<HubExtensionView>),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 422, description = "validation"),
        (status = 503, description = "hub unavailable")
    )
)]
pub async fn browse_hub(
    actor: Actor,
    State(state): State<AppState>,
    Query(params): Query<HubQueryParams>,
) -> Result<Json<Page<HubExtensionView>>, ApiError> {
    crate::require_read(&actor)?;
    browse(&state, &params).await
}

/// `GET /extensions/hub/search`: search the configured extension hub.
///
/// # Errors
///
/// Returns `403` without settings read permission, `422` for an empty search
/// or an unknown category, and `503` when the hub is not configured or cannot
/// be reached.
#[utoipa::path(
    get,
    path = "/api/v1/extensions/hub/search",
    operation_id = "searchExtensionHub",
    params(HubQueryParams),
    responses(
        (status = 200, body = http_core::PageOf<HubExtensionView>),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 422, description = "validation"),
        (status = 503, description = "hub unavailable")
    )
)]
pub async fn search_hub(
    actor: Actor,
    State(state): State<AppState>,
    Query(params): Query<HubQueryParams>,
) -> Result<Json<Page<HubExtensionView>>, ApiError> {
    crate::require_read(&actor)?;
    let blank = params.search.as_deref().map_or("", str::trim).is_empty();
    if blank {
        return Err(DomainError::validation("search", "must not be empty").into());
    }
    browse(&state, &params).await
}

/// `POST /extensions/hub/{id}/install`: download, verify, and install a hub
/// extension.
///
/// # Errors
///
/// Returns `403` without `settings update`, `404` when the hub does not
/// publish the extension, `422` when the checksum or archive is rejected, and
/// `503` when the hub is not configured or cannot be reached.
#[utoipa::path(
    post,
    path = "/api/v1/extensions/hub/{id}/install",
    operation_id = "installHubExtension",
    params(("id" = String, description = "The extension identifier")),
    responses(
        (status = 201, body = ExtensionView),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 404, description = "not found"),
        (status = 422, description = "validation"),
        (status = 503, description = "hub unavailable")
    )
)]
pub async fn install_hub_extension(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<(StatusCode, Json<ExtensionView>), ApiError> {
    actor.require(Permission::ExtensionCreate)?;
    let config = crate::hub_config(&state)?;
    let extension = state
        .extension_service
        .install_from_hub(&config, &id)
        .await
        .map_err(ApiError::from)?;
    crate::record_activity(
        &state,
        &actor,
        domain_audit::AuditEvent::AdminExtensionHubInstalled,
        &extension.id,
        serde_json::json!({
            "version": extension.manifest.as_ref().map(|manifest| manifest.version.to_string()),
        }),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(extension_view(&extension))))
}

/// `POST /extensions/hub/{id}/update`: download, verify, and apply a newer hub
/// version of an installed extension.
///
/// # Errors
///
/// Returns `403` without `settings update`, `404` when the extension or hub
/// entry is missing, `422` when the checksum or archive is rejected, and `503`
/// when the hub is not configured or cannot be reached.
#[utoipa::path(
    post,
    path = "/api/v1/extensions/hub/{id}/update",
    operation_id = "updateHubExtension",
    params(("id" = String, description = "The extension identifier")),
    responses(
        (status = 200, body = ExtensionView),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 404, description = "not found"),
        (status = 422, description = "validation"),
        (status = 503, description = "hub unavailable")
    )
)]
pub async fn update_hub_extension(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ExtensionView>, ApiError> {
    actor.require(Permission::ExtensionUpdate)?;
    let config = crate::hub_config(&state)?;
    let extension = state
        .extension_service
        .update_from_hub(&config, &id)
        .await
        .map_err(ApiError::from)?;
    crate::record_activity(
        &state,
        &actor,
        domain_audit::AuditEvent::AdminExtensionHubUpdated,
        &extension.id,
        serde_json::json!({
            "version": extension.manifest.as_ref().map(|manifest| manifest.version.to_string()),
        }),
    )
    .await?;
    Ok(Json(extension_view(&extension)))
}
