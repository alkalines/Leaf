//! `VirtAI` settings, VPS tools (containers, terminal, files, SFTP), and
//! installers.
use app_access::{RateLimitAction, RateLimitSubject};
use app_platform::{FileEntry, normalize_file_path};
use axum::body::{Body, Bytes};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get as route_get, post as route_post, put as route_put};
use axum::{Json, Router};
use domain_access::{Permission, ServerPermission};
use domain_audit::{AuditContext, AuditEvent, AuditSubject};
use domain_platform::{
    ComposeProject, Container, ContainerStatus, InstalledApplication, Installer, PortMapping,
    RestartPolicy, TerminalSession, VirtAiOverride, VirtAiSettings,
};
use domain_servers::Server;
use futures::StreamExt;
use http_core::{
    Actor, ApiError, AppState, CurrentUser, FILE_FRAME_BYTES, FileGrantAction, FileTunnelHandle,
    Page, SearchPageQuery, SortDirection, resolve_sort, sort_strings, text_filter, text_matches,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::ServerId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use utoipa::{IntoParams, ToSchema};

// --- VirtAI -------------------------------------------------------------

///  administrator settings as reads render them; the key is omitted.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct VirtAiSettingsView {
    /// Whether  is enabled.
    pub enabled: bool,
    /// The provider.
    pub provider: String,
    /// Whether an API key is stored.
    pub has_api_key: bool,
    /// The model.
    pub model: String,
    /// The custom endpoint, when set.
    pub endpoint: Option<String>,
    /// The bot display name.
    pub bot_name: String,
    /// Whether end users may bring their own key.
    pub allow_byok: bool,
}

/// What an administrator posts to save `VirtAI` settings.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SaveVirtAi {
    /// Whether  is enabled.
    #[serde(default)]
    pub enabled: bool,
    /// The provider.
    #[serde(default)]
    pub provider: String,
    /// A new API key, when set.
    pub api_key: Option<String>,
    /// The model.
    #[serde(default)]
    pub model: String,
    /// The custom endpoint.
    pub endpoint: Option<String>,
    /// The bot display name.
    #[serde(default)]
    pub bot_name: String,
    /// Whether end users may bring their own key.
    #[serde(default)]
    pub allow_byok: bool,
}

/// A user's `VirtAI` override as reads render it; the key is omitted.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct VirtAiOverrideView {
    /// The provider.
    pub provider: String,
    /// Whether an API key is stored.
    pub has_api_key: bool,
    /// The model.
    pub model: String,
    /// The custom endpoint, when set.
    pub endpoint: Option<String>,
}

/// What a user posts to save their own provider.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SaveVirtAiOverride {
    /// The provider.
    pub provider: String,
    /// A new API key, when set.
    pub api_key: Option<String>,
    /// The model.
    #[serde(default)]
    pub model: String,
    /// The custom endpoint.
    pub endpoint: Option<String>,
}

/// The provider configuration an assistant request uses.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct EffectiveVirtAiView {
    /// The provider.
    pub provider: String,
    /// The model.
    pub model: String,
    /// The custom endpoint.
    pub endpoint: Option<String>,
    /// Whether a key is stored.
    pub has_key: bool,
    /// Whether the configuration comes from a user override.
    pub from_override: bool,
}

/// `GET /virtai/settings`.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(get, path = "/api/v1/virtai/settings", operation_id = "getVirtAiSettings", responses((status = 200, body = VirtAiSettingsView), (status = 401, description = "no session"), (status = 403, description = "refused")))]
pub async fn get_virtai_settings(
    actor: Actor,
    State(state): State<AppState>,
) -> Result<Json<Option<VirtAiSettingsView>>, ApiError> {
    actor.require(Permission::PanelView)?;
    let settings = state.tools.virtai().await.map_err(ApiError::from)?;
    Ok(Json(settings.as_ref().map(virtai_settings_view)))
}

/// `PUT /virtai/settings`.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` when enabled without a
/// provider.
#[utoipa::path(put, path = "/api/v1/virtai/settings", operation_id = "saveVirtAiSettings", request_body = SaveVirtAi, responses((status = 200, body = VirtAiSettingsView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation")))]
pub async fn save_virtai_settings(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<SaveVirtAi>,
) -> Result<Json<VirtAiSettingsView>, ApiError> {
    actor.require(Permission::PanelUpdate)?;
    let settings = state
        .tools
        .save_virtai(
            request.enabled,
            request.provider,
            request.api_key,
            request.model,
            request.endpoint,
            request.bot_name,
            request.allow_byok,
        )
        .await
        .map_err(ApiError::from)?;
    Ok(Json(virtai_settings_view(&settings)))
}

/// `GET /virtai/override`.
///
/// # Errors
///
/// Propagates storage failures.
#[utoipa::path(get, path = "/api/v1/virtai/override", operation_id = "getVirtAiOverride", responses((status = 200, body = VirtAiOverrideView), (status = 401, description = "no session")))]
pub async fn get_virtai_override(
    user: CurrentUser,
    State(state): State<AppState>,
) -> Result<Json<Option<VirtAiOverrideView>>, ApiError> {
    let own = state
        .tools
        .virtai_override_for(user.id, user.id)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(own.as_ref().map(virtai_override_view)))
}

/// `PUT /virtai/override`.
///
/// # Errors
///
/// Returns `403` when BYOK is disabled and `422` for an invalid provider.
#[utoipa::path(put, path = "/api/v1/virtai/override", operation_id = "saveVirtAiOverride", request_body = SaveVirtAiOverride, responses((status = 200, body = VirtAiOverrideView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation")))]
pub async fn save_virtai_override(
    user: CurrentUser,
    State(state): State<AppState>,
    Json(request): Json<SaveVirtAiOverride>,
) -> Result<Json<VirtAiOverrideView>, ApiError> {
    let own = state
        .tools
        .save_virtai_override(
            user.id,
            request.provider,
            request.api_key,
            request.model,
            request.endpoint,
        )
        .await
        .map_err(ApiError::from)?;
    Ok(Json(virtai_override_view(&own)))
}

/// `GET /virtai/effective`: the provider configuration an assistant request
/// uses for the caller.
///
/// # Errors
///
/// Propagates storage failures.
#[utoipa::path(get, path = "/api/v1/virtai/effective", operation_id = "getEffectiveVirtAi", responses((status = 200, body = EffectiveVirtAiView), (status = 401, description = "no session"), (status = 404, description = "disabled")))]
pub async fn get_effective_virtai(
    user: CurrentUser,
    State(state): State<AppState>,
) -> Result<Json<EffectiveVirtAiView>, ApiError> {
    let settings = state
        .tools
        .virtai()
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::from(DomainError::not_found("virtai settings")))?;
    let own = state
        .tools
        .virtai_override_for(user.id, user.id)
        .await
        .map_err(ApiError::from)?;
    let from_override = settings.allows_byok() && own.is_some();
    let effective = settings
        .effective_for(own.as_ref())
        .ok_or_else(|| ApiError::from(DomainError::not_found("virtai settings")))?;
    Ok(Json(EffectiveVirtAiView {
        provider: effective.provider,
        model: effective.model,
        endpoint: effective.endpoint,
        has_key: effective.api_key_ciphertext.is_some(),
        from_override,
    }))
}

fn virtai_settings_view(settings: &VirtAiSettings) -> VirtAiSettingsView {
    VirtAiSettingsView {
        enabled: settings.is_enabled(),
        provider: settings.provider().to_owned(),
        has_api_key: settings.has_api_key(),
        model: settings.model().to_owned(),
        endpoint: settings.endpoint().map(ToOwned::to_owned),
        bot_name: settings.bot_name().to_owned(),
        allow_byok: settings.allows_byok(),
    }
}

fn virtai_override_view(settings: &VirtAiOverride) -> VirtAiOverrideView {
    VirtAiOverrideView {
        provider: settings.provider().to_owned(),
        has_api_key: settings.has_api_key(),
        model: settings.model().to_owned(),
        endpoint: settings.endpoint().map(ToOwned::to_owned),
    }
}

// --- Containers -------------------------------------------------------------

/// A port mapping on the wire.
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct PortMappingView {
    /// Host port.
    pub host: u16,
    /// Container port.
    pub container: u16,
    /// `tcp` or `udp`.
    #[serde(default = "default_protocol")]
    pub protocol: String,
}

fn default_protocol() -> String {
    "tcp".to_owned()
}

/// One container as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ContainerView {
    /// The container id.
    pub id: String,
    /// The server hosting it.
    pub server_id: String,
    /// The container name.
    pub name: String,
    /// The image.
    pub image: String,
    /// Published ports.
    pub ports: Vec<PortMappingView>,
    /// CPU cores granted.
    pub cores: u32,
    /// Memory in megabytes.
    pub memory_mb: u64,
    /// The restart policy.
    pub restart_policy: String,
    /// The status.
    pub status: String,
}
/// The filters, sort, and page of container lists.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ContainerListQuery {
    /// Only containers whose name contains this text, ignoring case.
    pub name: Option<String>,
    /// Only containers whose image contains this text, ignoring case.
    pub image: Option<String>,
    /// Only containers in this status.
    pub status: Option<String>,
    /// Sort key: `name`, `status`, `image`, or `id`; defaults to `name`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the container label fields.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The filters, sort, and page of container image lists.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ContainerImageQuery {
    /// Only images containing this text, ignoring case.
    pub image: Option<String>,
    /// Sort key: `image`; defaults to `image`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the image name.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// What an owner posts to run a container.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct RunContainer {
    /// The container name.
    pub name: String,
    /// The image.
    pub image: String,
    /// Published ports.
    #[serde(default)]
    pub ports: Vec<PortMappingView>,
    /// CPU cores.
    pub cores: u32,
    /// Memory in megabytes.
    pub memory_mb: u64,
    /// The restart policy.
    #[serde(default = "default_policy")]
    pub restart_policy: String,
}

fn default_policy() -> String {
    "unless_stopped".to_owned()
}

/// What an owner posts to deploy a compose project.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct DeployCompose {
    /// The project name.
    #[serde(default = "default_project")]
    pub name: String,
    /// The compose YAML document.
    pub compose: String,
}

fn default_project() -> String {
    "project".to_owned()
}

/// What an owner posts to set a restart policy.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SetRestartPolicy {
    /// The policy.
    pub policy: String,
}

/// `GET /servers/{id}/containers`.
///
/// # Errors
///
/// Returns `404` for an invisible server and `403` without permission.
#[utoipa::path(get, path = "/api/v1/servers/{id}/containers", operation_id = "listContainers", params(("id" = String, description = "The server id"), ContainerListQuery), responses((status = 200, body = http_core::PageOf<ContainerView>), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn list_containers(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<ContainerListQuery>,
) -> Result<Json<Page<ContainerView>>, ApiError> {
    let server = load_server(&state, &actor, &id).await?;
    let access = server_access(&state, &actor, &server).await?;
    access
        .require(ServerPermission::ControlStart)
        .map_err(ApiError::from)?;
    let name = text_filter(query.name.as_deref());
    let image = text_filter(query.image.as_deref());
    let status = text_filter(query.status.as_deref());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "name",
        &["name", "status", "image", "id"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let containers = state
        .tools
        .containers(server.id())
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<ContainerView> = containers
        .iter()
        .filter(|container| container.status() != ContainerStatus::Removed)
        .map(container_view)
        .filter(|view| text_matches(&view.name, name.as_deref()))
        .filter(|view| text_matches(&view.image, image.as_deref()))
        .filter(|view| text_matches(&view.status, status.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "status" => view.status.clone(),
        "image" => view.image.clone(),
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
        format!("{} {}", view.name, view.image)
    })))
}

/// `GET /servers/{id}/containers/images`.
///
/// # Errors
///
/// Returns `404` for an invisible server and `403` without permission.
#[utoipa::path(get, path = "/api/v1/servers/{id}/containers/images", operation_id = "listContainerImages", params(("id" = String, description = "The server id"), ContainerImageQuery), responses((status = 200, body = http_core::PageOf<String>), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn list_container_images(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<ContainerImageQuery>,
) -> Result<Json<Page<String>>, ApiError> {
    let server = load_server(&state, &actor, &id).await?;
    let access = server_access(&state, &actor, &server).await?;
    access
        .require(ServerPermission::ControlStart)
        .map_err(ApiError::from)?;
    let filter = text_filter(query.image.as_deref());
    let _ = resolve_sort(query.sort.as_deref(), "image", &["image"])?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let images = state
        .tools
        .container_images(server.id())
        .await
        .map_err(ApiError::from)?;
    let mut images: Vec<String> = images
        .into_iter()
        .filter(|image| text_matches(image, filter.as_deref()))
        .collect();
    sort_strings(&mut images, direction, Clone::clone);
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(images, Clone::clone)))
}

/// `POST /servers/{id}/containers`.
///
/// # Errors
///
/// Returns `403` without permission, `404` for an invisible server, `409` for
/// a duplicate name or port, and `422` for a quota above the server.
#[utoipa::path(post, path = "/api/v1/servers/{id}/containers", operation_id = "runContainer", request_body = RunContainer, params(("id" = String, description = "The server id")), responses((status = 201, body = ContainerView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 409, description = "conflict"), (status = 422, description = "validation")))]
pub async fn run_container(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<RunContainer>,
) -> Result<(StatusCode, Json<ContainerView>), ApiError> {
    let server = load_server(&state, &actor, &id).await?;
    let access = server_access(&state, &actor, &server).await?;
    access
        .require(ServerPermission::ControlStart)
        .map_err(ApiError::from)?;
    let ports = parse_ports(request.ports)?;
    let policy = RestartPolicy::parse(&request.restart_policy).map_err(ApiError::from)?;
    let container = state
        .tools
        .run_container(
            server.id(),
            request.name,
            request.image,
            ports,
            request.cores,
            request.memory_mb,
            policy,
        )
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(container_view(&container))))
}

/// `POST /servers/{id}/compose`.
///
/// # Errors
///
/// Returns `403` without permission, `404` for an invisible server, and `422`
/// for an invalid compose document or quota.
#[utoipa::path(post, path = "/api/v1/servers/{id}/compose", operation_id = "deployCompose", request_body = DeployCompose, params(("id" = String, description = "The server id")), responses((status = 201, body = Vec<ContainerView>), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation")))]
pub async fn deploy_compose(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<DeployCompose>,
) -> Result<(StatusCode, Json<Vec<ContainerView>>), ApiError> {
    let server = load_server(&state, &actor, &id).await?;
    let access = server_access(&state, &actor, &server).await?;
    access
        .require(ServerPermission::ControlStart)
        .map_err(ApiError::from)?;
    let project =
        ComposeProject::parse_yaml(request.name, &request.compose).map_err(ApiError::from)?;
    let containers = state
        .tools
        .deploy_compose_checked(server.id(), project)
        .await
        .map_err(ApiError::from)?;
    Ok((
        StatusCode::CREATED,
        Json(containers.iter().map(container_view).collect()),
    ))
}

/// `POST /servers/{id}/containers/{container}/start`.
///
/// # Errors
///
/// Returns `403` without permission and `404` for an unknown container.
#[utoipa::path(post, path = "/api/v1/servers/{id}/containers/{container}/start", operation_id = "startContainer", params(("id" = String, description = "The server id"), ("container" = String, description = "The container id")), responses((status = 200, body = ContainerView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn start_container(
    actor: Actor,
    State(state): State<AppState>,
    Path((id, container)): Path<(String, String)>,
) -> Result<Json<ContainerView>, ApiError> {
    container_action(
        state,
        actor,
        id,
        container,
        "start",
        ServerPermission::ControlStart,
    )
    .await
}

/// `POST /servers/{id}/containers/{container}/stop`.
///
/// # Errors
///
/// Returns `403` without permission and `404` for an unknown container.
#[utoipa::path(post, path = "/api/v1/servers/{id}/containers/{container}/stop", operation_id = "stopContainer", params(("id" = String, description = "The server id"), ("container" = String, description = "The container id")), responses((status = 200, body = ContainerView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn stop_container(
    actor: Actor,
    State(state): State<AppState>,
    Path((id, container)): Path<(String, String)>,
) -> Result<Json<ContainerView>, ApiError> {
    container_action(
        state,
        actor,
        id,
        container,
        "stop",
        ServerPermission::ControlStop,
    )
    .await
}

/// `DELETE /servers/{id}/containers/{container}`.
///
/// # Errors
///
/// Returns `403` without permission and `404` for an unknown container.
#[utoipa::path(delete, path = "/api/v1/servers/{id}/containers/{container}", operation_id = "removeContainer", params(("id" = String, description = "The server id"), ("container" = String, description = "The container id")), responses((status = 200, body = ContainerView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn remove_container(
    actor: Actor,
    State(state): State<AppState>,
    Path((id, container)): Path<(String, String)>,
) -> Result<Json<ContainerView>, ApiError> {
    container_action(
        state,
        actor,
        id,
        container,
        "remove",
        ServerPermission::ControlStart,
    )
    .await
}

async fn container_action(
    state: AppState,
    actor: Actor,
    id: String,
    container: String,
    action: &str,
    permission: ServerPermission,
) -> Result<Json<ContainerView>, ApiError> {
    let server = load_server(&state, &actor, &id).await?;
    let access = server_access(&state, &actor, &server).await?;
    access.require(permission).map_err(ApiError::from)?;
    let container_id = uuid::Uuid::parse_str(&container)
        .map_err(|_| ApiError::bad_request("malformed container id"))?;
    let result = state
        .tools
        .container_action(server.id(), container_id, action)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(container_view(&result)))
}

/// `PUT /servers/{id}/containers/{container}/restart-policy`.
///
/// # Errors
///
/// Returns `403` without permission, `404` for an unknown container, and `422`
/// for an unknown policy.
#[utoipa::path(put, path = "/api/v1/servers/{id}/containers/{container}/restart-policy", operation_id = "setContainerRestartPolicy", request_body = SetRestartPolicy, params(("id" = String, description = "The server id"), ("container" = String, description = "The container id")), responses((status = 200, body = ContainerView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation")))]
pub async fn set_restart_policy(
    actor: Actor,
    State(state): State<AppState>,
    Path((id, container)): Path<(String, String)>,
    Json(request): Json<SetRestartPolicy>,
) -> Result<Json<ContainerView>, ApiError> {
    let server = load_server(&state, &actor, &id).await?;
    let access = server_access(&state, &actor, &server).await?;
    access
        .require(ServerPermission::ControlStart)
        .map_err(ApiError::from)?;
    let container_id = uuid::Uuid::parse_str(&container)
        .map_err(|_| ApiError::bad_request("malformed container id"))?;
    let policy = RestartPolicy::parse(&request.policy).map_err(ApiError::from)?;
    let result = state
        .tools
        .set_restart_policy(server.id(), container_id, policy)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(container_view(&result)))
}

fn parse_ports(ports: Vec<PortMappingView>) -> Result<Vec<PortMapping>, ApiError> {
    ports
        .into_iter()
        .map(|port| PortMapping::new(port.host, port.container, port.protocol))
        .collect::<Result<Vec<_>, _>>()
        .map_err(ApiError::from)
}

fn container_view(container: &Container) -> ContainerView {
    ContainerView {
        id: container.id().to_string(),
        server_id: container.server_id().to_string(),
        name: container.name().to_owned(),
        image: container.image().to_owned(),
        ports: container
            .ports()
            .iter()
            .map(|port| PortMappingView {
                host: port.host,
                container: port.container,
                protocol: port.protocol.clone(),
            })
            .collect(),
        cores: container.cores(),
        memory_mb: container.memory_mb(),
        restart_policy: container.restart_policy().as_str().to_owned(),
        status: container.status().as_str().to_owned(),
    }
}

// --- Web terminal -----------------------------------------------------------

/// What a caller posts to open a terminal.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct OpenTerminal {
    /// `shell` or `podman`.
    #[serde(default = "default_runtime")]
    pub runtime: String,
}

fn default_runtime() -> String {
    "shell".to_owned()
}

/// A recorded terminal session.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct TerminalSessionView {
    /// The session id.
    pub id: String,
    /// The server.
    pub server_id: String,
    /// The user that opened it.
    pub user_id: String,
    /// The runtime.
    pub runtime: String,
    /// When it opened.
    pub opened_at: String,
}

/// `POST /servers/{id}/terminal`: authorize and record a terminal session.
///
/// # Errors
///
/// Returns `403` without permission, `404` for an invisible server, and `422`
/// for a Podman terminal without Podman.
#[utoipa::path(post, path = "/api/v1/servers/{id}/terminal", operation_id = "openTerminal", request_body = OpenTerminal, params(("id" = String, description = "The server id")), responses((status = 201, body = TerminalSessionView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation")))]
pub async fn open_terminal(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<OpenTerminal>,
) -> Result<(StatusCode, Json<TerminalSessionView>), ApiError> {
    let server = load_server(&state, &actor, &id).await?;
    let access = server_access(&state, &actor, &server).await?;
    access
        .require(ServerPermission::ControlConsole)
        .map_err(ApiError::from)?;
    let session = state
        .tools
        .open_terminal(actor.user_id, server.id(), &request.runtime)
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(terminal_view(&session))))
}

/// Query parameters for the terminal socket.
#[derive(Debug, Clone, Deserialize)]
pub struct TerminalQuery {
    /// `shell` or `podman`; defaults to `shell`.
    #[serde(default)]
    pub runtime: Option<String>,
}

/// `GET /servers/{id}/terminal/ws`: an interactive terminal over WebSocket.
///
/// Each text frame is one command run inside the server; the answer is a JSON
/// frame with `output` and `exit_code`, or an `error`.
///
/// # Errors
///
/// Returns `403` without permission, `404` for an invisible server, `429` when
/// the server exceeds its websocket allowance, `422` for an unknown runtime or
/// a Podman terminal without Podman, and `400` for a request that is not a
/// WebSocket upgrade.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}/terminal/ws",
    operation_id = "openServerTerminalSocket",
    params(
        ("id" = String, description = "The server id"),
        ("runtime" = Option<String>, Query, description = "`shell` or `podman`; defaults to `shell`")
    ),
    responses(
        (status = 101, description = "WebSocket terminal stream"),
        (status = 400, description = "not a websocket upgrade"),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 404, description = "not found"),
        (status = 422, description = "unknown runtime or Podman unavailable"),
        (status = 429, description = "rate limited")
    )
)]
pub async fn terminal_socket(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<TerminalQuery>,
    upgrade: Result<WebSocketUpgrade, axum::extract::ws::rejection::WebSocketUpgradeRejection>,
) -> Result<Response, ApiError> {
    let server = load_server(&state, &actor, &id).await?;
    let access = server_access(&state, &actor, &server).await?;
    let authorized = access.allows(ServerPermission::ControlConsole);
    state.check_rate_limit(
        RateLimitAction::WebsocketConnect,
        RateLimitSubject::Server(server.id()),
        actor.user_id,
        authorized,
    )?;
    access
        .require(ServerPermission::ControlConsole)
        .map_err(ApiError::from)?;
    let runtime = query.runtime.unwrap_or_else(|| "shell".to_owned());
    state
        .tools
        .open_terminal(actor.user_id, server.id(), &runtime)
        .await
        .map_err(ApiError::from)?;
    let upgrade = upgrade.map_err(|_| ApiError::bad_request("expected a websocket upgrade"))?;
    Ok(upgrade.on_upgrade(move |socket| bridge_terminal(socket, state, server, runtime)))
}

async fn bridge_terminal(mut socket: WebSocket, state: AppState, server: Server, runtime: String) {
    while let Some(message) = socket.recv().await {
        let command = match message {
            Ok(Message::Text(text)) => text.to_string(),
            Ok(Message::Binary(bytes)) => String::from_utf8_lossy(&bytes).into_owned(),
            Ok(Message::Close(_)) | Err(_) => break,
            Ok(Message::Ping(_) | Message::Pong(_)) => continue,
        };
        if command.trim().is_empty() {
            continue;
        }
        let payload = match tokio::time::timeout(
            TERMINAL_COMMAND_TIMEOUT,
            state
                .tools
                .run_terminal_command(server.id(), &runtime, &command),
        )
        .await
        {
            Ok(Ok(output)) => serde_json::json!({
                "type": "output",
                "output": truncate_terminal_output(output.output),
                "exit_code": output.exit_code,
            }),
            Ok(Err(error)) => serde_json::json!({
                "type": "error",
                "error": error.to_string(),
            }),
            Err(_) => serde_json::json!({
                "type": "error",
                "error": "the command timed out",
            }),
        };
        if socket
            .send(Message::Text(payload.to_string().into()))
            .await
            .is_err()
        {
            break;
        }
    }
    let _ = socket.send(Message::Close(None)).await;
}

/// How long one terminal command may run before the socket reports a timeout.
const TERMINAL_COMMAND_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// Cap the bytes of one terminal reply so a flooding command cannot exhaust
/// the socket's memory.
const TERMINAL_OUTPUT_LIMIT: usize = 64 * 1024;

fn truncate_terminal_output(mut output: String) -> String {
    if output.len() > TERMINAL_OUTPUT_LIMIT {
        output.truncate(TERMINAL_OUTPUT_LIMIT);
        while !output.is_char_boundary(output.len()) {
            output.pop();
        }
        output.push_str("\n[output truncated]");
    }
    output
}

fn terminal_view(session: &TerminalSession) -> TerminalSessionView {
    TerminalSessionView {
        id: session.id.to_string(),
        server_id: session.server_id.to_string(),
        user_id: session.user_id.to_string(),
        runtime: session.runtime.clone(),
        opened_at: session.opened_at.to_string(),
    }
}

// --- File manager -----------------------------------------------------------

/// One file entry as the API renders it; content is omitted from listings.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct FileEntryView {
    /// The absolute path.
    pub path: String,
    /// The last path component.
    pub name: String,
    /// `file`, `directory`, or `symlink`.
    pub kind: String,
    /// Whether it is a directory.
    pub is_dir: bool,
    /// Size in bytes.
    pub size_bytes: u64,
    /// Permission bits.
    pub permissions: String,
    /// Modification time in milliseconds since the Unix epoch.
    pub modified_at_unix_ms: i64,
    /// Whether the node lets the file manager overwrite the entry.
    pub editable: bool,
    /// The content, when a single file is uploaded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
}

/// What an owner posts to upload a file.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct UploadFile {
    /// The absolute path.
    pub path: String,
    /// The content.
    pub content: String,
    /// Permission bits.
    #[serde(default = "default_permissions")]
    pub permissions: String,
}

fn default_permissions() -> String {
    "644".to_owned()
}

/// What an owner posts to create a directory.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct DirectoryRequest {
    /// The absolute directory path.
    pub path: String,
}

/// What an owner posts to rename a file.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct RenameFile {
    /// The current path.
    pub path: String,
    /// The new path.
    pub new_path: String,
}

/// What an owner posts to copy a file.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CopyFile {
    /// The current path.
    pub path: String,
    /// The destination path.
    pub new_path: String,
}

/// What an owner posts to change permissions.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ChmodFile {
    /// The path.
    pub path: String,
    /// The new permission bits.
    pub permissions: String,
}

/// What an owner posts to compress files into an archive.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CompressFiles {
    /// The archive path.
    pub destination: String,
    /// The entries to include.
    pub sources: Vec<String>,
    /// The archive format, such as `tar.gz`.
    pub format: String,
}

/// What an owner posts to decompress an archive.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct DecompressFile {
    /// The archive path.
    pub source: String,
    /// The destination directory.
    pub destination: String,
}

/// What an owner posts to pull a remote URL into the server.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct PullFile {
    /// The URL to download.
    pub url: String,
    /// The destination directory.
    pub directory: String,
    /// The file name to write.
    pub filename: String,
    /// An optional request header.
    #[serde(default)]
    pub header: String,
}

/// Query parameters for deleting a file.
#[derive(Debug, Clone, Deserialize)]
pub struct PathQuery {
    /// The file path or wildcard pattern.
    pub path: String,
}

/// Query parameters for listing a directory.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ListFilesQuery {
    /// The directory to list; defaults to the root.
    #[serde(default)]
    pub path: Option<String>,
    /// Only entries whose name contains this text, ignoring case.
    pub name: Option<String>,
    /// Only entries of this kind: `file`, `directory`, or `symlink`.
    pub kind: Option<String>,
    /// Sort key: `name`, `path`, `kind`, `size_bytes`, or `modified_at_unix_ms`; defaults to `name`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the file name or path.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// Query parameters for searching files.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SearchFilesQuery {
    /// The root to search under; defaults to the root.
    #[serde(default)]
    pub path: Option<String>,
    /// The pattern to match.
    pub pattern: String,
    /// Only entries of this kind: `file`, `directory`, or `symlink`.
    pub kind: Option<String>,
    /// Sort key: `name`, `path`, `kind`, `size_bytes`, or `modified_at_unix_ms`; defaults to `name`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the file name or path.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// `GET /servers/{id}/files/download`.
///
/// # Errors
///
/// Returns `403` without file read content permission, `404` for an invisible
/// server or missing file, and `422` when the file exceeds the edit limit or
/// the path escapes the root.
#[utoipa::path(get, path = "/api/v1/servers/{id}/files/download", operation_id = "downloadServerFile", params(("id" = String, description = "The server id"), ("path" = String, Query, description = "The file path")), responses((status = 200, description = "The file bytes"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation")))]
pub async fn download_file(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<PathQuery>,
) -> Result<Response, ApiError> {
    let (server, access) = file_access(&state, &actor, &id).await?;
    require_file_permission(&access, ServerPermission::FileReadContent)?;
    let path = normalize_file_path(&query.path).map_err(ApiError::from)?;
    let limit = state
        .settings
        .current_panel_settings()
        .file_edit_limit_bytes()
        .max(1);
    let handle = state
        .file_tunnels
        .open_download(&server, &path, limit)
        .await
        .map_err(ApiError::from)?;
    record_file_activity(
        &state,
        Some((actor.user_id, actor.token_id)),
        AuditEvent::ServerFileRead,
        server.id(),
        serde_json::json!({ "path": path }),
    )
    .await?;
    Ok(streaming_download(handle))
}

/// `POST /servers/{id}/files`.
///
/// # Errors
///
/// Returns `403` without file create or update permission, `404` for an
/// invisible server, and `422` for an invalid path, mode, or traversal.
#[utoipa::path(post, path = "/api/v1/servers/{id}/files", operation_id = "uploadServerFile", request_body = UploadFile, params(("id" = String, description = "The server id")), responses((status = 201, body = FileEntryView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation")))]
pub async fn upload_file(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<UploadFile>,
) -> Result<(StatusCode, Json<FileEntryView>), ApiError> {
    let (server, access) = file_access(&state, &actor, &id).await?;
    require_any_file_permission(
        &access,
        &[ServerPermission::FileCreate, ServerPermission::FileUpdate],
    )?;
    let path = normalize_file_path(&request.path).map_err(ApiError::from)?;
    validate_file_permissions(&request.permissions)?;
    let limit = state
        .settings
        .current_panel_settings()
        .file_edit_limit_bytes();
    if request.content.len() as u64 > limit {
        return Err(ApiError::from(DomainError::validation(
            "file",
            "exceeds the file edit limit",
        )));
    }
    let max_bytes = u64::try_from(request.content.len())
        .unwrap_or(u64::MAX)
        .max(1);
    let handle = state
        .file_tunnels
        .open_upload(&server, &path, max_bytes)
        .await
        .map_err(ApiError::from)?;
    send_upload_bytes(&handle, request.content.as_bytes()).await?;
    let mut entry = await_upload_entry(handle).await?;
    if entry.permissions != request.permissions {
        let updated = state
            .tools
            .chmod_file(
                actor.user_id,
                actor.token_id,
                server.id(),
                &path,
                &request.permissions,
            )
            .await
            .map_err(ApiError::from)?;
        entry = file_view(&updated);
    }
    record_file_activity(
        &state,
        Some((actor.user_id, actor.token_id)),
        AuditEvent::ServerFileWrite,
        server.id(),
        serde_json::json!({ "path": path }),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(entry)))
}
/// `GET /servers/{id}/files`.
///
/// # Errors
///
/// Returns `403` without file read permission, `404` for an invisible server
/// or missing directory, and `422` for a path outside the server root.
#[utoipa::path(get, path = "/api/v1/servers/{id}/files", operation_id = "listServerFiles", params(("id" = String, description = "The server id"), ListFilesQuery), responses((status = 200, body = http_core::PageOf<FileEntryView>), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation")))]
pub async fn list_files(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<ListFilesQuery>,
) -> Result<Json<Page<FileEntryView>>, ApiError> {
    let (server, access) = file_access(&state, &actor, &id).await?;
    require_file_permission(&access, ServerPermission::FileRead)?;
    let files = state
        .tools
        .files(
            actor.user_id,
            actor.token_id,
            server.id(),
            query.path.as_deref().unwrap_or("/"),
        )
        .await
        .map_err(ApiError::from)?;
    file_page(
        files.iter().map(file_view).collect(),
        FilePageQuery {
            name: query.name.as_deref(),
            kind: query.kind.as_deref(),
            sort: query.sort.as_deref(),
            direction: query.direction.as_deref(),
            page: query.page,
            per_page: query.per_page,
            search: query.search.as_deref(),
            filter: query.filter.as_deref(),
        },
    )
}

/// `GET /servers/{id}/files/search`.
///
/// # Errors
///
/// Returns `403` without file read permission, `404` for an invisible server
/// or root, and `422` for a path outside the server root or a blank pattern.
#[utoipa::path(get, path = "/api/v1/servers/{id}/files/search", operation_id = "searchServerFiles", params(("id" = String, description = "The server id"), SearchFilesQuery), responses((status = 200, body = http_core::PageOf<FileEntryView>), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation")))]
pub async fn search_files(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<SearchFilesQuery>,
) -> Result<Json<Page<FileEntryView>>, ApiError> {
    let (server, access) = file_access(&state, &actor, &id).await?;
    require_file_permission(&access, ServerPermission::FileRead)?;
    let files = state
        .tools
        .search_files(
            actor.user_id,
            actor.token_id,
            server.id(),
            query.path.as_deref().unwrap_or("/"),
            &query.pattern,
        )
        .await
        .map_err(ApiError::from)?;
    file_page(
        files.iter().map(file_view).collect(),
        FilePageQuery {
            name: None,
            kind: query.kind.as_deref(),
            sort: query.sort.as_deref(),
            direction: query.direction.as_deref(),
            page: query.page,
            per_page: query.per_page,
            search: query.search.as_deref(),
            filter: query.filter.as_deref(),
        },
    )
}

#[derive(Clone, Copy)]
struct FilePageQuery<'a> {
    name: Option<&'a str>,
    kind: Option<&'a str>,
    sort: Option<&'a str>,
    direction: Option<&'a str>,
    page: Option<u64>,
    per_page: Option<u64>,
    search: Option<&'a str>,
    filter: Option<&'a str>,
}

fn file_page(
    mut views: Vec<FileEntryView>,
    query: FilePageQuery<'_>,
) -> Result<Json<Page<FileEntryView>>, ApiError> {
    let name = text_filter(query.name);
    let kind = text_filter(query.kind);
    let sort = resolve_sort(
        query.sort,
        "name",
        &["name", "path", "kind", "size_bytes", "modified_at_unix_ms"],
    )?;
    let direction = SortDirection::parse(query.direction)?;
    views.retain(|view| text_matches(&view.name, name.as_deref()));
    views.retain(|view| text_matches(&view.kind, kind.as_deref()));
    sort_strings(&mut views, direction, |view| match sort {
        "path" => view.path.clone(),
        "kind" => view.kind.clone(),
        "size_bytes" => format!("{:020}", view.size_bytes),
        "modified_at_unix_ms" => format!("{:020}", view.modified_at_unix_ms),
        _ => view.name.clone(),
    });
    let search =
        SearchPageQuery::from_parts(query.page, query.per_page, query.search, query.filter);
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!("{} {}", view.name, view.path)
    })))
}
/// `POST /servers/{id}/files/directory`.
///
/// # Errors
///
/// Returns `403` without file create permission, `404` for an invisible
/// server, and `422` for a path outside the server root.
#[utoipa::path(post, path = "/api/v1/servers/{id}/files/directory", operation_id = "createServerDirectory", request_body = DirectoryRequest, params(("id" = String, description = "The server id")), responses((status = 201, body = FileEntryView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 409, description = "conflict"), (status = 422, description = "validation")))]
pub async fn create_directory(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<DirectoryRequest>,
) -> Result<(StatusCode, Json<FileEntryView>), ApiError> {
    let (server, access) = file_access(&state, &actor, &id).await?;
    require_file_permission(&access, ServerPermission::FileCreate)?;
    let entry = state
        .tools
        .make_directory(actor.user_id, actor.token_id, server.id(), &request.path)
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(file_view(&entry))))
}

/// `POST /servers/{id}/files/rename`.
///
/// # Errors
///
/// Returns `403` without file update permission, `404` for an invisible
/// server or missing file, and `422` for a path outside the root.
#[utoipa::path(post, path = "/api/v1/servers/{id}/files/rename", operation_id = "renameServerFile", request_body = RenameFile, params(("id" = String, description = "The server id")), responses((status = 200, body = FileEntryView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation")))]
pub async fn rename_file(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<RenameFile>,
) -> Result<Json<FileEntryView>, ApiError> {
    let (server, access) = file_access(&state, &actor, &id).await?;
    require_file_permission(&access, ServerPermission::FileUpdate)?;
    let entry = state
        .tools
        .rename_file(
            actor.user_id,
            actor.token_id,
            server.id(),
            &request.path,
            &request.new_path,
        )
        .await
        .map_err(ApiError::from)?;
    Ok(Json(file_view(&entry)))
}

/// `POST /servers/{id}/files/copy`.
///
/// # Errors
///
/// Returns `403` without file update permission, `404` for an invisible
/// server or missing file, and `422` for a path outside the root.
#[utoipa::path(post, path = "/api/v1/servers/{id}/files/copy", operation_id = "copyServerFile", request_body = CopyFile, params(("id" = String, description = "The server id")), responses((status = 201, body = FileEntryView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 409, description = "conflict"), (status = 422, description = "validation")))]
pub async fn copy_file(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<CopyFile>,
) -> Result<(StatusCode, Json<FileEntryView>), ApiError> {
    let (server, access) = file_access(&state, &actor, &id).await?;
    require_file_permission(&access, ServerPermission::FileUpdate)?;
    let entry = state
        .tools
        .copy_file(
            actor.user_id,
            actor.token_id,
            server.id(),
            &request.path,
            &request.new_path,
        )
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(file_view(&entry))))
}

/// `PUT /servers/{id}/files/permissions`.
///
/// # Errors
///
/// Returns `403` without file update permission, `404` for an invisible
/// server or missing file, and `422` for a malformed mode or traversal.
#[utoipa::path(put, path = "/api/v1/servers/{id}/files/permissions", operation_id = "chmodServerFile", request_body = ChmodFile, params(("id" = String, description = "The server id")), responses((status = 200, body = FileEntryView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation")))]
pub async fn chmod_file(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<ChmodFile>,
) -> Result<Json<FileEntryView>, ApiError> {
    let (server, access) = file_access(&state, &actor, &id).await?;
    require_file_permission(&access, ServerPermission::FileUpdate)?;
    let entry = state
        .tools
        .chmod_file(
            actor.user_id,
            actor.token_id,
            server.id(),
            &request.path,
            &request.permissions,
        )
        .await
        .map_err(ApiError::from)?;
    Ok(Json(file_view(&entry)))
}

/// `DELETE /servers/{id}/files`.
///
/// # Errors
///
/// Returns `403` without file delete permission, `404` for an invisible
/// server or unmatched path, and `422` for a path outside the root.
#[utoipa::path(delete, path = "/api/v1/servers/{id}/files", operation_id = "deleteServerFile", params(("id" = String, description = "The server id"), ("path" = String, description = "The file path or wildcard pattern")), responses((status = 204, description = "deleted"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation")))]
pub async fn delete_file(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<PathQuery>,
) -> Result<StatusCode, ApiError> {
    let (server, access) = file_access(&state, &actor, &id).await?;
    require_file_permission(&access, ServerPermission::FileDelete)?;
    state
        .tools
        .delete_file(actor.user_id, actor.token_id, server.id(), &query.path)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /servers/{id}/files/compress`.
///
/// # Errors
///
/// Returns `403` without file archive permission, `404` for an invisible
/// server or missing source, and `422` for an invalid archive request.
#[utoipa::path(post, path = "/api/v1/servers/{id}/files/compress", operation_id = "compressServerFiles", request_body = CompressFiles, params(("id" = String, description = "The server id")), responses((status = 201, body = FileEntryView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation")))]
pub async fn compress_files(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<CompressFiles>,
) -> Result<(StatusCode, Json<FileEntryView>), ApiError> {
    let (server, access) = file_access(&state, &actor, &id).await?;
    require_file_permission(&access, ServerPermission::FileArchive)?;
    let entry = state
        .tools
        .compress_files(
            actor.user_id,
            actor.token_id,
            server.id(),
            &request.destination,
            &request.sources,
            &request.format,
        )
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(file_view(&entry))))
}

/// `POST /servers/{id}/files/decompress`.
///
/// # Errors
///
/// Returns `403` without file archive permission, `404` for an invisible
/// server or missing archive, and `422` for a path outside the root.
#[utoipa::path(post, path = "/api/v1/servers/{id}/files/decompress", operation_id = "decompressServerFile", request_body = DecompressFile, params(("id" = String, description = "The server id")), responses((status = 200, body = Vec<FileEntryView>), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation")))]
pub async fn decompress_file(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<DecompressFile>,
) -> Result<Json<Vec<FileEntryView>>, ApiError> {
    let (server, access) = file_access(&state, &actor, &id).await?;
    require_file_permission(&access, ServerPermission::FileArchive)?;
    let entries = state
        .tools
        .decompress_file(
            actor.user_id,
            actor.token_id,
            server.id(),
            &request.source,
            &request.destination,
        )
        .await
        .map_err(ApiError::from)?;
    Ok(Json(entries.iter().map(file_view).collect()))
}

/// `POST /servers/{id}/files/pull`.
///
/// # Errors
///
/// Returns `403` without file create permission, `404` for an invisible
/// server or missing directory, `422` for an invalid request, and `429` when
/// the server exceeds its pull allowance.
#[utoipa::path(post, path = "/api/v1/servers/{id}/files/pull", operation_id = "pullServerFile", request_body = PullFile, params(("id" = String, description = "The server id")), responses((status = 201, body = FileEntryView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation"), (status = 429, description = "rate limited")))]
pub async fn pull_file(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<PullFile>,
) -> Result<(StatusCode, Json<FileEntryView>), ApiError> {
    let (server, access) = file_access(&state, &actor, &id).await?;
    let authorized = access.allows(ServerPermission::FileCreate);
    state.check_rate_limit(
        RateLimitAction::FilePull,
        RateLimitSubject::Server(server.id()),
        actor.user_id,
        authorized,
    )?;
    require_file_permission(&access, ServerPermission::FileCreate)?;
    let entry = state
        .tools
        .pull_file(
            actor.user_id,
            actor.token_id,
            server.id(),
            &request.url,
            &request.directory,
            &request.filename,
            &request.header,
        )
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(file_view(&entry))))
}

fn file_view(entry: &FileEntry) -> FileEntryView {
    FileEntryView {
        path: entry.path.clone(),
        name: entry.name.clone(),
        kind: entry.kind.clone(),
        is_dir: entry.kind == "directory",
        size_bytes: entry.size_bytes,
        permissions: entry.permissions.clone(),
        modified_at_unix_ms: entry.modified_at_unix_ms,
        editable: entry.editable,
        content: None,
    }
}

/// What a caller posts to mint a signed transfer URL.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SignedUrlRequest {
    /// The file path.
    pub path: String,
    /// `download` or `upload`.
    pub action: String,
}

/// A signed transfer URL and when it expires.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SignedUrlView {
    /// The URL that transfers the file without a session.
    pub url: String,
    /// The expiry instant, RFC 3339.
    pub expires_at: String,
}

/// `POST /servers/{id}/files/signed-url`: mint a signed transfer URL.
///
/// # Errors
///
/// Returns `403` without the matching file permission, `404` for an invisible
/// server, and `422` for a relative path, traversal, or unknown action.
#[utoipa::path(post, path = "/api/v1/servers/{id}/files/signed-url", operation_id = "createSignedFileUrl", request_body = SignedUrlRequest, params(("id" = String, description = "The server id")), responses((status = 200, body = SignedUrlView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation")))]
pub async fn create_signed_url(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<SignedUrlRequest>,
) -> Result<Json<SignedUrlView>, ApiError> {
    let (server, access) = file_access(&state, &actor, &id).await?;
    let action = match request.action.as_str() {
        "download" => FileGrantAction::Download,
        "upload" => FileGrantAction::Upload,
        other => {
            return Err(
                DomainError::validation("action", format!("unknown action `{other}`")).into(),
            );
        }
    };
    match action {
        FileGrantAction::Download => {
            require_file_permission(&access, ServerPermission::FileReadContent)?;
        }
        FileGrantAction::Upload => {
            require_any_file_permission(
                &access,
                &[ServerPermission::FileCreate, ServerPermission::FileUpdate],
            )?;
        }
    }
    let path = normalize_file_path(&request.path).map_err(ApiError::from)?;
    let signed = state
        .file_tunnels
        .mint_signed_url(&server, &path, action)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(SignedUrlView {
        url: signed.url,
        expires_at: signed.expires_at.to_string(),
    }))
}

/// `GET /signed/files/{token}`: download a file through a signed URL.
///
/// The URL carries its own authorization, so no session is required.
///
/// # Errors
///
/// Returns `403` for an expired, altered, or wrong-action token and `404` for
/// an unknown server.
#[utoipa::path(
    get,
    path = "/api/v1/signed/files/{token}",
    operation_id = "downloadSignedFile",
    params(("token" = String, description = "The signed transfer token")),
    responses(
        (status = 200, description = "The file bytes"),
        (status = 403, description = "refused"),
        (status = 404, description = "not found")
    )
)]
pub async fn download_signed_file(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Result<Response, ApiError> {
    let claims = state
        .file_tunnels
        .verify_signed_grant(&token)
        .map_err(ApiError::from)?;
    if claims.action() != "file.download" {
        return Err(ApiError::from(DomainError::Forbidden));
    }
    let server = state
        .file_tunnels
        .server_for_grant(&claims, state.servers.servers())
        .await
        .map_err(ApiError::from)?;
    let path = signed_grant_path(&claims)?;
    let handle = state
        .file_tunnels
        .open_signed(&server, &token, &claims)
        .await
        .map_err(ApiError::from)?;
    record_file_activity(
        &state,
        None,
        AuditEvent::ServerFileDownload,
        server.id(),
        serde_json::json!({ "path": path }),
    )
    .await?;
    Ok(streaming_download(handle))
}

/// `PUT /signed/files/{token}`: upload a file through a signed URL.
///
/// # Errors
///
/// Returns `403` for an expired, altered, or wrong-action token, `404` for
/// an unknown server, and `422` when the node refuses the upload size.
#[utoipa::path(
    put,
    path = "/api/v1/signed/files/{token}",
    operation_id = "uploadSignedFile",
    params(("token" = String, description = "The signed transfer token")),
    request_body(content = Vec<u8>, content_type = "application/octet-stream"),
    responses(
        (status = 204, description = "uploaded"),
        (status = 403, description = "refused"),
        (status = 404, description = "not found"),
        (status = 422, description = "validation")
    )
)]
pub async fn upload_signed_file(
    State(state): State<AppState>,
    Path(token): Path<String>,
    body: Body,
) -> Result<StatusCode, ApiError> {
    let claims = state
        .file_tunnels
        .verify_signed_grant(&token)
        .map_err(ApiError::from)?;
    if claims.action() != "file.upload" {
        return Err(ApiError::from(DomainError::Forbidden));
    }
    let server = state
        .file_tunnels
        .server_for_grant(&claims, state.servers.servers())
        .await
        .map_err(ApiError::from)?;
    let path = signed_grant_path(&claims)?;
    let max_bytes = claims
        .max_size()
        .ok_or_else(|| ApiError::from(DomainError::Forbidden))?;
    let handle = state
        .file_tunnels
        .open_signed(&server, &token, &claims)
        .await
        .map_err(ApiError::from)?;
    relay_upload_body(&handle, body, max_bytes).await?;
    await_upload_status(handle).await?;
    record_file_activity(
        &state,
        None,
        AuditEvent::ServerFileUploaded,
        server.id(),
        serde_json::json!({ "path": path }),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

fn signed_grant_path(claims: &leaf_kernel::grants::GrantClaims) -> Result<String, ApiError> {
    let resource = claims
        .resource()
        .ok_or_else(|| ApiError::from(DomainError::Forbidden))?;
    let normalized = normalize_file_path(resource).map_err(ApiError::from)?;
    if normalized != resource {
        return Err(ApiError::from(DomainError::Forbidden));
    }
    Ok(normalized)
}

#[derive(Deserialize)]
struct FileUploadStatus {
    ok: bool,
    entry: Option<UploadedEntry>,
    code: Option<String>,
    message: Option<String>,
}

#[derive(Deserialize)]
struct UploadedEntry {
    path: String,
    name: String,
    kind: String,
    size_bytes: u64,
    permissions: String,
    modified_at_unix_ms: i64,
    editable: bool,
}

impl UploadedEntry {
    fn into_view(self) -> FileEntryView {
        FileEntryView {
            is_dir: self.kind == "directory",
            path: self.path,
            name: self.name,
            kind: self.kind,
            size_bytes: self.size_bytes,
            permissions: self.permissions,
            modified_at_unix_ms: self.modified_at_unix_ms,
            editable: self.editable,
            content: None,
        }
    }
}

async fn send_upload_bytes(handle: &FileTunnelHandle, content: &[u8]) -> Result<(), ApiError> {
    for chunk in content.chunks(FILE_FRAME_BYTES) {
        handle
            .send_chunk(chunk.to_vec())
            .await
            .map_err(ApiError::from)?;
    }
    handle.finish_input().await.map_err(ApiError::from)
}

async fn relay_upload_body(
    handle: &FileTunnelHandle,
    body: Body,
    max_bytes: u64,
) -> Result<(), ApiError> {
    let mut stream = body.into_data_stream();
    let mut sent = 0u64;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk
            .map_err(|error| ApiError::from(DomainError::validation("body", error.to_string())))?;
        sent = sent.saturating_add(u64::try_from(chunk.len()).unwrap_or(u64::MAX));
        if sent > max_bytes {
            handle.cancel();
            return Err(ApiError::from(DomainError::validation(
                "file",
                "the upload exceeds the size limit",
            )));
        }
        for part in chunk.chunks(FILE_FRAME_BYTES) {
            handle
                .send_chunk(part.to_vec())
                .await
                .map_err(ApiError::from)?;
        }
    }
    handle.finish_input().await.map_err(ApiError::from)
}

async fn await_upload_entry(handle: FileTunnelHandle) -> Result<FileEntryView, ApiError> {
    await_upload_status(handle)
        .await?
        .ok_or_else(|| ApiError::from(DomainError::unavailable("the node returned no file entry")))
}

async fn await_upload_status(handle: FileTunnelHandle) -> Result<Option<FileEntryView>, ApiError> {
    let frame = loop {
        match handle.recv().await {
            Ok(Some(frame)) if frame.data().is_empty() && !frame.end() => {}
            Ok(Some(frame)) => break frame,
            Ok(None) => {
                let closed_by_limit = handle
                    .close_reason()
                    .is_some_and(|reason| reason.as_str() == "limit_exceeded");
                handle.cancel();
                return Err(ApiError::from(if closed_by_limit {
                    DomainError::validation("file", "the upload exceeds the size limit")
                } else {
                    DomainError::unavailable("the node closed the file upload")
                }));
            }
            Err(error) => {
                handle.cancel();
                return Err(ApiError::from(error));
            }
        }
    };
    let status: FileUploadStatus = serde_json::from_slice(frame.data()).map_err(|error| {
        handle.cancel();
        ApiError::from(DomainError::validation("file", error.to_string()))
    })?;
    if !status.ok {
        let _ = handle.close().await;
        let code = status.code.as_deref().unwrap_or("file_error");
        let message = status
            .message
            .unwrap_or_else(|| "the file upload failed".to_owned());
        return Err(ApiError::from(upload_status_error(code, message)));
    }
    let _ = handle.close().await;
    Ok(status.entry.map(UploadedEntry::into_view))
}

fn upload_status_error(code: &str, message: String) -> DomainError {
    match code {
        "too_large" => DomainError::validation("file", message),
        "file_not_found" => DomainError::not_found("file"),
        "invalid_path" => DomainError::validation("path", message),
        "conflict" => DomainError::conflict(message),
        "file_forbidden" => DomainError::Forbidden,
        "unsupported" => DomainError::unsupported(message),
        _ => DomainError::unavailable(message),
    }
}

fn streaming_download(handle: FileTunnelHandle) -> Response {
    let stream = futures::stream::unfold(Some(handle), |state| async move {
        let handle = state?;
        loop {
            match handle.recv().await {
                Ok(Some(frame)) => {
                    if frame.end() && frame.data().is_empty() {
                        let _ = handle.close().await;
                        return None;
                    }
                    if frame.data().is_empty() {
                        continue;
                    }
                    let bytes = Bytes::copy_from_slice(frame.data());
                    if frame.end() {
                        let _ = handle.close().await;
                        return Some((Ok(bytes), None));
                    }
                    return Some((Ok(bytes), Some(handle)));
                }
                Ok(None) => {
                    let _ = handle.close().await;
                    return None;
                }
                Err(error) => {
                    handle.cancel();
                    return Some((Err(std::io::Error::other(error.to_string())), None));
                }
            }
        }
    });
    let body = Body::from_stream(stream);
    match Response::builder()
        .status(StatusCode::OK)
        .header(axum::http::header::CONTENT_TYPE, "application/octet-stream")
        .body(body)
    {
        Ok(response) => response,
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

async fn record_file_activity(
    state: &AppState,
    actor: Option<(leaf_kernel::id::UserId, Option<leaf_kernel::id::ApiKeyId>)>,
    event: AuditEvent,
    server_id: ServerId,
    properties: serde_json::Value,
) -> Result<(), ApiError> {
    let context = match actor {
        Some((user, Some(token))) => AuditContext::from_actor(
            domain_audit::Actor::user_with_token(user, user.to_string(), None, token),
        ),
        Some((user, None)) => AuditContext::user(user),
        None => AuditContext::system("tools", None),
    };
    let draft = context
        .activity(event, state.clock.now())
        .with_server(server_id)
        .with_subject(AuditSubject::server(server_id, None))
        .with_properties(properties);
    state
        .audit
        .record_activity(&draft)
        .await
        .map(|_| ())
        .map_err(ApiError::from)
}

fn validate_file_permissions(permissions: &str) -> Result<(), ApiError> {
    if permissions.len() >= 3
        && permissions.len() <= 4
        && permissions
            .chars()
            .all(|character| ('0'..='7').contains(&character))
    {
        Ok(())
    } else {
        Err(ApiError::from(DomainError::validation(
            "permissions",
            "must be three or four octal digits",
        )))
    }
}

async fn file_access(
    state: &AppState,
    actor: &Actor,
    id: &str,
) -> Result<(Server, domain_access::ServerAccess), ApiError> {
    let server = load_server(state, actor, id).await?;
    let access = server_access(state, actor, &server).await?;
    Ok((server, access))
}

fn require_file_permission(
    access: &domain_access::ServerAccess,
    permission: ServerPermission,
) -> Result<(), ApiError> {
    access.require(permission).map_err(ApiError::from)
}

fn require_any_file_permission(
    access: &domain_access::ServerAccess,
    permissions: &[ServerPermission],
) -> Result<(), ApiError> {
    if permissions
        .iter()
        .any(|permission| access.allows(*permission))
    {
        Ok(())
    } else {
        Err(ApiError::from(DomainError::Forbidden))
    }
}

// --- SFTP -------------------------------------------------------------------

/// Generated SFTP credentials as the API renders them; the password is
/// decrypted for the owning user's settings view.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SftpCredentialView {
    /// The server.
    pub server_id: String,
    /// The SFTP username.
    pub username: String,
    /// The credential fingerprint.
    pub fingerprint: String,
    /// The generated password, shown once.
    pub password: String,
}

/// What a caller posts to verify SFTP credentials.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SftpLogin {
    /// The server.
    pub server_id: String,
    /// The SFTP username.
    pub username: String,
    /// The password.
    pub password: String,
}

/// `GET /servers/{id}/sftp/credentials`: the caller's stored SFTP credentials.
///
/// # Errors
///
/// Returns `403` without permission and `404` for an invisible server.
#[utoipa::path(get, path = "/api/v1/servers/{id}/sftp/credentials", operation_id = "getSftpCredentials", params(("id" = String, description = "The server id")), responses((status = 200, body = Option<SftpCredentialView>), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn get_sftp_credentials(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Option<SftpCredentialView>>, ApiError> {
    let server = load_server(&state, &actor, &id).await?;
    let access = server_access(&state, &actor, &server).await?;
    access
        .require(ServerPermission::FileSftp)
        .map_err(ApiError::from)?;
    let credentials = state
        .tools
        .sftp_credentials(actor.user_id, server.id())
        .await
        .map_err(ApiError::from)?;
    Ok(Json(credentials.map(|(credential, password)| {
        SftpCredentialView {
            server_id: credential.server_id().to_string(),
            username: credential.username().to_owned(),
            fingerprint: credential.fingerprint().to_owned(),
            password,
        }
    })))
}

/// `POST /servers/{id}/sftp/credentials`.
///
/// # Errors
///
/// Returns `403` without permission and `404` for an invisible server.
#[utoipa::path(post, path = "/api/v1/servers/{id}/sftp/credentials", operation_id = "generateSftpCredentials", params(("id" = String, description = "The server id")), responses((status = 201, body = SftpCredentialView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn generate_sftp_credentials(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<(StatusCode, Json<SftpCredentialView>), ApiError> {
    let server = load_server(&state, &actor, &id).await?;
    let access = server_access(&state, &actor, &server).await?;
    access
        .require(ServerPermission::FileSftp)
        .map_err(ApiError::from)?;
    let (credential, password) = state
        .tools
        .generate_sftp_credentials(actor.user_id, server.id())
        .await
        .map_err(ApiError::from)?;
    Ok((
        StatusCode::CREATED,
        Json(SftpCredentialView {
            server_id: credential.server_id().to_string(),
            username: credential.username().to_owned(),
            fingerprint: credential.fingerprint().to_owned(),
            password,
        }),
    ))
}

/// `POST /sftp/authenticate`: verify SFTP credentials against the panel.
///
/// # Errors
///
/// Returns `403` when the credentials do not match.
#[utoipa::path(post, path = "/api/v1/sftp/authenticate", operation_id = "authenticateSftp", request_body = SftpLogin, responses((status = 204, description = "authenticated"), (status = 403, description = "refused")))]
pub async fn authenticate_sftp(
    State(state): State<AppState>,
    Json(request): Json<SftpLogin>,
) -> Result<StatusCode, ApiError> {
    let server: ServerId = request
        .server_id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed server id"))?;
    let credential = state
        .tools
        .authenticate_sftp(server, &request.username, &request.password)
        .await
        .map_err(ApiError::from)?;
    if let Some(permissions) = state
        .subusers
        .subuser_permissions(server, credential.user_id())
        .await
        .map_err(ApiError::from)?
        && !permissions.contains(ServerPermission::FileSftp)
    {
        return Err(ApiError::from(DomainError::Forbidden));
    }
    Ok(StatusCode::NO_CONTENT)
}

// --- Installers -------------------------------------------------------------

/// One installer as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct InstallerView {
    /// The installer slug.
    pub id: String,
    /// The display name.
    pub name: String,
    /// `panel` or `app`.
    pub kind: String,
    /// Supported operating systems.
    pub supported_os: Vec<String>,
    /// Access details reported after installation.
    pub access_url: String,
}

/// What an owner posts to install an application.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct InstallApplication {
    /// The installer slug.
    pub installer: String,
    /// The server's operating system.
    pub os: String,
}

/// An installed application as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct InstalledApplicationView {
    /// The installer slug.
    pub installer: String,
    /// The server.
    pub server_id: String,
    /// The access details.
    pub details: std::collections::BTreeMap<String, String>,
}
/// The filters, sort, and page of installer lists.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct InstallerListQuery {
    /// Only installers whose name contains this text, ignoring case.
    pub name: Option<String>,
    /// Only installers of this kind: `panel` or `app`.
    pub kind: Option<String>,
    /// Sort key: `name`, `kind`, or `id`; defaults to `name`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the installer name or kind.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The filters, sort, and page of installed application lists.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ApplicationListQuery {
    /// Only applications whose installer contains this text, ignoring case.
    pub installer: Option<String>,
    /// Sort key: `installer` or `server_id`; defaults to `installer`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the installer or server id.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The install task started by `POST /servers/{id}/installers`.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct InstallTaskView {
    /// The task id to follow through the operations API.
    pub task_id: String,
    /// The installer slug.
    pub installer: String,
    /// The server.
    pub server_id: String,
}

/// `GET /installers`.
///
/// # Errors
///
/// Never fails.
#[utoipa::path(get, path = "/api/v1/installers", operation_id = "listInstallers", params(InstallerListQuery), responses((status = 200, body = http_core::PageOf<InstallerView>), (status = 401, description = "no session")))]
pub async fn list_installers(
    _user: CurrentUser,
    State(state): State<AppState>,
    Query(query): Query<InstallerListQuery>,
) -> Result<Json<Page<InstallerView>>, ApiError> {
    let name = text_filter(query.name.as_deref());
    let kind = text_filter(query.kind.as_deref());
    let sort = resolve_sort(query.sort.as_deref(), "name", &["name", "kind", "id"])?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let mut views: Vec<InstallerView> = state
        .tools
        .installers()
        .iter()
        .map(installer_view)
        .filter(|view| text_matches(&view.name, name.as_deref()))
        .filter(|view| text_matches(&view.kind, kind.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "kind" => view.kind.clone(),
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
        format!("{} {}", view.name, view.kind)
    })))
}

/// `POST /servers/{id}/installers`.
///
/// # Errors
///
/// Returns `403` without permission, `404` for an unknown installer, and `422`
/// for an unsupported OS.
#[utoipa::path(post, path = "/api/v1/servers/{id}/installers", operation_id = "installApplication", request_body = InstallApplication, params(("id" = String, description = "The server id")), responses((status = 202, body = InstallTaskView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation")))]
pub async fn install_application(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<InstallApplication>,
) -> Result<(StatusCode, Json<InstallTaskView>), ApiError> {
    let server = load_server(&state, &actor, &id).await?;
    let access = server_access(&state, &actor, &server).await?;
    access
        .require(ServerPermission::SettingsReinstall)
        .map_err(ApiError::from)?;
    let (application, task_id) = state
        .tools
        .install_application(server.id(), &request.installer, &request.os)
        .await
        .map_err(ApiError::from)?;
    Ok((
        StatusCode::ACCEPTED,
        Json(InstallTaskView {
            task_id: task_id.to_string(),
            installer: application.installer,
            server_id: application.server_id.to_string(),
        }),
    ))
}

/// `GET /servers/{id}/applications`.
///
/// # Errors
///
/// Returns `404` for an invisible server.
#[utoipa::path(get, path = "/api/v1/servers/{id}/applications", operation_id = "listInstalledApplications", params(("id" = String, description = "The server id"), ApplicationListQuery), responses((status = 200, body = http_core::PageOf<InstalledApplicationView>), (status = 401, description = "no session"), (status = 404, description = "not found")))]
pub async fn list_applications(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<ApplicationListQuery>,
) -> Result<Json<Page<InstalledApplicationView>>, ApiError> {
    let server = load_server(&state, &actor, &id).await?;
    let installer = text_filter(query.installer.as_deref());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "installer",
        &["installer", "server_id"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let applications = state
        .tools
        .installed_applications(server.id())
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<InstalledApplicationView> = applications
        .iter()
        .map(installed_application_view)
        .filter(|view| text_matches(&view.installer, installer.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "server_id" => view.server_id.clone(),
        _ => view.installer.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!("{} {}", view.installer, view.server_id)
    })))
}

fn installer_view(installer: &Installer) -> InstallerView {
    InstallerView {
        id: installer.id.clone(),
        name: installer.name.clone(),
        kind: installer.kind.clone(),
        supported_os: installer.supported_os.clone(),
        access_url: installer.access_url.clone(),
    }
}

fn installed_application_view(application: &InstalledApplication) -> InstalledApplicationView {
    InstalledApplicationView {
        installer: application.installer.clone(),
        server_id: application.server_id.to_string(),
        details: application.details.clone(),
    }
}

async fn load_server(state: &AppState, _actor: &Actor, id: &str) -> Result<Server, ApiError> {
    let server_id: ServerId = id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed server id"))?;
    state
        .servers
        .servers()
        .find_by_id(server_id)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::from(DomainError::not_found("server")))
}

async fn server_access(
    state: &AppState,
    actor: &Actor,
    server: &Server,
) -> Result<domain_access::ServerAccess, ApiError> {
    let allowed_nodes = state
        .access
        .allowed_node_ids(actor.user_id)
        .await
        .map_err(ApiError::from)?;
    let memberships = state
        .organizations
        .memberships_of_user(actor.user_id)
        .await
        .map_err(ApiError::from)?;
    let organizations: BTreeSet<_> = memberships
        .into_iter()
        .map(|membership| membership.organization_id())
        .collect();
    let subuser_actor =
        app_access::Actor::new(actor.user_id, actor.permissions.clone(), allowed_nodes)
            .with_organizations(organizations)
            .with_read_only(state.settings.demo_mode())
            .with_access_token(actor.token_id);
    state
        .subusers
        .access_for(&subuser_actor, server)
        .await
        .map_err(ApiError::from)
}

/// Build the tools router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/virtai/settings",
            route_get(get_virtai_settings).put(save_virtai_settings),
        )
        .route(
            "/api/v1/virtai/override",
            route_get(get_virtai_override).put(save_virtai_override),
        )
        .route("/api/v1/virtai/effective", route_get(get_effective_virtai))
        .route(
            "/api/v1/servers/{id}/containers",
            route_get(list_containers).post(run_container),
        )
        .route(
            "/api/v1/servers/{id}/containers/images",
            route_get(list_container_images),
        )
        .route("/api/v1/servers/{id}/compose", route_post(deploy_compose))
        .route(
            "/api/v1/servers/{id}/containers/{container}/start",
            route_post(start_container),
        )
        .route(
            "/api/v1/servers/{id}/containers/{container}/stop",
            route_post(stop_container),
        )
        .route(
            "/api/v1/servers/{id}/containers/{container}/restart-policy",
            route_put(set_restart_policy),
        )
        .route(
            "/api/v1/servers/{id}/containers/{container}",
            delete(remove_container),
        )
        .route("/api/v1/servers/{id}/terminal", route_post(open_terminal))
        .route(
            "/api/v1/servers/{id}/terminal/ws",
            route_get(terminal_socket),
        )
        .route(
            "/api/v1/servers/{id}/files",
            route_get(list_files).post(upload_file).delete(delete_file),
        )
        .route("/api/v1/servers/{id}/files/search", route_get(search_files))
        .route(
            "/api/v1/servers/{id}/files/directory",
            route_post(create_directory),
        )
        .route("/api/v1/servers/{id}/files/rename", route_post(rename_file))
        .route("/api/v1/servers/{id}/files/copy", route_post(copy_file))
        .route(
            "/api/v1/servers/{id}/files/download",
            route_get(download_file),
        )
        .route(
            "/api/v1/servers/{id}/files/compress",
            route_post(compress_files),
        )
        .route(
            "/api/v1/servers/{id}/files/decompress",
            route_post(decompress_file),
        )
        .route("/api/v1/servers/{id}/files/pull", route_post(pull_file))
        .route(
            "/api/v1/servers/{id}/files/signed-url",
            route_post(create_signed_url),
        )
        .route(
            "/api/v1/signed/files/{token}",
            route_get(download_signed_file).put(upload_signed_file),
        )
        .route(
            "/api/v1/servers/{id}/files/permissions",
            route_put(chmod_file),
        )
        .route(
            "/api/v1/servers/{id}/sftp/credentials",
            route_get(get_sftp_credentials).post(generate_sftp_credentials),
        )
        .route("/api/v1/sftp/authenticate", route_post(authenticate_sftp))
        .route("/api/v1/installers", route_get(list_installers))
        .route(
            "/api/v1/servers/{id}/installers",
            route_post(install_application),
        )
        .route(
            "/api/v1/servers/{id}/applications",
            route_get(list_applications),
        )
}
