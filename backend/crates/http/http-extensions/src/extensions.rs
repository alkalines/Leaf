//! Extension management: list, import, install, enable, disable, update,
//! uninstall, reorder, and settings.

use std::collections::BTreeMap;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use domain_access::Permission;
use domain_extensions::{
    ExtensionCategory, ExtensionSettingsForm, ExtensionStatus, ExtensionSummary,
};
use http_core::{
    Actor, ApiError, AppState, Page, SearchPageQuery, SortDirection, resolve_sort, sort_strings,
    text_filter, text_matches,
};
use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

/// One extension's lifecycle status as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ExtensionStatusView {
    /// `not_installed`, `disabled`, `enabled`, `errored`, `incompatible`, or
    /// `crashed`.
    pub state: String,
    /// The failure message, when failed.
    pub message: Option<String>,
}

impl From<&ExtensionStatus> for ExtensionStatusView {
    fn from(status: &ExtensionStatus) -> Self {
        let state = match status {
            ExtensionStatus::NotInstalled => "not_installed",
            ExtensionStatus::Disabled => "disabled",
            ExtensionStatus::Enabled => "enabled",
            ExtensionStatus::Errored { .. } => "errored",
            ExtensionStatus::Incompatible { .. } => "incompatible",
            ExtensionStatus::Crashed { .. } => "crashed",
        };
        Self {
            state: state.to_owned(),
            message: status.message().map(ToOwned::to_owned),
        }
    }
}

/// One installed or discovered extension as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ExtensionView {
    /// Extension identifier.
    pub id: String,
    /// Display name, when the manifest parsed.
    pub name: Option<String>,
    /// Author name, when the manifest parsed.
    pub author: Option<String>,
    /// Installed version, when the manifest parsed.
    pub version: Option<String>,
    /// Short description, when the manifest parsed.
    pub description: Option<String>,
    /// `extension` or `language`, when the manifest parsed.
    pub category: Option<String>,
    /// Panel areas the extension contributes to.
    pub panels: Vec<String>,
    /// Optional update source URL.
    pub update_source: Option<String>,
    /// Current lifecycle status.
    pub status: ExtensionStatusView,
    /// Whether the extension is enabled in persisted state.
    pub enabled: bool,
    /// Effective load order; lower values load first.
    pub load_order: i64,
    /// Effective settings: declared defaults overlaid with saved values.
    pub settings: BTreeMap<String, String>,
    /// Installed readme text, when present.
    pub readme: Option<String>,
    /// Newer version advertised by the update source.
    pub update_available: Option<String>,
}

/// One field of an extension settings form.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ExtensionSettingFieldView {
    /// Machine key used in saved settings.
    pub key: String,
    /// Human label shown in the settings form.
    pub label: String,
    /// Value used until an administrator saves a replacement.
    pub default: Option<String>,
    /// Current effective value.
    pub value: String,
}

/// The settings form an administrator views and saves for one extension.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ExtensionSettingsFormView {
    /// Identifier of the extension the form belongs to.
    pub extension: String,
    /// Fields in the order the manifest declares them.
    pub fields: Vec<ExtensionSettingFieldView>,
}

/// The list filters of `GET /extensions`.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ExtensionListQuery {
    /// Filter by category: `extension` or `language`.
    pub category: Option<String>,
    /// Only extensions whose id or name contains this text, ignoring case.
    pub name: Option<String>,
    /// Only extensions whose status contains this text, ignoring case.
    pub status: Option<String>,
    /// Sort key: `name`, `id`, or `load_order`; defaults to `name`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the extension label fields.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The checksum query accepted by archive import and update.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ArchiveQuery {
    /// Expected SHA-256 hex digest of the archive.
    pub checksum: Option<String>,
}

/// What an administrator posts to install an extension from a URL.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct InstallFromUrlRequest {
    /// Absolute HTTP(S) URL of the extension archive.
    pub url: String,
    /// Expected SHA-256 hex digest of the archive.
    #[serde(default)]
    pub checksum: Option<String>,
}

/// What an administrator posts to reorder extensions.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ReorderExtensionsRequest {
    /// Extension identifiers in load order.
    pub ids: Vec<String>,
}

/// What an administrator posts to save an extension's settings.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SaveExtensionSettingsRequest {
    /// Setting values keyed by declared setting name.
    pub values: BTreeMap<String, String>,
}

pub(crate) fn extension_view(extension: &ExtensionSummary) -> ExtensionView {
    let manifest = extension.manifest.as_ref();
    ExtensionView {
        id: extension.id.clone(),
        name: manifest.map(|manifest| manifest.name.clone()),
        author: manifest.map(|manifest| manifest.author.clone()),
        version: manifest.map(|manifest| manifest.version.to_string()),
        description: manifest.map(|manifest| manifest.description.clone()),
        category: manifest.map(|manifest| manifest.category.as_str().to_owned()),
        panels: manifest.map_or_else(Vec::new, |manifest| manifest.panels.clone()),
        update_source: manifest.and_then(|manifest| manifest.update_source.clone()),
        status: ExtensionStatusView::from(&extension.status),
        enabled: extension.enabled,
        load_order: extension.load_order,
        settings: extension.settings.clone(),
        readme: extension.readme.clone(),
        update_available: extension.update_available.as_ref().map(ToString::to_string),
    }
}

fn settings_form_view(form: &ExtensionSettingsForm) -> ExtensionSettingsFormView {
    ExtensionSettingsFormView {
        extension: form.extension.clone(),
        fields: form
            .fields
            .iter()
            .map(|field| ExtensionSettingFieldView {
                key: field.key.clone(),
                label: field.label.clone(),
                default: field.default.clone(),
                value: field.value.clone(),
            })
            .collect(),
    }
}

fn parse_category(raw: Option<&str>) -> Result<Option<ExtensionCategory>, ApiError> {
    match raw.map(str::trim) {
        None | Some("") => Ok(None),
        Some("extension") => Ok(Some(ExtensionCategory::Extension)),
        Some("language") => Ok(Some(ExtensionCategory::Language)),
        Some(other) => {
            Err(DomainError::validation("category", format!("unknown category `{other}`")).into())
        }
    }
}

/// `GET /extensions`: every discovered extension, optionally filtered by
/// category, with available updates refreshed from each update source.
///
/// # Errors
///
/// Returns `403` without settings read permission and `422` for an unknown
/// category.
#[utoipa::path(
    get,
    path = "/api/v1/extensions",
    operation_id = "listExtensions",
    params(ExtensionListQuery),
    responses(
        (status = 200, body = http_core::PageOf<ExtensionView>),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 422, description = "validation")
    )
)]
pub async fn list_extensions(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<ExtensionListQuery>,
) -> Result<Json<Page<ExtensionView>>, ApiError> {
    crate::require_read(&actor)?;
    let category = parse_category(query.category.as_deref())?;
    let name = text_filter(query.name.as_deref());
    let status = text_filter(query.status.as_deref());
    let sort = resolve_sort(query.sort.as_deref(), "name", &["name", "id", "load_order"])?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let _ = state.extension_service.check_updates().await;
    let extensions = state
        .extension_service
        .list(category)
        .map_err(ApiError::from)?;
    let mut views: Vec<ExtensionView> = extensions
        .iter()
        .map(extension_view)
        .filter(|view| {
            text_matches(&view.id, name.as_deref())
                || view
                    .name
                    .as_deref()
                    .is_some_and(|value| text_matches(value, name.as_deref()))
        })
        .filter(|view| text_matches(&view.status.state, status.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "id" => view.id.clone(),
        "load_order" => format!("{:012}", view.load_order),
        _ => view.name.clone().unwrap_or_else(|| view.id.clone()),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!("{} {}", view.id, view.name.clone().unwrap_or_default())
    })))
}

/// `GET /extensions/{id}`: one installed extension with its available update
/// refreshed from its update source.
///
/// # Errors
///
/// Returns `403` without settings read permission, `404` for an unknown
/// extension, and `422` for a malformed identifier.
#[utoipa::path(
    get,
    path = "/api/v1/extensions/{id}",
    operation_id = "getExtension",
    params(("id" = String, description = "The extension identifier")),
    responses(
        (status = 200, body = ExtensionView),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 404, description = "not found"),
        (status = 422, description = "validation")
    )
)]
pub async fn get_extension(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ExtensionView>, ApiError> {
    crate::require_read(&actor)?;
    let extension = state
        .extension_service
        .check_update(&id)
        .await
        .or_else(|_| state.extension_service.get(&id))
        .map_err(ApiError::from)?;
    Ok(Json(extension_view(&extension)))
}

/// `POST /extensions/import`: import an uploaded extension archive.
///
/// # Errors
///
/// Returns `403` without `settings update` and `422` when the archive or
/// manifest is rejected.
#[utoipa::path(
    post,
    path = "/api/v1/extensions/import",
    operation_id = "importExtension",
    params(ArchiveQuery),
    request_body(content = Vec<u8>, content_type = "application/octet-stream"),
    responses(
        (status = 201, body = ExtensionView),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 422, description = "validation")
    )
)]
pub async fn import_extension(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<ArchiveQuery>,
    body: Bytes,
) -> Result<(StatusCode, Json<ExtensionView>), ApiError> {
    actor.require(Permission::ExtensionCreate)?;
    let extension = state
        .extension_service
        .import_archive(body.to_vec(), query.checksum)
        .map_err(ApiError::from)?;
    crate::record_activity(
        &state,
        &actor,
        domain_audit::AuditEvent::AdminExtensionImported,
        &extension.id,
        serde_json::json!({
            "version": extension.manifest.as_ref().map(|manifest| manifest.version.to_string()),
        }),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(extension_view(&extension))))
}

/// `POST /extensions/install`: download an extension archive from a URL and
/// install it.
///
/// # Errors
///
/// Returns `403` without `settings update`, `422` for an invalid URL or
/// rejected archive, and `503` when the download fails.
#[utoipa::path(
    post,
    path = "/api/v1/extensions/install",
    operation_id = "installExtension",
    request_body = InstallFromUrlRequest,
    responses(
        (status = 201, body = ExtensionView),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 422, description = "validation"),
        (status = 503, description = "download failed")
    )
)]
pub async fn install_extension(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<InstallFromUrlRequest>,
) -> Result<(StatusCode, Json<ExtensionView>), ApiError> {
    actor.require(Permission::ExtensionCreate)?;
    let extension = state
        .extension_service
        .install_from_url(&request.url, request.checksum)
        .await
        .map_err(ApiError::from)?;
    crate::record_activity(
        &state,
        &actor,
        domain_audit::AuditEvent::AdminExtensionInstalled,
        &extension.id,
        serde_json::json!({
            "version": extension.manifest.as_ref().map(|manifest| manifest.version.to_string()),
        }),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(extension_view(&extension))))
}

/// `POST /extensions/{id}/enable`: enable an installed extension and load its
/// contributions.
///
/// # Errors
///
/// Returns `403` without `settings update`, `404` for an unknown extension,
/// `409` in safe mode, and `422` when the extension is incompatible.
#[utoipa::path(
    post,
    path = "/api/v1/extensions/{id}/enable",
    operation_id = "enableExtension",
    params(("id" = String, description = "The extension identifier")),
    responses(
        (status = 200, body = ExtensionView),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 404, description = "not found"),
        (status = 409, description = "safe mode"),
        (status = 422, description = "validation")
    )
)]
pub async fn enable_extension(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ExtensionView>, ApiError> {
    actor.require(Permission::ExtensionUpdate)?;
    let extension = state
        .extension_service
        .enable(&id)
        .map_err(ApiError::from)?;
    crate::record_activity(
        &state,
        &actor,
        domain_audit::AuditEvent::AdminExtensionEnabled,
        &extension.id,
        serde_json::json!({}),
    )
    .await?;
    Ok(Json(extension_view(&extension)))
}

/// `POST /extensions/{id}/disable`: disable an installed extension and unload
/// its contributions.
///
/// # Errors
///
/// Returns `403` without `settings update` and `404` for an unknown extension.
#[utoipa::path(
    post,
    path = "/api/v1/extensions/{id}/disable",
    operation_id = "disableExtension",
    params(("id" = String, description = "The extension identifier")),
    responses(
        (status = 200, body = ExtensionView),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 404, description = "not found")
    )
)]
pub async fn disable_extension(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ExtensionView>, ApiError> {
    actor.require(Permission::ExtensionUpdate)?;
    let extension = state
        .extension_service
        .disable(&id)
        .map_err(ApiError::from)?;
    crate::record_activity(
        &state,
        &actor,
        domain_audit::AuditEvent::AdminExtensionDisabled,
        &extension.id,
        serde_json::json!({}),
    )
    .await?;
    Ok(Json(extension_view(&extension)))
}

/// `POST /extensions/{id}/update`: replace an installed extension with a newer
/// uploaded archive.
///
/// # Errors
///
/// Returns `403` without `settings update`, `404` for an unknown extension,
/// and `422` when the archive is rejected or not newer.
#[utoipa::path(
    post,
    path = "/api/v1/extensions/{id}/update",
    operation_id = "updateExtension",
    params(("id" = String, description = "The extension identifier"), ArchiveQuery),
    request_body(content = Vec<u8>, content_type = "application/octet-stream"),
    responses(
        (status = 200, body = ExtensionView),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 404, description = "not found"),
        (status = 422, description = "validation")
    )
)]
pub async fn update_extension(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<ArchiveQuery>,
    body: Bytes,
) -> Result<Json<ExtensionView>, ApiError> {
    actor.require(Permission::ExtensionUpdate)?;
    let extension = state
        .extension_service
        .update(&id, body.to_vec(), query.checksum)
        .map_err(ApiError::from)?;
    crate::record_activity(
        &state,
        &actor,
        domain_audit::AuditEvent::AdminExtensionUpdated,
        &extension.id,
        serde_json::json!({
            "version": extension.manifest.as_ref().map(|manifest| manifest.version.to_string()),
        }),
    )
    .await?;
    Ok(Json(extension_view(&extension)))
}

/// `POST /extensions/{id}/update-from-source`: download and apply the newer
/// version advertised by the extension's update source.
///
/// # Errors
///
/// Returns `403` without `settings update`, `404` for an unknown extension,
/// `422` when the extension has no update source, the source advertises no
/// newer version, or the archive is rejected, and `503` when the source or
/// archive download fails.
#[utoipa::path(
    post,
    path = "/api/v1/extensions/{id}/update-from-source",
    operation_id = "updateExtensionFromSource",
    params(("id" = String, description = "The extension identifier")),
    responses(
        (status = 200, body = ExtensionView),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 404, description = "not found"),
        (status = 422, description = "validation"),
        (status = 503, description = "update source unavailable")
    )
)]
pub async fn update_extension_from_source(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ExtensionView>, ApiError> {
    actor.require(Permission::ExtensionUpdate)?;
    let extension = state
        .extension_service
        .update_from_source(&id)
        .await
        .map_err(ApiError::from)?;
    crate::record_activity(
        &state,
        &actor,
        domain_audit::AuditEvent::AdminExtensionUpdated,
        &extension.id,
        serde_json::json!({
            "version": extension.manifest.as_ref().map(|manifest| manifest.version.to_string()),
        }),
    )
    .await?;
    Ok(Json(extension_view(&extension)))
}

/// `DELETE /extensions/{id}`: remove an installed extension and its
/// contributions.
///
/// # Errors
///
/// Returns `403` without `settings update` and `404` for an unknown extension.
#[utoipa::path(
    delete,
    path = "/api/v1/extensions/{id}",
    operation_id = "uninstallExtension",
    params(("id" = String, description = "The extension identifier")),
    responses(
        (status = 204, description = "removed"),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 404, description = "not found")
    )
)]
pub async fn uninstall_extension(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::ExtensionDelete)?;
    state
        .extension_service
        .uninstall(&id)
        .map_err(ApiError::from)?;
    crate::record_activity(
        &state,
        &actor,
        domain_audit::AuditEvent::AdminExtensionUninstalled,
        &id,
        serde_json::json!({}),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `PUT /extensions/order`: assign extension load orders.
///
/// # Errors
///
/// Returns `403` without `settings update`, `404` for an unknown identifier,
/// and `422` for a duplicate identifier.
#[utoipa::path(
    put,
    path = "/api/v1/extensions/order",
    operation_id = "reorderExtensions",
    request_body = ReorderExtensionsRequest,
    responses(
        (status = 200, body = Vec<ExtensionView>),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 404, description = "not found"),
        (status = 422, description = "validation")
    )
)]
pub async fn reorder_extensions(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<ReorderExtensionsRequest>,
) -> Result<Json<Vec<ExtensionView>>, ApiError> {
    actor.require(Permission::ExtensionUpdate)?;
    state
        .extension_service
        .reorder(&request.ids)
        .map_err(ApiError::from)?;
    crate::record_activity(
        &state,
        &actor,
        domain_audit::AuditEvent::AdminExtensionReordered,
        "order",
        serde_json::json!({ "ids": request.ids }),
    )
    .await?;
    let extensions = state.extension_service.list(None).map_err(ApiError::from)?;
    Ok(Json(extensions.iter().map(extension_view).collect()))
}

/// `GET /extensions/{id}/settings`: the settings form for an installed
/// extension.
///
/// # Errors
///
/// Returns `403` without settings read permission, `404` for an unknown
/// extension, and `422` when the manifest is unreadable.
#[utoipa::path(
    get,
    path = "/api/v1/extensions/{id}/settings",
    operation_id = "getExtensionSettings",
    params(("id" = String, description = "The extension identifier")),
    responses(
        (status = 200, body = ExtensionSettingsFormView),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 404, description = "not found"),
        (status = 422, description = "validation")
    )
)]
pub async fn get_extension_settings(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ExtensionSettingsFormView>, ApiError> {
    crate::require_read(&actor)?;
    let form = state
        .extension_service
        .settings_form(&id)
        .map_err(ApiError::from)?;
    Ok(Json(settings_form_view(&form)))
}

/// `PUT /extensions/{id}/settings`: save an extension's settings.
///
/// # Errors
///
/// Returns `403` without `settings update`, `404` for an unknown extension,
/// and `422` for an undeclared or oversized value.
#[utoipa::path(
    put,
    path = "/api/v1/extensions/{id}/settings",
    operation_id = "saveExtensionSettings",
    params(("id" = String, description = "The extension identifier")),
    request_body = SaveExtensionSettingsRequest,
    responses(
        (status = 200, body = ExtensionSettingsFormView),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 404, description = "not found"),
        (status = 422, description = "validation")
    )
)]
pub async fn save_extension_settings(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<SaveExtensionSettingsRequest>,
) -> Result<Json<ExtensionSettingsFormView>, ApiError> {
    actor.require(Permission::ExtensionUpdate)?;
    let before = state
        .extension_service
        .settings_form(&id)
        .map_err(ApiError::from)?;
    let after = state
        .extension_service
        .save_settings(&id, request.values)
        .map_err(ApiError::from)?;
    let before_values = serde_json::to_value(before.values()).unwrap_or_default();
    let after_values = serde_json::to_value(after.values()).unwrap_or_default();
    let _ = http_core::record_admin_audit(
        &state,
        &actor,
        domain_audit::AuditEvent::AdminExtensionSettingsUpdated,
        domain_audit::AuditSubject::user(actor.user_id, None),
        domain_audit::field_changes(&before_values, &after_values),
        serde_json::json!({}),
    )
    .await;
    Ok(Json(settings_form_view(&after)))
}
