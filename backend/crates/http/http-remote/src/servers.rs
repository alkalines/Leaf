//! Server, install, transfer, status, reset, and activity remote routes.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use domain_servers::{Server, ServerStatus};
use http_core::{ApiError, AppState};
use leaf_kernel::id::{ServerId, UserId};
use serde::Deserialize;
use serde_json::{Value, json};
use utoipa::{IntoParams, ToSchema};

use crate::auth::authenticate;

/// One page of the boot list.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct PageParams {
    #[serde(default)]
    page: usize,
    #[serde(default = "default_per_page")]
    per_page: usize,
}

fn default_per_page() -> usize {
    50
}

async fn load_authorized_server(
    state: &AppState,
    node: leaf_kernel::id::NodeId,
    uuid: &str,
) -> Result<Server, ApiError> {
    let id = uuid
        .parse::<ServerId>()
        .map_err(|_| ApiError::from(leaf_kernel::error::DomainError::not_found("server")))?;
    let server = state
        .servers
        .servers()
        .find_by_id(id)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::from(leaf_kernel::error::DomainError::not_found("server")))?;
    if server.node_id() == node {
        return Ok(server);
    }
    if let Some(transfer) = state
        .transfer_repo
        .active_for_server(id)
        .await
        .map_err(ApiError::from)?
        && (transfer.source_node() == node || transfer.target_node() == node)
    {
        return Ok(server);
    }
    Err(ApiError::forbidden())
}

async fn server_documents(state: &AppState, server: &Server) -> Result<(Value, Value), ApiError> {
    let configuration = state
        .configuration
        .server_configuration(server)
        .await
        .map_err(ApiError::from)?;
    let primary = configuration
        .allocations
        .iter()
        .find(|allocation| allocation.primary)
        .or_else(|| configuration.allocations.first());
    let mut mappings: BTreeMap<String, Vec<u16>> = BTreeMap::new();
    for allocation in &configuration.allocations {
        mappings
            .entry(allocation.ip.clone())
            .or_default()
            .push(allocation.port);
    }
    let default_allocation = primary.map_or(
        Value::Null,
        |allocation| json!({ "ip": allocation.ip, "port": allocation.port }),
    );
    let build = json!({
        "memory_limit": server.spec().memory_mb(),
        "swap": 0,
        "io_weight": 500,
        "cpu_limit": server.spec().cores() * 100,
        "disk_space": server.spec().disk_gb() * 1024,
        "threads": "",
        "oom_killer": false,
    });
    let settings = json!({
        "uuid": server.id().to_string(),
        "meta": { "name": server.name() },
        "suspended": server.is_suspended(),
        "environment": configuration.environment,
        "allocations": { "default": default_allocation, "mappings": mappings },
        "build": build,
        "mounts": configuration.mounts,
        "egg": {
            "id": server.egg_id().map_or_else(|| "0".to_owned(), |id| id.to_string()),
            "file_denylist": [],
        },
        "container": { "image": configuration.image },
        "labels": server.docker_labels(),
        "skip_egg_scripts": server.skip_install_scripts(),
        "invocation": configuration.startup,
    });
    let process_configuration = serde_json::to_value(&configuration.process_configuration)
        .map_err(|error| {
            ApiError::from(leaf_kernel::error::DomainError::validation(
                "process_configuration",
                error.to_string(),
            ))
        })?;
    Ok((settings, process_configuration))
}

/// `GET /api/remote/servers`: the node's boot list.
///
/// # Errors
///
/// Returns `403` without a valid node credential.
#[utoipa::path(get, path = "/api/remote/servers", operation_id = "remoteListServers", params(PageParams), responses((status = 200, body = serde_json::Value), (status = 403, description = "refused")))]
pub(crate) async fn list_servers(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<PageParams>,
) -> Result<Json<Value>, ApiError> {
    let node = authenticate(&state, &headers).await?;
    let mut servers = state
        .servers
        .servers()
        .list_by_node(node)
        .await
        .map_err(ApiError::from)?;
    servers.sort_by_key(Server::id);
    let total = servers.len();
    let per_page = query.per_page.max(1);
    let start = query.page.saturating_mul(per_page);
    let mut data = Vec::new();
    for server in servers.iter().skip(start).take(per_page) {
        let (settings, process_configuration) = server_documents(&state, server).await?;
        data.push(json!({
            "uuid": server.id().to_string(),
            "settings": settings,
            "process_configuration": process_configuration,
        }));
    }
    let last_page = if total == 0 {
        1
    } else {
        total.div_ceil(per_page)
    };
    Ok(Json(json!({
        "data": data,
        "meta": {
            "current_page": query.page,
            "from": if data.is_empty() { 0 } else { start + 1 },
            "last_page": last_page,
            "per_page": per_page,
            "to": start + data.len(),
            "total": total,
        },
    })))
}

/// `GET /api/remote/servers/{uuid}`: one server's settings and process
/// configuration.
///
/// # Errors
///
/// Returns `403` for a server on another node and `404` when absent.
#[utoipa::path(get, path = "/api/remote/servers/{uuid}", operation_id = "remoteGetServer", params(("uuid" = String, description = "The server id")), responses((status = 200, body = serde_json::Value), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub(crate) async fn get_server(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(uuid): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let node = authenticate(&state, &headers).await?;
    let server = load_authorized_server(&state, node, &uuid).await?;
    let (settings, process_configuration) = server_documents(&state, &server).await?;
    Ok(Json(json!({
        "settings": settings,
        "process_configuration": process_configuration,
    })))
}

/// `GET /api/remote/servers/{uuid}/install`: the server's install script.
///
/// # Errors
///
/// Returns `403` for a server on another node and `404` when absent.
#[utoipa::path(get, path = "/api/remote/servers/{uuid}/install", operation_id = "remoteGetInstall", params(("uuid" = String, description = "The server id")), responses((status = 200, body = serde_json::Value), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub(crate) async fn get_install(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(uuid): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let node = authenticate(&state, &headers).await?;
    let server = load_authorized_server(&state, node, &uuid).await?;
    let script = match server.egg_id() {
        Some(id) => match state.eggs.get_egg(id).await {
            Ok(egg) => egg.install_script().map(|script| {
                json!({
                    "container_image": script.container,
                    "entrypoint": script.entrypoint,
                    "script": script.script,
                })
            }),
            Err(_) => None,
        },
        None => None,
    };
    Ok(Json(script.unwrap_or_else(|| {
        json!({
            "container_image": "alpine:3.22",
            "entrypoint": "ash",
            "script": "echo installed\n",
        })
    })))
}

#[derive(Debug, Deserialize, ToSchema)]
pub(crate) struct InstallReport {
    #[serde(default)]
    successful: bool,
    #[serde(default)]
    reinstall: bool,
}

/// `POST /api/remote/servers/{uuid}/install`: report an install outcome.
///
/// # Errors
///
/// Returns `403` for a server on another node and `404` when absent.
#[utoipa::path(post, path = "/api/remote/servers/{uuid}/install", operation_id = "remotePostInstall", request_body = InstallReport, params(("uuid" = String, description = "The server id")), responses((status = 204, description = "recorded"), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub(crate) async fn post_install(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(uuid): Path<String>,
    Json(report): Json<InstallReport>,
) -> Result<StatusCode, ApiError> {
    let node = authenticate(&state, &headers).await?;
    let server = load_authorized_server(&state, node, &uuid).await?;
    state
        .servers
        .remote_report_install(server.id(), report.successful, report.reinstall)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize, Default, ToSchema)]
pub(crate) struct SuccessFlag {
    #[serde(default)]
    successful: bool,
}

/// `POST /api/remote/servers/{uuid}/archive`: report an archive outcome.
///
/// # Errors
///
/// Returns `403` for a server on another node and `404` when absent.
#[utoipa::path(post, path = "/api/remote/servers/{uuid}/archive", operation_id = "remotePostArchive", request_body = SuccessFlag, params(("uuid" = String, description = "The server id")), responses((status = 204, description = "recorded"), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub(crate) async fn post_archive(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(uuid): Path<String>,
    Json(flag): Json<SuccessFlag>,
) -> Result<StatusCode, ApiError> {
    let node = authenticate(&state, &headers).await?;
    let server = load_authorized_server(&state, node, &uuid).await?;
    state
        .servers
        .remote_report_archive(server.id(), flag.successful)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/remote/servers/{uuid}/transfer/{state}`: report a transfer
/// outcome.
///
/// # Errors
///
/// Returns `400` for an unknown state, `403` for the wrong node, and `409`
/// without an active transfer.
#[utoipa::path(post, path = "/api/remote/servers/{uuid}/transfer/{state}", operation_id = "remotePostTransfer", params(("uuid" = String, description = "The server id"), ("state" = String, description = "success or failure")), responses((status = 204, description = "recorded"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 409, description = "conflict")))]
pub(crate) async fn post_transfer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((uuid, report)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    let node = authenticate(&state, &headers).await?;
    let success = match report.as_str() {
        "success" => true,
        "failure" => false,
        other => {
            return Err(ApiError::bad_request(format!(
                "unknown transfer state `{other}`"
            )));
        }
    };
    let id = uuid
        .parse::<ServerId>()
        .map_err(|_| ApiError::from(leaf_kernel::error::DomainError::not_found("server")))?;
    let server = state
        .servers
        .servers()
        .find_by_id(id)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::from(leaf_kernel::error::DomainError::not_found("server")))?;
    let transfer = state
        .transfer_repo
        .active_for_server(id)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| {
            ApiError::from(leaf_kernel::error::DomainError::conflict(
                "no active transfer",
            ))
        })?;
    if success {
        if node != transfer.target_node() {
            return Err(ApiError::forbidden());
        }
        state
            .transfers
            .report(id, true, None)
            .await
            .map_err(ApiError::from)?;
        state
            .backups
            .settle_transfer_backups(
                id,
                transfer.source_node(),
                transfer.target_node(),
                transfer.backups(),
            )
            .await
            .map_err(ApiError::from)?;
        if let Some(provider_id) = server.provider_id() {
            let _ = state
                .servers
                .gateway()
                .delete_instance(transfer.source_node(), provider_id, server.kind().as_str())
                .await;
        }
    } else {
        if node != transfer.source_node() && node != transfer.target_node() {
            return Err(ApiError::forbidden());
        }
        state
            .transfers
            .report(id, false, Some("transfer failed".to_owned()))
            .await
            .map_err(ApiError::from)?;
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize, ToSchema)]
pub(crate) struct StateChange {
    data: StateChangeBody,
}

#[derive(Debug, Deserialize, ToSchema)]
pub(crate) struct StateChangeBody {
    #[serde(default, rename = "previous_state")]
    _previous_state: String,
    new_state: String,
}

fn status_from_wings(name: &str) -> ServerStatus {
    match name {
        "running" => ServerStatus::Running,
        "starting" | "provisioning" => ServerStatus::Provisioning,
        "installing" => ServerStatus::Installing,
        "restoring_backup" => ServerStatus::RestoringBackup,
        "install_failed" => ServerStatus::InstallFailed,
        "reinstall_failed" => ServerStatus::ReinstallFailed,
        "stopping" | "offline" | "stopped" => ServerStatus::Stopped,
        "suspended" => ServerStatus::Suspended,
        "deleting" => ServerStatus::Deleting,
        _ => ServerStatus::Error,
    }
}

/// `POST /api/remote/servers/{uuid}/container/status`: report a container
/// state change.
///
/// # Errors
///
/// Returns `403` for a server on another node and `404` when absent.
#[utoipa::path(post, path = "/api/remote/servers/{uuid}/container/status", operation_id = "remotePostStatus", request_body = StateChange, params(("uuid" = String, description = "The server id")), responses((status = 204, description = "recorded"), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub(crate) async fn post_status(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(uuid): Path<String>,
    Json(change): Json<StateChange>,
) -> Result<StatusCode, ApiError> {
    let node = authenticate(&state, &headers).await?;
    let server = load_authorized_server(&state, node, &uuid).await?;
    state
        .servers
        .remote_report_status(server.id(), status_from_wings(&change.data.new_state))
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/remote/servers/reset`: report a node restart.
///
/// # Errors
///
/// Returns `403` without a valid node credential.
#[utoipa::path(post, path = "/api/remote/servers/reset", operation_id = "remoteResetNode", responses((status = 204, description = "recorded"), (status = 403, description = "refused")))]
pub(crate) async fn reset(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    let node = authenticate(&state, &headers).await?;
    state
        .servers
        .remote_reset_node(node)
        .await
        .map_err(ApiError::from)?;
    state
        .transfers
        .fail_for_node(node, "the node restarted")
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize, ToSchema)]
pub(crate) struct ActivityEnvelope {
    #[serde(default)]
    data: Vec<RemoteActivityItem>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub(crate) struct RemoteActivityItem {
    event: String,
    #[serde(default)]
    server: Option<String>,
    #[serde(default)]
    server_id: Option<String>,
    #[serde(default)]
    timestamp: Option<String>,
    #[serde(default)]
    actor: Option<String>,
    #[serde(default)]
    actor_id: Option<String>,
    #[serde(default)]
    ip: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    properties: Value,
    #[serde(default)]
    metadata: Value,
}

/// `POST /api/remote/activity`: ingest a batch of daemon activity events.
///
/// # Errors
///
/// Returns `403` without a valid node credential.
#[utoipa::path(post, path = "/api/remote/activity", operation_id = "remotePostActivity", request_body = ActivityEnvelope, responses((status = 204, description = "recorded"), (status = 403, description = "refused")))]
pub(crate) async fn post_activity(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(envelope): Json<ActivityEnvelope>,
) -> Result<StatusCode, ApiError> {
    let node = authenticate(&state, &headers).await?;
    let servers = state
        .servers
        .servers()
        .list_by_node(node)
        .await
        .map_err(ApiError::from)?;
    for item in envelope.data {
        let Some(server_text) = item.server.or(item.server_id) else {
            continue;
        };
        let Ok(server_id) = server_text.parse::<ServerId>() else {
            continue;
        };
        if !servers.iter().any(|server| server.id() == server_id) {
            continue;
        }
        let Ok(event) = item.event.parse::<domain_audit::AuditEvent>() else {
            continue;
        };
        let occurred_at = item
            .timestamp
            .as_deref()
            .and_then(|text| text.parse::<jiff::Timestamp>().ok())
            .unwrap_or_else(|| state.clock.now());
        let actor = item
            .actor
            .or(item.actor_id)
            .and_then(|id| id.parse::<UserId>().ok())
            .map(|id| {
                domain_audit::Actor::user(
                    id,
                    id.to_string(),
                    None,
                    domain_audit::AuthMethod::Session,
                )
            });
        let properties = if item.properties.is_null() {
            item.metadata
        } else {
            item.properties
        };
        let draft = domain_audit::ActivityDraft::new(event, actor, occurred_at)
            .with_server(server_id)
            .with_node(node)
            .with_source(domain_audit::AuditSource::Agent)
            .with_ip(item.ip)
            .with_description(item.description)
            .with_subject(domain_audit::AuditSubject::server(server_id, None))
            .with_properties(if properties.is_null() {
                json!({})
            } else {
                properties
            });
        state
            .audit
            .record_activity(&draft)
            .await
            .map_err(ApiError::from)?;
    }
    Ok(StatusCode::NO_CONTENT)
}
