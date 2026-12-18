//! Server, install, transfer, status, reset, and activity remote routes.

use std::collections::BTreeMap;
use std::net::IpAddr;

use app_operations::NodeActivityEvent;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use domain_servers::{Server, ServerStatus};
use http_core::{ApiError, AppState};
use leaf_kernel::id::{ServerId, UserId};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::authenticate;

/// One page of the boot list.
#[derive(Debug, Deserialize)]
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

#[derive(Debug, Deserialize)]
pub(crate) struct InstallReport {
    #[serde(default)]
    successful: bool,
    #[serde(default)]
    reinstall: bool,
}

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

#[derive(Debug, Deserialize, Default)]
pub(crate) struct SuccessFlag {
    #[serde(default)]
    successful: bool,
}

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
                .delete_instance(transfer.source_node(), provider_id)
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

#[derive(Debug, Deserialize)]
pub(crate) struct StateChange {
    data: StateChangeBody,
}

#[derive(Debug, Deserialize)]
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
        "deleting" => ServerStatus::Deleting,
        _ => ServerStatus::Error,
    }
}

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

#[derive(Debug, Deserialize)]
pub(crate) struct ActivityEnvelope {
    #[serde(default)]
    data: Vec<RemoteActivityItem>,
}

#[derive(Debug, Deserialize)]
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
    let mut events = Vec::new();
    for item in envelope.data {
        let Some(server_text) = item.server.or(item.server_id) else {
            continue;
        };
        let Ok(server_id) = server_text.parse::<ServerId>() else {
            continue;
        };
        let properties = if item.properties.is_null() {
            item.metadata
        } else {
            item.properties
        };
        events.push(NodeActivityEvent {
            event: item.event,
            server_id,
            timestamp: item.timestamp,
            actor: item
                .actor
                .or(item.actor_id)
                .and_then(|id| id.parse::<UserId>().ok()),
            ip: item.ip.and_then(|ip| ip.parse::<IpAddr>().ok()),
            description: item.description,
            properties: if properties.is_null() {
                json!({})
            } else {
                properties
            },
        });
    }
    let dispatch = events.clone();
    state
        .activity
        .ingest_node_events(node, &servers, events)
        .await
        .map_err(ApiError::from)?;
    for event in dispatch {
        if !event.event.starts_with("server:")
            || !servers
                .iter()
                .any(|server| server.id() == event.server_id && server.node_id() == node)
        {
            continue;
        }
        let _ = state
            .webhooks
            .dispatch(
                &event.event,
                Some(event.server_id),
                event.properties.clone(),
            )
            .await;
        let _ = state
            .webhooks
            .dispatch(
                "activity.logged",
                Some(event.server_id),
                json!({ "event": event.event, "properties": event.properties }),
            )
            .await;
    }
    Ok(StatusCode::NO_CONTENT)
}
