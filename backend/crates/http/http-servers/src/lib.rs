//! `/servers`: CRUD, power actions, the stats stream and the console.
//!
//! Console VNC subresources live in [`console`].

pub mod configuration;
pub mod console;

pub mod lifecycle;

pub mod schedules;
pub mod startup;

use std::collections::BTreeMap;
use std::sync::Arc;

use app_servers::service::{Actor, NewServer};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{get as route_get, post};
use axum::{Json, Router};
use domain_access::ServerPermission;
use domain_nodes::gateway::{ConsoleFrame, InstanceRef};
use domain_servers::{
    Allocation, PowerAction, PowerActionRecord, PowerActionStatus, Server, ServerKind, ServerOwner,
    ServerSpec, ServerStatus,
};
use futures::{SinkExt, StreamExt};
use http_core::{
    ApiError, AppState, CurrentUser, FilterOperator, Page, SearchPageQuery, SortDirection,
    resolve_sort, sort_strings, text_filter, text_matches,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{AllocationId, ApiKeyId, NodeId, OrganizationId, ServerId, UserId};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
/// The filters, sort, and page of server address lists.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct AddressQuery {
    /// Only addresses containing this text.
    pub address: Option<String>,
    /// Only IPv6 (`true`) or IPv4 (`false`) addresses.
    pub ipv6: Option<bool>,
    /// Sort key: `address` or `pool_id`; defaults to `address`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the address or pool id.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The filters, sort, and page of power action history.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PowerActionQuery {
    /// Only actions whose action or status contains this text, ignoring case.
    pub status: Option<String>,
    /// Sort key: `action`, `status`, or `requested_by`; defaults to `action`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the action or status.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The filters, sort, and page of a server's allocations.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ServerAllocationQuery {
    /// Only allocations whose ip contains this text.
    pub ip: Option<String>,
    /// Only allocations whose alias contains this text, ignoring case.
    pub alias: Option<String>,
    /// Sort key: `port`, `address`, `alias`, or `id`; defaults to `port`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the allocation label fields.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The filters, sort, and page of server command history.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct CommandHistoryQuery {
    /// Only commands containing this text, ignoring case.
    pub command: Option<String>,
    /// Sort key: `command`; defaults to `command`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the command.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The filters, sort, and page of transfer batch lists.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct BatchListQuery {
    /// Only batches whose status contains this text, ignoring case.
    pub status: Option<String>,
    /// Sort key: `status`, `id`, `source_node`, or `target_node`; defaults to `status`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the batch status or id.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// What a user posts to create a server.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateServer {
    /// The node to place it on.
    pub node_id: Option<String>,
    /// The free allocation to bind, when chosen; omitted selects one automatically.
    #[serde(default)]
    pub allocation_id: Option<String>,
    /// The operator-facing name.
    pub name: String,
    /// `vm`, `container` or `game`.
    pub kind: String,
    /// Virtual CPU cores.
    #[serde(default)]
    pub cores: u32,
    /// Memory, in megabytes.
    #[serde(default)]
    pub memory_mb: u64,
    /// Disk, in gigabytes.
    #[serde(default)]
    pub disk_gb: u64,
    /// The image to create it from.
    #[serde(default)]
    pub image: String,
    /// The egg the server uses, when any.
    #[serde(default)]
    pub egg_id: Option<String>,
    /// The selected startup command; defaults to the egg's first command.
    #[serde(default)]
    pub startup: Option<String>,
    /// Initial values for the egg's variables, keyed by environment name.
    #[serde(default)]
    pub egg_variables: std::collections::BTreeMap<String, String>,
    /// The guest hostname, when set at creation.
    #[serde(default)]
    pub hostname: Option<String>,
    /// The organization that owns the server, when not the caller's personal account.
    #[serde(default)]
    pub organization_id: Option<String>,
    /// The OS template to create it from, when chosen.
    #[serde(default)]
    pub template_id: Option<String>,
    /// The ISO to create it from, when chosen.
    #[serde(default)]
    pub iso_id: Option<String>,
    /// The VPS plan to place it on, when chosen.
    #[serde(default)]
    pub plan_id: Option<String>,
    /// Whether the server also requests an IPv6 address.
    #[serde(default)]
    pub ipv6: bool,
    /// The external identifier, when set.
    #[serde(default)]
    pub external_id: Option<String>,
    #[serde(default)]
    pub swap_mb: Option<i64>,
    /// Relative IO weight, 1 to 1000.
    #[serde(default)]
    pub io_weight: Option<u16>,
    /// CPU percentage limit.
    #[serde(default)]
    pub cpu_percent: Option<u32>,
    /// Pinned CPU threads.
    #[serde(default)]
    pub cpu_threads: Option<String>,
    /// Whether the OOM killer is enabled.
    #[serde(default)]
    pub oom_killer: Option<bool>,
    /// Maximum databases; zero means none.
    #[serde(default)]
    pub database_limit: Option<u32>,
    /// Maximum allocations; zero means none.
    #[serde(default)]
    pub allocation_limit: Option<u32>,
    /// Maximum backups; zero means none.
    #[serde(default)]
    pub backup_limit: Option<u32>,
}

/// What an owner changes about a server.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct UpdateServer {
    /// A new name.
    pub name: Option<String>,
    /// A new description.
    pub description: Option<String>,
    /// A new Docker image.
    pub image: Option<String>,
}

/// What an administrator changes about a server's limits.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct UpdateServerLimits {
    /// Swap in megabytes; `-1` means unlimited.
    pub swap_mb: Option<i64>,
    /// Relative IO weight, 1 to 1000.
    pub io_weight: Option<u16>,
    /// CPU percentage limit.
    pub cpu_percent: Option<u32>,
    /// Pinned CPU threads.
    pub cpu_threads: Option<String>,
    /// Whether the OOM killer is enabled.
    pub oom_killer: Option<bool>,
    /// Maximum databases.
    pub database_limit: Option<u32>,
    /// Maximum allocations.
    pub allocation_limit: Option<u32>,
    /// Maximum backups.
    pub backup_limit: Option<u32>,
}

/// What a caller posts to hand a server to a new owner.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct TransferServer {
    /// `user` or `organization`.
    pub owner_type: String,
    /// The id of the new owner.
    pub owner_id: String,
}

/// What a user posts to request power.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct PowerRequest {
    /// `start`, `stop`, `restart` or `kill`.
    pub action: String,
}

/// One server as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the API view mirrors independent flags stored on the server"
)]
pub struct ServerView {
    /// The server id.
    pub id: String,
    /// The owning account or organization.
    pub owner_id: String,
    /// `user` or `organization`.
    pub owner_type: String,
    /// The owning organization, when the server is organization-owned.
    pub organization_id: Option<String>,
    /// The node hosting it.
    pub node_id: String,
    /// The operator-facing name.
    pub name: String,
    /// `vm`, `container` or `game`.
    pub kind: String,
    /// The provisioning status.
    pub status: String,
    /// Why it failed, when it did.
    pub error_reason: Option<String>,
    /// The operator-facing description, when set.
    pub description: Option<String>,
    /// The eight-character short identifier.
    pub short_id: String,
    /// The external identifier, when set.
    pub external_id: Option<String>,
    /// The server icon, when set.
    pub icon: Option<String>,
    /// Whether install scripts are skipped.
    pub skip_install_scripts: bool,
    /// Whether the server is marked installed.
    pub installed: bool,
    /// When the server was marked installed.
    pub install_time: Option<String>,
    /// Docker labels attached to the instance.
    pub docker_labels: std::collections::BTreeMap<String, String>,
    /// Virtual CPU cores.
    pub cores: u32,
    /// Memory, in megabytes.
    pub memory_mb: u64,
    /// Disk, in gigabytes.
    pub disk_gb: u64,
    /// The image it was created from.
    pub image: String,
    /// The guest hostname, when set.
    pub hostname: Option<String>,
    /// The OS template the server was created from, when any.
    pub template_id: Option<String>,
    /// The ISO the server was created from, when any.
    pub iso_id: Option<String>,
    /// Notes attached to the server.
    pub notes: String,
    /// Tags attached to the server.
    pub tags: Vec<String>,
    /// Whether the server is locked.
    pub locked: bool,
    /// Whether rescue mode is enabled.
    pub rescue_enabled: bool,
    /// Whether the server is suspended.
    pub suspended: bool,
    /// The plan the server references, when any.
    pub plan_id: Option<String>,
    /// The OS reinstall limit; zero means unlimited.
    pub reinstall_limit: u32,
    /// How many times the server was reinstalled.
    pub reinstall_count: u32,
    /// Monthly bandwidth allowance in gigabytes; zero means unlimited.
    pub bandwidth_limit_gb: u64,
    /// Bandwidth used this month in bytes.
    pub bandwidth_used_bytes: u64,
    /// Whether bandwidth overuse suspended the network.
    pub bandwidth_suspended: bool,
    /// The upload cap in Mbps; zero means unlimited.
    pub speed_cap_upload_mbps: u32,
    /// The download cap in Mbps; zero means unlimited.
    pub speed_cap_download_mbps: u32,
    /// The interface speed in Mbps; zero means unlimited.
    pub speed_cap_interface_mbps: u32,
    /// The configured self-shutdown time, when any.
    pub self_shutdown: Option<SelfShutdownView>,
    /// The VNC keymap.
    pub vnc_keymap: String,
    /// Advanced VM configuration.
    pub advanced: AdvancedView,
    /// Swap in megabytes; `-1` means unlimited.
    pub swap_mb: i64,
    /// Relative IO weight.
    pub io_weight: u16,
    /// CPU percentage limit.
    pub cpu_percent: u32,
    /// Pinned CPU threads.
    pub cpu_threads: Option<String>,
    /// Whether the OOM killer is enabled.
    pub oom_killer: bool,
    /// Maximum databases.
    pub database_limit: u32,
    /// Maximum allocations.
    pub allocation_limit: u32,
    /// Maximum backups.
    pub backup_limit: u32,
}

/// The configured self-shutdown time.
#[derive(Debug, Clone, Copy, Serialize, ToSchema)]
pub struct SelfShutdownView {
    /// Hour of the day in UTC.
    pub hour: u8,
    /// Minute of the hour.
    pub minute: u8,
}

/// Advanced VM configuration as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AdvancedView {
    /// Boot order, first device first.
    pub boot_order: Vec<String>,
    /// CPU mode.
    pub cpu_mode: String,
    /// CPU topology: sockets, cores per socket, threads per core.
    pub cpu_topology: Option<Vec<u16>>,
    /// Pinned host core indices.
    pub cpu_pinning: Vec<u16>,
    /// Whether NUMA is enabled.
    pub numa: bool,
    /// NUMA node placement, when any.
    pub numa_node: Option<u8>,
    /// Disk cache mode.
    pub disk_cache: String,
    /// I/O mode.
    pub io_mode: String,
    /// Disk IOPS limit, when any.
    pub iops_limit: Option<u32>,
    /// Disk bandwidth limit in Mbps, when any.
    pub disk_bandwidth_limit_mbps: Option<u32>,
    /// Memory overcommit percentage.
    pub memory_overcommit_percent: u16,
    /// Whether MAC anti-spoofing is enabled.
    pub mac_anti_spoofing: bool,
    /// The ISO attached to the primary CD-ROM slot, when any.
    pub cdrom_primary: Option<String>,
    /// The ISO attached to the secondary CD-ROM slot, when any.
    pub cdrom_secondary: Option<String>,
}

/// One entry of a server's power history.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PowerActionView {
    /// `start`, `stop`, `restart` or `kill`.
    pub action: String,
    /// `requested`, `completed` or `failed`.
    pub status: String,
    /// The account that asked.
    pub requested_by: String,
    /// Why it failed, when it did.
    pub error: Option<String>,
}

/// One stats reading on the wire.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct StatsMessage {
    /// CPU in use, as hundredths of one core.
    pub cpu_centi: u32,
    /// Memory in use, in megabytes.
    pub memory_used_mb: u64,
    /// Memory the instance may use, in megabytes.
    pub memory_limit_mb: u64,
    /// Memory the instance may use, in the configured display units.
    pub memory_limit_display: String,
    /// Disk in use, in bytes.
    pub disk_used_bytes: u64,
    /// Bytes received by the instance.
    pub rx_bytes: u64,
    /// Bytes transmitted by the instance.
    pub tx_bytes: u64,
    /// The guest IP address, when the provider reports one.
    pub guest_ip: Option<String>,
}

/// One network address a server holds.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ServerAddressView {
    /// The address in text form.
    pub address: String,
    /// The pool the address belongs to, when any.
    pub pool_id: Option<String>,
    /// Whether it is the server's primary IPv4 address.
    pub primary: bool,
    /// Whether the address is IPv6.
    pub ipv6: bool,
    /// Whether the allocation is a delegated IPv6 router prefix.
    pub router: bool,
}

/// `GET /servers/{id}/addresses`: the addresses a server holds.
///
/// # Errors
///
/// Returns `404` for a server the caller may not see.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}/addresses",
    operation_id = "listServerAddresses",
    params(("id" = String, description = "The server id"), AddressQuery),
    responses((status = 200, body = http_core::PageOf<ServerAddressView>), (status = 401, description = "no session"), (status = 404, description = "not found"))
)]
pub async fn addresses(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<AddressQuery>,
) -> Result<Json<Page<ServerAddressView>>, ApiError> {
    let id = parse_server(&id)?;
    let (_, actor) = actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.token_id,
        id,
        &[ServerPermission::AllocationRead],
    )
    .await?;
    let address = text_filter(query.address.as_deref());
    let sort = resolve_sort(query.sort.as_deref(), "address", &["address", "pool_id"])?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let addresses = state
        .servers
        .addresses(actor, id)
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<ServerAddressView> = addresses
        .into_iter()
        .map(|address| ServerAddressView {
            address: address.address,
            pool_id: address.pool_id,
            primary: address.primary,
            ipv6: address.ipv6,
            router: address.router,
        })
        .filter(|view| text_matches(&view.address, address.as_deref()))
        .filter(|view| query.ipv6.is_none_or(|ipv6| view.ipv6 == ipv6))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "pool_id" => view.pool_id.clone().unwrap_or_default(),
        _ => view.address.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!(
            "{} {}",
            view.address,
            view.pool_id.clone().unwrap_or_default()
        )
    })))
}

/// `GET /servers`: the servers the caller may see.
///
/// # Errors
///
/// Propagates storage failures.
#[utoipa::path(
    get,
    path = "/api/v1/servers",
    operation_id = "listServers",
    params(
        ("owner_id" = Option<String>, Query, description = "Only this owner's servers"),
        ("tag" = Option<String>, Query, description = "Only servers carrying this tag"),
        ("kind" = Option<String>, Query, description = "Only servers of this kind"),
        ("state" = Option<String>, Query, description = "Only servers in this state"),
        ("page" = Option<u64>, Query, description = "The 1-based page number"),
        ("per_page" = Option<u64>, Query, description = "Items per page, at most 200"),
        ("search" = Option<String>, Query, description = "Case-insensitive text matched against the server name, owner, or organization")
    ),
    responses((status = 200, body = http_core::PageOf<ServerView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list(
    user: CurrentUser,
    State(state): State<AppState>,
    query: Query<ListQuery>,
) -> Result<Json<Page<ServerView>>, ApiError> {
    let actor = actor(&state, user).await?;
    let servers = state.servers.list(actor).await.map_err(ApiError::from)?;

    let owner: Option<UserId> = match query.owner_id.as_deref() {
        Some(text) => Some(
            text.parse()
                .map_err(|_| ApiError::bad_request("malformed owner id"))?,
        ),
        None => None,
    };
    let kind = match query.kind.as_deref() {
        Some(text) => Some(parse_kind(text)?),
        None => None,
    };
    let status = match query.state.as_deref() {
        Some(text) => Some(
            text.parse::<domain_servers::ServerStatus>()
                .map_err(ApiError::from)?,
        ),
        None => None,
    };
    let matching: Vec<Server> = servers
        .into_iter()
        .filter(|server| owner.is_none_or(|owner| server.owner() == ServerOwner::User(owner)))
        .filter(|server| kind.is_none_or(|kind| server.kind() == kind))
        .filter(|server| status.is_none_or(|status| server.status() == status))
        .filter(|server| {
            query
                .tag
                .as_deref()
                .is_none_or(|tag| server.tags().contains(tag))
        })
        .collect();

    let filter = query.page.filter_group()?;
    let views: Vec<ServerView> = matching
        .iter()
        .map(|server| view_with_status(server, state.servers.effective_status(server)))
        .collect();
    let views = apply_filter(views, filter.as_ref())?;
    let matching = query.page.matching(views, |view| {
        format!(
            "{} {} {} {}",
            view.name,
            view.hostname.as_deref().unwrap_or_default(),
            view.owner_id,
            view.organization_id.as_deref().unwrap_or_default()
        )
    });
    Ok(Json(query.page.page_query().paginate(matching)))
}

const SERVER_FILTER_FIELDS: &[(&str, &[FilterOperator])] = &[
    ("owner_id", &[FilterOperator::Eq]),
    ("organization_id", &[FilterOperator::Eq]),
    ("node_id", &[FilterOperator::Eq]),
    ("state", &[FilterOperator::Eq]),
    ("kind", &[FilterOperator::Eq]),
    ("tag", &[FilterOperator::Eq]),
];

fn apply_filter(
    views: Vec<ServerView>,
    filter: Option<&http_core::FilterGroup>,
) -> Result<Vec<ServerView>, ApiError> {
    let Some(group) = filter else {
        return Ok(views);
    };
    group.validate(SERVER_FILTER_FIELDS)?;

    Ok(views
        .into_iter()
        .filter(|view| {
            group.matches(|rule| match rule.field.as_str() {
                "owner_id" => Some(view.owner_id.clone()),
                "organization_id" => view.organization_id.clone(),
                "node_id" => Some(view.node_id.clone()),
                "state" => Some(view.status.clone()),
                "kind" => Some(view.kind.clone()),
                "tag" => view
                    .tags
                    .iter()
                    .find(|tag| tag.as_str() == rule.value.as_str())
                    .cloned(),
                _ => None,
            })
        })
        .collect())
}

/// `GET /api/v1/admin/servers`: every server, for administration.
///
/// # Errors
///
/// Returns `403` without `server list` and propagates storage failures.
#[utoipa::path(
    get,
    path = "/api/v1/admin/servers",
    operation_id = "adminListServers",
    params(
        ("owner_id" = Option<String>, Query, description = "Only this user's servers"),
        ("organization_id" = Option<String>, Query, description = "Only this organization's servers"),
        ("page" = Option<u64>, Query, description = "The 1-based page number"),
        ("per_page" = Option<u64>, Query, description = "Items per page, at most 200"),
        ("search" = Option<String>, Query, description = "Case-insensitive text matched against the server name, owner, or organization"),
        ("filter" = Option<String>, Query, description = "URL-encoded JSON describing a FilterGroup")
    ),
    responses((status = 200, body = http_core::PageOf<ServerView>), (status = 403, description = "refused"))
)]
pub async fn admin_list(
    request_actor: http_core::Actor,
    State(state): State<AppState>,
    query: Query<AdminListQuery>,
) -> Result<Json<Page<ServerView>>, ApiError> {
    request_actor.require(domain_access::Permission::ServerList)?;
    let owner = match query.owner_id.as_deref() {
        Some(text) => Some(
            text.parse::<UserId>()
                .map_err(|_| ApiError::bad_request("malformed owner id"))?,
        ),
        None => None,
    };
    let organization = match query.organization_id.as_deref() {
        Some(text) => Some(
            text.parse::<OrganizationId>()
                .map_err(|_| ApiError::bad_request("malformed organization id"))?,
        ),
        None => None,
    };
    let actor = actor_for(
        &state,
        request_actor.user_id,
        request_actor.is_admin(),
        request_actor.token_id,
    )
    .await?;
    let servers = state
        .servers
        .list_admin(actor, owner, organization)
        .await
        .map_err(ApiError::from)?;

    let filter = query.page.filter_group()?;
    let views: Vec<ServerView> = servers
        .iter()
        .map(|server| view_with_status(server, state.servers.effective_status(server)))
        .collect();
    let views = apply_filter(views, filter.as_ref())?;
    let matching = query.page.matching(views, |view| {
        format!(
            "{} {} {} {}",
            view.name,
            view.hostname.as_deref().unwrap_or_default(),
            view.owner_id,
            view.organization_id.as_deref().unwrap_or_default()
        )
    });
    Ok(Json(query.page.page_query().paginate(matching)))
}

/// The list filters of `GET /admin/servers`.
#[derive(Debug, Clone, Deserialize)]
pub struct AdminListQuery {
    /// Only this user's servers.
    pub owner_id: Option<String>,
    /// Only this organization's servers.
    pub organization_id: Option<String>,
    /// The page to read.
    #[serde(flatten)]
    pub page: SearchPageQuery,
}

/// The list filters of `GET /servers`.
#[derive(Debug, Clone, Deserialize)]
pub struct ListQuery {
    /// Only this owner's servers, which only an administrator may narrow.
    pub owner_id: Option<String>,
    /// Only servers carrying this tag.
    pub tag: Option<String>,
    /// Only servers of this kind.
    pub kind: Option<String>,
    /// Only servers in this state.
    pub state: Option<String>,
    /// The page to read.
    #[serde(flatten)]
    pub page: SearchPageQuery,
}

/// `POST /servers`: create a server and start provisioning.
///
/// # Errors
///
/// Returns `404` for an unknown node or allocation, `409` when the node is
/// offline or the chosen allocation is bound, and `422` for a name or spec the
/// domain rejects.
#[utoipa::path(
    post,
    path = "/api/v1/servers",
    operation_id = "createServer",
    request_body = CreateServer,
    responses((status = 202, body = ServerView), (status = 401, description = "no session"), (status = 404, description = "refused"), (status = 409, description = "conflict"))
)]
#[expect(
    clippy::too_many_lines,
    reason = "the create handler resolves templates, plans, limits, and allocation in one flow"
)]
pub async fn create(
    user: CurrentUser,
    State(state): State<AppState>,
    Json(request): Json<CreateServer>,
) -> Result<(StatusCode, Json<ServerView>), ApiError> {
    let node_id: NodeId = match request.node_id.as_deref() {
        Some(text) => text
            .parse()
            .map_err(|_| ApiError::bad_request("malformed node id"))?,
        None => state
            .servers
            .select_node(request.cores, request.memory_mb, request.disk_gb)
            .await
            .map_err(ApiError::from)?,
    };
    let kind = parse_kind(&request.kind)?;
    let allocation_id = match request.allocation_id.as_deref() {
        Some(text) => Some(
            text.parse::<leaf_kernel::id::AllocationId>()
                .map_err(|_| ApiError::bad_request("malformed allocation id"))?,
        ),
        None => None,
    };
    let egg = match request.egg_id.as_deref() {
        Some(text) => Some(
            state
                .eggs
                .get_egg(
                    text.parse()
                        .map_err(|_| ApiError::bad_request("malformed egg id"))?,
                )
                .await
                .map_err(ApiError::from)?,
        ),
        None => None,
    };
    if request.startup.is_some() && egg.is_none() {
        return Err(DomainError::validation("startup", "requires an egg").into());
    }
    let actor = actor(&state, user).await?;

    let template = match request.template_id.as_deref() {
        Some(text) => Some(validate_template(&state, actor.clone(), node_id, kind, text).await?),
        None => None,
    };
    if let Some(text) = request.iso_id.as_deref() {
        validate_iso(&state, actor.clone(), node_id, text).await?;
    }

    let (spec, plan_id, reinstall_limit, bandwidth_gb) =
        if let Some(text) = request.plan_id.as_deref() {
            let plan = resolve_plan(&state, actor.clone(), text).await?;
            let resources = plan.resources();
            let image = if let Some(template) = &template {
                template.image_reference()
            } else if !request.image.trim().is_empty() {
                request.image.clone()
            } else if let Some(egg) = &egg {
                egg.docker_images()[0].clone()
            } else {
                return Err(DomainError::validation("image", "blank").into());
            };
            let spec = ServerSpec::builder()
                .cores(resources.cores())
                .memory_mb(resources.memory_mb())
                .disk_gb(resources.disk_gb())
                .image(image)
                .build()
                .map_err(ApiError::from)?;
            (
                spec,
                Some(plan.id().as_uuid()),
                plan.reinstall_limit(),
                resources.bandwidth_gb(),
            )
        } else {
            let image = if let Some(template) = &template {
                template.image_reference()
            } else if !request.image.trim().is_empty() {
                request.image.clone()
            } else if let Some(egg) = &egg {
                egg.docker_images()[0].clone()
            } else {
                return Err(DomainError::validation("image", "blank").into());
            };
            let spec = ServerSpec::builder()
                .cores(request.cores)
                .memory_mb(request.memory_mb)
                .disk_gb(request.disk_gb)
                .image(image)
                .build()
                .map_err(ApiError::from)?;
            (spec, None, 0, 0)
        };

    enforce_user_caps(&state, actor.clone(), &spec).await?;
    if let Some(egg) = &egg
        && !egg
            .docker_images()
            .iter()
            .any(|allowed| allowed == spec.image())
    {
        return Err(DomainError::validation("image", "not one of the egg's images").into());
    }
    let startup = match &egg {
        Some(egg) => {
            let selected = request
                .startup
                .clone()
                .unwrap_or_else(|| egg.startup_commands()[0].clone());
            if !egg
                .startup_commands()
                .iter()
                .any(|command| command == &selected)
            {
                return Err(DomainError::validation(
                    "startup",
                    "not one of the egg's startup commands",
                )
                .into());
            }
            Some(selected)
        }
        None => None,
    };
    let egg_variables = match &egg {
        Some(egg) => {
            let variables = state
                .eggs
                .list_variables(egg.id())
                .await
                .map_err(ApiError::from)?;
            domain_eggs::resolve_values(&variables, &request.egg_variables)
                .map_err(ApiError::from)?
        }
        None => std::collections::BTreeMap::new(),
    };
    enforce_node_kind(&state, node_id, kind).await?;
    let organization_id = match request.organization_id.as_deref() {
        Some(text) => Some(
            text.parse()
                .map_err(|_| ApiError::bad_request("malformed organization id"))?,
        ),
        None => None,
    };

    let template_id = template.as_ref().map(|template| template.id().as_uuid());
    let iso_id = match request.iso_id.as_deref() {
        Some(text) => Some(
            text.parse::<domain_media::IsoId>()
                .map_err(ApiError::from)?
                .as_uuid(),
        ),
        None => None,
    };
    let resource_limits = domain_servers::ResourceLimits::new(
        request.swap_mb.unwrap_or(0),
        request.io_weight.unwrap_or(500),
        request.cpu_percent.unwrap_or(0),
        request.cpu_threads,
        request.oom_killer.unwrap_or(true),
    )
    .map_err(ApiError::from)?;
    let feature_limits = domain_servers::FeatureLimits::new(
        request.database_limit.unwrap_or(0),
        request.allocation_limit.unwrap_or(0),
        request.backup_limit.unwrap_or(0),
    );

    let mut server = state
        .servers
        .create(
            actor,
            NewServer {
                node_id,
                allocation_id,
                name: request.name,
                kind,
                spec,
                hostname: request.hostname,
                organization_id,
                template_id,
                iso_id,
                plan_id,
                reinstall_limit,
                bandwidth_gb,
                ipv6: request.ipv6,
                resource_limits,
                feature_limits,
                egg_id: egg.as_ref().map(domain_eggs::Egg::id),
                startup,
                egg_variables,
            },
        )
        .await
        .map_err(ApiError::from)?;
    if let Some(external_id) = request.external_id {
        server.set_external_id(Some(external_id));
        state
            .servers
            .servers()
            .update(&server)
            .await
            .map_err(ApiError::from)?;
    }

    Ok((StatusCode::ACCEPTED, Json(view(&server))))
}

/// Resolve a template the caller may use on the node.
async fn validate_template(
    state: &AppState,
    actor: Actor,
    node: NodeId,
    kind: ServerKind,
    text: &str,
) -> Result<domain_media::Template, ApiError> {
    let id: domain_media::TemplateId = text.parse().map_err(ApiError::from)?;
    let template = state.media.template(id).await.map_err(ApiError::from)?;
    let expected = match kind {
        ServerKind::Vm => Some(domain_media::TemplateKind::Vm),
        ServerKind::Container => Some(domain_media::TemplateKind::Container),
        ServerKind::Game => None,
    };
    if expected != Some(template.kind()) {
        return Err(
            DomainError::validation("template_id", "does not match the server kind").into(),
        );
    }
    if !template.is_available_on(node) {
        return Err(DomainError::validation("template_id", "not available on the node").into());
    }
    if !actor.is_admin {
        let groups = state
            .media
            .user_groups(actor.user_id)
            .await
            .map_err(ApiError::from)?;
        if !template.visible_to(&groups) {
            return Err(DomainError::validation("template_id", "not visible to the caller").into());
        }
    }
    Ok(template)
}

/// Check an ISO the caller may use on the node.
pub(crate) async fn validate_iso(
    state: &AppState,
    actor: Actor,
    node: NodeId,
    text: &str,
) -> Result<(), ApiError> {
    let id: domain_media::IsoId = text.parse().map_err(ApiError::from)?;
    let iso = state.media.iso(id).await.map_err(ApiError::from)?;
    if !iso.is_available_on(node) {
        return Err(DomainError::validation("iso_id", "not available on the node").into());
    }
    if !actor.is_admin {
        let groups = state
            .media
            .user_groups(actor.user_id)
            .await
            .map_err(ApiError::from)?;
        if !iso.visible_to(actor.user_id, &groups) {
            return Err(DomainError::validation("iso_id", "not visible to the caller").into());
        }
    }
    Ok(())
}

/// Resolve a VPS plan the caller may select.
async fn resolve_plan(
    state: &AppState,
    actor: Actor,
    text: &str,
) -> Result<domain_platform::VpsPlan, ApiError> {
    let id: domain_platform::VpsPlanId = text.parse().map_err(ApiError::from)?;
    let plan = state.platform.vps_plan(id).await.map_err(ApiError::from)?;
    if !actor.is_admin {
        let user_plan = state
            .platform
            .user_plan_for(actor.user_id)
            .await
            .map_err(ApiError::from)?;
        if !plan.is_visible_to(user_plan.as_ref().map(domain_platform::UserPlan::id), false) {
            return Err(DomainError::validation("plan_id", "not available to the caller").into());
        }
    }
    Ok(plan)
}

/// Refuse creation that would exceed the owner's user-plan caps.
async fn enforce_user_caps(
    state: &AppState,
    actor: Actor,
    spec: &ServerSpec,
) -> Result<(), ApiError> {
    if actor.is_admin {
        return Ok(());
    }
    let owned = state
        .servers
        .servers()
        .list_by_owner(actor.user_id)
        .await
        .map_err(ApiError::from)?;
    let usage = domain_platform::UserUsage {
        servers: u32::try_from(owned.len()).unwrap_or(u32::MAX),
        memory_mb: owned.iter().map(|server| server.spec().memory_mb()).sum(),
        disk_gb: owned.iter().map(|server| server.spec().disk_gb()).sum(),
        bandwidth_gb: owned
            .iter()
            .map(|server| server.bandwidth_limit().as_gb())
            .sum(),
        backups: 0,
        vpcs: 0,
    };
    let requested = domain_platform::RequestedResources {
        memory_mb: spec.memory_mb(),
        disk_gb: spec.disk_gb(),
        bandwidth_gb: 0,
    };
    state
        .platform
        .check_user_caps(actor.user_id, usage, requested)
        .await
        .map_err(ApiError::from)
}

/// Refuse creation for a kind the node is not configured to serve.
async fn enforce_node_kind(
    state: &AppState,
    node: NodeId,
    kind: ServerKind,
) -> Result<(), ApiError> {
    let virtualization = state
        .panel
        .node_virtualization(node)
        .await
        .map_err(ApiError::from)?;
    let wanted = match kind {
        ServerKind::Vm => domain_platform::VirtualizationKind::Vm,
        ServerKind::Container => domain_platform::VirtualizationKind::Container,
        ServerKind::Game => domain_platform::VirtualizationKind::Game,
    };
    virtualization
        .ensure_accepts(wanted)
        .map_err(ApiError::from)
}

/// `GET /servers/{id}`: one server.
///
/// # Errors
///
/// Returns `404` for a server the caller may not see.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}",
    operation_id = "getServer",
    params(
        ("id" = String, description = "The resource id")
    ),
    responses((status = 200, body = ServerView), (status = 401, description = "no session"), (status = 404, description = "refused"))
)]
pub async fn get(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ServerView>, ApiError> {
    let id = parse_server(&id)?;
    let (server, _) = actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.token_id,
        id,
        &[],
    )
    .await?;

    Ok(Json(view_with_status(
        &server,
        state.servers.effective_status(&server),
    )))
}

/// `PATCH /servers/{id}`: rename a server.
///
/// # Errors
///
/// Returns `404` for a server the caller may not see, `409` while it is being
/// worked on, and `422` for a blank name.
#[utoipa::path(
    patch,
    path = "/api/v1/servers/{id}",
    operation_id = "updateServer",
    request_body = UpdateServer,
    params(
        ("id" = String, description = "The resource id")
    ),
    responses((status = 200, body = ServerView), (status = 401, description = "no session"), (status = 404, description = "refused"))
)]
pub async fn update(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(changes): Json<UpdateServer>,
) -> Result<Json<ServerView>, ApiError> {
    let id = parse_server(&id)?;
    let mut required = Vec::new();
    if changes.name.is_some() {
        required.push(ServerPermission::SettingsRename);
    }
    if changes.description.is_some() {
        required.push(ServerPermission::SettingsDescription);
    }
    if changes.image.is_some() {
        required.push(ServerPermission::StartupDockerImage);
    }
    let (mut server, actor) = actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.token_id,
        id,
        &required,
    )
    .await?;
    state
        .servers
        .ensure_operable(&server)
        .await
        .map_err(ApiError::from)?;
    if let Some(name) = changes.name {
        server = state
            .servers
            .rename(actor.clone(), id, name)
            .await
            .map_err(ApiError::from)?;
    }
    if let Some(description) = changes.description {
        if !state.editable_descriptions_enabled() {
            return Err(ApiError::forbidden());
        }
        let previous = server.description().map(str::to_owned);
        server.set_description(Some(description.clone()));
        state
            .servers
            .servers()
            .update(&server)
            .await
            .map_err(ApiError::from)?;
        http_core::record_server_activity(
            &state,
            &actor.audit,
            domain_audit::AuditEvent::ServerDescriptionUpdate,
            server.id(),
            serde_json::json!({
                "old": previous,
                "new": description,
            }),
        )
        .await?;
    }
    if let Some(image) = changes.image {
        state
            .startup
            .validate_image(&server, &image)
            .await
            .map_err(ApiError::from)?;
        server.set_image(image).map_err(ApiError::from)?;
        state
            .servers
            .servers()
            .update(&server)
            .await
            .map_err(ApiError::from)?;
        http_core::record_server_activity(
            &state,
            &actor.audit,
            domain_audit::AuditEvent::ServerImageUpdate,
            server.id(),
            serde_json::json!({ "image": server.spec().image() }),
        )
        .await?;
    }

    Ok(Json(view(&server)))
}

/// `DELETE /servers/{id}`: request deletion.
///
/// # Errors
///
/// Returns `404` for a server the caller may not see and `409` when it is
/// already being deleted.
#[utoipa::path(
    delete,
    path = "/api/v1/servers/{id}",
    operation_id = "removeServer",
    params(
        ("id" = String, description = "The resource id"),
        ("force" = Option<bool>, Query, description = "Remove the panel record even when the node is unreachable; the response then carries any `node_error`"),
        ("keep_backups" = Option<bool>, Query, description = "Keep successful backups when removing the record")
    ),
    responses((status = 202, body = ServerView), (status = 401, description = "no session"), (status = 404, description = "refused"))
)]
pub async fn remove(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(options): Query<DeleteServerOptions>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    let id = parse_server(&id)?;
    if options.force {
        user.require(domain_access::Permission::ServerDelete)?;
    }
    let (_, actor) = actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.token_id,
        id,
        &[],
    )
    .await?;
    actor.require_full_access().map_err(ApiError::from)?;
    if options.force {
        let (server, node_error) = state
            .servers
            .force_delete(actor, id)
            .await
            .map_err(ApiError::from)?;
        state
            .backups
            .delete_for_server(id, options.keep_backups, user.token_id)
            .await
            .map_err(ApiError::from)?;
        let mut body = serde_json::to_value(view(&server))
            .map_err(|_| ApiError::from(DomainError::unavailable("serializing the server")))?;
        body["node_error"] = serde_json::json!(node_error);
        return Ok((StatusCode::ACCEPTED, Json(body)));
    }
    state
        .servers
        .delete(actor.clone(), id)
        .await
        .map_err(ApiError::from)?;
    state
        .backups
        .delete_for_server(id, options.keep_backups, user.token_id)
        .await
        .map_err(ApiError::from)?;
    let server = state.servers.get(actor, id).await.map_err(ApiError::from)?;
    let body = serde_json::to_value(view(&server))
        .map_err(|_| ApiError::from(DomainError::unavailable("serializing the server")))?;
    Ok((StatusCode::ACCEPTED, Json(body)))
}

/// The deletion options of `DELETE /servers/{id}`.
#[derive(Debug, Clone, Copy, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct DeleteServerOptions {
    /// Remove the panel record even when the node is unreachable.
    #[serde(default)]
    pub force: bool,
    /// Keep successful backups when removing the record.
    #[serde(default)]
    pub keep_backups: bool,
}

/// `POST /servers/{id}/power-actions`: request a power action.
///
/// # Errors
///
/// Returns `404` for a server the caller may not see, `409` when the current
/// state does not allow the action, and `422` for an action outside the set.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/power-actions",
    operation_id = "requestPower",
    request_body = PowerRequest,
    params(
        ("id" = String, description = "The resource id")
    ),
    responses((status = 202, body = PowerActionView), (status = 401, description = "no session"), (status = 404, description = "refused"))
)]
pub async fn power(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<PowerRequest>,
) -> Result<(StatusCode, Json<PowerActionView>), ApiError> {
    let action = parse_action(&request.action)?;
    let required = match action {
        PowerAction::Start => ServerPermission::ControlStart,
        PowerAction::Stop | PowerAction::Kill => ServerPermission::ControlStop,
        PowerAction::Restart => ServerPermission::ControlRestart,
    };
    let id = parse_server(&id)?;
    let (_, actor) = actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.token_id,
        id,
        &[required],
    )
    .await?;
    let record = state
        .servers
        .power(actor, id, action)
        .await
        .map_err(ApiError::from)?;

    Ok((StatusCode::ACCEPTED, Json(power_view(&record))))
}

/// `GET /servers/{id}/power-actions`: the history.
///
/// # Errors
///
/// Returns `404` for a server the caller may not see.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}/power-actions",
    operation_id = "listPowerActions",
    params(("id" = String, description = "The server id"), PowerActionQuery),
    responses((status = 200, body = http_core::PageOf<PowerActionView>), (status = 401, description = "no session"), (status = 404, description = "refused"))
)]
pub async fn power_history(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<PowerActionQuery>,
) -> Result<Json<Page<PowerActionView>>, ApiError> {
    let id = parse_server(&id)?;
    let (_, actor) = actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.token_id,
        id,
        &[],
    )
    .await?;
    let status = text_filter(query.status.as_deref());
    let sort = query
        .sort
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let sort = match sort {
        Some(key) => Some(resolve_sort(
            Some(key),
            "action",
            &["action", "status", "requested_by"],
        )?),
        None => None,
    };
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let records = state
        .servers
        .power_history(actor, id)
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<PowerActionView> = records
        .iter()
        .map(power_view)
        .filter(|view| {
            text_matches(&view.action, status.as_deref())
                || text_matches(&view.status, status.as_deref())
        })
        .collect();
    if let Some(sort) = sort {
        sort_strings(&mut views, direction, |view| match sort {
            "status" => view.status.clone(),
            "requested_by" => view.requested_by.clone(),
            _ => view.action.clone(),
        });
    }
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!("{} {}", view.action, view.status)
    })))
}

/// `GET /servers/{id}/stats/stream`: stats over WebSocket.
///
/// # Errors
///
/// Returns `404` for a server the caller may not see, `429` when the server
/// exceeds its websocket allowance, and `400` for a request that is not a
/// WebSocket upgrade.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}/stats/stream",
    operation_id = "streamServerStats",
    params(("id" = String, description = "The server id")),
    responses(
        (status = 101, description = "WebSocket stats stream"),
        (status = 400, description = "not a websocket upgrade"),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 404, description = "not found"),
        (status = 429, description = "rate limited")
    )
)]
pub async fn stats_stream(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    upgrade: Result<WebSocketUpgrade, axum::extract::ws::rejection::WebSocketUpgradeRejection>,
) -> Result<Response, ApiError> {
    let id = parse_server(&id)?;
    let (server, access) = state.server_access(user.id, &user.permissions, id).await?;
    let authorized = access.allows(ServerPermission::WebsocketConnect);
    state.check_rate_limit(
        http_core::RateLimitAction::WebsocketConnect,
        http_core::RateLimitSubject::Server(id),
        user.id,
        authorized,
    )?;
    access
        .require(ServerPermission::WebsocketConnect)
        .map_err(ApiError::from)?;
    let upgrade = upgrade.map_err(|_| ApiError::bad_request("expected a websocket upgrade"))?;

    Ok(upgrade.on_upgrade(move |socket| stream_stats(socket, state, server)))
}

async fn stream_stats(mut socket: WebSocket, state: AppState, server: Server) {
    let Some(instance) = server
        .provider_id()
        .and_then(|provider_id| InstanceRef::parse(server.kind().as_str(), provider_id).ok())
    else {
        // A server the node does not know yet has nothing to report; closing is
        // the honest answer, and the client reconnects once it is provisioned.
        let _ = socket.close().await;
        return;
    };

    loop {
        let reading = state
            .servers
            .gateway()
            .instance_stats(server.node_id(), &instance)
            .await;

        let message = match reading {
            Ok(reading) => StatsMessage {
                cpu_centi: reading.cpu_centi,
                memory_used_mb: reading.memory_used_mb,
                memory_limit_mb: reading.memory_limit_mb,
                memory_limit_display: state
                    .settings
                    .current_panel_settings()
                    .display_units()
                    .format_memory_mb(reading.memory_limit_mb),
                disk_used_bytes: reading.disk_used_bytes,
                rx_bytes: reading.rx_bytes,
                tx_bytes: reading.tx_bytes,
                guest_ip: reading.guest_ip,
            },
            Err(error) => {
                let _ = socket.close().await;
                tracing::debug!(%error, "closing a stats stream");

                return;
            }
        };

        let Ok(payload) = serde_json::to_string(&message) else {
            return;
        };

        if socket.send(Message::Text(payload.into())).await.is_err() {
            return;
        }

        // One reading per tick, so the browser chart gets a steady cadence
        // instead of a burst whenever the node answers quickly.
        tokio::time::sleep(state.stats_interval).await;
    }
}

/// `GET /servers/{id}/console`: the console over WebSocket.
///
/// # Errors
///
/// Returns `404` for a server the caller may not see, `429` when the server
/// exceeds its websocket allowance, and `400` for a request that is not a
/// WebSocket upgrade.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}/console",
    operation_id = "openServerConsole",
    params(("id" = String, description = "The server id")),
    responses(
        (status = 101, description = "WebSocket console stream"),
        (status = 400, description = "not a websocket upgrade"),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 404, description = "not found"),
        (status = 429, description = "rate limited")
    )
)]
pub async fn console(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: axum::http::HeaderMap,
    upgrade: Result<WebSocketUpgrade, axum::extract::ws::rejection::WebSocketUpgradeRejection>,
) -> Result<Response, ApiError> {
    let id = parse_server(&id)?;
    let (server, access) = state.server_access(user.id, &user.permissions, id).await?;
    let authorized = access.allows(ServerPermission::WebsocketConnect)
        && access.allows(ServerPermission::ControlConsole);
    state.check_rate_limit(
        http_core::RateLimitAction::WebsocketConnect,
        http_core::RateLimitSubject::Server(id),
        user.id,
        authorized,
    )?;
    access
        .require_all(&[
            ServerPermission::WebsocketConnect,
            ServerPermission::ControlConsole,
        ])
        .map_err(ApiError::from)?;
    let upgrade = upgrade.map_err(|_| ApiError::bad_request("expected a websocket upgrade"))?;
    let actor = crate::actor_for(&state, user.id, user.is_admin, user.token_id)
        .await?
        .with_server_access(access);
    if state.servers.tunnel_installed() {
        let origin = headers
            .get(axum::http::header::ORIGIN)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let tunnel = state
            .servers
            .open_console_tunnel(actor, &server, origin)
            .await
            .map_err(ApiError::from)?;
        let servers = Arc::clone(&state.servers);
        let server_id = server.id();
        return Ok(upgrade
            .on_upgrade(move |socket| bridge_console_tunnel(socket, tunnel, servers, server_id)));
    }

    Ok(upgrade.on_upgrade(move |socket| bridge_console(socket, state, server)))
}

async fn bridge_console_tunnel(
    socket: WebSocket,
    tunnel: app_servers::ConsoleTunnel,
    servers: Arc<app_servers::ServerService>,
    server_id: ServerId,
) {
    let tunnel = Arc::new(tunnel);
    let (mut sink, mut stream) = socket.split();
    let connection = servers.register_console(server_id);
    let history = servers.console_scrollback(server_id);
    let writer_tunnel = Arc::clone(&tunnel);
    let writer_servers = Arc::clone(&servers);
    let writer = tokio::spawn(async move {
        if !history.is_empty() && sink.send(Message::Binary(history.into())).await.is_err() {
            return;
        }
        loop {
            match writer_tunnel.recv().await {
                Ok(Some(ConsoleFrame::Output(bytes))) => {
                    writer_servers.record_console_output(server_id, connection, &bytes);
                    if sink.send(Message::Binary(bytes.into())).await.is_err() {
                        return;
                    }
                }
                Ok(Some(_)) => {}
                Ok(None) | Err(_) => break,
            }
        }
        let _ = sink.close().await;
    });

    while let Some(message) = stream.next().await {
        let frame = match message {
            Ok(Message::Binary(bytes)) => ConsoleFrame::Input(bytes.to_vec()),
            Ok(Message::Text(text)) => console_text_frame(&text),
            Ok(Message::Close(_)) | Err(_) => break,
            Ok(Message::Ping(_) | Message::Pong(_)) => continue,
        };
        if tunnel.send_frame(frame).await.is_err() {
            break;
        }
    }

    writer.abort();
    let _ = writer.await;
    drop(tunnel);
    servers.unregister_console(server_id, connection);
}

fn console_text_frame(text: &str) -> ConsoleFrame {
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(text)
        && value["type"] == "resize"
        && let (Some(columns), Some(rows)) = (value["columns"].as_u64(), value["rows"].as_u64())
    {
        ConsoleFrame::Resize {
            columns: u32::try_from(columns).unwrap_or(u32::MAX),
            rows: u32::try_from(rows).unwrap_or(u32::MAX),
        }
    } else {
        ConsoleFrame::Input(text.as_bytes().to_vec())
    }
}

async fn bridge_console(socket: WebSocket, state: AppState, server: Server) {
    let mut socket = socket;
    let Some(instance) = server
        .provider_id()
        .and_then(|provider_id| InstanceRef::parse(server.kind().as_str(), provider_id).ok())
    else {
        let _ = socket.close().await;
        return;
    };

    let (mut sink, mut stream) = socket.split();
    let (input_tx, input_rx) = tokio::sync::mpsc::unbounded_channel::<ConsoleFrame>();
    let (output_tx, mut output_rx) = tokio::sync::mpsc::unbounded_channel::<ConsoleFrame>();

    let gateway = Arc::clone(&state.servers);
    let gateway = gateway.gateway();
    let node = server.node_id();
    let server_id = server.id();
    let connection = state.servers.register_console(server_id);
    let history = state.servers.console_scrollback(server_id);
    let servers = Arc::clone(&state.servers);
    let pump = tokio::spawn(async move {
        gateway
            .open_console(node, &instance, input_rx, output_tx)
            .await
    });

    let writer = tokio::spawn(async move {
        if !history.is_empty() && sink.send(Message::Binary(history.into())).await.is_err() {
            return;
        }
        while let Some(frame) = output_rx.recv().await {
            let ConsoleFrame::Output(bytes) = frame else {
                continue;
            };
            servers.record_console_output(server_id, connection, &bytes);
            if sink.send(Message::Binary(bytes.into())).await.is_err() {
                return;
            }
        }
    });

    while let Some(message) = stream.next().await {
        let frame = match message {
            Ok(Message::Binary(bytes)) => ConsoleFrame::Input(bytes.to_vec()),
            Ok(Message::Text(text)) => {
                if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text)
                    && value["type"] == "resize"
                    && let (Some(columns), Some(rows)) =
                        (value["columns"].as_u64(), value["rows"].as_u64())
                {
                    ConsoleFrame::Resize {
                        columns: u32::try_from(columns).unwrap_or(u32::MAX),
                        rows: u32::try_from(rows).unwrap_or(u32::MAX),
                    }
                } else {
                    ConsoleFrame::Input(text.as_bytes().to_vec())
                }
            }
            Ok(Message::Close(_)) | Err(_) => break,
            Ok(Message::Ping(_) | Message::Pong(_)) => continue,
        };

        if input_tx.send(frame).is_err() {
            break;
        }
    }

    drop(input_tx);
    let _ = pump.await;
    writer.abort();
    let _ = writer.await;
    state.servers.unregister_console(server_id, connection);
}

/// `POST /servers/{id}/transfers`: hand a server to a new owner.
///
/// # Errors
///
/// Returns `404` for a server the caller may not see, `403` when the caller
/// may not transfer it or hand it to the target, `409` while it is being
/// deleted, and `422` for an unknown owner type.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/transfers",
    operation_id = "transferServer",
    request_body = TransferServer,
    params(("id" = String, description = "The resource id")),
    responses((status = 200, body = ServerView), (status = 403, description = "refused"), (status = 404, description = "refused"))
)]
pub async fn transfer(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<TransferServer>,
) -> Result<Json<ServerView>, ApiError> {
    let new_owner = parse_owner(&request.owner_type, &request.owner_id)?;
    let id = parse_server(&id)?;
    let (_, actor) = actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.token_id,
        id,
        &[],
    )
    .await?;
    actor.require_full_access().map_err(ApiError::from)?;
    let server = state
        .servers
        .transfer(actor, id, new_owner)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(view(&server)))
}

pub(crate) async fn actor(state: &AppState, user: CurrentUser) -> Result<Actor, ApiError> {
    http_core::server_actor_for(state, user.id, user.is_admin, user.token_id).await
}

pub(crate) async fn actor_for(
    state: &AppState,
    user_id: UserId,
    is_admin: bool,
    access_token: Option<ApiKeyId>,
) -> Result<Actor, ApiError> {
    http_core::server_actor_for(state, user_id, is_admin, access_token).await
}

/// Resolve a server and the service actor for one server-scoped request.
///
/// The access helper decides visibility and the required server permission,
/// and the attached grant lets the service accept a permitted subuser.
pub(crate) async fn actor_for_server(
    state: &AppState,
    user_id: UserId,
    permissions: domain_access::PermissionSet,
    is_admin: bool,
    access_token: Option<ApiKeyId>,
    server_id: ServerId,
    required: &[domain_access::ServerPermission],
) -> Result<(Server, Actor), ApiError> {
    let (server, access) = state
        .server_access(user_id, &permissions, server_id)
        .await?;
    access.require_all(required).map_err(ApiError::from)?;
    let actor = actor_for(state, user_id, is_admin, access_token)
        .await?
        .with_server_access(access);
    Ok((server, actor))
}

fn parse_owner(owner_type: &str, owner_id: &str) -> Result<ServerOwner, ApiError> {
    match owner_type {
        "user" => owner_id
            .parse()
            .map(ServerOwner::User)
            .map_err(|_| ApiError::bad_request("malformed owner id")),
        "organization" => owner_id
            .parse()
            .map(ServerOwner::Organization)
            .map_err(|_| ApiError::bad_request("malformed organization id")),
        other => Err(DomainError::validation(
            "owner_type",
            format!("unknown owner type `{other}`"),
        )
        .into()),
    }
}

pub(crate) fn view(server: &Server) -> ServerView {
    view_with_status(server, server.status())
}

pub(crate) fn view_with_status(server: &Server, status: ServerStatus) -> ServerView {
    let spec = server.spec();
    let caps = server.speed_caps();
    let advanced = server.advanced();
    let (owner_type, organization_id) = match server.owner() {
        ServerOwner::User(_) => ("user".to_owned(), None),
        ServerOwner::Organization(id) => ("organization".to_owned(), Some(id.to_string())),
    };

    ServerView {
        id: server.id().to_string(),
        owner_id: server.owner().id_text(),
        owner_type,
        organization_id,
        node_id: server.node_id().to_string(),
        description: server.description().map(str::to_owned),
        short_id: server.short_id().to_owned(),
        external_id: server.external_id().map(str::to_owned),
        icon: server.icon().map(str::to_owned),
        skip_install_scripts: server.skip_install_scripts(),
        installed: server.is_installed(),
        install_time: server.install_time().map(|at| at.to_string()),
        docker_labels: server.docker_labels().clone(),
        name: server.name().to_string(),
        kind: server.kind().as_str().to_owned(),
        status: status.as_str().to_owned(),
        error_reason: server.error_reason().map(std::borrow::ToOwned::to_owned),
        cores: spec.cores(),
        memory_mb: spec.memory_mb(),
        disk_gb: spec.disk_gb(),
        image: spec.image().to_string(),
        hostname: server.hostname().map(std::borrow::ToOwned::to_owned),
        template_id: server.template_id().map(|id| id.to_string()),
        iso_id: server.iso_id().map(|id| id.to_string()),
        notes: server.notes().to_owned(),
        tags: server.tags().iter().cloned().collect(),
        locked: server.is_locked(),
        rescue_enabled: server.rescue_enabled(),
        suspended: server.is_suspended(),
        plan_id: server.plan_id().map(|id| id.to_string()),
        reinstall_limit: server.reinstall_limit(),
        reinstall_count: server.reinstall_count(),
        bandwidth_limit_gb: server.bandwidth_limit().as_gb(),
        bandwidth_used_bytes: server.bandwidth_usage().used_bytes(),
        bandwidth_suspended: server.is_bandwidth_suspended(),
        speed_cap_upload_mbps: caps.upload().as_mbps(),
        speed_cap_download_mbps: caps.download().as_mbps(),
        speed_cap_interface_mbps: caps.interface_speed().as_mbps(),
        self_shutdown: server.self_shutdown().map(|at| SelfShutdownView {
            hour: at.hour(),
            minute: at.minute(),
        }),
        vnc_keymap: server.vnc_keymap().to_owned(),
        advanced: AdvancedView {
            boot_order: advanced
                .boot_order()
                .iter()
                .map(|device| device.as_str().to_owned())
                .collect(),
            cpu_mode: advanced.cpu_mode().as_str().to_owned(),
            cpu_topology: advanced.cpu_topology().map(|topology| {
                vec![
                    topology.sockets(),
                    topology.cores_per_socket(),
                    topology.threads_per_core(),
                ]
            }),
            cpu_pinning: advanced.cpu_pinning().to_vec(),
            numa: advanced.numa().enabled(),
            numa_node: advanced.numa().node(),
            disk_cache: advanced.disk_cache().as_str().to_owned(),
            io_mode: advanced.io_mode().as_str().to_owned(),
            iops_limit: advanced.iops_limit(),
            disk_bandwidth_limit_mbps: advanced.disk_bandwidth_limit_mbps(),
            memory_overcommit_percent: advanced.memory_overcommit().percent(),
            mac_anti_spoofing: advanced.mac_anti_spoofing(),
            cdrom_primary: advanced
                .cdrom(domain_servers::CdRomSlot::Primary)
                .map(|id| id.to_string()),
            cdrom_secondary: advanced
                .cdrom(domain_servers::CdRomSlot::Secondary)
                .map(|id| id.to_string()),
        },
        swap_mb: server.resource_limits().swap_mb(),
        io_weight: server.resource_limits().io_weight(),
        cpu_percent: server.resource_limits().cpu_percent(),
        cpu_threads: server.resource_limits().cpu_threads().map(str::to_owned),
        oom_killer: server.resource_limits().oom_killer(),
        database_limit: server.feature_limits().databases(),
        allocation_limit: server.feature_limits().allocations(),
        backup_limit: server.feature_limits().backups(),
    }
}

fn power_view(record: &PowerActionRecord) -> PowerActionView {
    PowerActionView {
        action: record.action().as_str().to_owned(),
        status: power_status(record.status()),
        requested_by: record.requested_by().to_string(),
        error: record.error().map(std::borrow::ToOwned::to_owned),
    }
}

/// The wire form of a power-action outcome.
fn power_status(status: PowerActionStatus) -> String {
    match status {
        PowerActionStatus::Requested => "requested",
        PowerActionStatus::Completed => "completed",
        PowerActionStatus::Failed => "failed",
    }
    .to_owned()
}

pub(crate) fn parse_server(text: &str) -> Result<ServerId, ApiError> {
    text.parse()
        .map_err(|_| ApiError::bad_request("malformed server id"))
}

fn parse_kind(text: &str) -> Result<ServerKind, ApiError> {
    match text {
        "vm" => Ok(ServerKind::Vm),
        "container" => Ok(ServerKind::Container),
        "game" => Ok(ServerKind::Game),
        other => Err(DomainError::validation("kind", format!("unknown kind `{other}`")).into()),
    }
}

fn parse_action(text: &str) -> Result<PowerAction, ApiError> {
    match text {
        "start" => Ok(PowerAction::Start),
        "stop" => Ok(PowerAction::Stop),
        "restart" => Ok(PowerAction::Restart),
        "kill" => Ok(PowerAction::Kill),
        other => Err(DomainError::validation("action", format!("unknown action `{other}`")).into()),
    }
}

/// `GET /servers/{id}/resources`: the current resource utilization.
///
/// # Errors
///
/// Returns `404` for an invisible server and `503` when the node cannot be
/// reached.
#[utoipa::path(get, path = "/api/v1/servers/{id}/resources", operation_id = "getServerResources", params(("id" = String, description = "The server id")), responses((status = 200, body = StatsMessage), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 503, description = "node unreachable")))]
pub async fn resources(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<StatsMessage>, ApiError> {
    let id = parse_server(&id)?;
    let (server, _) = actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.token_id,
        id,
        &[],
    )
    .await?;
    let provider_id = server
        .provider_id()
        .ok_or_else(|| ApiError::from(DomainError::conflict("the server has no instance yet")))?;
    let instance =
        InstanceRef::parse(server.kind().as_str(), provider_id).map_err(ApiError::from)?;
    let reading = state
        .servers
        .gateway()
        .instance_stats(server.node_id(), &instance)
        .await
        .map_err(ApiError::from)?;
    let display_units = state.settings.current_panel_settings().display_units();
    Ok(Json(StatsMessage {
        cpu_centi: reading.cpu_centi,
        memory_used_mb: reading.memory_used_mb,
        memory_limit_mb: reading.memory_limit_mb,
        memory_limit_display: display_units.format_memory_mb(reading.memory_limit_mb),
        disk_used_bytes: reading.disk_used_bytes,
        rx_bytes: reading.rx_bytes,
        tx_bytes: reading.tx_bytes,
        guest_ip: reading.guest_ip,
    }))
}

/// What the caller may do on one server.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ServerAccessView {
    /// Whether the caller holds every server permission as the owner or an
    /// administrator, rather than through a subuser grant.
    pub full_access: bool,
    /// The server permission names the caller holds, such as `file.read`.
    pub permissions: Vec<String>,
}

/// `GET /servers/{id}/access`: the caller's effective permissions on the
/// server, which the interface uses to hide controls the caller cannot use.
///
/// # Errors
///
/// Returns `404` for an unknown server or one invisible to the caller.
#[utoipa::path(get, path = "/api/v1/servers/{id}/access", operation_id = "getServerAccess", params(("id" = String, description = "The server id")), responses((status = 200, body = ServerAccessView), (status = 401, description = "no session"), (status = 404, description = "not found")))]
pub async fn access(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ServerAccessView>, ApiError> {
    let id = parse_server(&id)?;
    let (_, access) = state.server_access(user.id, &user.permissions, id).await?;

    Ok(Json(ServerAccessView {
        full_access: access.holds_all_permissions(),
        permissions: access.effective_permissions().names(),
    }))
}

/// `PATCH /servers/{id}/limits`: update resource and feature limits.
///
/// # Errors
///
/// Returns `403` without server update, `404` for an unknown server, and
/// `422` for limits outside their allowed range.
#[utoipa::path(patch, path = "/api/v1/servers/{id}/limits", operation_id = "updateServerLimits", request_body = UpdateServerLimits, params(("id" = String, description = "The server id")), responses((status = 200, body = ServerView), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation")))]
pub async fn update_limits(
    actor: http_core::Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<UpdateServerLimits>,
) -> Result<Json<ServerView>, ApiError> {
    actor.require(domain_access::Permission::ServerUpdate)?;
    let id = parse_server(&id)?;
    let mut server = state
        .servers
        .servers()
        .find_by_id(id)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::from(DomainError::not_found("server")))?;
    let current = server.resource_limits().clone();
    let limits = domain_servers::ResourceLimits::new(
        request.swap_mb.unwrap_or(current.swap_mb()),
        request.io_weight.unwrap_or(current.io_weight()),
        request.cpu_percent.unwrap_or(current.cpu_percent()),
        request
            .cpu_threads
            .or_else(|| current.cpu_threads().map(str::to_owned)),
        request.oom_killer.unwrap_or(current.oom_killer()),
    )
    .map_err(ApiError::from)?;
    let features = server.feature_limits();
    let features = domain_servers::FeatureLimits::new(
        request.database_limit.unwrap_or(features.databases()),
        request.allocation_limit.unwrap_or(features.allocations()),
        request.backup_limit.unwrap_or(features.backups()),
    );
    server.set_resource_limits(limits);
    server.set_feature_limits(features);
    state
        .servers
        .servers()
        .update(&server)
        .await
        .map_err(ApiError::from)?;
    http_core::record_admin_audit(
        &state,
        &actor,
        domain_audit::AuditEvent::AdminServerLimitsUpdated,
        domain_audit::AuditSubject::server(server.id(), None),
        Vec::new(),
        serde_json::json!({
            "swap_mb": server.resource_limits().swap_mb(),
            "io_weight": server.resource_limits().io_weight(),
            "cpu_percent": server.resource_limits().cpu_percent(),
            "oom_killer": server.resource_limits().oom_killer(),
            "database_limit": server.feature_limits().databases(),
            "allocation_limit": server.feature_limits().allocations(),
            "backup_limit": server.feature_limits().backups(),
        }),
    )
    .await?;
    Ok(Json(view(&server)))
}

/// One allocation as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AllocationView {
    /// The allocation id.
    pub id: String,
    /// The bound address.
    pub ip: String,
    /// The displayed address, omitting the port when its display is disabled.
    pub address: String,
    /// The bound port.
    pub port: u16,
    /// The server holding it, when bound.
    pub server_id: Option<String>,
    /// The optional operator alias.
    pub alias: Option<String>,
    /// Operator notes.
    pub notes: String,
    /// Whether it is the server's primary allocation.
    pub primary: bool,
    /// Whether an administrator locked it.
    pub locked: bool,
    /// Whether the port is shown publicly.
    pub show_port: bool,
}

impl From<domain_servers::Allocation> for AllocationView {
    fn from(allocation: domain_servers::Allocation) -> Self {
        Self {
            id: allocation.id().to_string(),
            ip: allocation.ip().to_string(),
            address: allocation.display_address(),
            port: allocation.port(),
            server_id: allocation.server_id().map(|id| id.to_string()),
            alias: allocation.alias().map(str::to_owned),
            notes: allocation.notes().to_owned(),
            primary: allocation.is_primary(),
            locked: allocation.is_locked(),
            show_port: allocation.show_port(),
        }
    }
}

/// The node's hostname, used to replace an unspecified allocation bind IP.
async fn node_hostname(state: &AppState, node: NodeId) -> Option<String> {
    state
        .nodes
        .get(node)
        .await
        .ok()
        .map(|node| node.hostname().to_owned())
}

/// A server allocation view with an unspecified bind IP replaced by the node
/// hostname, so the user gets a connectable address instead of `0.0.0.0`.
fn server_allocation_view(allocation: Allocation, hostname: Option<&str>) -> AllocationView {
    let unspecified = allocation.ip().is_unspecified();
    let mut view = AllocationView::from(allocation);
    if unspecified && let Some(hostname) = hostname {
        view.address = if view.show_port {
            format!("{hostname}:{}", view.port)
        } else {
            hostname.to_owned()
        };
    }
    view
}

/// What a caller changes about an allocation.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct UpdateAllocation {
    /// New operator notes.
    pub notes: Option<String>,
    /// Whether this becomes the primary allocation.
    pub primary: Option<bool>,
    /// Whether the port is shown publicly.
    pub show_port: Option<bool>,
    /// New alias.
    pub alias: Option<String>,
}

/// `GET /servers/{id}/allocations`: the server's allocations.
///
/// # Errors
///
/// Returns `404` for an invisible server and `403` without allocation read.
#[utoipa::path(get, path = "/api/v1/servers/{id}/allocations", operation_id = "listServerAllocations", params(("id" = String, description = "The server id"), ServerAllocationQuery), responses((status = 200, body = http_core::PageOf<AllocationView>), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn list_allocations(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<ServerAllocationQuery>,
) -> Result<Json<Page<AllocationView>>, ApiError> {
    let id = parse_server(&id)?;
    let (server, _) = actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.token_id,
        id,
        &[ServerPermission::AllocationRead],
    )
    .await?;
    let ip = text_filter(query.ip.as_deref());
    let alias = text_filter(query.alias.as_deref());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "port",
        &["port", "address", "alias", "id"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let hostname = node_hostname(&state, server.node_id()).await;
    let allocations = state
        .servers
        .servers()
        .list_allocations(server.node_id())
        .await
        .map_err(ApiError::from)?
        .into_iter()
        .filter(|allocation| allocation.server_id() == Some(server.id()))
        .map(|allocation| server_allocation_view(allocation, hostname.as_deref()))
        .filter(|view| text_matches(&view.ip, ip.as_deref()))
        .filter(|view| {
            alias.as_deref().is_none_or(|needle| {
                view.alias
                    .as_deref()
                    .is_some_and(|value| text_matches(value, Some(needle)))
            })
        })
        .collect::<Vec<_>>();
    let mut views = allocations;
    sort_strings(&mut views, direction, |view| match sort {
        "address" => view.address.clone(),
        "alias" => view.alias.clone().unwrap_or_default(),
        "id" => view.id.clone(),
        _ => format!("{:05}", view.port),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!(
            "{} {}",
            view.address,
            view.alias.clone().unwrap_or_default()
        )
    })))
}

/// `POST /servers/{id}/allocations`: claim a free allocation.
///
/// # Errors
///
/// Returns `403` when client allocations are disabled, `409` at the limit or
/// when no free allocation exists, `404` for an invisible server, and `429`
/// when the server exceeds its allocation creation allowance.
#[expect(
    clippy::too_many_lines,
    reason = "the handler validates limits, filters or creates an allocation, and binds it in one flow"
)]
#[utoipa::path(post, path = "/api/v1/servers/{id}/allocations", operation_id = "addServerAllocation", params(("id" = String, description = "The server id")), responses((status = 201, body = AllocationView), (status = 403, description = "refused"), (status = 409, description = "conflict"), (status = 429, description = "rate limited")))]
pub async fn add_allocation(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<(StatusCode, Json<AllocationView>), ApiError> {
    state
        .effective_features()
        .require_allocations()
        .map_err(ApiError::from)?;
    let id = parse_server(&id)?;
    let (server, access) = state.server_access(user.id, &user.permissions, id).await?;
    let authorized = access.allows(ServerPermission::AllocationCreate);
    state.check_rate_limit(
        http_core::RateLimitAction::AllocationCreate,
        http_core::RateLimitSubject::Server(server.id()),
        user.id,
        authorized,
    )?;
    access
        .require(ServerPermission::AllocationCreate)
        .map_err(ApiError::from)?;
    let all = state
        .servers
        .servers()
        .list_allocations(server.node_id())
        .await
        .map_err(ApiError::from)?;
    let held = all
        .iter()
        .filter(|allocation| allocation.server_id() == Some(server.id()))
        .count();
    let limit = server.feature_limits().allocations();
    if limit == 0 || held >= limit as usize {
        return Err(ApiError::from(DomainError::conflict(
            "the allocation limit is reached",
        )));
    }
    let settings = state.settings.current_panel_settings();
    let range = settings.allocation_port_range();
    let mut free = all
        .iter()
        .filter(|allocation| allocation.is_free() && range.contains(allocation.port()))
        .min_by_key(|allocation| allocation.port())
        .cloned();
    if free.is_none() && settings.allocation_creation_enabled() {
        let ip = all
            .iter()
            .find(|allocation| allocation.server_id() == Some(server.id()))
            .or_else(|| {
                all.iter()
                    .find(|allocation| allocation.node_id() == server.node_id())
            })
            .map(Allocation::ip);
        if let Some(ip) = ip {
            let used_ports: std::collections::BTreeSet<u16> = all
                .iter()
                .filter(|allocation| allocation.ip() == ip)
                .map(Allocation::port)
                .collect();
            if let Some(port) =
                (range.start()..=range.end()).find(|port| !used_ports.contains(port))
            {
                let allocation = Allocation::new(AllocationId::new(), server.node_id(), ip, port);
                state
                    .servers
                    .servers()
                    .create_allocation(&allocation)
                    .await
                    .map_err(ApiError::from)?;
                free = Some(allocation);
            }
        }
    }
    let free = free
        .ok_or_else(|| ApiError::from(DomainError::conflict("no free allocation on the node")))?;
    state
        .servers
        .servers()
        .bind_allocation(free.id(), server.id())
        .await
        .map_err(ApiError::from)?;
    let mut bound = state
        .servers
        .servers()
        .find_allocation(free.id())
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::from(DomainError::not_found("allocation")))?;
    if held == 0 {
        bound.set_primary(true);
        state
            .servers
            .servers()
            .update_allocation(&bound)
            .await
            .map_err(ApiError::from)?;
    }
    http_core::record_server_activity(
        &state,
        &user.audit(),
        domain_audit::AuditEvent::ServerAllocationCreate,
        server.id(),
        serde_json::json!({ "allocation": bound.id().to_string() }),
    )
    .await?;
    let hostname = node_hostname(&state, server.node_id()).await;
    Ok((
        StatusCode::CREATED,
        Json(server_allocation_view(bound, hostname.as_deref())),
    ))
}

/// `PATCH /servers/{id}/allocations/{allocation}`: edit notes, primary, or
/// port visibility.
///
/// # Errors
///
/// Returns `403` without allocation update, `404` for a foreign allocation,
/// and `409` when a locked allocation is changed without node update.
#[utoipa::path(patch, path = "/api/v1/servers/{id}/allocations/{allocation}", operation_id = "updateServerAllocation", request_body = UpdateAllocation, params(("id" = String, description = "The server id"), ("allocation" = String, description = "The allocation id")), responses((status = 200, body = AllocationView), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn update_allocation(
    user: CurrentUser,
    State(state): State<AppState>,
    Path((id, allocation_id)): Path<(String, String)>,
    Json(request): Json<UpdateAllocation>,
) -> Result<Json<AllocationView>, ApiError> {
    let id = parse_server(&id)?;
    let allocation_id: leaf_kernel::id::AllocationId = allocation_id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed allocation id"))?;
    let may_manage = user.allows(domain_access::Permission::NodeUpdate);
    let (server, actor) = actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.token_id,
        id,
        &[ServerPermission::AllocationUpdate],
    )
    .await?;
    let mut allocation = state
        .servers
        .servers()
        .find_allocation(allocation_id)
        .await
        .map_err(ApiError::from)?
        .filter(|allocation| allocation.server_id() == Some(server.id()))
        .ok_or_else(|| ApiError::from(DomainError::not_found("allocation")))?;
    if allocation.is_locked() && !may_manage {
        return Err(ApiError::forbidden());
    }
    if let Some(notes) = request.notes {
        allocation.set_notes(notes);
    }
    if let Some(alias) = request.alias {
        let alias = alias.trim();
        allocation.set_alias(if alias.is_empty() {
            None
        } else {
            Some(alias.to_owned())
        });
    }
    if let Some(show) = request.show_port {
        allocation.set_show_port(show);
    }
    if request.primary == Some(true) {
        for mut other in state
            .servers
            .servers()
            .list_allocations(server.node_id())
            .await
            .map_err(ApiError::from)?
            .into_iter()
            .filter(|other| other.server_id() == Some(server.id()) && other.id() != allocation.id())
        {
            if other.is_primary() {
                other.set_primary(false);
                state
                    .servers
                    .servers()
                    .update_allocation(&other)
                    .await
                    .map_err(ApiError::from)?;
            }
        }
        allocation.set_primary(true);
    } else if request.primary == Some(false) {
        allocation.set_primary(false);
    }
    state
        .servers
        .servers()
        .update_allocation(&allocation)
        .await
        .map_err(ApiError::from)?;
    http_core::record_server_activity(
        &state,
        &actor.audit,
        domain_audit::AuditEvent::ServerAllocationUpdate,
        server.id(),
        serde_json::json!({ "allocation": allocation.id().to_string() }),
    )
    .await?;
    let hostname = node_hostname(&state, server.node_id()).await;
    Ok(Json(server_allocation_view(
        allocation,
        hostname.as_deref(),
    )))
}

/// `DELETE /servers/{id}/allocations/{allocation}`: release an allocation.
///
/// # Errors
///
/// Returns `409` for the last allocation, `403` for a locked allocation
/// without node update, and `404` for a foreign allocation.
#[utoipa::path(delete, path = "/api/v1/servers/{id}/allocations/{allocation}", operation_id = "releaseServerAllocation", params(("id" = String, description = "The server id"), ("allocation" = String, description = "The allocation id")), responses((status = 204, description = "released"), (status = 403, description = "refused"), (status = 409, description = "conflict")))]
pub async fn release_allocation(
    user: CurrentUser,
    State(state): State<AppState>,
    Path((id, allocation_id)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    let id = parse_server(&id)?;
    let allocation_id: leaf_kernel::id::AllocationId = allocation_id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed allocation id"))?;
    let may_manage = user.allows(domain_access::Permission::NodeUpdate);
    let (server, actor) = actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.token_id,
        id,
        &[ServerPermission::AllocationDelete],
    )
    .await?;
    let all: Vec<domain_servers::Allocation> = state
        .servers
        .servers()
        .list_allocations(server.node_id())
        .await
        .map_err(ApiError::from)?
        .into_iter()
        .filter(|allocation| allocation.server_id() == Some(server.id()))
        .collect();
    let target = all
        .iter()
        .find(|allocation| allocation.id() == allocation_id)
        .cloned()
        .ok_or_else(|| ApiError::from(DomainError::not_found("allocation")))?;
    if all.len() <= 1 {
        return Err(ApiError::from(DomainError::conflict(
            "a server must keep at least one allocation",
        )));
    }
    if target.is_locked() && !may_manage {
        return Err(ApiError::forbidden());
    }
    let was_primary = target.is_primary();
    state
        .servers
        .servers()
        .release_allocation(allocation_id)
        .await
        .map_err(ApiError::from)?;
    if was_primary {
        let mut remaining: Vec<domain_servers::Allocation> = all
            .into_iter()
            .filter(|allocation| allocation.id() != allocation_id)
            .collect();
        remaining.sort_by_key(domain_servers::Allocation::id);
        if let Some(mut promoted) = remaining.into_iter().next() {
            promoted.set_primary(true);
            state
                .servers
                .servers()
                .update_allocation(&promoted)
                .await
                .map_err(ApiError::from)?;
        }
    }
    http_core::record_server_activity(
        &state,
        &actor.audit,
        domain_audit::AuditEvent::ServerAllocationDelete,
        server.id(),
        serde_json::json!({ "allocation": allocation_id.to_string() }),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The install output of one server.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct InstallLogsView {
    /// The latest install output.
    pub logs: String,
}

/// What an administrator posts to mark a server installed or uninstalled.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct InstallStateRequest {
    /// Whether the server is installed.
    pub installed: bool,
}

/// What a caller posts to upload a server icon.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct IconRequest {
    /// The icon data.
    pub icon: String,
}

/// What an administrator posts to toggle install scripts.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SkipScriptsRequest {
    /// Whether install scripts are skipped.
    pub skip: bool,
}

/// What an administrator posts to replace Docker labels.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct LabelsRequest {
    /// The labels.
    pub labels: std::collections::BTreeMap<String, String>,
}

/// The lookup filters of `GET /servers/lookup`.
#[derive(Debug, Clone, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct LookupQuery {
    /// Match the short identifier.
    pub short_id: Option<String>,
    /// Match the external identifier.
    pub external_id: Option<String>,
}

/// `GET /servers/{id}/install-logs`: the node's install output.
///
/// # Errors
///
/// Returns `403` without server update and `404` for an unknown server.
#[utoipa::path(get, path = "/api/v1/servers/{id}/install-logs", operation_id = "getServerInstallLogs", params(("id" = String, description = "The server id")), responses((status = 200, body = InstallLogsView), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn install_logs(
    actor: http_core::Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<InstallLogsView>, ApiError> {
    actor.require(domain_access::Permission::ServerUpdate)?;
    let id = parse_server(&id)?;
    let server = state
        .servers
        .servers()
        .find_by_id(id)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::from(DomainError::not_found("server")))?;
    let provider_id = server
        .provider_id()
        .ok_or_else(|| ApiError::from(DomainError::conflict("the server has no instance yet")))?;
    let instance =
        InstanceRef::parse(server.kind().as_str(), provider_id).map_err(ApiError::from)?;
    let logs = state
        .servers
        .gateway()
        .install_logs(server.node_id(), &instance)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(InstallLogsView { logs }))
}

/// `POST /servers/{id}/install-state`: mark a server installed or uninstalled.
///
/// # Errors
///
/// Returns `403` without server update and `404` for an unknown server.
#[utoipa::path(post, path = "/api/v1/servers/{id}/install-state", operation_id = "setServerInstallState", request_body = InstallStateRequest, params(("id" = String, description = "The server id")), responses((status = 200, body = ServerView), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn set_install_state(
    actor: http_core::Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<InstallStateRequest>,
) -> Result<Json<ServerView>, ApiError> {
    actor.require(domain_access::Permission::ServerUpdate)?;
    let id = parse_server(&id)?;
    let mut server = state
        .servers
        .servers()
        .find_by_id(id)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::from(DomainError::not_found("server")))?;
    server.set_installed(request.installed, state.clock.now());
    state
        .servers
        .servers()
        .update(&server)
        .await
        .map_err(ApiError::from)?;
    http_core::record_admin_audit(
        &state,
        &actor,
        domain_audit::AuditEvent::AdminServerInstallStateUpdated,
        domain_audit::AuditSubject::server(server.id(), None),
        Vec::new(),
        serde_json::json!({ "installed": request.installed }),
    )
    .await?;
    Ok(Json(view(&server)))
}

/// `POST /servers/{id}/icon`: set the server icon.
///
/// # Errors
///
/// Returns `403` without icon permission and `404` for an invisible server.
#[utoipa::path(post, path = "/api/v1/servers/{id}/icon", operation_id = "uploadServerIcon", request_body = IconRequest, params(("id" = String, description = "The server id")), responses((status = 200, body = ServerView), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn upload_icon(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<IconRequest>,
) -> Result<Json<ServerView>, ApiError> {
    if request.icon.trim().is_empty() {
        return Err(ApiError::from(DomainError::validation("icon", "blank")));
    }
    let id = parse_server(&id)?;
    let (mut server, actor) = actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.token_id,
        id,
        &[ServerPermission::SettingsChangeIcon],
    )
    .await?;
    state
        .servers
        .ensure_operable(&server)
        .await
        .map_err(ApiError::from)?;
    server.set_icon(Some(request.icon));
    state
        .servers
        .servers()
        .update(&server)
        .await
        .map_err(ApiError::from)?;
    http_core::record_server_activity(
        &state,
        &actor.audit,
        domain_audit::AuditEvent::ServerIconUpdate,
        server.id(),
        serde_json::json!({}),
    )
    .await?;
    Ok(Json(view(&server)))
}

/// `DELETE /servers/{id}/icon`: remove the server icon.
///
/// # Errors
///
/// Returns `403` without icon permission and `404` for an invisible server.
#[utoipa::path(delete, path = "/api/v1/servers/{id}/icon", operation_id = "removeServerIcon", params(("id" = String, description = "The server id")), responses((status = 200, body = ServerView), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn remove_icon(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ServerView>, ApiError> {
    let id = parse_server(&id)?;
    let (mut server, actor) = actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.token_id,
        id,
        &[ServerPermission::SettingsChangeIcon],
    )
    .await?;
    state
        .servers
        .ensure_operable(&server)
        .await
        .map_err(ApiError::from)?;
    server.set_icon(None);
    state
        .servers
        .servers()
        .update(&server)
        .await
        .map_err(ApiError::from)?;
    http_core::record_server_activity(
        &state,
        &actor.audit,
        domain_audit::AuditEvent::ServerIconDelete,
        server.id(),
        serde_json::json!({}),
    )
    .await?;
    Ok(Json(view(&server)))
}

/// `PATCH /servers/{id}/skip-install-scripts`: toggle install scripts.
///
/// # Errors
///
/// Returns `403` without server update and `404` for an unknown server.
#[utoipa::path(patch, path = "/api/v1/servers/{id}/skip-install-scripts", operation_id = "setServerSkipInstallScripts", request_body = SkipScriptsRequest, params(("id" = String, description = "The server id")), responses((status = 200, body = ServerView), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn set_skip_install_scripts(
    actor: http_core::Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<SkipScriptsRequest>,
) -> Result<Json<ServerView>, ApiError> {
    actor.require(domain_access::Permission::ServerUpdate)?;
    let id = parse_server(&id)?;
    let mut server = state
        .servers
        .servers()
        .find_by_id(id)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::from(DomainError::not_found("server")))?;
    server.set_skip_install_scripts(request.skip);
    state
        .servers
        .servers()
        .update(&server)
        .await
        .map_err(ApiError::from)?;
    http_core::record_admin_audit(
        &state,
        &actor,
        domain_audit::AuditEvent::AdminServerSkipScriptsUpdated,
        domain_audit::AuditSubject::server(server.id(), None),
        Vec::new(),
        serde_json::json!({ "skip": request.skip }),
    )
    .await?;
    Ok(Json(view(&server)))
}

/// `PATCH /servers/{id}/labels`: replace Docker labels.
///
/// # Errors
///
/// Returns `403` without server update and `404` for an unknown server.
#[utoipa::path(patch, path = "/api/v1/servers/{id}/labels", operation_id = "setServerLabels", request_body = LabelsRequest, params(("id" = String, description = "The server id")), responses((status = 200, body = ServerView), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn set_labels(
    actor: http_core::Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<LabelsRequest>,
) -> Result<Json<ServerView>, ApiError> {
    actor.require(domain_access::Permission::ServerUpdate)?;
    let id = parse_server(&id)?;
    let mut server = state
        .servers
        .servers()
        .find_by_id(id)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::from(DomainError::not_found("server")))?;
    server.set_docker_labels(request.labels);
    state
        .servers
        .servers()
        .update(&server)
        .await
        .map_err(ApiError::from)?;
    http_core::record_admin_audit(
        &state,
        &actor,
        domain_audit::AuditEvent::AdminServerLabelsUpdated,
        domain_audit::AuditSubject::server(server.id(), None),
        Vec::new(),
        serde_json::json!({}),
    )
    .await?;
    Ok(Json(view(&server)))
}

/// `GET /servers/lookup`: find a server by short or external identifier.
///
/// # Errors
///
/// Returns `403` without server list and `404` when no server matches.
#[utoipa::path(get, path = "/api/v1/servers/lookup", operation_id = "lookupServer", params(LookupQuery), responses((status = 200, body = ServerView), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn lookup(
    actor: http_core::Actor,
    State(state): State<AppState>,
    Query(query): Query<LookupQuery>,
) -> Result<Json<ServerView>, ApiError> {
    actor.require(domain_access::Permission::ServerList)?;
    let servers = state
        .servers
        .servers()
        .list()
        .await
        .map_err(ApiError::from)?;
    let found = servers.into_iter().find(|server| {
        query
            .short_id
            .as_deref()
            .is_some_and(|short| server.short_id() == short)
            || query
                .external_id
                .as_deref()
                .is_some_and(|external| server.external_id() == Some(external))
    });
    found
        .map(|server| Json(view(&server)))
        .ok_or_else(|| ApiError::from(DomainError::not_found("server")))
}

/// What a caller submits to the server console.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CommandRequest {
    /// The command line.
    pub command: String,
}

/// The console output produced by a command.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CommandView {
    /// The captured output.
    pub output: String,
}

/// `POST /servers/{id}/commands`: submit one console command.
///
/// # Errors
///
/// Returns `403` without console permission, `404` for an invisible server,
/// and `502` when the server is not running or the node fails.
#[utoipa::path(post, path = "/api/v1/servers/{id}/commands", operation_id = "sendServerCommand", request_body = CommandRequest, params(("id" = String, description = "The server id")), responses((status = 200, body = CommandView), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 502, description = "bad gateway")))]
pub async fn send_command(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<CommandRequest>,
) -> Result<Json<CommandView>, ApiError> {
    if request.command.trim().is_empty() {
        return Err(ApiError::from(DomainError::validation("command", "blank")));
    }
    let id = parse_server(&id)?;
    let (server, actor) = actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.token_id,
        id,
        &[ServerPermission::ControlConsole],
    )
    .await?;
    if server.status() != domain_servers::ServerStatus::Running {
        return Err(ApiError::bad_gateway("the server is not running"));
    }
    let instance = InstanceRef::parse(
        server.kind().as_str(),
        server
            .provider_id()
            .ok_or_else(|| ApiError::bad_gateway("the server has no instance yet"))?,
    )
    .map_err(ApiError::from)?;
    let (input_tx, input_rx) = tokio::sync::mpsc::unbounded_channel();
    let (output_tx, mut output_rx) = tokio::sync::mpsc::unbounded_channel();
    let servers = Arc::clone(&state.servers);
    let node = server.node_id();
    let pump = tokio::spawn(async move {
        servers
            .gateway()
            .open_console(node, &instance, input_rx, output_tx)
            .await
    });
    let _ = input_tx.send(domain_nodes::gateway::ConsoleFrame::Input(
        format!("{}\n", request.command).into_bytes(),
    ));
    let mut output = String::new();
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(150);
    while let Ok(Some(frame)) = tokio::time::timeout_at(deadline, output_rx.recv()).await {
        if let domain_nodes::gateway::ConsoleFrame::Output(bytes) = frame {
            output.push_str(&String::from_utf8_lossy(&bytes));
        }
    }
    drop(input_tx);
    let _ = tokio::time::timeout(std::time::Duration::from_millis(200), pump).await;
    http_core::record_server_activity(
        &state,
        &actor.audit,
        domain_audit::AuditEvent::ServerConsoleCommand,
        server.id(),
        serde_json::json!({ "command": request.command }),
    )
    .await?;
    Ok(Json(CommandView { output }))
}

/// `GET /servers/{id}/commands/history`: recent submitted commands.
///
/// # Errors
///
/// Returns `403` without console permission and `404` for an invisible server.
#[utoipa::path(get, path = "/api/v1/servers/{id}/commands/history", operation_id = "listServerCommandHistory", params(("id" = String, description = "The server id"), CommandHistoryQuery), responses((status = 200, body = http_core::PageOf<String>), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn command_history(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<CommandHistoryQuery>,
) -> Result<Json<Page<String>>, ApiError> {
    let id = parse_server(&id)?;
    let (server, _) = actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.token_id,
        id,
        &[ServerPermission::ControlConsole],
    )
    .await?;
    let filter = text_filter(query.command.as_deref());
    let _ = resolve_sort(query.sort.as_deref(), "command", &["command"])?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let records = state
        .audit
        .query_activity(
            &domain_audit::ActivityQuery {
                event: Some(domain_audit::AuditEvent::ServerConsoleCommand),
                server_id: Some(server.id()),
                ..domain_audit::ActivityQuery::default()
            },
            &domain_audit::ActivityScope::Server {
                server_id: server.id(),
                see_ip: false,
            },
        )
        .await
        .map_err(ApiError::from)?;
    let mut commands: Vec<String> = records
        .entries()
        .iter()
        .filter_map(|record| {
            record
                .properties()
                .get("command")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        })
        .filter(|command| text_matches(command, filter.as_deref()))
        .collect();
    if commands.len() > 50 {
        commands = commands.split_off(commands.len() - 50);
    }
    sort_strings(&mut commands, direction, Clone::clone);
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(commands, Clone::clone)))
}

/// What an administrator posts to start a server transfer.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct TransferStartRequest {
    /// The target node id.
    pub target_node: String,
    /// The target allocation ids to reserve.
    #[serde(default)]
    pub allocations: Vec<String>,
    /// The backup identifiers to move.
    #[serde(default)]
    pub backups: Vec<String>,
}

/// One transfer as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct TransferView {
    /// The transfer id.
    pub id: String,
    /// The server being transferred.
    pub server_id: String,
    /// The source node.
    pub source_node: String,
    /// The target node.
    pub target_node: String,
    /// The transfer status.
    pub status: String,
    /// The failure reason, when failed.
    pub error: Option<String>,
    /// The reserved target allocations.
    pub allocations: Vec<String>,
    /// The requested backups.
    pub backups: Vec<String>,
    /// When the transfer started.
    pub created_at: String,
    /// When the transfer finished.
    pub finished_at: Option<String>,
}

impl From<domain_servers::Transfer> for TransferView {
    fn from(transfer: domain_servers::Transfer) -> Self {
        Self {
            id: transfer.id().to_string(),
            server_id: transfer.server_id().to_string(),
            source_node: transfer.source_node().to_string(),
            target_node: transfer.target_node().to_string(),
            status: transfer.status().as_str().to_owned(),
            error: transfer.error().map(str::to_owned),
            allocations: transfer
                .allocations()
                .iter()
                .map(ToString::to_string)
                .collect(),
            backups: transfer.backups().to_vec(),
            created_at: transfer.created_at().to_string(),
            finished_at: transfer.finished_at().map(|at| at.to_string()),
        }
    }
}

/// `POST /servers/{id}/transfer`: start a node transfer.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `406` without target capacity, and
/// `409` when the server is busy.
#[utoipa::path(post, path = "/api/v1/servers/{id}/transfer", operation_id = "startServerTransfer", request_body = TransferStartRequest, params(("id" = String, description = "The server id")), responses((status = 202, body = TransferView), (status = 403, description = "refused"), (status = 406, description = "no capacity"), (status = 409, description = "conflict")))]
pub async fn start_transfer(
    actor: http_core::Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<TransferStartRequest>,
) -> Result<(StatusCode, Json<TransferView>), ApiError> {
    actor.require(domain_access::Permission::ServerUpdate)?;
    let id = parse_server(&id)?;
    let is_admin = actor.is_admin();
    let (_, app_actor) = actor_for_server(
        &state,
        actor.user_id,
        actor.permissions,
        is_admin,
        actor.token_id,
        id,
        &[],
    )
    .await?;
    let target_node: NodeId = request
        .target_node
        .parse()
        .map_err(|_| ApiError::bad_request("malformed node id"))?;
    let allocations = request
        .allocations
        .iter()
        .map(|text| {
            text.parse()
                .map_err(|_| ApiError::bad_request("malformed allocation id"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let transfer = state
        .transfers
        .start(
            &app_actor,
            id,
            app_servers::transfer::TransferRequest {
                target_node,
                allocations,
                backups: request.backups,
            },
        )
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::ACCEPTED, Json(transfer.into())))
}

/// `GET /servers/{id}/transfer`: the active or latest transfer.
///
/// # Errors
///
/// Returns `404` for an invisible server or when no transfer exists.
#[utoipa::path(get, path = "/api/v1/servers/{id}/transfer", operation_id = "getServerTransfer", params(("id" = String, description = "The server id")), responses((status = 200, body = TransferView), (status = 404, description = "not found")))]
pub async fn get_transfer(
    actor: http_core::Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<TransferView>, ApiError> {
    let id = parse_server(&id)?;
    let is_admin = actor.is_admin();
    let (_, _) = actor_for_server(
        &state,
        actor.user_id,
        actor.permissions,
        is_admin,
        actor.token_id,
        id,
        &[],
    )
    .await?;
    if let Some(transfer) = state
        .transfer_repo
        .active_for_server(id)
        .await
        .map_err(ApiError::from)?
    {
        return Ok(Json(transfer.into()));
    }
    let latest = state
        .transfer_repo
        .list()
        .await
        .map_err(ApiError::from)?
        .into_iter()
        .filter(|transfer| transfer.server_id() == id)
        .max_by_key(domain_servers::Transfer::created_at);
    latest
        .map(|transfer| Json(transfer.into()))
        .ok_or_else(|| ApiError::from(DomainError::not_found("transfer")))
}

/// `DELETE /servers/{id}/transfer`: cancel an active transfer.
///
/// # Errors
///
/// Returns `406` when no transfer is active.
#[utoipa::path(delete, path = "/api/v1/servers/{id}/transfer", operation_id = "cancelServerTransfer", params(("id" = String, description = "The server id")), responses((status = 200, body = TransferView), (status = 406, description = "no active transfer")))]
pub async fn cancel_transfer(
    actor: http_core::Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<TransferView>, ApiError> {
    actor.require(domain_access::Permission::ServerUpdate)?;
    let id = parse_server(&id)?;
    let is_admin = actor.is_admin();
    let (_, app_actor) = actor_for_server(
        &state,
        actor.user_id,
        actor.permissions,
        is_admin,
        actor.token_id,
        id,
        &[],
    )
    .await?;
    let transfer = state
        .transfers
        .cancel(&app_actor, id)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(transfer.into()))
}

/// What an administrator posts to start a batch transfer.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct BatchStartRequest {
    /// The target node id.
    pub target_node: String,
    /// The servers to move.
    pub servers: Vec<String>,
    /// Backup identifiers to move, keyed by server id.
    #[serde(default)]
    pub backups: BTreeMap<String, Vec<String>>,
}

/// One batch item as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct BatchItemView {
    /// The server id.
    pub server_id: String,
    /// The item status.
    pub status: String,
    /// Whether the server was running before the batch.
    pub was_running: bool,
    /// The failure reason.
    pub error: Option<String>,
}

/// One batch transfer as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct BatchView {
    /// The batch id.
    pub id: String,
    /// The source node.
    pub source_node: String,
    /// The target node.
    pub target_node: String,
    /// The batch status.
    pub status: String,
    /// The items.
    pub items: Vec<BatchItemView>,
}

impl From<domain_servers::TransferBatch> for BatchView {
    fn from(batch: domain_servers::TransferBatch) -> Self {
        Self {
            id: batch.id().to_string(),
            source_node: batch.source_node().to_string(),
            target_node: batch.target_node().to_string(),
            status: batch.status().as_str().to_owned(),
            items: batch
                .items()
                .iter()
                .map(|item| BatchItemView {
                    server_id: item.server_id.to_string(),
                    status: item.status.as_str().to_owned(),
                    was_running: item.was_running,
                    error: item.error.clone(),
                })
                .collect(),
        }
    }
}

/// `POST /nodes/{id}/transfer-batches`: start a batch transfer.
///
/// # Errors
///
/// Returns `406` without aggregate target capacity and `409` on a conflicting
/// batch.
#[utoipa::path(post, path = "/api/v1/nodes/{id}/transfer-batches", operation_id = "startTransferBatch", request_body = BatchStartRequest, params(("id" = String, description = "The source node id")), responses((status = 202, body = BatchView), (status = 406, description = "no capacity"), (status = 409, description = "conflict")))]
pub async fn start_batch(
    actor: http_core::Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<BatchStartRequest>,
) -> Result<(StatusCode, Json<BatchView>), ApiError> {
    actor.require(domain_access::Permission::NodeUpdate)?;
    let source_node: NodeId = id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed node id"))?;
    let target_node: NodeId = request
        .target_node
        .parse()
        .map_err(|_| ApiError::bad_request("malformed node id"))?;
    let servers = request
        .servers
        .iter()
        .map(|text| {
            text.parse()
                .map_err(|_| ApiError::bad_request("malformed server id"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let backups = request
        .backups
        .iter()
        .map(|(server, backups)| {
            let server: ServerId = server
                .parse()
                .map_err(|_| ApiError::bad_request("malformed server id"))?;
            Ok((server, backups.clone()))
        })
        .collect::<Result<BTreeMap<_, _>, ApiError>>()?;
    let is_admin = actor.is_admin();
    let (_, app_actor) = actor_for_server(
        &state,
        actor.user_id,
        actor.permissions,
        is_admin,
        actor.token_id,
        servers
            .first()
            .copied()
            .ok_or_else(|| ApiError::bad_request("at least one server is required"))?,
        &[],
    )
    .await?;
    let batch = state
        .transfers
        .start_batch(
            &app_actor,
            source_node,
            app_servers::transfer::BatchRequest {
                target_node,
                servers,
                backups,
            },
        )
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::ACCEPTED, Json(batch.into())))
}

/// `GET /nodes/{id}/transfer-batches`: batches touching a node.
///
/// # Errors
///
/// Returns `403` without node view.
#[utoipa::path(get, path = "/api/v1/nodes/{id}/transfer-batches", operation_id = "listTransferBatches", params(("id" = String, description = "The node id"), BatchListQuery), responses((status = 200, body = http_core::PageOf<BatchView>), (status = 403, description = "refused")))]
pub async fn list_batches(
    actor: http_core::Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<BatchListQuery>,
) -> Result<Json<Page<BatchView>>, ApiError> {
    actor.require(domain_access::Permission::NodeView)?;
    let node: NodeId = id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed node id"))?;
    let status = text_filter(query.status.as_deref());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "status",
        &["status", "id", "source_node", "target_node"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let timeout = state
        .settings
        .current_panel_settings()
        .transfer_batch_timeout_minutes();
    let _ = state.transfers.expire_batches(timeout).await;
    let batches = state
        .transfers
        .list_batches(Some(node))
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<BatchView> = batches
        .into_iter()
        .map(BatchView::from)
        .filter(|view| text_matches(&view.status, status.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "id" => view.id.clone(),
        "source_node" => view.source_node.clone(),
        "target_node" => view.target_node.clone(),
        _ => view.status.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!("{} {}", view.status, view.id)
    })))
}

/// `DELETE /transfer-batches/{id}`: cancel a batch transfer.
///
/// # Errors
///
/// Returns `406` when the batch is not active.
#[utoipa::path(delete, path = "/api/v1/transfer-batches/{id}", operation_id = "cancelTransferBatch", params(("id" = String, description = "The batch id")), responses((status = 200, body = BatchView), (status = 406, description = "not active")))]
pub async fn cancel_batch(
    actor: http_core::Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<BatchView>, ApiError> {
    actor.require(domain_access::Permission::NodeUpdate)?;
    let batch_id: leaf_kernel::id::TransferBatchId = id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed batch id"))?;
    let app_actor = app_servers::Actor {
        user_id: actor.user_id,
        is_admin: actor.is_admin(),
        organizations: Vec::new(),
        allowed_nodes: None,
        server_access: None,
        access_token: actor.token_id,
        audit: actor.audit(),
    };
    let batch = state
        .transfers
        .cancel_batch(&app_actor, batch_id)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(batch.into()))
}
/// Build the server router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/servers", route_get(list).post(create))
        .route(
            "/api/v1/servers/{id}",
            route_get(get).patch(update).delete(remove),
        )
        .route(
            "/api/v1/servers/{id}/power-actions",
            route_get(power_history).post(power),
        )
        .route("/api/v1/servers/{id}/transfers", post(transfer))
        .route(
            "/api/v1/servers/{id}/transfer",
            route_get(get_transfer)
                .post(start_transfer)
                .delete(cancel_transfer),
        )
        .route(
            "/api/v1/nodes/{id}/transfer-batches",
            route_get(list_batches).post(start_batch),
        )
        .route(
            "/api/v1/transfer-batches/{id}",
            axum::routing::delete(cancel_batch),
        )
        .route("/api/v1/servers/{id}/stats/stream", route_get(stats_stream))
        .route("/api/v1/servers/{id}/addresses", route_get(addresses))
        .route("/api/v1/servers/{id}/resources", route_get(resources))
        .route("/api/v1/servers/{id}/access", route_get(access))
        .route(
            "/api/v1/servers/{id}/allocations",
            route_get(list_allocations).post(add_allocation),
        )
        .route(
            "/api/v1/servers/{id}/allocations/{allocation}",
            axum::routing::patch(update_allocation).delete(release_allocation),
        )
        .route("/api/v1/servers/{id}/console", route_get(console))
        .route(
            "/api/v1/servers/{id}/commands",
            axum::routing::post(send_command),
        )
        .route(
            "/api/v1/servers/{id}/commands/history",
            route_get(command_history),
        )
        .route("/api/v1/servers/lookup", route_get(lookup))
        .route("/api/v1/servers/{id}/install-logs", route_get(install_logs))
        .route(
            "/api/v1/servers/{id}/install-state",
            axum::routing::post(set_install_state),
        )
        .route(
            "/api/v1/servers/{id}/icon",
            axum::routing::post(upload_icon).delete(remove_icon),
        )
        .route(
            "/api/v1/servers/{id}/skip-install-scripts",
            axum::routing::patch(set_skip_install_scripts),
        )
        .route(
            "/api/v1/servers/{id}/labels",
            axum::routing::patch(set_labels),
        )
        .route("/api/v1/admin/servers", route_get(admin_list))
        .route(
            "/api/v1/servers/{id}/limits",
            axum::routing::patch(update_limits),
        )
        .merge(lifecycle::router())
        .merge(startup::router())
        .merge(configuration::router())
        .merge(console::router())
        .merge(schedules::router())
}

/// The `OpenAPI` paths this crate owns.
#[must_use]
#[expect(
    clippy::too_many_lines,
    reason = "the OpenAPI document lists every route this crate owns"
)]
pub fn document() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(
        paths(
            list,
            admin_list,
            create,
            get,
            addresses,
            update,
            update_limits,
            resources,
            access,
            list_allocations,
            add_allocation,
            update_allocation,
            release_allocation,
            remove,
            lookup,
            send_command,
            command_history,
            install_logs,
            set_install_state,
            upload_icon,
            remove_icon,
            set_skip_install_scripts,
            set_labels,
            power,
            power_history,
            transfer,
            start_transfer,
            get_transfer,
            stats_stream,
            console,
            cancel_transfer,
            start_batch,
            list_batches,
            cancel_batch,
            lifecycle::rebuild,
            lifecycle::reinstall,
            lifecycle::clone,
            lifecycle::rescue,
            lifecycle::disable_rescue,
            lifecycle::set_lock,
            lifecycle::set_hostname,
            lifecycle::set_root_password,
            lifecycle::set_notes,
            lifecycle::set_configuration,
            lifecycle::resize,
            lifecycle::upgrade_plan,
            lifecycle::migrate,
            lifecycle::migrate_disk,
            lifecycle::set_self_shutdown,
            lifecycle::suspend,
            lifecycle::unsuspend,
            lifecycle::attach_iso,
            lifecycle::detach_iso,
            console::get_keymap,
            console::set_keymap,
            console::set_password,
            console::open_session,
            console::list_sessions,
            schedules::list,
            schedules::create,
            schedules::get,
            schedules::update,
            schedules::remove,
            schedules::create_task,
            schedules::update_task,
            schedules::remove_task,
            schedules::export,
            schedules::import,
            schedules::execute,
            schedules::task_types,
            startup::get_startup,
            startup::update_startup,
            startup::update_variable,
            startup::update_image,
            configuration::get_node_configuration,
        ),
        components(schemas(
            ServerView,
            CommandRequest,
            CommandView,
            TransferStartRequest,
            TransferView,
            BatchStartRequest,
            BatchItemView,
            BatchView,
            ServerAddressView,
            InstallLogsView,
            InstallStateRequest,
            IconRequest,
            SkipScriptsRequest,
            LabelsRequest,
            AllocationView,
            UpdateAllocation,
            SelfShutdownView,
            AdvancedView,
            CreateServer,
            UpdateServer,
            UpdateServerLimits,
            TransferServer,
            PowerRequest,
            PowerActionView,
            StatsMessage,
            ServerAccessView,
            lifecycle::RebuildRequest,
            lifecycle::CloneRequest,
            lifecycle::RescueRequest,
            lifecycle::LockRequest,
            lifecycle::HostnameRequest,
            lifecycle::RootPasswordRequest,
            lifecycle::NotesTagsRequest,
            lifecycle::AdvancedRequest,
            lifecycle::ResizeRequest,
            lifecycle::PlanUpgradeRequest,
            lifecycle::MigrateRequest,
            lifecycle::MigrateDiskRequest,
            lifecycle::SelfShutdownRequest,
            lifecycle::AttachIsoRequest,
            lifecycle::DetachIsoRequest,
            console::KeymapView,
            console::KeymapRequest,
            console::VncPasswordRequest,
            console::VncSessionView,
            console::ConsoleSessionView,
            schedules::CreateSchedule,
            schedules::UpdateSchedule,
            schedules::CreateTask,
            schedules::UpdateTask,
            schedules::ScheduleView,
            schedules::ScheduleTaskView,
            schedules::ScheduleDocumentView,
            schedules::ScheduleTaskDocumentView,
            schedules::TaskTypeView,
            schedules::ImportScheduleRequest,
            startup::StartupView,
            startup::StartupVariableView,
            startup::UpdateStartupVariableRequest,
            startup::UpdateDockerImageRequest,
            startup::UpdateStartupCommandRequest,
            configuration::NodeConfigurationView,
            configuration::ConfigurationAllocationView,
            configuration::AppliedMountView,
            configuration::ProcessConfigurationView,
            configuration::ProcessStartupView,
            configuration::StopConfigurationView,
            configuration::ResolvedConfigFileView,
            configuration::ResolvedReplacementView,
            configuration::LogConfigurationView,
        ))
    )]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
}
