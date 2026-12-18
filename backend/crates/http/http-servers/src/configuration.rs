//! `/servers/{id}/node-configuration`: the provider-facing configuration sent
//! to a server's node.

use std::collections::BTreeMap;

use app_servers::{
    ConfigurationAllocation, ProcessConfiguration, ProcessStartup, ResolvedConfigFile,
    ResolvedReplacement, ServerConfiguration, StopConfiguration,
};
use axum::extract::{Path, State};
use axum::routing::get as route_get;
use axum::{Json, Router};
use domain_eggs::LogConfiguration;
use domain_mounts::AppliedMount;
use http_core::{ApiError, AppState};
use serde::Serialize;
use utoipa::ToSchema;

use crate::parse_server;

/// The provider-facing configuration document as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NodeConfigurationView {
    /// Environment variables, including the panel's `SERVER_*` values.
    pub environment: BTreeMap<String, String>,
    /// The startup command with placeholders resolved.
    pub startup: String,
    /// The selected Docker image.
    pub image: String,
    /// The allocations bound to the server.
    pub allocations: Vec<ConfigurationAllocationView>,
    /// The mounts that apply to the server.
    pub mounts: Vec<AppliedMountView>,
    /// The egg's process configuration.
    pub process_configuration: ProcessConfigurationView,
}

/// One allocation as the node configuration renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ConfigurationAllocationView {
    /// The allocation id.
    pub id: String,
    /// The bound IP address.
    pub ip: String,
    /// The bound port.
    pub port: u16,
    /// Whether this is the server's primary allocation.
    pub primary: bool,
}

/// One mount as the node configuration renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AppliedMountView {
    /// The path on the node.
    pub source: String,
    /// The path inside the server.
    pub target: String,
    /// Whether the server mounts it read-only.
    pub read_only: bool,
}

/// The egg's process configuration as the node reads it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ProcessConfigurationView {
    /// Startup detection lines and ANSI handling.
    pub startup: ProcessStartupView,
    /// The stop command or kill signal.
    pub stop: StopConfigurationView,
    /// The resolved configuration files.
    pub configs: Vec<ResolvedConfigFileView>,
    /// Where the server writes its logs.
    pub log_configuration: LogConfigurationView,
}

/// Startup detection as the node reads it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ProcessStartupView {
    /// Lines that mark the server as started.
    pub done: Vec<String>,
    /// Interactive prompts, which the panel does not declare.
    pub user_interaction: Vec<String>,
    /// Whether ANSI escape sequences are stripped before matching.
    pub strip_ansi: bool,
}

/// The stop command or signal as the node reads it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct StopConfigurationView {
    /// `command` or `signal`.
    #[serde(rename = "type")]
    pub kind: String,
    /// The command text or signal name.
    pub value: String,
}

/// One configuration file as the node reads it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ResolvedConfigFileView {
    /// The file path relative to the server directory.
    pub file: String,
    /// The parser that reads the file.
    pub parser: String,
    /// The replacements to apply.
    pub replace: Vec<ResolvedReplacementView>,
    /// Whether the node creates the file when missing.
    pub create_file: bool,
}

/// One replacement as the node reads it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ResolvedReplacementView {
    /// The key to find.
    #[serde(rename = "match")]
    pub match_key: String,
    /// The current file value that triggers the replacement, when conditional.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub if_value: Option<String>,
    /// The replacement text with placeholders resolved.
    pub replace_with: String,
}

/// Where the server writes its logs.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct LogConfigurationView {
    /// The log file path relative to the server directory.
    pub location: Option<String>,
    /// The directory holding rotated logs.
    pub directory: Option<String>,
}

fn view(configuration: &ServerConfiguration) -> NodeConfigurationView {
    NodeConfigurationView {
        environment: configuration.environment.clone(),
        startup: configuration.startup.clone(),
        image: configuration.image.clone(),
        allocations: configuration
            .allocations
            .iter()
            .map(allocation_view)
            .collect(),
        mounts: configuration.mounts.iter().map(mount_view).collect(),
        process_configuration: process_view(&configuration.process_configuration),
    }
}

fn allocation_view(allocation: &ConfigurationAllocation) -> ConfigurationAllocationView {
    ConfigurationAllocationView {
        id: allocation.id.clone(),
        ip: allocation.ip.clone(),
        port: allocation.port,
        primary: allocation.primary,
    }
}

fn mount_view(mount: &AppliedMount) -> AppliedMountView {
    AppliedMountView {
        source: mount.source.clone(),
        target: mount.target.clone(),
        read_only: mount.read_only,
    }
}

fn process_view(process: &ProcessConfiguration) -> ProcessConfigurationView {
    ProcessConfigurationView {
        startup: startup_view(&process.startup),
        stop: stop_view(&process.stop),
        configs: process.configs.iter().map(config_file_view).collect(),
        log_configuration: log_view(&process.log_configuration),
    }
}

fn startup_view(startup: &ProcessStartup) -> ProcessStartupView {
    ProcessStartupView {
        done: startup.done.clone(),
        user_interaction: startup.user_interaction.clone(),
        strip_ansi: startup.strip_ansi,
    }
}

fn stop_view(stop: &StopConfiguration) -> StopConfigurationView {
    StopConfigurationView {
        kind: match stop.kind {
            app_servers::StopKind::Command => "command".to_owned(),
            app_servers::StopKind::Signal => "signal".to_owned(),
        },
        value: stop.value.clone(),
    }
}

fn config_file_view(config: &ResolvedConfigFile) -> ResolvedConfigFileView {
    ResolvedConfigFileView {
        file: config.file.clone(),
        parser: config.parser.clone(),
        replace: config.replace.iter().map(replacement_view).collect(),
        create_file: config.create_file,
    }
}

fn replacement_view(replacement: &ResolvedReplacement) -> ResolvedReplacementView {
    ResolvedReplacementView {
        match_key: replacement.match_key.clone(),
        if_value: replacement.if_value.clone(),
        replace_with: replacement.replace_with.clone(),
    }
}

fn log_view(log: &LogConfiguration) -> LogConfigurationView {
    LogConfigurationView {
        location: log.location.clone(),
        directory: log.directory.clone(),
    }
}

/// `GET /servers/{id}/node-configuration`: the provider-facing configuration
/// document for the server.
///
/// # Errors
///
/// Returns `403` without the administrator's server view permission, `404` for
/// an invisible server, and propagates storage failures.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}/node-configuration",
    operation_id = "getServerNodeConfiguration",
    params(("id" = String, description = "The server id")),
    responses(
        (status = 200, body = NodeConfigurationView),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 404, description = "not found")
    )
)]
pub async fn get_node_configuration(
    request_actor: http_core::Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<NodeConfigurationView>, ApiError> {
    request_actor.require(domain_access::Permission::ServerView)?;
    let id = parse_server(&id)?;
    let actor = crate::actor_for(
        &state,
        request_actor.user_id,
        request_actor.is_admin(),
        request_actor.access_token,
    )
    .await?;
    let configuration = state
        .configuration
        .configuration(actor, id)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(view(&configuration)))
}

/// Build the node configuration router.
pub fn router() -> Router<AppState> {
    Router::new().route(
        "/api/v1/servers/{id}/node-configuration",
        route_get(get_node_configuration),
    )
}
