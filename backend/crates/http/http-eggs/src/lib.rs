//! `/eggs` and `/eggs/{id}/variables`: admin egg templates and their variables.

use std::collections::BTreeMap;

use app_eggs::{
    EggChanges, EggDocument, EggDocumentFormat, EggVariableChanges, EggVariableDocument, NewEgg,
    NewEggVariable, decode_document, encode_document,
};
use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use domain_access::Permission;
use domain_eggs::{
    CatalogEntry, ConfigFile, ConfigReplacement, DEFAULT_EGG_VERSION, Egg, EggVariable,
    InstallScript, LogConfiguration, StartupDetection, deserialize_done_lines, deserialize_rules,
};
use http_core::{
    Actor, ApiError, AppState, Page, SearchPageQuery, SortDirection, resolve_sort, sort_strings,
    text_filter, text_matches,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{EggId, EggVariableId};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

/// The install script as a request body.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct InstallScriptRequest {
    /// The container image the installer runs in.
    pub container: String,
    /// The entrypoint command inside the installer container.
    pub entrypoint: String,
    /// Whether the installer runs privileged.
    #[serde(default)]
    pub privileged: bool,
    /// The script body.
    pub script: String,
}

/// A configuration replacement as a request body.
#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(untagged)]
pub enum ConfigReplacementRequest {
    /// The unconditional replacement text.
    Value(String),
    /// Replacements selected by the variable value.
    Conditional(BTreeMap<String, String>),
}

/// One configuration file as a request body.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ConfigFileRequest {
    /// The path relative to the server directory.
    pub path: String,
    /// The parser that reads the file.
    pub parser: String,
    /// Find keys mapped to their replacements.
    #[serde(default)]
    pub find: BTreeMap<String, ConfigReplacementRequest>,
}

/// Startup detection as a request body.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct StartupDetectionRequest {
    /// Lines that mark the server as started.
    #[serde(default, deserialize_with = "deserialize_done_lines")]
    pub done: Vec<String>,
    /// Whether ANSI escape sequences are stripped before matching.
    #[serde(default)]
    pub strip_ansi: bool,
}

/// Log configuration as a request body.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct LogConfigurationRequest {
    /// The log file path relative to the server directory.
    #[serde(default)]
    pub location: Option<String>,
    /// The directory holding rotated logs.
    #[serde(default)]
    pub directory: Option<String>,
}

/// What an administrator posts to create an egg.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateEggRequest {
    /// Egg definition semantic version; defaults to `1.0.0`.
    #[serde(default)]
    pub version: Option<String>,
    /// Operator-facing name.
    pub name: String,
    /// Unique slug; derived from the name when blank.
    #[serde(default)]
    pub identifier: String,
    /// Author name.
    #[serde(default)]
    pub author: String,
    /// Description.
    #[serde(default)]
    pub description: String,
    /// Icon URL or identifier.
    #[serde(default)]
    pub icon: Option<String>,
    /// Docker images the egg may run, at least one.
    #[serde(default)]
    pub docker_images: Vec<String>,
    /// Startup commands, at least one and distinct.
    #[serde(default)]
    pub startup_commands: Vec<String>,
    /// Install script override.
    #[serde(default)]
    pub install_script: Option<InstallScriptRequest>,
    /// Configuration files override.
    #[serde(default)]
    pub config_files: Option<Vec<ConfigFileRequest>>,
    /// Startup detection override.
    #[serde(default)]
    pub startup_detection: Option<StartupDetectionRequest>,
    /// Stop command or `^`-prefixed signal override.
    #[serde(default)]
    pub stop_command: Option<String>,
    /// Log configuration override.
    #[serde(default)]
    pub log_configuration: Option<LogConfigurationRequest>,
    /// Supported feature names.
    #[serde(default)]
    pub features: Vec<String>,
    /// Files hidden from the file manager.
    #[serde(default)]
    pub file_denylist: Vec<String>,
    /// Whether outbound traffic uses the primary allocation.
    #[serde(default)]
    pub force_outgoing_ip: bool,
    /// URL the panel checks for updates.
    #[serde(default)]
    pub update_url: Option<String>,
    /// Free-form tags.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Parent egg whose unset configuration and script fields are inherited.
    #[serde(default)]
    pub parent_id: Option<String>,
}

/// What an administrator posts to change an egg.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct UpdateEggRequest {
    /// A new semantic version.
    pub version: Option<String>,
    /// A new name.
    pub name: Option<String>,
    /// A new identifier.
    pub identifier: Option<String>,
    /// A new author.
    pub author: Option<String>,
    /// A new description.
    pub description: Option<String>,
    /// A new icon.
    pub icon: Option<String>,
    /// New Docker images.
    pub docker_images: Option<Vec<String>>,
    /// New startup commands.
    pub startup_commands: Option<Vec<String>>,
    /// A new install script override.
    pub install_script: Option<InstallScriptRequest>,
    /// New configuration files override.
    pub config_files: Option<Vec<ConfigFileRequest>>,
    /// A new startup detection override.
    pub startup_detection: Option<StartupDetectionRequest>,
    /// A new stop command override.
    pub stop_command: Option<String>,
    /// A new log configuration override.
    pub log_configuration: Option<LogConfigurationRequest>,
    /// New features.
    pub features: Option<Vec<String>>,
    /// A new file denylist.
    pub file_denylist: Option<Vec<String>>,
    /// A new force-outgoing-IP flag.
    pub force_outgoing_ip: Option<bool>,
    /// A new update URL.
    pub update_url: Option<String>,
    /// New tags.
    pub tags: Option<Vec<String>>,
    /// A new parent egg.
    pub parent_id: Option<String>,
}

/// The install script as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct InstallScriptView {
    /// The container image the installer runs in.
    pub container: String,
    /// The entrypoint command inside the installer container.
    pub entrypoint: String,
    /// Whether the installer runs privileged.
    pub privileged: bool,
    /// The script body.
    pub script: String,
}

/// A configuration replacement as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
#[serde(untagged)]
pub enum ConfigReplacementView {
    /// The unconditional replacement text.
    Value(String),
    /// Replacements selected by the variable value.
    Conditional(BTreeMap<String, String>),
}

/// One configuration file as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ConfigFileView {
    /// The path relative to the server directory.
    pub path: String,
    /// The parser that reads the file.
    pub parser: String,
    /// Find keys mapped to their replacements.
    pub find: BTreeMap<String, ConfigReplacementView>,
}

/// Startup detection as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct StartupDetectionView {
    /// Lines that mark the server as started.
    pub done: Vec<String>,
    /// Whether ANSI escape sequences are stripped before matching.
    pub strip_ansi: bool,
}

/// Log configuration as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct LogConfigurationView {
    /// The log file path relative to the server directory.
    pub location: Option<String>,
    /// The directory holding rotated logs.
    pub directory: Option<String>,
}

/// One egg as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct EggView {
    /// The egg id.
    pub id: String,
    /// Egg definition version.
    pub version: String,
    /// Version advertised by the update URL when newer.
    pub update_available: Option<String>,
    /// Operator-facing name.
    pub name: String,
    /// Unique identifier.
    pub identifier: String,
    /// Author name.
    pub author: String,
    /// Description.
    pub description: String,
    /// Icon URL or identifier.
    pub icon: Option<String>,
    /// Docker images the egg may run.
    pub docker_images: Vec<String>,
    /// Startup commands.
    pub startup_commands: Vec<String>,
    /// Install script, inherited from the parent when unset.
    pub install_script: Option<InstallScriptView>,
    /// Configuration files, inherited from the parent when unset.
    pub config_files: Option<Vec<ConfigFileView>>,
    /// Startup detection, inherited from the parent when unset.
    pub startup_detection: Option<StartupDetectionView>,
    /// Stop command or `^`-prefixed signal, inherited when unset.
    pub stop_command: Option<String>,
    /// Log configuration, inherited from the parent when unset.
    pub log_configuration: Option<LogConfigurationView>,
    /// Supported feature names.
    pub features: Vec<String>,
    /// Files hidden from the file manager.
    pub file_denylist: Vec<String>,
    /// Whether outbound traffic uses the primary allocation.
    pub force_outgoing_ip: bool,
    /// URL the panel checks for updates.
    pub update_url: Option<String>,
    /// Free-form tags.
    pub tags: Vec<String>,
    /// Parent egg, when set.
    pub parent_id: Option<String>,
}

/// What an administrator posts to add a variable.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateVariableRequest {
    /// Display name.
    pub name: String,
    /// Description.
    #[serde(default)]
    pub description: String,
    /// Environment variable name.
    #[serde(default)]
    pub env_variable: String,
    /// Default value.
    #[serde(default)]
    pub default_value: String,
    /// Validation rules.
    #[serde(default, deserialize_with = "deserialize_rules")]
    pub rules: Vec<String>,
    /// Sort order.
    #[serde(default)]
    pub sort_order: i32,
    /// Whether users may view the value.
    #[serde(default = "default_true")]
    pub user_viewable: bool,
    /// Whether users may edit the value.
    #[serde(default = "default_true")]
    pub user_editable: bool,
}

/// What an administrator posts to change a variable.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct UpdateVariableRequest {
    /// A new display name.
    pub name: Option<String>,
    /// A new description.
    pub description: Option<String>,
    /// A new environment variable name.
    pub env_variable: Option<String>,
    /// A new default value.
    pub default_value: Option<String>,
    /// New validation rules.
    pub rules: Option<Vec<String>>,
    /// A new sort order.
    pub sort_order: Option<i32>,
    /// A new viewable flag.
    pub user_viewable: Option<bool>,
    /// A new editable flag.
    pub user_editable: Option<bool>,
}

/// One egg variable as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct VariableView {
    /// The variable id.
    pub id: String,
    /// The egg that owns the variable.
    pub egg_id: String,
    /// Display name.
    pub name: String,
    /// Description.
    pub description: String,
    /// Environment variable name.
    pub env_variable: String,
    /// Default value.
    pub default_value: String,
    /// Validation rules.
    pub rules: Vec<String>,
    /// Whether a `required` rule marks the variable required.
    pub required: bool,
    /// Sort order.
    pub sort_order: i32,
    /// Whether users may view the value.
    pub user_viewable: bool,
    /// Whether users may edit the value.
    pub user_editable: bool,
}
/// The filters, sort, and page of `GET /eggs/{id}/variables`.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct VariableListQuery {
    /// Only variables whose name contains this text, ignoring case.
    pub name: Option<String>,
    /// Only variables whose environment name contains this text, ignoring case.
    pub env_variable: Option<String>,
    /// Sort key: `sort_order`, `name`, `env_variable`, or `id`; defaults to `sort_order`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the variable label fields.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The filters, sort, and page of egg lists.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct EggListQuery {
    /// Only eggs whose name contains this text, ignoring case.
    pub name: Option<String>,
    /// Only eggs whose identifier contains this text, ignoring case.
    pub identifier: Option<String>,
    /// Sort key: `name`, `identifier`, `author`, or `id`; defaults to `name`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the egg label fields.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// One variable in an imported egg document.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct EggVariableDocumentRequest {
    /// Display name.
    pub name: String,
    /// Description.
    #[serde(default)]
    pub description: String,
    /// Environment variable name.
    pub env_variable: String,
    /// Default value.
    #[serde(default)]
    pub default_value: String,
    /// Validation rules.
    #[serde(default, deserialize_with = "deserialize_rules")]
    pub rules: Vec<String>,
    /// Sort order.
    #[serde(default)]
    pub sort_order: i32,
    /// Whether users may view the value.
    #[serde(default = "default_true")]
    pub user_viewable: bool,
    /// Whether users may edit the value.
    #[serde(default = "default_true")]
    pub user_editable: bool,
}

/// A portable egg document as an import request body.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct EggDocumentRequest {
    /// The document format version.
    pub version: u32,
    /// Semantic version of the egg definition.
    #[serde(default = "default_egg_version")]
    pub egg_version: String,
    /// Operator-facing name.
    pub name: String,
    /// Unique slug; derived from the name when blank.
    #[serde(default)]
    pub identifier: String,
    /// Author name.
    #[serde(default)]
    pub author: String,
    /// Description.
    #[serde(default)]
    pub description: String,
    /// Icon URL or identifier.
    #[serde(default)]
    pub icon: Option<String>,
    /// Docker images the egg may run, at least one.
    pub docker_images: Vec<String>,
    /// Startup commands, at least one and distinct.
    pub startup_commands: Vec<String>,
    /// Install script, when set.
    #[serde(default)]
    pub install_script: Option<InstallScriptRequest>,
    /// Configuration files, when set.
    #[serde(default)]
    pub config_files: Option<Vec<ConfigFileRequest>>,
    /// Startup detection, when set.
    #[serde(default)]
    pub startup_detection: Option<StartupDetectionRequest>,
    /// Stop command or `^`-prefixed signal, when set.
    #[serde(default)]
    pub stop_command: Option<String>,
    /// Log configuration, when set.
    #[serde(default)]
    pub log_configuration: Option<LogConfigurationRequest>,
    /// Supported feature names.
    #[serde(default)]
    pub features: Vec<String>,
    /// Files hidden from the file manager.
    #[serde(default)]
    pub file_denylist: Vec<String>,
    /// Whether outbound traffic uses the server's primary allocation.
    #[serde(default)]
    pub force_outgoing_ip: bool,
    /// URL the panel checks for updates.
    #[serde(default)]
    pub update_url: Option<String>,
    /// Free-form tags.
    #[serde(default)]
    pub tags: Vec<String>,
    /// The egg's variables.
    #[serde(default)]
    pub variables: Vec<EggVariableDocumentRequest>,
}

/// One variable in an exported egg document.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct EggVariableDocumentView {
    /// Display name.
    pub name: String,
    /// Description.
    pub description: String,
    /// Environment variable name.
    pub env_variable: String,
    /// Default value.
    pub default_value: String,
    /// Validation rules.
    pub rules: Vec<String>,
    /// Sort order.
    pub sort_order: i32,
    /// Whether users may view the value.
    pub user_viewable: bool,
    /// Whether users may edit the value.
    pub user_editable: bool,
}

/// A portable egg document as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct EggDocumentView {
    /// The document format version.
    pub version: u32,
    /// Semantic version of the egg definition.
    pub egg_version: String,
    /// Operator-facing name.
    pub name: String,
    /// Unique slug.
    pub identifier: String,
    /// Author name.
    pub author: String,
    /// Description.
    pub description: String,
    /// Icon URL or identifier.
    pub icon: Option<String>,
    /// Docker images the egg may run.
    pub docker_images: Vec<String>,
    /// Startup commands.
    pub startup_commands: Vec<String>,
    /// Install script, when set.
    pub install_script: Option<InstallScriptView>,
    /// Configuration files, when set.
    pub config_files: Option<Vec<ConfigFileView>>,
    /// Startup detection, when set.
    pub startup_detection: Option<StartupDetectionView>,
    /// Stop command or `^`-prefixed signal, when set.
    pub stop_command: Option<String>,
    /// Log configuration, when set.
    pub log_configuration: Option<LogConfigurationView>,
    /// Supported feature names.
    pub features: Vec<String>,
    /// Files hidden from the file manager.
    pub file_denylist: Vec<String>,
    /// Whether outbound traffic uses the server's primary allocation.
    pub force_outgoing_ip: bool,
    /// URL the panel checks for updates.
    pub update_url: Option<String>,
    /// Free-form tags.
    pub tags: Vec<String>,
    /// The egg's variables.
    pub variables: Vec<EggVariableDocumentView>,
}
/// One catalog entry as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CatalogEntryView {
    /// The egg identifier slug.
    pub identifier: String,
    /// The operator-facing name.
    pub name: String,
    /// The egg author.
    pub author: String,
    /// What the egg runs.
    pub description: String,
    /// The advertised document version.
    pub version: String,
    /// Where the egg document can be downloaded.
    pub url: String,
    /// Icon URL or identifier.
    pub icon: Option<String>,
    /// Free-form tags.
    pub tags: Vec<String>,
    /// Features the egg declares.
    pub features: Vec<String>,
}

/// Search, sort, and page parameters for the cached egg catalog.
#[derive(Debug, Clone, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct CatalogQuery {
    /// Case-insensitive search text.
    pub search: Option<String>,
    /// Sort key: `name`, `identifier`, or `author`; defaults to `name`.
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

/// What an administrator posts to import an egg from the catalog or a URL.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ImportEggRequest {
    /// Catalog entry identifier to import.
    pub identifier: Option<String>,
    /// URL of an egg document to import.
    pub url: Option<String>,
}

/// Query parameters for exporting an egg.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ExportEggQuery {
    /// Output format: `json` (default) or `yaml`.
    pub format: Option<String>,
}

/// The result of checking an egg's update URL.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct EggUpdateView {
    /// Whether a newer version is available.
    pub available: bool,
    /// The newer version, when available.
    pub version: Option<String>,
}

fn default_true() -> bool {
    true
}

fn default_egg_version() -> String {
    DEFAULT_EGG_VERSION.to_owned()
}

/// `GET /eggs`: every egg, with inherited configuration resolved.
///
/// # Errors
///
/// Returns `403` for a caller without `egg list`.
#[utoipa::path(
    get,
    path = "/api/v1/eggs",
    operation_id = "listEggs",
    params(EggListQuery),
    responses((status = 200, body = http_core::PageOf<EggView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_eggs(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<EggListQuery>,
) -> Result<Json<Page<EggView>>, ApiError> {
    actor.require(Permission::EggList)?;
    let name = text_filter(query.name.as_deref());
    let identifier = text_filter(query.identifier.as_deref());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "name",
        &["name", "identifier", "author", "id"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let eggs = state.eggs.list_eggs().await.map_err(ApiError::from)?;
    let mut views: Vec<EggView> = eggs
        .iter()
        .map(egg_view)
        .filter(|view| text_matches(&view.name, name.as_deref()))
        .filter(|view| text_matches(&view.identifier, identifier.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "identifier" => view.identifier.clone(),
        "author" => view.author.clone(),
        "id" => view.id.clone(),
        _ => view.name.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!("{} {}", view.name, view.identifier)
    })))
}

/// `POST /eggs`: create an egg.
///
/// # Errors
///
/// Returns `403` for a caller without `egg create`, `409` for a duplicate
/// identifier, and `422` for invalid fields or a broken parent.
#[utoipa::path(
    post,
    path = "/api/v1/eggs",
    operation_id = "createEgg",
    request_body = CreateEggRequest,
    responses((status = 201, body = EggView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 409, description = "conflict"), (status = 422, description = "validation"))
)]
pub async fn create_egg(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<CreateEggRequest>,
) -> Result<(StatusCode, Json<EggView>), ApiError> {
    actor.require(Permission::EggCreate)?;
    let new = new_egg(request)?;
    let created = state.eggs.create_egg(new).await.map_err(ApiError::from)?;
    let egg = state
        .eggs
        .get_egg(created.id())
        .await
        .map_err(ApiError::from)?;
    http_core::record_admin_audit(
        &state,
        &actor,
        domain_audit::AuditEvent::AdminEggCreated,
        domain_audit::AuditSubject::user(actor.user_id, None),
        Vec::new(),
        serde_json::json!({
            "egg": egg.id().to_string(),
            "name": egg.name(),
            "identifier": egg.identifier(),
        }),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(egg_view(&egg))))
}

/// `GET /eggs/{id}`: one egg, with inherited configuration resolved.
///
/// # Errors
///
/// Returns `403` for a caller without `egg view` and `404` for an unknown egg.
#[utoipa::path(
    get,
    path = "/api/v1/eggs/{id}",
    operation_id = "getEgg",
    params(("id" = String, description = "The egg id")),
    responses((status = 200, body = EggView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn get_egg(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<EggView>, ApiError> {
    actor.require(Permission::EggView)?;
    let egg = state
        .eggs
        .get_egg(parse_egg_id(&id)?)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(egg_view(&egg)))
}

/// `PATCH /eggs/{id}`: change an egg.
///
/// # Errors
///
/// Returns `403` for a caller without `egg update`, `404` for an unknown egg,
/// `409` for a duplicate identifier, and `422` for invalid fields or a cyclic
/// parent.
#[utoipa::path(
    patch,
    path = "/api/v1/eggs/{id}",
    operation_id = "updateEgg",
    request_body = UpdateEggRequest,
    params(("id" = String, description = "The egg id")),
    responses((status = 200, body = EggView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 409, description = "conflict"), (status = 422, description = "validation"))
)]
pub async fn update_egg(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<UpdateEggRequest>,
) -> Result<Json<EggView>, ApiError> {
    actor.require(Permission::EggUpdate)?;
    let id = parse_egg_id(&id)?;
    let before = state.eggs.get_egg(id).await.map_err(ApiError::from)?;
    let egg = state
        .eggs
        .update_egg(id, egg_changes(request)?)
        .await
        .map_err(ApiError::from)?;
    let changes = domain_audit::field_changes(&egg_audit_json(&before), &egg_audit_json(&egg));
    if !changes.is_empty() {
        http_core::record_admin_audit(
            &state,
            &actor,
            domain_audit::AuditEvent::AdminEggUpdated,
            domain_audit::AuditSubject::user(actor.user_id, None),
            changes,
            serde_json::json!({
                "egg": egg.id().to_string(),
                "name": egg.name(),
            }),
        )
        .await?;
    }
    Ok(Json(egg_view(&egg)))
}

/// `DELETE /eggs/{id}`: delete an unused egg without children.
///
/// # Errors
///
/// Returns `403` for a caller without `egg delete`, `404` for an unknown egg,
/// and `409` when a server uses the egg or a child inherits from it.
#[utoipa::path(
    delete,
    path = "/api/v1/eggs/{id}",
    operation_id = "deleteEgg",
    params(("id" = String, description = "The egg id")),
    responses((status = 204, description = "deleted"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn delete_egg(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::EggDelete)?;
    let id = parse_egg_id(&id)?;
    let egg = state.eggs.get_egg(id).await.map_err(ApiError::from)?;
    state.eggs.delete_egg(id).await.map_err(ApiError::from)?;
    http_core::record_admin_audit(
        &state,
        &actor,
        domain_audit::AuditEvent::AdminEggDeleted,
        domain_audit::AuditSubject::user(actor.user_id, None),
        Vec::new(),
        serde_json::json!({
            "egg": id.to_string(),
            "name": egg.name(),
        }),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /eggs/{id}/variables`: every variable of an egg.
///
/// # Errors
///
/// Returns `403` for a caller without `egg view` and `404` for an unknown egg.
#[utoipa::path(
    get,
    path = "/api/v1/eggs/{id}/variables",
    operation_id = "listEggVariables",
    params(("id" = String, description = "The egg id"), VariableListQuery),
    responses((status = 200, body = http_core::PageOf<VariableView>), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn list_variables(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<VariableListQuery>,
) -> Result<Json<Page<VariableView>>, ApiError> {
    actor.require(Permission::EggView)?;
    let name = text_filter(query.name.as_deref());
    let env = text_filter(query.env_variable.as_deref());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "sort_order",
        &["sort_order", "name", "env_variable", "id"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let variables = state
        .eggs
        .list_variables(parse_egg_id(&id)?)
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<VariableView> = variables
        .iter()
        .map(variable_view)
        .filter(|view| text_matches(&view.name, name.as_deref()))
        .filter(|view| text_matches(&view.env_variable, env.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "name" => view.name.clone(),
        "env_variable" => view.env_variable.clone(),
        "id" => view.id.clone(),
        _ => format!("{:010}", view.sort_order),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!("{} {}", view.name, view.env_variable)
    })))
}

/// `POST /eggs/{id}/variables`: add a variable to an egg.
///
/// # Errors
///
/// Returns `403` for a caller without `egg update`, `404` for an unknown egg,
/// `409` for a duplicate environment name, and `422` for an invalid or
/// reserved environment name.
#[utoipa::path(
    post,
    path = "/api/v1/eggs/{id}/variables",
    operation_id = "createEggVariable",
    request_body = CreateVariableRequest,
    params(("id" = String, description = "The egg id")),
    responses((status = 201, body = VariableView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 409, description = "conflict"), (status = 422, description = "validation"))
)]
pub async fn create_variable(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<CreateVariableRequest>,
) -> Result<(StatusCode, Json<VariableView>), ApiError> {
    actor.require(Permission::EggUpdate)?;
    let variable = state
        .eggs
        .create_variable(parse_egg_id(&id)?, new_variable(request))
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(variable_view(&variable))))
}

/// `GET /eggs/{id}/variables/{variable_id}`: one variable of an egg.
///
/// # Errors
///
/// Returns `403` for a caller without `egg view` and `404` for an unknown
/// variable.
#[utoipa::path(
    get,
    path = "/api/v1/eggs/{id}/variables/{variable_id}",
    operation_id = "getEggVariable",
    params(("id" = String, description = "The egg id"), ("variable_id" = String, description = "The variable id")),
    responses((status = 200, body = VariableView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn get_variable(
    actor: Actor,
    State(state): State<AppState>,
    Path((id, variable_id)): Path<(String, String)>,
) -> Result<Json<VariableView>, ApiError> {
    actor.require(Permission::EggView)?;
    let variable = state
        .eggs
        .get_variable(parse_egg_id(&id)?, parse_variable_id(&variable_id)?)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(variable_view(&variable)))
}

/// `PATCH /eggs/{id}/variables/{variable_id}`: change a variable.
///
/// # Errors
///
/// Returns `403` for a caller without `egg update`, `404` for an unknown
/// variable, `409` for a duplicate environment name, and `422` for an invalid
/// or reserved environment name.
#[utoipa::path(
    patch,
    path = "/api/v1/eggs/{id}/variables/{variable_id}",
    operation_id = "updateEggVariable",
    request_body = UpdateVariableRequest,
    params(("id" = String, description = "The egg id"), ("variable_id" = String, description = "The variable id")),
    responses((status = 200, body = VariableView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 409, description = "conflict"), (status = 422, description = "validation"))
)]
pub async fn update_variable(
    actor: Actor,
    State(state): State<AppState>,
    Path((id, variable_id)): Path<(String, String)>,
    Json(request): Json<UpdateVariableRequest>,
) -> Result<Json<VariableView>, ApiError> {
    actor.require(Permission::EggUpdate)?;
    let variable = state
        .eggs
        .update_variable(
            parse_egg_id(&id)?,
            parse_variable_id(&variable_id)?,
            variable_changes(request),
        )
        .await
        .map_err(ApiError::from)?;
    Ok(Json(variable_view(&variable)))
}

/// `DELETE /eggs/{id}/variables/{variable_id}`: remove a variable.
///
/// # Errors
///
/// Returns `403` for a caller without `egg update` and `404` for an unknown
/// variable.
#[utoipa::path(
    delete,
    path = "/api/v1/eggs/{id}/variables/{variable_id}",
    operation_id = "deleteEggVariable",
    params(("id" = String, description = "The egg id"), ("variable_id" = String, description = "The variable id")),
    responses((status = 204, description = "deleted"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn delete_variable(
    actor: Actor,
    State(state): State<AppState>,
    Path((id, variable_id)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::EggUpdate)?;
    state
        .eggs
        .delete_variable(parse_egg_id(&id)?, parse_variable_id(&variable_id)?)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /eggs/import`: import an egg from a portable JSON or YAML document.
///
/// # Errors
///
/// Returns `403` for a caller without `egg create` and `422` for a malformed
/// document, an unsupported version, or invalid egg fields.
#[utoipa::path(
    post,
    path = "/api/v1/eggs/import",
    operation_id = "importEgg",
    request_body = EggDocumentRequest,
    responses((status = 201, body = EggView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn import_egg(
    actor: Actor,
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<(StatusCode, Json<EggView>), ApiError> {
    actor.require(Permission::EggCreate)?;
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok());
    let request: EggDocumentRequest =
        decode_document(&body, content_type).map_err(ApiError::from)?;
    let created = state
        .eggs
        .import_egg(document_from_request(request))
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(egg_view(&created))))
}

/// `GET /eggs/{id}/export`: export an egg and its variables as a portable JSON
/// or YAML document.
///
/// # Errors
///
/// Returns `403` for a caller without `egg view`, `404` for an unknown egg,
/// and `422` for an unsupported format.
#[utoipa::path(
    get,
    path = "/api/v1/eggs/{id}/export",
    operation_id = "exportEgg",
    params(("id" = String, description = "The egg id"), ("format" = Option<String>, Query, description = "Output format: json or yaml")),
    responses((status = 200, body = EggDocumentView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation"))
)]
pub async fn export_egg(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<ExportEggQuery>,
) -> Result<Response, ApiError> {
    actor.require(Permission::EggView)?;
    let format = query
        .format
        .as_deref()
        .map_or(Ok(EggDocumentFormat::Json), EggDocumentFormat::parse)?;
    let document = state
        .eggs
        .export_egg(parse_egg_id(&id)?)
        .await
        .map_err(ApiError::from)?;
    let body = encode_document(&document_view(&document), format).map_err(ApiError::from)?;
    let content_type = match format {
        EggDocumentFormat::Json => "application/json",
        EggDocumentFormat::Yaml => "application/yaml",
    };
    Ok(([(header::CONTENT_TYPE, content_type)], body).into_response())
}

/// `POST /eggs/{id}/update-check`: check the egg's update URL and cache a
/// newer advertised version.
///
/// # Errors
///
/// Returns `403` for a caller without `egg update`, `404` for an unknown egg,
/// `422` for a malformed advertised version, and `503` when the update URL is
/// unreachable.
#[utoipa::path(
    post,
    path = "/api/v1/eggs/{id}/update-check",
    operation_id = "checkEggUpdate",
    params(("id" = String, description = "The egg id")),
    responses((status = 200, body = EggUpdateView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation"), (status = 503, description = "unavailable"))
)]
pub async fn check_egg_update(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<EggUpdateView>, ApiError> {
    actor.require(Permission::EggUpdate)?;
    let version = state
        .eggs
        .check_update(parse_egg_id(&id)?)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(EggUpdateView {
        available: version.is_some(),
        version,
    }))
}
/// `GET /egg-catalog`: search the cached egg catalog.
///
/// # Errors
///
/// Returns `403` for a caller without `egg list`.
#[utoipa::path(
    get,
    path = "/api/v1/egg-catalog",
    operation_id = "listEggCatalog",
    params(CatalogQuery),
    responses((status = 200, body = http_core::PageOf<CatalogEntryView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_catalog(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<CatalogQuery>,
) -> Result<Json<Page<CatalogEntryView>>, ApiError> {
    actor.require(Permission::EggList)?;
    let search = query.search.as_deref().unwrap_or("");
    let sort = resolve_sort(
        query.sort.as_deref(),
        "name",
        &["name", "identifier", "author"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let entries = state
        .egg_catalog
        .search(search)
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<CatalogEntryView> = entries.iter().map(catalog_entry_view).collect();
    sort_strings(&mut views, direction, |view| match sort {
        "identifier" => view.identifier.clone(),
        "author" => view.author.clone(),
        _ => view.name.clone(),
    });
    let page =
        SearchPageQuery::from_parts(query.page, query.per_page, None, query.filter.as_deref());
    Ok(Json(page.filter_and_paginate(views, |view| {
        format!("{} {}", view.name, view.identifier)
    })))
}

/// `POST /egg-catalog/refresh`: refresh the catalog from the configured index.
///
/// # Errors
///
/// Returns `403` for a caller without `egg update`, `422` for a malformed
/// index, and `503` when the index cannot be reached.
#[utoipa::path(
    post,
    path = "/api/v1/egg-catalog/refresh",
    operation_id = "refreshEggCatalog",
    responses((status = 200, body = Vec<CatalogEntryView>), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"), (status = 503, description = "unreachable"))
)]
pub async fn refresh_catalog(
    actor: Actor,
    State(state): State<AppState>,
) -> Result<Json<Vec<CatalogEntryView>>, ApiError> {
    actor.require(Permission::EggUpdate)?;
    let entries = state.egg_catalog.refresh().await.map_err(ApiError::from)?;
    Ok(Json(entries.iter().map(catalog_entry_view).collect()))
}

/// `POST /egg-catalog/imports`: import an egg from a catalog entry or a URL.
///
/// # Errors
///
/// Returns `403` for a caller without `egg create`, `404` for an unknown
/// catalog entry, `409` for a duplicate identifier, `422` for a malformed
/// request or document, and `503` when the source cannot be reached.
#[utoipa::path(
    post,
    path = "/api/v1/egg-catalog/imports",
    operation_id = "importEggFromCatalogOrUrl",
    request_body = ImportEggRequest,
    responses((status = 201, body = EggView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 409, description = "conflict"), (status = 422, description = "validation"), (status = 503, description = "unreachable"))
)]
pub async fn import_catalog_egg(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<ImportEggRequest>,
) -> Result<(StatusCode, Json<EggView>), ApiError> {
    actor.require(Permission::EggCreate)?;
    let installed = match (
        request.identifier.as_deref().map(str::trim),
        request.url.as_deref().map(str::trim),
    ) {
        (Some(identifier), None) if !identifier.is_empty() => state
            .egg_catalog
            .install_from_catalog(identifier)
            .await
            .map_err(ApiError::from)?,
        (None, Some(url)) if !url.is_empty() => state
            .egg_catalog
            .install_from_url(url)
            .await
            .map_err(ApiError::from)?,
        _ => {
            return Err(ApiError::from(DomainError::validation(
                "identifier",
                "provide either a catalog identifier or a URL",
            )));
        }
    };
    let egg = state
        .eggs
        .get_egg(installed.id())
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(egg_view(&egg))))
}

fn parse_egg_id(id: &str) -> Result<EggId, ApiError> {
    id.parse().map_err(ApiError::from)
}

fn parse_variable_id(id: &str) -> Result<EggVariableId, ApiError> {
    id.parse().map_err(ApiError::from)
}

fn parse_parent_id(parent_id: Option<String>) -> Result<Option<EggId>, ApiError> {
    parent_id
        .map(|id| id.parse::<EggId>().map_err(ApiError::from))
        .transpose()
}

fn install_script(request: InstallScriptRequest) -> InstallScript {
    InstallScript {
        container: request.container,
        entrypoint: request.entrypoint,
        privileged: request.privileged,
        script: request.script,
    }
}

fn config_files(files: Vec<ConfigFileRequest>) -> Vec<ConfigFile> {
    files
        .into_iter()
        .map(|file| ConfigFile {
            path: file.path,
            parser: file.parser,
            find: file
                .find
                .into_iter()
                .map(|(key, replacement)| {
                    let replacement = match replacement {
                        ConfigReplacementRequest::Value(value) => ConfigReplacement::Value(value),
                        ConfigReplacementRequest::Conditional(map) => {
                            ConfigReplacement::Conditional(map)
                        }
                    };
                    (key, replacement)
                })
                .collect(),
        })
        .collect()
}

fn startup_detection(request: StartupDetectionRequest) -> StartupDetection {
    StartupDetection {
        done: request.done,
        strip_ansi: request.strip_ansi,
    }
}

fn log_configuration(request: LogConfigurationRequest) -> LogConfiguration {
    LogConfiguration {
        location: request.location,
        directory: request.directory,
    }
}

fn new_egg(request: CreateEggRequest) -> Result<NewEgg, ApiError> {
    Ok(NewEgg {
        version: request
            .version
            .unwrap_or_else(|| DEFAULT_EGG_VERSION.to_owned()),
        name: request.name,
        identifier: request.identifier,
        author: request.author,
        description: request.description,
        icon: request.icon,
        docker_images: request.docker_images,
        startup_commands: request.startup_commands,
        install_script: request.install_script.map(install_script),
        config_files: request.config_files.map(config_files),
        startup_detection: request.startup_detection.map(startup_detection),
        stop_command: request.stop_command,
        log_configuration: request.log_configuration.map(log_configuration),
        features: request.features,
        file_denylist: request.file_denylist,
        force_outgoing_ip: request.force_outgoing_ip,
        update_url: request.update_url,
        tags: request.tags,
        parent_id: parse_parent_id(request.parent_id)?,
    })
}

fn egg_changes(request: UpdateEggRequest) -> Result<EggChanges, ApiError> {
    Ok(EggChanges {
        version: request.version,
        name: request.name,
        identifier: request.identifier,
        author: request.author,
        description: request.description,
        icon: request.icon,
        docker_images: request.docker_images,
        startup_commands: request.startup_commands,
        install_script: request.install_script.map(install_script),
        config_files: request.config_files.map(config_files),
        startup_detection: request.startup_detection.map(startup_detection),
        stop_command: request.stop_command,
        log_configuration: request.log_configuration.map(log_configuration),
        features: request.features,
        file_denylist: request.file_denylist,
        force_outgoing_ip: request.force_outgoing_ip,
        update_url: request.update_url,
        tags: request.tags,
        parent_id: parse_parent_id(request.parent_id)?,
    })
}

fn new_variable(request: CreateVariableRequest) -> NewEggVariable {
    NewEggVariable {
        name: request.name,
        description: request.description,
        env_variable: request.env_variable,
        default_value: request.default_value,
        rules: request.rules,
        sort_order: request.sort_order,
        user_viewable: request.user_viewable,
        user_editable: request.user_editable,
    }
}

fn variable_changes(request: UpdateVariableRequest) -> EggVariableChanges {
    EggVariableChanges {
        name: request.name,
        description: request.description,
        env_variable: request.env_variable,
        default_value: request.default_value,
        rules: request.rules,
        sort_order: request.sort_order,
        user_viewable: request.user_viewable,
        user_editable: request.user_editable,
    }
}

fn document_from_request(request: EggDocumentRequest) -> EggDocument {
    EggDocument {
        version: request.version,
        egg_version: request.egg_version,
        name: request.name,
        identifier: request.identifier,
        author: request.author,
        description: request.description,
        icon: request.icon,
        docker_images: request.docker_images,
        startup_commands: request.startup_commands,
        install_script: request.install_script.map(install_script),
        config_files: request.config_files.map(config_files),
        startup_detection: request.startup_detection.map(startup_detection),
        stop_command: request.stop_command,
        log_configuration: request.log_configuration.map(log_configuration),
        features: request.features,
        file_denylist: request.file_denylist,
        force_outgoing_ip: request.force_outgoing_ip,
        update_url: request.update_url,
        tags: request.tags,
        variables: request
            .variables
            .into_iter()
            .map(|variable| EggVariableDocument {
                name: variable.name,
                description: variable.description,
                env_variable: variable.env_variable,
                default_value: variable.default_value,
                rules: variable.rules,
                sort_order: variable.sort_order,
                user_viewable: variable.user_viewable,
                user_editable: variable.user_editable,
            })
            .collect(),
    }
}

fn install_script_view(script: &InstallScript) -> InstallScriptView {
    InstallScriptView {
        container: script.container.clone(),
        entrypoint: script.entrypoint.clone(),
        privileged: script.privileged,
        script: script.script.clone(),
    }
}

fn config_files_view(files: &[ConfigFile]) -> Vec<ConfigFileView> {
    files.iter().map(config_file_view).collect()
}

fn config_file_view(file: &ConfigFile) -> ConfigFileView {
    ConfigFileView {
        path: file.path.clone(),
        parser: file.parser.clone(),
        find: file
            .find
            .iter()
            .map(|(key, replacement)| {
                let replacement = match replacement {
                    ConfigReplacement::Value(value) => ConfigReplacementView::Value(value.clone()),
                    ConfigReplacement::Conditional(map) => {
                        ConfigReplacementView::Conditional(map.clone())
                    }
                };
                (key.clone(), replacement)
            })
            .collect(),
    }
}

fn startup_detection_view(detection: &StartupDetection) -> StartupDetectionView {
    StartupDetectionView {
        done: detection.done.clone(),
        strip_ansi: detection.strip_ansi,
    }
}

fn log_configuration_view(configuration: &LogConfiguration) -> LogConfigurationView {
    LogConfigurationView {
        location: configuration.location.clone(),
        directory: configuration.directory.clone(),
    }
}

fn egg_view(egg: &Egg) -> EggView {
    EggView {
        id: egg.id().to_string(),
        version: egg.version().to_owned(),

        update_available: egg.update_available().map(str::to_owned),
        name: egg.name().to_owned(),
        identifier: egg.identifier().to_owned(),
        author: egg.author().to_owned(),
        description: egg.description().to_owned(),
        icon: egg.icon().map(str::to_owned),
        docker_images: egg.docker_images().to_vec(),
        startup_commands: egg.startup_commands().to_vec(),
        install_script: egg.install_script().map(install_script_view),
        config_files: egg.config_files().map(|files| config_files_view(files)),
        startup_detection: egg.startup_detection().map(startup_detection_view),
        stop_command: egg.stop_command().map(str::to_owned),
        log_configuration: egg.log_configuration().map(log_configuration_view),
        features: egg.features().to_vec(),
        file_denylist: egg.file_denylist().to_vec(),
        force_outgoing_ip: egg.force_outgoing_ip(),
        update_url: egg.update_url().map(str::to_owned),
        tags: egg.tags().to_vec(),
        parent_id: egg.parent_id().map(|id| id.to_string()),
    }
}

fn egg_audit_json(egg: &Egg) -> serde_json::Value {
    serde_json::to_value(egg_view(egg)).unwrap_or_default()
}

fn variable_view(variable: &EggVariable) -> VariableView {
    VariableView {
        id: variable.id().to_string(),
        egg_id: variable.egg_id().to_string(),
        name: variable.name().to_owned(),
        description: variable.description().to_owned(),
        env_variable: variable.env_variable().to_owned(),
        default_value: variable.default_value().to_owned(),
        rules: variable.rules().to_vec(),
        required: variable.is_required(),
        sort_order: variable.sort_order(),
        user_viewable: variable.user_viewable(),
        user_editable: variable.user_editable(),
    }
}

fn document_view(document: &EggDocument) -> EggDocumentView {
    EggDocumentView {
        version: document.version,
        egg_version: document.egg_version.clone(),
        name: document.name.clone(),
        identifier: document.identifier.clone(),
        author: document.author.clone(),
        description: document.description.clone(),
        icon: document.icon.clone(),
        docker_images: document.docker_images.clone(),
        startup_commands: document.startup_commands.clone(),
        install_script: document.install_script.as_ref().map(install_script_view),
        config_files: document.config_files.as_deref().map(config_files_view),
        startup_detection: document
            .startup_detection
            .as_ref()
            .map(startup_detection_view),
        stop_command: document.stop_command.clone(),
        log_configuration: document
            .log_configuration
            .as_ref()
            .map(log_configuration_view),
        features: document.features.clone(),
        file_denylist: document.file_denylist.clone(),
        force_outgoing_ip: document.force_outgoing_ip,
        update_url: document.update_url.clone(),
        tags: document.tags.clone(),
        variables: document
            .variables
            .iter()
            .map(variable_document_view)
            .collect(),
    }
}

fn variable_document_view(variable: &EggVariableDocument) -> EggVariableDocumentView {
    EggVariableDocumentView {
        name: variable.name.clone(),
        description: variable.description.clone(),
        env_variable: variable.env_variable.clone(),
        default_value: variable.default_value.clone(),
        rules: variable.rules.clone(),
        sort_order: variable.sort_order,
        user_viewable: variable.user_viewable,
        user_editable: variable.user_editable,
    }
}
fn catalog_entry_view(entry: &CatalogEntry) -> CatalogEntryView {
    CatalogEntryView {
        identifier: entry.identifier.clone(),
        name: entry.name.clone(),
        author: entry.author.clone(),
        description: entry.description.clone(),
        version: entry.version.clone(),
        url: entry.url.clone(),
        icon: entry.icon.clone(),
        tags: entry.tags.clone(),
        features: entry.features.clone(),
    }
}

/// Build the egg router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/eggs",
            axum::routing::get(list_eggs).post(create_egg),
        )
        .route("/api/v1/eggs/import", axum::routing::post(import_egg))
        .route(
            "/api/v1/eggs/{id}",
            axum::routing::get(get_egg)
                .patch(update_egg)
                .delete(delete_egg),
        )
        .route("/api/v1/eggs/{id}/export", axum::routing::get(export_egg))
        .route(
            "/api/v1/eggs/{id}/update-check",
            axum::routing::post(check_egg_update),
        )
        .route(
            "/api/v1/eggs/{id}/variables",
            axum::routing::get(list_variables).post(create_variable),
        )
        .route(
            "/api/v1/eggs/{id}/variables/{variable_id}",
            axum::routing::get(get_variable)
                .patch(update_variable)
                .delete(delete_variable),
        )
        .route("/api/v1/egg-catalog", axum::routing::get(list_catalog))
        .route(
            "/api/v1/egg-catalog/refresh",
            axum::routing::post(refresh_catalog),
        )
        .route(
            "/api/v1/egg-catalog/imports",
            axum::routing::post(import_catalog_egg),
        )
}

/// The `OpenAPI` paths this crate owns.
#[must_use]
pub fn document() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(
        paths(
            list_eggs,
            create_egg,
            get_egg,
            update_egg,
            delete_egg,
            import_egg,
            export_egg,
            check_egg_update,
            list_variables,
            create_variable,
            get_variable,
            update_variable,
            delete_variable,
            list_catalog,
            refresh_catalog,
            import_catalog_egg
        ),
        components(schemas(
            InstallScriptRequest,
            ConfigReplacementRequest,
            ConfigFileRequest,
            StartupDetectionRequest,
            LogConfigurationRequest,
            CreateEggRequest,
            UpdateEggRequest,
            InstallScriptView,
            ConfigReplacementView,
            ConfigFileView,
            StartupDetectionView,
            LogConfigurationView,
            EggView,
            EggVariableDocumentRequest,
            EggDocumentRequest,
            EggVariableDocumentView,
            EggDocumentView,
            EggUpdateView,
            CreateVariableRequest,
            UpdateVariableRequest,
            VariableView,
            CatalogEntryView,
            ImportEggRequest
        ))
    )]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
}
