//! `/nodes` and `/allocations`: node administration and port allocations.

use std::collections::BTreeMap;
use std::net::IpAddr;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use axum::routing::get as route_get;
use axum::{Json, Router};
use domain_access::Permission;
use domain_nodes::gateway::{InstanceRef, NodeResourceGateway};
use domain_nodes::{
    CapabilityState, FirewallEnforcement, NodeCapabilities, NodeConfigRevision, NodeHealth,
    NodeScheme, NodeStatus, ObservedAppliedConfig, ObservedDataRoot, ObservedInstance,
};
use domain_servers::Allocation;
use futures::SinkExt;
use http_core::{
    Actor, ApiError, AppState, Page, SearchPageQuery, SortDirection, resolve_sort, sort_strings,
    text_filter, text_matches,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{AllocationId, NodeId, ServerId};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

/// What an administrator posts to register a node.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct RegisterNode {
    /// Operator-facing name, unique across the installation.
    pub name: String,
    /// Host or IP the agent listens on.
    pub hostname: String,
    /// The agent's gRPC port.
    pub port: u16,
    /// Operator-facing location label.
    pub location: String,
    /// Scheme the daemon API uses: `http` or `https`; defaults to `https`.
    #[serde(default)]
    pub scheme: Option<String>,
    /// Whether the daemon sits behind a TLS-terminating proxy.
    #[serde(default)]
    pub behind_proxy: bool,
    /// Daemon listen port; defaults to 8080.
    #[serde(default)]
    pub daemon_listen_port: Option<u16>,
    /// Daemon connect port; defaults to 8080.
    #[serde(default)]
    pub daemon_connect_port: Option<u16>,
    /// SFTP port; defaults to 2022.
    #[serde(default)]
    pub daemon_sftp_port: Option<u16>,
    /// Optional hostname advertised for SFTP.
    #[serde(default)]
    pub sftp_alias: Option<String>,
    /// Directory holding server volumes; defaults to `/var/lib/leaf/volumes`.
    #[serde(default)]
    pub base_directory: Option<String>,
    /// Upload size limit in bytes; zero uses the node default.
    #[serde(default)]
    pub upload_size_bytes: Option<u64>,
    /// Whether the node is offered for automatic deployment; defaults to true.
    #[serde(default)]
    pub public: Option<bool>,
    /// Optional operator description.
    #[serde(default)]
    pub description: Option<String>,
    /// Tags used to match deployment requests.
    #[serde(default)]
    pub tags: Vec<String>,
}

/// One node as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NodeView {
    /// The node id.
    pub id: String,
    /// Operator-facing name.
    pub name: String,
    /// Host or IP the agent listens on.
    pub hostname: String,
    /// The agent's gRPC port.
    pub port: u16,
    /// Operator-facing location label.
    pub location: String,
    /// The derived connection status.
    pub status: String,
    /// When the node last reported, RFC 3339, or `null`.
    pub last_seen: Option<String>,
    /// When the node's latest observation was recorded, RFC 3339, or `null`.
    pub observed_at: Option<String>,
    /// How long ago the node's latest observation was recorded, in seconds, or
    /// `null`.
    pub age_seconds: Option<u64>,
    /// Whether the node has no observation or its observation is older than
    /// the liveness window.
    pub stale: bool,
    /// The instance kinds the node serves.
    pub kinds: Vec<String>,
    /// Total memory, in megabytes; zero means unknown.
    pub memory_total_mb: u64,
    /// Total disk, in gigabytes; zero means unknown.
    pub disk_total_gb: u64,
    /// Total CPU cores; zero means unknown.
    pub cpu_cores: u32,
    /// CPU cores allocated to the node's servers.
    pub allocated_cpu_cores: u32,
    /// Memory in megabytes allocated to the node's servers.
    pub allocated_memory_mb: u64,
    /// Disk in gigabytes allocated to the node's servers.
    pub allocated_disk_gb: u64,
    /// Software the node reports, keyed by name.
    pub software_versions: BTreeMap<String, String>,
    /// CPU overallocation percentage; `-1` means unlimited.
    pub cpu_overallocate_percent: i32,
    /// Memory overallocation percentage; `-1` means unlimited.
    pub memory_overallocate_percent: i32,
    /// Disk overallocation percentage; `-1` means unlimited.
    pub disk_overallocate_percent: i32,
    /// Scheme the daemon API uses.
    pub scheme: String,
    /// Whether the daemon sits behind a TLS-terminating proxy.
    pub behind_proxy: bool,
    /// Port the daemon listens on.
    pub daemon_listen_port: u16,
    /// Port clients reach the daemon on.
    pub daemon_connect_port: u16,
    /// Port the SFTP service listens on.
    pub daemon_sftp_port: u16,
    /// Optional hostname advertised for SFTP.
    pub sftp_alias: Option<String>,
    /// Directory holding server volumes.
    pub base_directory: String,
    /// Upload size limit in bytes; zero uses the node default.
    pub upload_size_bytes: u64,
    /// Whether the node is offered for automatic deployment.
    pub public: bool,
    /// Optional operator description.
    pub description: Option<String>,
    /// Tags used to match deployment requests.
    pub tags: Vec<String>,
    /// Each capability's readiness state and reason.
    pub capabilities: Vec<NodeCapabilityView>,
    /// The latest desired configuration revision summary, or `null` when none
    /// is stored.
    pub config: Option<NodeConfigSummaryView>,
    /// The result of pushing the update to the agent, on update responses.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub push: Option<NodePushView>,
}

/// Whether a node update reached its agent.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NodePushView {
    /// Whether the configuration was pushed.
    pub pushed: bool,
    /// Why the push failed, when it did.
    pub error: Option<String>,
}

/// One capability entry as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NodeCapabilityView {
    /// The capability scope: `node`, `vm`, `container`, or `game`.
    pub scope: String,
    /// The operation name in `snake_case`.
    pub operation: String,
    /// Readiness: `ready`, `unavailable`, or `unsupported`.
    pub state: String,
    /// Why the operation is unavailable, when it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// The node's health as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ObservedHealthView {
    /// `healthy`, `degraded`, or `unhealthy`.
    pub state: String,
    /// Why the node is degraded or unhealthy, when it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// One data root's observed health.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ObservedDataRootView {
    /// The configured root name.
    pub name: String,
    /// Whether the root can accept new placement.
    pub available: bool,
    /// Whether the filesystem accepted a write probe.
    pub writable: bool,
    /// Total filesystem capacity in bytes.
    pub capacity_bytes: u64,
    /// Free filesystem space in bytes.
    pub free_bytes: u64,
    /// Why the root is unavailable, when it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// The firewall enforcement status a node reports.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ObservedFirewallView {
    /// `enforced` or `unavailable`.
    pub state: String,
    /// Why enforcement is unavailable, when it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// The configuration revision the node reports as applied.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ObservedAppliedConfigView {
    /// The applied revision.
    pub revision: u64,
    /// The digest of the applied revision.
    pub digest: String,
    /// `applied`, `degraded`, `failed`, or `restart_required`.
    pub status: String,
    /// Why the apply did not fully succeed, when it did not.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// One instance as the node observes it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ObservedInstanceStateView {
    /// The provider-assigned instance identifier.
    pub provider_id: String,
    /// The instance kind: `vm`, `container`, or `game`.
    pub kind: String,
    /// The observed lifecycle.
    pub lifecycle: String,
    /// The in-flight operation id, when known.
    pub operation_id: Option<String>,
    /// The operation progress percentage, when known.
    pub progress: Option<u8>,
    /// The operation step, when known.
    pub step: Option<String>,
    /// When the observed record last changed, RFC 3339.
    pub updated_at: String,
}

/// A node's latest observed snapshot with its age and readiness.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ObservedSnapshotView {
    /// The node boot the snapshot belongs to.
    pub boot_id: String,
    /// The node's monotonic state revision.
    pub revision: u64,
    /// When the snapshot was observed, RFC 3339.
    pub observed_at: String,
    /// How long ago the snapshot was observed, in seconds.
    pub age_seconds: u64,
    /// Whether the observation is older than the liveness window.
    pub stale: bool,
    /// The node's health.
    pub health: ObservedHealthView,
    /// Software the node reports, keyed by name.
    pub software_versions: BTreeMap<String, String>,
    /// Each capability's readiness state and reason.
    pub capabilities: Vec<NodeCapabilityView>,
    /// The health of each configured data root.
    pub data_roots: Vec<ObservedDataRootView>,
    /// The firewall enforcement status.
    pub firewall: ObservedFirewallView,
    /// The configuration revision the node reports as applied, or `null`.
    pub applied_config: Option<ObservedAppliedConfigView>,
    /// The observed instance records.
    pub instances: Vec<ObservedInstanceStateView>,
}

/// `GET /nodes/{id}/observed-state`: the node's latest observed snapshot.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ObservedStateResponse {
    /// The latest snapshot, or `null` before the node's first report.
    pub observed_state: Option<ObservedSnapshotView>,
}

/// One desired configuration revision and its apply status.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NodeConfigRevisionView {
    /// The revision number.
    pub revision: u64,
    /// The digest of the desired document.
    pub digest: String,
    /// `pending`, `applied`, `degraded`, `restart_required`, or `failed`.
    pub status: String,
    /// Why the revision did not apply cleanly, when it did not.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// When the revision was first stored, RFC 3339.
    pub created_at: String,
    /// The node's applied revision as last reported for this revision.
    pub applied_revision: Option<u64>,
}

/// A node's configuration apply status and revision history.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NodeConfigStatusView {
    /// The latest revision number, or `null` when none is stored.
    pub latest_revision: Option<u64>,
    /// The digest of the latest revision, or `null`.
    pub latest_digest: Option<String>,
    /// The latest revision's apply status, or `null`.
    pub status: Option<String>,
    /// Why the latest revision did not apply cleanly, when it did not.
    pub reason: Option<String>,
    /// The highest applied revision the panel has observed, or `null`.
    pub applied_revision: Option<u64>,
    /// The last push or apply error recorded for the latest revision, or
    /// `null`.
    pub last_error: Option<String>,
    /// Every stored revision, oldest first.
    pub revisions: Vec<NodeConfigRevisionView>,
}

/// A compact summary of a node's desired configuration and apply state.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NodeConfigSummaryView {
    /// The latest revision number.
    pub latest_revision: u64,
    /// The highest applied revision the panel has observed, or `null`.
    pub applied_revision: Option<u64>,
    /// `pending`, `applied`, `degraded`, `restart_required`, or `failed`.
    pub apply_status: String,
    /// Why the latest revision did not apply cleanly, when it did not.
    pub reason: Option<String>,
}

/// A node's configuration document.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NodeConfigurationView {
    /// The node id.
    pub id: String,
    /// The operator-facing name.
    pub name: String,
    /// Host or IP the agent listens on.
    pub hostname: String,
    /// The agent's gRPC port.
    pub port: u16,
    /// Scheme the daemon API uses.
    pub scheme: String,
    /// Whether the daemon sits behind a TLS-terminating proxy.
    pub behind_proxy: bool,
    /// Port the daemon listens on.
    pub daemon_listen_port: u16,
    /// Port clients reach the daemon on.
    pub daemon_connect_port: u16,
    /// Port the SFTP service listens on.
    pub daemon_sftp_port: u16,
    /// Optional hostname advertised for SFTP.
    pub sftp_alias: Option<String>,
    /// Directory holding server volumes.
    pub base_directory: String,
    /// Upload size limit in bytes.
    pub upload_size_bytes: u64,
    /// Whether the node is offered for automatic deployment.
    pub public: bool,
    /// Optional operator description.
    pub description: Option<String>,
    /// Tags used to match deployment requests.
    pub tags: Vec<String>,
    /// The panel's public base URL.
    pub panel_url: String,
    /// The node credential, or its redaction marker.
    pub credential: Option<String>,
    /// The credential scope.
    pub credential_scope: Option<String>,
    /// When the credential expires.
    pub credential_expires_at: Option<String>,
    /// The one-time enrollment token, or its redaction marker.
    pub enrollment_token: Option<String>,
    /// When the enrollment token expires.
    pub enrollment_token_expires_at: Option<String>,
    /// The CA certificate nodes trust.
    pub ca_certificate: String,
}

/// A copyable deployment command and the credentials it carries.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NodeDeploymentView {
    /// The shell command an operator runs on the node.
    pub command: String,
    /// The panel's public base URL.
    pub panel_url: String,
    /// The node id.
    pub node_id: String,
    /// The node credential.
    pub credential: String,
    /// The credential scope.
    pub credential_scope: String,
    /// When the credential expires.
    pub credential_expires_at: String,
    /// The one-time enrollment token.
    pub enrollment_token: String,
    /// When the enrollment token expires.
    pub enrollment_expires_at: String,
}

/// A freshly issued node credential.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NodeCredentialView {
    /// The credential secret.
    pub credential: String,
    /// The credential scope.
    pub scope: String,
    /// When the credential expires.
    pub expires_at: String,
}

/// A freshly issued one-time enrollment token.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct EnrollmentTokenView {
    /// The enrollment token.
    pub token: String,
    /// When the token expires.
    pub expires_at: String,
}

/// What a node posts to enroll its certificate.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct EnrollNode {
    /// The one-time enrollment token.
    pub token: String,
    /// The certificate signing request, PEM encoded.
    pub csr_pem: String,
}

/// The certificate material returned after enrollment.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct EnrollmentView {
    /// The signed node certificate, PEM encoded.
    pub certificate_pem: String,
    /// The CA certificate, PEM encoded.
    pub ca_pem: String,
}

/// What an administrator changes about a node.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct UpdateNode {
    /// A new name.
    pub name: Option<String>,
    /// A new hostname.
    pub hostname: Option<String>,
    /// A new port.
    pub port: Option<u16>,
    /// A new location label.
    pub location: Option<String>,
    /// The status an administrator sets, which is how maintenance is entered.
    pub status: Option<String>,
    /// The instance kinds the node serves.
    pub kinds: Option<Vec<String>>,
    /// Total memory, in megabytes.
    pub memory_total_mb: Option<u64>,
    /// Total disk, in gigabytes.
    pub disk_total_gb: Option<u64>,
    /// Total CPU cores.
    pub cpu_cores: Option<u32>,
    /// CPU overallocation percentage.
    pub cpu_overallocate_percent: Option<i32>,
    /// Memory overallocation percentage.
    pub memory_overallocate_percent: Option<i32>,
    /// Disk overallocation percentage.
    pub disk_overallocate_percent: Option<i32>,
    /// A new scheme: `http` or `https`.
    pub scheme: Option<String>,
    /// Whether the daemon sits behind a TLS-terminating proxy.
    pub behind_proxy: Option<bool>,
    /// A new daemon listen port.
    pub daemon_listen_port: Option<u16>,
    /// A new daemon connect port.
    pub daemon_connect_port: Option<u16>,
    /// A new SFTP port.
    pub daemon_sftp_port: Option<u16>,
    /// A new SFTP alias; blank clears it.
    pub sftp_alias: Option<String>,
    /// A new base directory.
    pub base_directory: Option<String>,
    /// A new upload size limit in bytes.
    pub upload_size_bytes: Option<u64>,
    /// A new public flag.
    pub public: Option<bool>,
    /// A new description; blank clears it.
    pub description: Option<String>,
    /// A new tag set.
    pub tags: Option<Vec<String>>,
}

/// A port allocation on a node.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AllocationView {
    /// The allocation id.
    pub id: String,
    /// The node that owns the port.
    pub node_id: String,
    /// The address the port is bound to.
    pub ip: String,
    /// The displayed address, omitting the port when its display is disabled.
    pub address: String,
    /// The port number.
    pub port: u16,
    /// The server holding it, or `null` while it is free.
    pub server_id: Option<String>,
    /// The optional operator alias.
    pub alias: Option<String>,
    /// Operator notes.
    pub notes: String,
    /// Whether an administrator locked it.
    pub locked: bool,
    /// Whether the port is shown publicly.
    pub show_port: bool,
}

/// One free allocation a caller can choose when creating a server.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AvailableAllocationView {
    /// The allocation id.
    pub id: String,
    /// The displayed address, with the node hostname replacing an unspecified bind IP.
    pub address: String,
    /// The port number.
    pub port: u16,
    /// The optional operator alias.
    pub alias: Option<String>,
    /// Whether the port is shown publicly.
    pub show_port: bool,
}

/// The node filter and page of `GET /allocations/available`.
#[derive(Debug, Clone, Deserialize)]
pub struct AvailableAllocationQuery {
    /// The node whose free allocations are listed.
    pub node_id: String,
    /// The page to read.
    #[serde(flatten)]
    pub page: SearchPageQuery,
}

/// What an administrator posts to add an allocation.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateAllocation {
    /// The address to bind.
    pub ip: String,
    /// The port number.
    pub port: u16,
    /// The optional operator alias.
    pub alias: Option<String>,
    /// Operator notes.
    pub notes: Option<String>,
    /// Whether an administrator locks it.
    pub locked: Option<bool>,
    /// Whether the port is shown publicly.
    pub show_port: Option<bool>,
}

/// The filters and sort of `GET /nodes`.
#[derive(Debug, Clone, Deserialize)]
pub struct NodeListQuery {
    /// Only nodes in this status: `online`, `offline`, or `maintenance`.
    pub status: Option<String>,
    /// Only nodes serving this instance kind.
    pub kind: Option<String>,
    /// Only nodes carrying this tag.
    pub tag: Option<String>,
    /// Only nodes whose name contains this text, ignoring case.
    pub name: Option<String>,
    /// Sort key: `name`, `status`, `location`, or `last_seen`; defaults to `name`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the node label fields.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The sort key of `GET /nodes`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NodeSortKey {
    Name,
    Status,
    Location,
    LastSeen,
}

impl NodeSortKey {
    fn parse(text: &str) -> Result<Self, DomainError> {
        match text {
            "name" => Ok(Self::Name),
            "status" => Ok(Self::Status),
            "location" => Ok(Self::Location),
            "last_seen" => Ok(Self::LastSeen),
            other => Err(DomainError::validation(
                "sort",
                format!("unknown sort key `{other}`"),
            )),
        }
    }
}

/// `GET /nodes`: every node, filtered and sorted.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for an unknown filter or
/// sort value.
#[utoipa::path(
    get,
    path = "/api/v1/nodes",
    operation_id = "listNodes",
    params(
        ("status" = Option<String>, Query, description = "Only nodes in this status: `online`, `offline`, or `maintenance`"),
        ("kind" = Option<String>, Query, description = "Only nodes serving this instance kind"),
        ("tag" = Option<String>, Query, description = "Only nodes carrying this tag"),
        ("name" = Option<String>, Query, description = "Only nodes whose name contains this text, ignoring case"),
        ("sort" = Option<String>, Query, description = "Sort key: `name`, `status`, `location`, or `last_seen`; defaults to `name`"),
        ("direction" = Option<String>, Query, description = "Sort direction: `asc` or `desc`; defaults to `asc`"),
        ("page" = Option<u64>, Query, description = "The 1-based page number"),
        ("per_page" = Option<u64>, Query, description = "Items per page, at most 200"),
        ("search" = Option<String>, Query, description = "Case-insensitive text matched against the node label fields"),
        ("filter" = Option<String>, Query, description = "URL-encoded JSON describing a `FilterGroup`")
    ),
    responses((status = 200, body = http_core::PageOf<NodeView>), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn list(
    actor: Actor,
    State(state): State<AppState>,
    query: Query<NodeListQuery>,
) -> Result<Json<Page<NodeView>>, ApiError> {
    actor.require(Permission::NodeList)?;
    let status = query
        .status
        .as_deref()
        .filter(|text| !text.is_empty())
        .map(str::parse::<NodeStatus>)
        .transpose()
        .map_err(ApiError::from)?;
    let sort_key = query
        .sort
        .as_deref()
        .filter(|text| !text.is_empty())
        .map(NodeSortKey::parse)
        .transpose()
        .map_err(ApiError::from)?
        .unwrap_or(NodeSortKey::Name);
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let needle = query
        .name
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_lowercase);
    let kind = query.kind.as_deref().filter(|text| !text.is_empty());
    let tag = query.tag.as_deref().filter(|text| !text.is_empty());

    let nodes = state.nodes.list().await.map_err(ApiError::from)?;
    let all: Vec<NodeId> = nodes.iter().map(domain_nodes::Node::id).collect();
    let visible = state
        .access
        .visible_nodes(actor.user_id, &all)
        .await
        .map_err(ApiError::from)?;
    let mut matching: Vec<&domain_nodes::Node> = nodes
        .iter()
        .filter(|node| visible.contains(&node.id()))
        .filter(|node| status.is_none_or(|status| node.status() == status))
        .filter(|node| kind.is_none_or(|kind| node.serves_kind(kind)))
        .filter(|node| tag.is_none_or(|tag| node.tags().contains(tag)))
        .filter(|node| {
            needle
                .as_ref()
                .is_none_or(|needle| node.name().to_lowercase().contains(needle))
        })
        .collect();
    matching.sort_by(|left, right| {
        let ordering = match sort_key {
            NodeSortKey::Name => left.name().to_lowercase().cmp(&right.name().to_lowercase()),
            NodeSortKey::Status => left.status().as_str().cmp(right.status().as_str()),
            NodeSortKey::Location => left
                .location()
                .to_lowercase()
                .cmp(&right.location().to_lowercase()),
            NodeSortKey::LastSeen => left.last_seen().cmp(&right.last_seen()),
        };
        let ordering = match direction {
            SortDirection::Asc => ordering,
            SortDirection::Desc => ordering.reverse(),
        };
        ordering.then_with(|| left.id().cmp(&right.id()))
    });
    let mut views = Vec::with_capacity(matching.len());
    for node in matching {
        views.push(view_with_details(&state, node).await?);
    }

    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!("{} {} {}", view.name, view.hostname, view.location)
    })))
}

/// `POST /nodes`: register a node.
///
/// # Errors
///
/// Returns `409` for a taken name and `422` for a blank name or hostname.
#[utoipa::path(
    post,
    path = "/api/v1/nodes",
    operation_id = "registerNode",
    request_body = RegisterNode,
    responses((status = 201, body = NodeView), (status = 401, description = "no session"), (status = 409, description = "refused"))
)]
pub async fn register(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<RegisterNode>,
) -> Result<(StatusCode, Json<NodeView>), ApiError> {
    actor.require(Permission::NodeCreate)?;
    let scheme = match request.scheme.as_deref() {
        Some(text) => Some(text.parse::<NodeScheme>().map_err(ApiError::from)?),
        None => None,
    };
    let node = state
        .nodes
        .register(
            actor.audit(),
            app_nodes::NewNode {
                name: request.name,
                hostname: request.hostname,
                port: request.port,
                location: request.location,
                scheme,
                behind_proxy: request.behind_proxy,
                daemon_listen_port: request.daemon_listen_port,
                daemon_connect_port: request.daemon_connect_port,
                daemon_sftp_port: request.daemon_sftp_port,
                sftp_alias: request.sftp_alias,
                base_directory: request.base_directory,
                upload_size_bytes: request.upload_size_bytes,
                public: request.public,
                description: request.description,
                tags: request.tags,
            },
        )
        .await
        .map_err(ApiError::from)?;

    Ok((
        StatusCode::CREATED,
        Json(view_with_details(&state, &node).await?),
    ))
}

/// `GET /nodes/{id}`: one node.
///
/// # Errors
///
/// Returns `404` for an unknown node.
#[utoipa::path(
    get,
    path = "/api/v1/nodes/{id}",
    operation_id = "getNode",
    params(
        ("id" = String, description = "The resource id")
    ),
    responses((status = 200, body = NodeView), (status = 401, description = "no session"), (status = 404, description = "refused"))
)]
pub async fn get(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<NodeView>, ApiError> {
    actor.require(Permission::NodeView)?;
    let id = parse_node(&id)?;
    require_visible(&state, &actor, id).await?;
    let node = state.nodes.get(id).await.map_err(ApiError::from)?;

    Ok(Json(view_with_details(&state, &node).await?))
}

/// `GET /nodes/{id}/observed-state`: the node's latest observed snapshot with
/// its age and capability readiness.
///
/// # Errors
///
/// Returns `403` without node view and `404` for an unknown or invisible node.
#[utoipa::path(
    get,
    path = "/api/v1/nodes/{id}/observed-state",
    operation_id = "getNodeObservedState",
    params(("id" = String, description = "The node id")),
    responses(
        (status = 200, body = ObservedStateResponse),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 404, description = "not found")
    )
)]
pub async fn observed_state(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ObservedStateResponse>, ApiError> {
    actor.require(Permission::NodeView)?;
    let id = parse_node(&id)?;
    require_visible(&state, &actor, id).await?;
    let reading = state
        .nodes
        .observed_state(id)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(ObservedStateResponse {
        observed_state: reading.as_ref().map(observed_snapshot_view),
    }))
}

/// `GET /nodes/{id}/config-status`: the node's latest configuration apply
/// status and revision history.
///
/// # Errors
///
/// Returns `403` without node view and `404` for an unknown or invisible node.
#[utoipa::path(
    get,
    path = "/api/v1/nodes/{id}/config-status",
    operation_id = "getNodeConfigStatus",
    params(("id" = String, description = "The node id")),
    responses(
        (status = 200, body = NodeConfigStatusView),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 404, description = "not found")
    )
)]
pub async fn config_status(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<NodeConfigStatusView>, ApiError> {
    actor.require(Permission::NodeView)?;
    let id = parse_node(&id)?;
    require_visible(&state, &actor, id).await?;
    let revisions = state
        .nodes
        .config_revisions(id)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(config_status_view(&revisions)))
}

/// `PATCH /nodes/{id}`: change a node.
///
/// # Errors
///
/// Returns `404` for an unknown node and `422` for a value it rejects.
#[utoipa::path(
    patch,
    path = "/api/v1/nodes/{id}",
    operation_id = "updateNode",
    request_body = UpdateNode,
    params(
        ("id" = String, description = "The resource id")
    ),
    responses((status = 200, body = NodeView), (status = 401, description = "no session"), (status = 404, description = "refused"))
)]
pub async fn update(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(changes): Json<UpdateNode>,
) -> Result<Json<NodeView>, ApiError> {
    actor.require(Permission::NodeUpdate)?;
    let target = parse_node(&id)?;
    require_visible(&state, &actor, target).await?;
    let status = match changes.status {
        Some(status) => Some(status.parse::<NodeStatus>().map_err(ApiError::from)?),
        None => None,
    };
    let scheme = match changes.scheme.as_deref() {
        Some(text) => Some(text.parse::<NodeScheme>().map_err(ApiError::from)?),
        None => None,
    };

    let outcome = state
        .nodes
        .update(
            actor.audit(),
            target,
            app_nodes::NodeChanges {
                name: changes.name,
                hostname: changes.hostname,
                port: changes.port,
                location: changes.location,
                status,
                kinds: changes.kinds,
                memory_total_mb: changes.memory_total_mb,
                disk_total_gb: changes.disk_total_gb,
                cpu_cores: changes.cpu_cores,
                cpu_overallocate_percent: changes.cpu_overallocate_percent,
                memory_overallocate_percent: changes.memory_overallocate_percent,
                disk_overallocate_percent: changes.disk_overallocate_percent,
                scheme,
                behind_proxy: changes.behind_proxy,
                daemon_listen_port: changes.daemon_listen_port,
                daemon_connect_port: changes.daemon_connect_port,
                daemon_sftp_port: changes.daemon_sftp_port,
                sftp_alias: changes.sftp_alias,
                base_directory: changes.base_directory,
                upload_size_bytes: changes.upload_size_bytes,
                public: changes.public,
                description: changes.description,
                tags: changes.tags,
            },
        )
        .await
        .map_err(ApiError::from)?;
    let node = outcome.node;

    let mut rendered = view_with_details(&state, &node).await?;
    rendered.push = Some(NodePushView {
        pushed: outcome.push_error.is_none(),
        error: outcome.push_error,
    });
    Ok(Json(rendered))
}

/// `GET /nodes/{id}/configuration`: the node's configuration document.
///
/// Credentials are redacted unless the caller holds node update permission.
///
/// # Errors
///
/// Returns `403` without node view and `404` for an unknown or invisible node.
#[utoipa::path(
    get,
    path = "/api/v1/nodes/{id}/configuration",
    operation_id = "getNodeConfiguration",
    params(("id" = String, description = "The node id")),
    responses((status = 200, body = NodeConfigurationView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn configuration(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<NodeConfigurationView>, ApiError> {
    actor.require(Permission::NodeView)?;
    let id = parse_node(&id)?;
    require_visible(&state, &actor, id).await?;
    let include_credentials = actor.allows(Permission::NodeUpdate);
    let document = state
        .nodes
        .configuration(id, include_credentials)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(configuration_view(document)))
}

/// `GET /node-agent/nodes/{id}/configuration`: a node reads its configuration
/// with its node-read credential.
///
/// # Errors
///
/// Returns `401` for a missing, invalid, or expired credential.
#[utoipa::path(
    get,
    path = "/api/v1/node-agent/nodes/{id}/configuration",
    operation_id = "getNodeAgentConfiguration",
    params(("id" = String, description = "The node id")),
    responses((status = 200, body = NodeConfigurationView), (status = 401, description = "invalid credential"))
)]
pub async fn agent_configuration(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<NodeConfigurationView>, ApiError> {
    let id = parse_node(&id)?;
    let token = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .ok_or_else(ApiError::unauthorized)?;
    match state.nodes.verify_credential(id, token).await {
        Ok(_grant) => {}
        Err(leaf_kernel::error::DomainError::Forbidden) => return Err(ApiError::unauthorized()),
        Err(error) => return Err(ApiError::from(error)),
    }
    let document = state
        .nodes
        .configuration(id, false)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(configuration_view(document)))
}

/// `POST /node-agent/nodes/{id}/reset`: a node reports a restart so the panel
/// recovers its interrupted installs and restores.
///
/// # Errors
///
/// Returns `401` for a missing, invalid, or expired credential.
#[utoipa::path(
    post,
    path = "/api/v1/node-agent/nodes/{id}/reset",
    operation_id = "reportNodeReset",
    params(("id" = String, description = "The node id")),
    responses((status = 204, description = "recovery queued"), (status = 401, description = "invalid credential"))
)]
pub async fn agent_reset(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    let id = parse_node(&id)?;
    let token = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .ok_or_else(ApiError::unauthorized)?;
    match state.nodes.verify_credential(id, token).await {
        Ok(_grant) => {}
        Err(leaf_kernel::error::DomainError::Forbidden) => return Err(ApiError::unauthorized()),
        Err(error) => return Err(ApiError::from(error)),
    }
    state
        .servers
        .report_node_reset(id)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

/// `GET /nodes/{id}/deployment`: the copyable deployment command.
///
/// # Errors
///
/// Returns `403` without node update and `404` for an unknown or invisible
/// node.
#[utoipa::path(
    get,
    path = "/api/v1/nodes/{id}/deployment",
    operation_id = "getNodeDeployment",
    params(("id" = String, description = "The node id")),
    responses((status = 200, body = NodeDeploymentView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn deployment(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<NodeDeploymentView>, ApiError> {
    actor.require(Permission::NodeUpdate)?;
    let id = parse_node(&id)?;
    require_visible(&state, &actor, id).await?;
    let deployment = state.nodes.deployment(id).await.map_err(ApiError::from)?;

    Ok(Json(NodeDeploymentView {
        command: deployment.command,
        panel_url: deployment.panel_url,
        node_id: deployment.node_id.to_string(),
        credential: deployment.credential,
        credential_scope: deployment.credential_scope,
        credential_expires_at: deployment.credential_expires_at.to_string(),
        enrollment_token: deployment.enrollment_token,
        enrollment_expires_at: deployment.enrollment_expires_at.to_string(),
    }))
}

/// `POST /nodes/{id}/rotate-credential`: rotate the node credential.
///
/// # Errors
///
/// Returns `403` without node update and `404` for an unknown or invisible
/// node.
#[utoipa::path(
    post,
    path = "/api/v1/nodes/{id}/rotate-credential",
    operation_id = "rotateNodeCredential",
    params(("id" = String, description = "The node id")),
    responses((status = 200, body = NodeCredentialView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn rotate_credential(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<NodeCredentialView>, ApiError> {
    actor.require(Permission::NodeUpdate)?;
    let id = parse_node(&id)?;
    require_visible(&state, &actor, id).await?;
    let credential = state
        .nodes
        .rotate_credential(id)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(NodeCredentialView {
        credential: credential.token,
        scope: credential.scope,
        expires_at: credential.expires_at.to_string(),
    }))
}

/// `POST /nodes/{id}/enrollment-token`: issue a one-time enrollment token.
///
/// # Errors
///
/// Returns `403` without node update and `404` for an unknown or invisible
/// node.
#[utoipa::path(
    post,
    path = "/api/v1/nodes/{id}/enrollment-token",
    operation_id = "issueNodeEnrollmentToken",
    params(("id" = String, description = "The node id")),
    responses((status = 200, body = EnrollmentTokenView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn issue_enrollment_token(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<EnrollmentTokenView>, ApiError> {
    actor.require(Permission::NodeUpdate)?;
    let id = parse_node(&id)?;
    require_visible(&state, &actor, id).await?;
    let token = state
        .nodes
        .issue_enrollment_token(id)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(EnrollmentTokenView {
        token: token.token,
        expires_at: token.expires_at.to_string(),
    }))
}

/// `POST /nodes/{id}/enroll`: sign a node's CSR with a one-time token.
///
/// # Errors
///
/// Returns `401` for an invalid, expired, or already-used token and `422` for
/// a malformed CSR.
#[utoipa::path(
    post,
    path = "/api/v1/nodes/{id}/enroll",
    operation_id = "enrollNode",
    request_body = EnrollNode,
    params(("id" = String, description = "The node id")),
    responses((status = 200, body = EnrollmentView), (status = 401, description = "invalid token"), (status = 422, description = "malformed csr"))
)]
pub async fn enroll(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<EnrollNode>,
) -> Result<Json<EnrollmentView>, ApiError> {
    let id = parse_node(&id)?;
    match state
        .nodes
        .enroll(id, &request.token, &request.csr_pem)
        .await
    {
        Ok(result) => Ok(Json(EnrollmentView {
            certificate_pem: result.certificate_pem,
            ca_pem: result.ca_pem,
        })),
        Err(leaf_kernel::error::DomainError::Forbidden) => Err(ApiError::unauthorized()),
        Err(error) => Err(ApiError::from(error)),
    }
}

/// `DELETE /nodes/{id}`: remove a node.
///
/// # Errors
///
/// Returns `404` for an unknown node and `409` while it still hosts servers.
#[utoipa::path(
    delete,
    path = "/api/v1/nodes/{id}",
    operation_id = "removeNode",
    params(
        ("id" = String, description = "The resource id")
    ),
    responses((status = 204, description = "removed"), (status = 401, description = "no session"), (status = 404, description = "refused"))
)]
pub async fn remove(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::NodeDelete)?;
    let id = parse_node(&id)?;
    require_visible(&state, &actor, id).await?;
    let batches = state
        .transfers
        .list_batches(Some(id))
        .await
        .map_err(ApiError::from)?;
    if batches.iter().any(domain_servers::TransferBatch::is_active) {
        return Err(leaf_kernel::error::DomainError::conflict(
            "the node is part of a transfer batch",
        )
        .into());
    }
    state
        .nodes
        .remove(actor.audit(), id)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

/// What a caller needs to choose where a server goes: no addresses, no
/// certificates, only the choices.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PlacementView {
    /// The node id.
    pub id: String,
    /// Operator-facing name.
    pub name: String,
    /// `online`, `offline` or `maintenance`.
    pub status: String,
}
/// The filters, sort, and page of `GET /nodes/placement`.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PlacementQuery {
    /// Only nodes whose name contains this text, ignoring case.
    pub name: Option<String>,
    /// Only nodes in this status: `online`, `offline`, or `maintenance`.
    pub status: Option<String>,
    /// Sort key: `name`, `status`, or `id`; defaults to `name`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the node name.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// `GET /nodes/placement`: the nodes a server may be created on.
///
/// A regular user creates servers but does not administer nodes, so this read is
/// open to any session while the administrative list stays admin-only. It
/// exposes nothing an address would: the panel dials the node, the browser never
/// does.
///
/// # Errors
///
/// Returns `401` without a session.
#[utoipa::path(
    get,
    path = "/api/v1/nodes/placement",
    operation_id = "listPlacement",
    params(PlacementQuery),
    responses((status = 200, body = http_core::PageOf<PlacementView>), (status = 401, description = "no session"))
)]
pub async fn placement(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<PlacementQuery>,
) -> Result<Json<Page<PlacementView>>, ApiError> {
    let name = text_filter(query.name.as_deref());
    let status = text_filter(query.status.as_deref());
    let sort = resolve_sort(query.sort.as_deref(), "name", &["name", "status", "id"])?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let nodes = state.nodes.list().await.map_err(ApiError::from)?;
    let all: Vec<NodeId> = nodes.iter().map(domain_nodes::Node::id).collect();
    let visible = state
        .access
        .visible_nodes(actor.user_id, &all)
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<PlacementView> = nodes
        .iter()
        .filter(|node| visible.contains(&node.id()))
        .map(|node| PlacementView {
            id: node.id().to_string(),
            name: node.name().to_string(),
            status: node.status().as_str().to_owned(),
        })
        .filter(|view| text_matches(&view.name, name.as_deref()))
        .filter(|view| text_matches(&view.status, status.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "status" => view.status.clone(),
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
        format!("{} {}", view.name, view.status)
    })))
}

/// `GET /nodes/{id}/allocations`: the ports of a node.
///
/// # Errors
///
/// Returns `404` for an unknown node.
#[utoipa::path(
    get,
    path = "/api/v1/nodes/{id}/allocations",
    operation_id = "listAllocations",
    params(
        ("id" = String, description = "The resource id"),
        SearchPageQuery
    ),
    responses((status = 200, body = http_core::PageOf<AllocationView>), (status = 401, description = "no session"), (status = 404, description = "refused"))
)]
pub async fn list_allocations(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    query: Query<SearchPageQuery>,
) -> Result<Json<Page<AllocationView>>, ApiError> {
    actor.require(Permission::AllocationList)?;
    let node = parse_node(&id)?;
    require_visible(&state, &actor, node).await?;
    state.nodes.get(node).await.map_err(ApiError::from)?;

    let allocations = state
        .servers
        .servers()
        .list_allocations(node)
        .await
        .map_err(ApiError::from)?
        .iter()
        .map(allocation_view)
        .collect();

    Ok(Json(query.0.filter_and_paginate(allocations, |view| {
        format!("{} {}", view.address, view.port)
    })))
}

/// `GET /allocations/available`: the free ports a caller can choose when
/// creating a server on a node.
///
/// Open to any authenticated caller that can see the node, so a regular user
/// picks an allocation without administering nodes. Bound allocations are never
/// listed; the administrative node list stays permission-gated.
///
/// # Errors
///
/// Returns `404` for an unknown or invisible node.
#[utoipa::path(
    get,
    path = "/api/v1/allocations/available",
    operation_id = "listAvailableAllocations",
    params(
        ("node_id" = String, Query, description = "The node whose free allocations are listed"),
        SearchPageQuery
    ),
    responses((status = 200, body = http_core::PageOf<AvailableAllocationView>), (status = 401, description = "no session"), (status = 404, description = "refused"))
)]
pub async fn available_allocations(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<AvailableAllocationQuery>,
) -> Result<Json<Page<AvailableAllocationView>>, ApiError> {
    let node = parse_node(&query.node_id)?;
    require_visible(&state, &actor, node).await?;
    let hostname = state
        .nodes
        .get(node)
        .await
        .map_err(ApiError::from)?
        .hostname()
        .to_owned();
    let views: Vec<AvailableAllocationView> = state
        .servers
        .servers()
        .list_allocations(node)
        .await
        .map_err(ApiError::from)?
        .into_iter()
        .filter(Allocation::is_free)
        .map(|allocation| {
            let address = if allocation.ip().is_unspecified() {
                if allocation.show_port() {
                    format!("{hostname}:{}", allocation.port())
                } else {
                    hostname.clone()
                }
            } else {
                allocation.display_address()
            };
            AvailableAllocationView {
                id: allocation.id().to_string(),
                address,
                port: allocation.port(),
                alias: allocation.alias().map(str::to_owned),
                show_port: allocation.show_port(),
            }
        })
        .collect();
    let search = SearchPageQuery::from_parts(
        query.page.page,
        query.page.per_page,
        query.page.search.as_deref(),
        query.page.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!("{} {}", view.address, view.port)
    })))
}

/// `POST /nodes/{id}/allocations`: add a port to a node.
///
/// # Errors
///
/// Returns `404` for an unknown node, `422` for a malformed address, and `429`
/// when the caller exceeds the allocation creation allowance.
#[utoipa::path(
    post,
    path = "/api/v1/nodes/{id}/allocations",
    operation_id = "createAllocation",
    request_body = CreateAllocation,
    params(
        ("id" = String, description = "The resource id")
    ),
    responses((status = 201, body = AllocationView), (status = 401, description = "no session"), (status = 404, description = "refused"), (status = 429, description = "rate limited"))
)]
pub async fn create_allocation(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<CreateAllocation>,
) -> Result<(StatusCode, Json<AllocationView>), ApiError> {
    let authorized = actor.allows(Permission::AllocationCreate);
    state.check_rate_limit(
        http_core::RateLimitAction::AllocationCreate,
        http_core::RateLimitSubject::User(actor.user_id),
        actor.user_id,
        authorized,
    )?;
    actor.require(Permission::AllocationCreate)?;
    let node = parse_node(&id)?;
    require_visible(&state, &actor, node).await?;
    state.nodes.get(node).await.map_err(ApiError::from)?;

    let ip: IpAddr = request
        .ip
        .parse()
        .map_err(|_| ApiError::bad_request("malformed ip address"))?;

    let mut allocation = Allocation::new(AllocationId::new(), node, ip, request.port);
    if let Some(alias) = request.alias {
        allocation.set_alias(Some(alias));
    }
    if let Some(notes) = request.notes {
        allocation.set_notes(notes);
    }
    if let Some(locked) = request.locked {
        allocation.set_locked(locked);
    }
    if let Some(show_port) = request.show_port {
        allocation.set_show_port(show_port);
    }
    state
        .servers
        .servers()
        .create_allocation(&allocation)
        .await
        .map_err(ApiError::from)?;
    http_core::record_admin_audit(
        &state,
        &actor,
        domain_audit::AuditEvent::AdminAllocationCreated,
        domain_audit::AuditSubject::node(node, None),
        Vec::new(),
        serde_json::json!({
            "allocation": allocation.id().to_string(),
            "ip": allocation.ip().to_string(),
            "port": allocation.port(),
        }),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(allocation_view(&allocation))))
}

/// What an administrator posts to add allocations in bulk.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct BulkAllocationRequest {
    /// An IP address, an `ip:port`, `ip:start-end`, or IPv4 CIDR block.
    pub address: String,
    /// The port for a plain IP or CIDR block.
    pub port: Option<u16>,
    /// Port entries for a plain IP or CIDR block: a port, `start-end`, or
    /// `start+count` (the inclusive range from `start` through `start+count`).
    pub ports: Option<Vec<String>>,
    /// The optional alias for every created allocation.
    pub alias: Option<String>,
    /// The optional notes for every created allocation.
    pub notes: Option<String>,
    /// Whether an administrator locks every created allocation.
    pub locked: Option<bool>,
    /// Whether the ports are shown publicly.
    pub show_port: Option<bool>,
}

/// `POST /nodes/{id}/allocations/bulk`: add allocations from a range or block.
///
/// # Errors
///
/// Returns `403` without allocation create, `422` for an invalid range or
/// block, and `429` when the caller exceeds the allocation creation allowance.
#[utoipa::path(post, path = "/api/v1/nodes/{id}/allocations/bulk", operation_id = "createBulkAllocations", request_body = BulkAllocationRequest, params(("id" = String, description = "The node id")), responses((status = 201, body = Vec<AllocationView>), (status = 403, description = "refused"), (status = 422, description = "validation"), (status = 429, description = "rate limited")))]
pub async fn create_bulk_allocations(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<BulkAllocationRequest>,
) -> Result<(StatusCode, Json<Vec<AllocationView>>), ApiError> {
    let authorized = actor.allows(Permission::AllocationCreate);
    state.check_rate_limit(
        http_core::RateLimitAction::AllocationCreate,
        http_core::RateLimitSubject::User(actor.user_id),
        actor.user_id,
        authorized,
    )?;
    actor.require(Permission::AllocationCreate)?;
    let node = parse_node(&id)?;
    require_visible(&state, &actor, node).await?;
    state.nodes.get(node).await.map_err(ApiError::from)?;
    let pairs = parse_bulk_address(&request.address, request.port, request.ports.as_deref())?;
    let mut existing: std::collections::HashSet<(IpAddr, u16)> = state
        .servers
        .servers()
        .list_allocations(node)
        .await
        .map_err(ApiError::from)?
        .into_iter()
        .map(|allocation| (allocation.ip(), allocation.port()))
        .collect();
    let mut created = Vec::new();
    for (ip, port) in pairs {
        // Insert first so an entry repeated in the same request is skipped too.
        if !existing.insert((ip, port)) {
            continue;
        }
        let mut allocation = Allocation::new(AllocationId::new(), node, ip, port);
        allocation.set_alias(request.alias.clone());
        if let Some(notes) = &request.notes {
            allocation.set_notes(notes.clone());
        }
        if let Some(locked) = request.locked {
            allocation.set_locked(locked);
        }
        if let Some(show) = request.show_port {
            allocation.set_show_port(show);
        }
        state
            .servers
            .servers()
            .create_allocation(&allocation)
            .await
            .map_err(ApiError::from)?;
        created.push(allocation_view(&allocation));
    }
    http_core::record_admin_audit(
        &state,
        &actor,
        domain_audit::AuditEvent::AdminAllocationBulkCreated,
        domain_audit::AuditSubject::node(node, None),
        Vec::new(),
        serde_json::json!({ "created": created.len() }),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(created)))
}

fn validation(field: &'static str, reason: &str) -> ApiError {
    ApiError::from(leaf_kernel::error::DomainError::validation(field, reason))
}

fn parse_bulk_address(
    address: &str,
    port: Option<u16>,
    ports: Option<&[String]>,
) -> Result<Vec<(IpAddr, u16)>, ApiError> {
    if let Some(entries) = ports {
        if port.is_some() {
            return Err(validation("port", "cannot combine port and ports"));
        }
        if entries.is_empty() {
            return Err(validation("ports", "must include at least one port"));
        }
        let ips = parse_bulk_ips(address)?;
        let ports = parse_port_entries(entries.iter().map(String::as_str))?;
        let mut pairs = Vec::with_capacity(ips.len() * ports.len());
        for ip in ips {
            for port in &ports {
                pairs.push((ip, *port));
            }
        }
        return Ok(pairs);
    }

    if address.contains('/') {
        let ips = parse_bulk_ips(address)?;
        let port = validate_allocation_port(port.unwrap_or(25565))?;
        return Ok(ips.into_iter().map(|ip| (ip, port)).collect());
    }

    let (ip_part, ports_part) = match address.split_once(':') {
        Some((ip, ports)) => (ip, Some(ports)),
        None => (address, None),
    };
    let ip: IpAddr = ip_part
        .parse()
        .map_err(|_| ApiError::bad_request("malformed ip address"))?;
    let ports = match ports_part {
        Some(spec) => parse_port_entries(spec.split(','))?,
        None => vec![validate_allocation_port(
            port.ok_or_else(|| ApiError::bad_request("missing port"))?,
        )?],
    };
    Ok(ports.into_iter().map(|port| (ip, port)).collect())
}

fn parse_bulk_ips(address: &str) -> Result<Vec<IpAddr>, ApiError> {
    if let Some((ip_part, prefix_part)) = address.split_once('/') {
        let base: std::net::Ipv4Addr = ip_part
            .parse()
            .map_err(|_| ApiError::bad_request("malformed ip address"))?;
        let prefix: u8 = prefix_part
            .parse()
            .map_err(|_| ApiError::bad_request("malformed prefix"))?;
        if !(25..=32).contains(&prefix) {
            return Err(validation("prefix", "must be 25 to 32"));
        }
        let count = 1_u32 << (32 - prefix);
        let start = u32::from(base);
        let mut ips = Vec::with_capacity(count as usize);
        for offset in 0..count {
            ips.push(IpAddr::V4(std::net::Ipv4Addr::from(start + offset)));
        }
        return Ok(ips);
    }
    let ip: IpAddr = address
        .parse()
        .map_err(|_| ApiError::bad_request("malformed ip address"))?;
    Ok(vec![ip])
}

fn parse_port_entries<'a>(
    entries: impl IntoIterator<Item = &'a str>,
) -> Result<Vec<u16>, ApiError> {
    let mut ports = Vec::new();
    for entry in entries {
        ports.extend(parse_port_entry(entry)?);
    }
    if ports.is_empty() {
        return Err(validation("ports", "must include at least one port"));
    }
    Ok(ports)
}

fn parse_port_entry(entry: &str) -> Result<Vec<u16>, ApiError> {
    let entry = entry.trim();
    if let Some((start, count)) = entry.split_once('+') {
        let start = parse_port_number(start)?;
        let count = parse_port_count(count)?;
        if count >= 1000 {
            return Err(validation("port", "range exceeds 1000 ports"));
        }
        let end = u32::from(start) + count;
        let end =
            u16::try_from(end).map_err(|_| validation("port", "must be between 1024 and 65535"))?;
        validate_allocation_port(start)?;
        return Ok((start..=end).collect());
    }
    if let Some((start, end)) = entry.split_once('-') {
        let start = parse_port_number(start)?;
        let end = parse_port_number(end)?;
        if end < start {
            return Err(validation("port", "range ends before it starts"));
        }
        if u32::from(end) - u32::from(start) + 1 > 1000 {
            return Err(validation("port", "range exceeds 1000 ports"));
        }
        validate_allocation_port(start)?;
        validate_allocation_port(end)?;
        return Ok((start..=end).collect());
    }
    let port = parse_port_number(entry)?;
    Ok(vec![validate_allocation_port(port)?])
}

fn parse_port_number(text: &str) -> Result<u16, ApiError> {
    let text = text.trim();
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(ApiError::bad_request("malformed port"));
    }
    text.parse()
        .map_err(|_| ApiError::bad_request("malformed port"))
}

fn parse_port_count(text: &str) -> Result<u32, ApiError> {
    let text = text.trim();
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(ApiError::bad_request("malformed port"));
    }
    text.parse()
        .map_err(|_| validation("port", "range exceeds 1000 ports"))
}

fn validate_allocation_port(port: u16) -> Result<u16, ApiError> {
    if (1024..=65535).contains(&port) {
        Ok(port)
    } else {
        Err(validation("port", "must be between 1024 and 65535"))
    }
}

/// `GET /allocations/{id}`: one allocation.
///
/// # Errors
///
/// Returns `404` for an unknown allocation.
#[utoipa::path(
    get,
    path = "/api/v1/allocations/{id}",
    operation_id = "getAllocation",
    params(
        ("id" = String, description = "The resource id")
    ),
    responses((status = 200, body = AllocationView), (status = 401, description = "no session"), (status = 404, description = "refused"))
)]
pub async fn get_allocation(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<AllocationView>, ApiError> {
    actor.require(Permission::AllocationView)?;
    let allocation = state
        .servers
        .servers()
        .find_allocation(parse_allocation(&id)?)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| leaf_kernel::error::DomainError::not_found("allocation"))?;
    require_visible(&state, &actor, allocation.node_id()).await?;

    Ok(Json(allocation_view(&allocation)))
}

/// `DELETE /allocations/{id}`: remove an allocation.
///
/// # Errors
///
/// Returns `404` for an unknown allocation.
#[utoipa::path(
    delete,
    path = "/api/v1/allocations/{id}",
    operation_id = "removeAllocation",
    params(
        ("id" = String, description = "The resource id")
    ),
    responses((status = 204, description = "released"), (status = 401, description = "no session"), (status = 404, description = "refused"))
)]
pub async fn remove_allocation(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::AllocationDelete)?;
    let allocation = state
        .servers
        .servers()
        .find_allocation(parse_allocation(&id)?)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| leaf_kernel::error::DomainError::not_found("allocation"))?;
    require_visible(&state, &actor, allocation.node_id()).await?;
    if allocation.server_id().is_some() {
        return Err(ApiError::from(leaf_kernel::error::DomainError::conflict(
            "a bound allocation cannot be deleted",
        )));
    }

    state
        .servers
        .servers()
        .release_allocation(allocation.id())
        .await
        .map_err(ApiError::from)?;
    http_core::record_admin_audit(
        &state,
        &actor,
        domain_audit::AuditEvent::AdminAllocationDeleted,
        domain_audit::AuditSubject::node(allocation.node_id(), None),
        Vec::new(),
        serde_json::json!({
            "allocation": allocation.id().to_string(),
        }),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /nodes/{id}/stats/stream`: node stats over WebSocket.
///
/// # Errors
///
/// Returns `404` for an unknown node and `400` for a request that is not a
/// WebSocket upgrade.
#[utoipa::path(
    get,
    path = "/api/v1/nodes/{id}/stats/stream",
    operation_id = "streamNodeStats",
    params(("id" = String, description = "The node id")),
    responses(
        (status = 101, description = "WebSocket stats stream"),
        (status = 400, description = "not a websocket upgrade"),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 404, description = "not found")
    )
)]
pub async fn stats_stream(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    upgrade: Result<WebSocketUpgrade, axum::extract::ws::rejection::WebSocketUpgradeRejection>,
) -> Result<Response, ApiError> {
    actor.require(Permission::NodeView)?;
    let node = parse_node(&id)?;
    require_visible(&state, &actor, node).await?;
    state.nodes.get(node).await.map_err(ApiError::from)?;
    let upgrade = upgrade.map_err(|_| ApiError::bad_request("expected a websocket upgrade"))?;

    Ok(upgrade.on_upgrade(move |socket| stream_stats(socket, state, node)))
}

async fn stream_stats(mut socket: WebSocket, state: AppState, node: NodeId) {
    loop {
        let Ok(reading) = state.nodes.stats(node).await else {
            let _ = socket.close().await;

            return;
        };

        let message = StatsMessage {
            load_centi: reading.load_centi,
            memory_used_mb: reading.memory_used_mb,
            memory_total_mb: reading.memory_total_mb,
            disk_used_gb: reading.disk_used_gb,
            disk_total_gb: reading.disk_total_gb,
        };

        let Ok(payload) = serde_json::to_string(&message) else {
            return;
        };

        if socket.send(Message::Text(payload.into())).await.is_err() {
            return;
        }

        tokio::time::sleep(state.stats_interval).await;
    }
}

/// One node stats reading on the wire.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct StatsMessage {
    /// CPU load, as hundredths of a percent.
    pub load_centi: u32,
    /// Memory in use, in megabytes.
    pub memory_used_mb: u64,
    /// Total memory, in megabytes.
    pub memory_total_mb: u64,
    /// Disk in use, in gigabytes.
    pub disk_used_gb: u64,
    /// Total disk, in gigabytes.
    pub disk_total_gb: u64,
}

fn view(node: &domain_nodes::Node) -> NodeView {
    NodeView {
        id: node.id().to_string(),
        name: node.name().to_string(),
        hostname: node.hostname().to_string(),
        port: node.port(),
        location: node.location().to_string(),
        status: node.status().as_str().to_owned(),
        last_seen: node.last_seen().map(|seen| seen.to_string()),
        observed_at: None,
        age_seconds: None,
        stale: true,
        kinds: node.kinds().to_vec(),
        memory_total_mb: node.memory_total_mb(),
        disk_total_gb: node.disk_total_gb(),
        cpu_cores: node.cpu_cores(),
        allocated_cpu_cores: 0,
        allocated_memory_mb: 0,
        allocated_disk_gb: 0,
        software_versions: BTreeMap::new(),
        cpu_overallocate_percent: node.cpu_overallocate_percent(),
        memory_overallocate_percent: node.memory_overallocate_percent(),
        disk_overallocate_percent: node.disk_overallocate_percent(),
        scheme: node.scheme().as_str().to_owned(),
        behind_proxy: node.is_behind_proxy(),
        daemon_listen_port: node.daemon_listen_port(),
        daemon_connect_port: node.daemon_connect_port(),
        daemon_sftp_port: node.daemon_sftp_port(),
        sftp_alias: node.sftp_alias().map(str::to_owned),
        base_directory: node.base_directory().to_owned(),
        upload_size_bytes: node.upload_size_bytes(),
        public: node.is_public(),
        description: node.description().map(str::to_owned),
        tags: node.tags().iter().cloned().collect(),
        capabilities: Vec::new(),
        config: None,
        push: None,
    }
}

/// Render a node with its allocated resources and reported software versions.
async fn view_with_details(
    state: &AppState,
    node: &domain_nodes::Node,
) -> Result<NodeView, ApiError> {
    let servers = state
        .servers
        .servers()
        .list_by_node(node.id())
        .await
        .map_err(ApiError::from)?;
    let mut rendered = view(node);
    rendered.allocated_cpu_cores = servers.iter().map(|server| server.spec().cores()).sum();
    rendered.allocated_memory_mb = servers.iter().map(|server| server.spec().memory_mb()).sum();
    rendered.allocated_disk_gb = servers.iter().map(|server| server.spec().disk_gb()).sum();
    rendered.software_versions = state
        .nodes
        .software_versions(node.id())
        .await
        .map_err(ApiError::from)?;
    let now = state.clock.now();
    rendered.observed_at = node
        .observed_state()
        .map(|observed| observed.observed_at().to_string());
    rendered.age_seconds = node.observed_age(now).map(|age| age.as_secs());
    rendered.stale = node.is_observation_stale(now, app_nodes::NodeService::liveness_window());
    rendered.capabilities = capability_views(node.capabilities());
    let revisions = state
        .nodes
        .config_revisions(node.id())
        .await
        .map_err(ApiError::from)?;
    rendered.config = config_summary_view(&revisions);
    Ok(rendered)
}

fn capability_views(capabilities: &NodeCapabilities) -> Vec<NodeCapabilityView> {
    capabilities
        .iter()
        .map(|((scope, operation), state)| {
            let (state, reason) = match state {
                CapabilityState::Ready => ("ready", None),
                CapabilityState::Unavailable { reason } => ("unavailable", Some(reason.clone())),
                CapabilityState::Unsupported => ("unsupported", None),
            };
            NodeCapabilityView {
                scope: scope.as_str().to_owned(),
                operation: operation.as_str().to_owned(),
                state: state.to_owned(),
                reason,
            }
        })
        .collect()
}

fn health_view(health: &NodeHealth) -> ObservedHealthView {
    let state = match health {
        NodeHealth::Healthy => "healthy",
        NodeHealth::Degraded { .. } => "degraded",
        NodeHealth::Unhealthy { .. } => "unhealthy",
    };
    ObservedHealthView {
        state: state.to_owned(),
        reason: health.reason().map(str::to_owned),
    }
}

fn data_root_views(roots: &[ObservedDataRoot]) -> Vec<ObservedDataRootView> {
    roots
        .iter()
        .map(|root| ObservedDataRootView {
            name: root.name().to_owned(),
            available: root.available(),
            writable: root.writable(),
            capacity_bytes: root.capacity_bytes(),
            free_bytes: root.free_bytes(),
            reason: root.reason().map(str::to_owned),
        })
        .collect()
}

fn firewall_view(firewall: &FirewallEnforcement) -> ObservedFirewallView {
    let state = match firewall {
        FirewallEnforcement::Enforced => "enforced",
        FirewallEnforcement::Unavailable { .. } => "unavailable",
    };
    ObservedFirewallView {
        state: state.to_owned(),
        reason: firewall.reason().map(str::to_owned),
    }
}

fn applied_config_view(config: &ObservedAppliedConfig) -> ObservedAppliedConfigView {
    ObservedAppliedConfigView {
        revision: config.revision(),
        digest: config.digest().to_owned(),
        status: config.status().as_str().to_owned(),
        reason: config.status().reason().map(str::to_owned),
    }
}

fn observed_instance_views(instances: &[ObservedInstance]) -> Vec<ObservedInstanceStateView> {
    instances
        .iter()
        .map(|instance| ObservedInstanceStateView {
            provider_id: instance.provider_id().to_owned(),
            kind: instance.kind().as_str().to_owned(),
            lifecycle: instance.lifecycle().as_str().to_owned(),
            operation_id: instance.operation_id().map(str::to_owned),
            progress: instance.progress(),
            step: instance.step().map(str::to_owned),
            updated_at: instance.updated_at().to_string(),
        })
        .collect()
}

fn observed_snapshot_view(reading: &app_nodes::ObservedStateReading) -> ObservedSnapshotView {
    let state = reading.state();
    ObservedSnapshotView {
        boot_id: state.boot_id().to_owned(),
        revision: state.revision(),
        observed_at: reading.observed_at().to_string(),
        age_seconds: reading.age().as_secs(),
        stale: reading.age() > app_nodes::NodeService::liveness_window(),
        health: health_view(state.health()),
        software_versions: state.software_versions().clone(),
        capabilities: capability_views(state.capabilities()),
        data_roots: data_root_views(state.data_roots()),
        firewall: firewall_view(state.firewall()),
        applied_config: state.applied_config().map(applied_config_view),
        instances: observed_instance_views(state.instances()),
    }
}

fn config_revision_view(revision: &NodeConfigRevision) -> NodeConfigRevisionView {
    NodeConfigRevisionView {
        revision: revision.revision(),
        digest: revision.digest().to_owned(),
        status: revision.status().as_str().to_owned(),
        reason: revision.status().reason().map(str::to_owned),
        created_at: revision.created_at().to_string(),
        applied_revision: revision.applied_revision(),
    }
}

fn highest_applied_revision(revisions: &[NodeConfigRevision]) -> Option<u64> {
    revisions
        .iter()
        .filter_map(NodeConfigRevision::applied_revision)
        .max()
}

fn config_status_view(revisions: &[NodeConfigRevision]) -> NodeConfigStatusView {
    let latest = revisions.last();
    NodeConfigStatusView {
        latest_revision: latest.map(NodeConfigRevision::revision),
        latest_digest: latest.map(|revision| revision.digest().to_owned()),
        status: latest.map(|revision| revision.status().as_str().to_owned()),
        reason: latest.and_then(|revision| revision.status().reason().map(str::to_owned)),
        applied_revision: highest_applied_revision(revisions),
        last_error: latest.and_then(|revision| revision.last_error().map(str::to_owned)),
        revisions: revisions.iter().map(config_revision_view).collect(),
    }
}

fn config_summary_view(revisions: &[NodeConfigRevision]) -> Option<NodeConfigSummaryView> {
    let latest = revisions.last()?;
    Some(NodeConfigSummaryView {
        latest_revision: latest.revision(),
        applied_revision: highest_applied_revision(revisions),
        apply_status: latest.status().as_str().to_owned(),
        reason: latest.status().reason().map(str::to_owned),
    })
}

fn configuration_view(document: app_nodes::NodeConfigDocument) -> NodeConfigurationView {
    NodeConfigurationView {
        id: document.id.to_string(),
        name: document.name,
        hostname: document.hostname,
        port: document.port,
        scheme: document.scheme.as_str().to_owned(),
        behind_proxy: document.behind_proxy,
        daemon_listen_port: document.daemon_listen_port,
        daemon_connect_port: document.daemon_connect_port,
        daemon_sftp_port: document.daemon_sftp_port,
        sftp_alias: document.sftp_alias,
        base_directory: document.base_directory,
        upload_size_bytes: document.upload_size_bytes,
        public: document.public,
        description: document.description,
        tags: document.tags,
        panel_url: document.panel_url,
        credential: document.credential,
        credential_scope: document.credential_scope,
        credential_expires_at: document.credential_expires_at.map(|at| at.to_string()),
        enrollment_token: document.enrollment_token,
        enrollment_token_expires_at: document
            .enrollment_token_expires_at
            .map(|at| at.to_string()),
        ca_certificate: document.ca_certificate,
    }
}

fn allocation_view(allocation: &Allocation) -> AllocationView {
    AllocationView {
        id: allocation.id().to_string(),
        node_id: allocation.node_id().to_string(),
        ip: allocation.ip().to_string(),
        address: allocation.display_address(),
        port: allocation.port(),
        server_id: allocation.server_id().map(|id| id.to_string()),
        alias: allocation.alias().map(str::to_owned),
        notes: allocation.notes().to_owned(),
        locked: allocation.is_locked(),
        show_port: allocation.show_port(),
    }
}

fn parse_node(text: &str) -> Result<NodeId, ApiError> {
    text.parse()
        .map_err(|_| ApiError::bad_request("malformed node id"))
}

/// The resource request of `GET /nodes/deployable`.
#[derive(Debug, Clone, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct DeployableQuery {
    /// Requested CPU cores.
    pub cpu_cores: Option<u32>,
    /// Requested memory in megabytes.
    pub memory_mb: Option<u64>,
    /// Requested disk in gigabytes.
    pub disk_gb: Option<u64>,
    /// Requested tags, comma-separated; the node must carry every one.
    pub tags: Option<String>,
    /// Only nodes whose name contains this text, ignoring case.
    pub name: Option<String>,
    /// Only nodes in this status: `online`, `offline`, or `maintenance`.
    pub status: Option<String>,
    /// Sort key: `name`, `status`, `location`, or `id`; defaults to `name`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the node label fields.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// `GET /nodes/deployable`: nodes that can host the requested resources.
///
/// # Errors
///
/// Returns `403` without node list permission.
#[utoipa::path(get, path = "/api/v1/nodes/deployable", operation_id = "listDeployableNodes", params(DeployableQuery), responses((status = 200, body = http_core::PageOf<NodeView>), (status = 403, description = "refused")))]
pub async fn deployable(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<DeployableQuery>,
) -> Result<Json<Page<NodeView>>, ApiError> {
    actor.require(Permission::NodeList)?;
    let tags: Vec<String> = query.tags.as_deref().map_or_default(|raw| {
        raw.split(',')
            .map(str::trim)
            .filter(|tag| !tag.is_empty())
            .map(str::to_owned)
            .collect()
    });
    let name = text_filter(query.name.as_deref());
    let status = text_filter(query.status.as_deref());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "name",
        &["name", "status", "location", "id"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let nodes = state
        .nodes
        .viable_nodes(
            query.cpu_cores.unwrap_or(0),
            query.memory_mb.unwrap_or(0),
            query.disk_gb.unwrap_or(0),
            &tags,
        )
        .await
        .map_err(ApiError::from)?;
    let all: Vec<NodeId> = nodes.iter().map(domain_nodes::Node::id).collect();
    let visible = state
        .access
        .visible_nodes(actor.user_id, &all)
        .await
        .map_err(ApiError::from)?;
    let mut views = Vec::with_capacity(nodes.len());
    for node in &nodes {
        if !visible.contains(&node.id()) {
            continue;
        }
        let view = view_with_details(&state, node).await?;
        if text_matches(&view.name, name.as_deref())
            && text_matches(&view.status, status.as_deref())
        {
            views.push(view);
        }
    }
    sort_strings(&mut views, direction, |view| match sort {
        "status" => view.status.clone(),
        "location" => view.location.clone(),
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
        format!("{} {} {}", view.name, view.status, view.location)
    })))
}

/// A node connectivity probe result.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ProbeView {
    /// Whether the agent answered.
    pub reachable: bool,
    /// Whether the stats WebSocket can connect.
    pub websocket: bool,
}

/// `GET /nodes/{id}/probe`: probe reachability and WebSocket connectivity.
///
/// # Errors
///
/// Returns `403` without node view.
#[utoipa::path(get, path = "/api/v1/nodes/{id}/probe", operation_id = "probeNode", params(("id" = String, description = "The node id")), responses((status = 200, body = ProbeView), (status = 403, description = "refused")))]
pub async fn probe(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ProbeView>, ApiError> {
    actor.require(Permission::NodeView)?;
    let node = parse_node(&id)?;
    require_visible(&state, &actor, node).await?;
    let reachable = state.nodes.stats(node).await.is_ok();
    Ok(Json(ProbeView {
        reachable,
        websocket: reachable,
    }))
}

/// System information about a node's host.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NodeSystemInfoView {
    /// The host's name.
    pub hostname: String,
    /// The operating system distribution or name.
    pub os: String,
    /// The kernel version.
    pub kernel: String,
    /// The CPU architecture.
    pub architecture: String,
    /// The CPU model.
    pub cpu_model: String,
    /// Logical CPU cores.
    pub cpu_cores: u32,
    /// Total memory in megabytes.
    pub memory_total_mb: u64,
    /// Total disk space in gigabytes.
    pub disk_total_gb: u64,
}

/// A node's live resource utilization.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct UtilizationView {
    /// CPU load, as hundredths of a percent.
    pub load_centi: u32,
    /// Memory in use, in megabytes.
    pub memory_used_mb: u64,
    /// Total memory, in megabytes.
    pub memory_total_mb: u64,
    /// Disk in use, in gigabytes.
    pub disk_used_gb: u64,
    /// Total disk, in gigabytes.
    pub disk_total_gb: u64,
}

/// A node's overview: version, host facts, utilization, and IP addresses.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NodeOverviewView {
    /// The agent's software version.
    pub version: String,
    /// Instance kinds the node serves.
    pub supported_kinds: Vec<String>,
    /// System information about the host.
    pub system_info: NodeSystemInfoView,
    /// Resource utilization.
    pub utilization: UtilizationView,
    /// IP addresses assigned to the host.
    pub ip_addresses: Vec<String>,
}

/// Recent node log lines and endpoint information.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NodeDiagnosticsView {
    /// Recent log lines, oldest first.
    pub log_lines: Vec<String>,
    /// Endpoint information, keyed by name.
    pub endpoints: BTreeMap<String, String>,
}

/// Map a gateway failure for a node onto an API error.
fn node_gateway_error(node: NodeId, error: leaf_kernel::error::DomainError) -> ApiError {
    match error {
        leaf_kernel::error::DomainError::Unavailable(reason) => {
            ApiError::unreachable(format!("node {node} is unreachable: {reason}"))
        }
        other => ApiError::from(other),
    }
}

/// `GET /nodes/{id}/overview`: version, system information, utilization, and
/// IP addresses.
///
/// # Errors
///
/// Returns `403` without node view, `404` for an unknown node, and `503` when
/// the node cannot be reached.
#[utoipa::path(
    get,
    path = "/api/v1/nodes/{id}/overview",
    operation_id = "getNodeOverview",
    params(("id" = String, description = "The node id")),
    responses(
        (status = 200, body = NodeOverviewView),
        (status = 403, description = "refused"),
        (status = 404, description = "not found"),
        (status = 503, description = "node unreachable")
    )
)]
pub async fn overview(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<NodeOverviewView>, ApiError> {
    actor.require(Permission::NodeView)?;
    let node = parse_node(&id)?;
    require_visible(&state, &actor, node).await?;
    let overview = state
        .nodes
        .overview(node)
        .await
        .map_err(|error| node_gateway_error(node, error))?;

    Ok(Json(NodeOverviewView {
        version: overview.version,
        supported_kinds: overview.supported_kinds,
        system_info: NodeSystemInfoView {
            hostname: overview.system_info.hostname,
            os: overview.system_info.os,
            kernel: overview.system_info.kernel,
            architecture: overview.system_info.architecture,
            cpu_model: overview.system_info.cpu_model,
            cpu_cores: overview.system_info.cpu_cores,
            memory_total_mb: overview.system_info.memory_total_mb,
            disk_total_gb: overview.system_info.disk_total_gb,
        },
        utilization: UtilizationView {
            load_centi: overview.utilization.load_centi,
            memory_used_mb: overview.utilization.memory_used_mb,
            memory_total_mb: overview.utilization.memory_total_mb,
            disk_used_gb: overview.utilization.disk_used_gb,
            disk_total_gb: overview.utilization.disk_total_gb,
        },
        ip_addresses: overview.ip_addresses,
    }))
}

/// `GET /nodes/{id}/diagnostics`: recent redacted log lines and endpoint
/// information.
///
/// # Errors
///
/// Returns `403` without node view, `404` for an unknown node, and `503` when
/// the node cannot be reached.
#[utoipa::path(
    get,
    path = "/api/v1/nodes/{id}/diagnostics",
    operation_id = "collectNodeDiagnostics",
    params(("id" = String, description = "The node id")),
    responses(
        (status = 200, body = NodeDiagnosticsView),
        (status = 403, description = "refused"),
        (status = 404, description = "not found"),
        (status = 503, description = "node unreachable")
    )
)]
pub async fn diagnostics(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<NodeDiagnosticsView>, ApiError> {
    actor.require(Permission::NodeView)?;
    let node = parse_node(&id)?;
    require_visible(&state, &actor, node).await?;
    let diagnostics = state
        .nodes
        .diagnostics(node)
        .await
        .map_err(|error| node_gateway_error(node, error))?;

    Ok(Json(NodeDiagnosticsView {
        log_lines: diagnostics.log_lines,
        endpoints: diagnostics.endpoints,
    }))
}

/// What an administrator posts for bulk power.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct BulkPowerRequest {
    /// `start`, `stop`, `restart`, or `kill`.
    pub action: String,
    /// The selected server ids.
    pub servers: Vec<String>,
}

/// One server outcome in a bulk power action.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct BulkPowerOutcome {
    /// The server id.
    pub server_id: String,
    /// `requested`, `skipped`, or `failed`.
    pub status: String,
    /// The failure reason, when failed.
    pub error: Option<String>,
}

/// `POST /nodes/{id}/bulk-power`: apply a power action to eligible servers.
///
/// # Errors
///
/// Returns `403` without node update and `422` for an unknown action.
#[utoipa::path(post, path = "/api/v1/nodes/{id}/bulk-power", operation_id = "bulkNodePower", request_body = BulkPowerRequest, params(("id" = String, description = "The node id")), responses((status = 200, body = Vec<BulkPowerOutcome>), (status = 403, description = "refused"), (status = 422, description = "validation")))]
pub async fn bulk_power(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<BulkPowerRequest>,
) -> Result<Json<Vec<BulkPowerOutcome>>, ApiError> {
    actor.require(Permission::NodeUpdate)?;
    let node = parse_node(&id)?;
    require_visible(&state, &actor, node).await?;
    let action = match request.action.as_str() {
        "start" => domain_servers::PowerAction::Start,
        "stop" => domain_servers::PowerAction::Stop,
        "restart" => domain_servers::PowerAction::Restart,
        "kill" => domain_servers::PowerAction::Kill,
        other => {
            return Err(leaf_kernel::error::DomainError::validation(
                "action",
                format!("unknown action `{other}`"),
            )
            .into());
        }
    };
    let is_admin = actor.is_admin();
    let mut outcomes = Vec::new();
    for text in request.servers {
        let Ok(server_id) = text.parse::<leaf_kernel::id::ServerId>() else {
            outcomes.push(BulkPowerOutcome {
                server_id: text,
                status: "skipped".to_owned(),
                error: Some("malformed server id".to_owned()),
            });
            continue;
        };
        let Some(server) = state
            .servers
            .servers()
            .find_by_id(server_id)
            .await
            .map_err(ApiError::from)?
        else {
            outcomes.push(BulkPowerOutcome {
                server_id: text,
                status: "skipped".to_owned(),
                error: Some("server not found".to_owned()),
            });
            continue;
        };
        let eligible = server.node_id() == node
            && match action {
                domain_servers::PowerAction::Start => {
                    server.status() == domain_servers::ServerStatus::Stopped
                }
                _ => server.status() == domain_servers::ServerStatus::Running,
            };
        if !eligible {
            outcomes.push(BulkPowerOutcome {
                server_id: text,
                status: "skipped".to_owned(),
                error: None,
            });
            continue;
        }
        let app_actor = app_servers::Actor {
            user_id: actor.user_id,
            is_admin,
            organizations: Vec::new(),
            allowed_nodes: None,
            server_access: None,
            access_token: actor.token_id,
            audit: actor.audit(),
        };
        match state.servers.power(app_actor, server_id, action).await {
            Ok(_) => outcomes.push(BulkPowerOutcome {
                server_id: text,
                status: "requested".to_owned(),
                error: None,
            }),
            Err(error) => outcomes.push(BulkPowerOutcome {
                server_id: text,
                status: "failed".to_owned(),
                error: Some(error.to_string()),
            }),
        }
    }
    Ok(Json(outcomes))
}
/// What an administrator posts to open a node terminal session.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct OpenNodeTerminal {
    /// The server on the node the terminal runs commands in.
    pub server_id: String,
}

/// A recorded node terminal session.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NodeTerminalSessionView {
    /// The session id.
    pub id: String,
    /// The node the session runs on.
    pub node_id: String,
    /// The server the terminal is attached to.
    pub server_id: String,
    /// The administrator that opened it.
    pub user_id: String,
    /// When it opened, RFC 3339.
    pub opened_at: String,
    /// The WebSocket path that drives the session.
    pub websocket_path: String,
}

/// What an administrator posts to rebuild a node's DHCP configuration.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct RebuildDhcpRequest {
    /// The network to rebuild; blank uses `default`.
    #[serde(default)]
    pub network: String,
}

/// Query parameters for the node terminal socket.
#[derive(Debug, Clone, Deserialize)]
pub struct NodeTerminalQuery {
    /// The server on the node the terminal runs commands in.
    pub server: String,
    /// The session opened before attaching, when any.
    pub session: Option<String>,
}

/// `POST /nodes/{id}/terminal`: open and record a node terminal session.
///
/// # Errors
///
/// Returns `403` without node terminal permission, `404` for an unknown node
/// or a server outside it, and `502` when the server has no instance.
#[utoipa::path(
    post,
    path = "/api/v1/nodes/{id}/terminal",
    operation_id = "openNodeTerminal",
    request_body = OpenNodeTerminal,
    params(("id" = String, description = "The node id")),
    responses(
        (status = 201, body = NodeTerminalSessionView),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 404, description = "not found"),
        (status = 502, description = "bad gateway")
    )
)]
pub async fn open_terminal(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<OpenNodeTerminal>,
) -> Result<(StatusCode, Json<NodeTerminalSessionView>), ApiError> {
    actor.require(Permission::NodeTerminal)?;
    let node = parse_node(&id)?;
    require_visible(&state, &actor, node).await?;
    state.nodes.get(node).await.map_err(ApiError::from)?;
    let server = node_terminal_server(&state, node, &request.server_id).await?;
    if server.provider_id().is_none() {
        return Err(ApiError::bad_gateway("the server has no instance yet"));
    }
    let opened_at = state.clock.now();
    let session = uuid::Uuid::now_v7();
    http_core::record_admin_audit(
        &state,
        &actor,
        domain_audit::AuditEvent::AdminNodeTerminalOpened,
        domain_audit::AuditSubject::node(node, None),
        Vec::new(),
        serde_json::json!({
            "session": session.to_string(),
            "server_id": server.id().to_string(),
        }),
    )
    .await?;

    Ok((
        StatusCode::CREATED,
        Json(NodeTerminalSessionView {
            id: session.to_string(),
            node_id: node.to_string(),
            server_id: server.id().to_string(),
            user_id: actor.user_id.to_string(),
            opened_at: opened_at.to_string(),
            websocket_path: format!(
                "/api/v1/nodes/{node}/terminal/ws?server={}&session={session}",
                server.id()
            ),
        }),
    ))
}

/// `GET /nodes/{id}/terminal/ws`: an interactive terminal to a server on the
/// node, driven through the node agent.
///
/// Each text frame is one command; the reply is a JSON frame with `output`
/// and `exit_code`, or an `error`. Closing the socket records the session
/// duration in the admin log.
///
/// # Errors
///
/// Returns `403` without node terminal permission, `404` for an unknown node
/// or a server outside it, `502` when the server has no instance, and `400`
/// for a request that is not a WebSocket upgrade.
#[utoipa::path(
    get,
    path = "/api/v1/nodes/{id}/terminal/ws",
    operation_id = "openNodeTerminalSocket",
    params(
        ("id" = String, description = "The node id"),
        ("server" = String, Query, description = "The server on the node the terminal runs commands in"),
        ("session" = Option<String>, Query, description = "The session opened before attaching, when any")
    ),
    responses(
        (status = 101, description = "WebSocket terminal stream"),
        (status = 400, description = "not a websocket upgrade"),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 404, description = "not found"),
        (status = 429, description = "rate limited"),
        (status = 502, description = "server has no instance")
    )
)]
pub async fn terminal_socket(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<NodeTerminalQuery>,
    upgrade: Result<WebSocketUpgrade, axum::extract::ws::rejection::WebSocketUpgradeRejection>,
) -> Result<Response, ApiError> {
    actor.require(Permission::NodeTerminal)?;
    let node = parse_node(&id)?;
    require_visible(&state, &actor, node).await?;
    state.nodes.get(node).await.map_err(ApiError::from)?;
    let server = node_terminal_server(&state, node, &query.server).await?;
    let instance = InstanceRef::parse(
        server.kind().as_str(),
        server
            .provider_id()
            .ok_or_else(|| ApiError::bad_gateway("the server has no instance yet"))?,
    )
    .map_err(ApiError::from)?;
    state.check_rate_limit(
        http_core::RateLimitAction::WebsocketConnect,
        http_core::RateLimitSubject::Server(server.id()),
        actor.user_id,
        true,
    )?;
    let upgrade = upgrade.map_err(|_| ApiError::bad_request("expected a websocket upgrade"))?;
    let session = query.session.unwrap_or_default();
    let started = state.clock.now().as_millisecond();
    Ok(upgrade.on_upgrade(move |socket| {
        bridge_node_terminal(
            socket,
            state,
            node,
            server.id(),
            instance,
            actor,
            session,
            started,
        )
    }))
}

async fn node_terminal_server(
    state: &AppState,
    node: NodeId,
    server_text: &str,
) -> Result<domain_servers::Server, ApiError> {
    let server_id: ServerId = server_text
        .parse()
        .map_err(|_| ApiError::bad_request("malformed server id"))?;
    let server = state
        .servers
        .servers()
        .find_by_id(server_id)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| leaf_kernel::error::DomainError::not_found("server"))?;
    if server.node_id() != node {
        return Err(leaf_kernel::error::DomainError::not_found("server").into());
    }
    Ok(server)
}

#[expect(
    clippy::too_many_arguments,
    reason = "the bridge owns the socket, target, actor, and session timing"
)]
async fn bridge_node_terminal(
    mut socket: WebSocket,
    state: AppState,
    node: NodeId,
    server_id: ServerId,
    instance: InstanceRef,
    actor: Actor,
    session: String,
    started_ms: i64,
) {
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
        let gateway = state.servers.gateway();
        let resources: &dyn NodeResourceGateway = gateway.as_ref();
        let program = ["sh".to_owned(), "-c".to_owned(), command];
        let payload = match tokio::time::timeout(
            NODE_TERMINAL_COMMAND_TIMEOUT,
            resources.exec(node, &instance, &program),
        )
        .await
        {
            Ok(Ok(output)) => serde_json::json!({
                "type": "output",
                "output": truncate_node_terminal_output(combined_output(&output)),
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
    let duration_ms = (state.clock.now().as_millisecond() - started_ms).max(0);
    let _ = http_core::record_admin_audit(
        &state,
        &actor,
        domain_audit::AuditEvent::AdminNodeTerminal,
        domain_audit::AuditSubject::node(node, None),
        Vec::new(),
        serde_json::json!({
            "session": session,
            "server_id": server_id.to_string(),
            "duration_ms": duration_ms,
        }),
    )
    .await;
}

const NODE_TERMINAL_COMMAND_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
const NODE_TERMINAL_OUTPUT_LIMIT: usize = 64 * 1024;

fn combined_output(output: &domain_nodes::gateway::ExecOutput) -> String {
    let mut combined = output.stdout.clone();
    if !output.stderr.is_empty() {
        if !combined.is_empty() && !combined.ends_with('\n') {
            combined.push('\n');
        }
        combined.push_str(&output.stderr);
    }
    combined
}

fn truncate_node_terminal_output(mut output: String) -> String {
    if output.len() > NODE_TERMINAL_OUTPUT_LIMIT {
        output.truncate(NODE_TERMINAL_OUTPUT_LIMIT);
    }
    output
}

/// `POST /nodes/{id}/dhcp/rebuild`: rebuild the node's DHCP configuration.
///
/// # Errors
///
/// Returns `403` without the DHCP rebuild permission, `404` for an unknown or
/// invisible node, and `503` when the node is unreachable.
#[utoipa::path(
    post,
    path = "/api/v1/nodes/{id}/dhcp/rebuild",
    operation_id = "rebuildNodeDhcp",
    request_body = RebuildDhcpRequest,
    params(("id" = String, description = "The node id")),
    responses(
        (status = 204, description = "rebuilt"),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 404, description = "not found"),
        (status = 503, description = "node unreachable")
    )
)]
pub async fn rebuild_dhcp(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Option<Json<RebuildDhcpRequest>>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::DhcpRebuild)?;
    let node = parse_node(&id)?;
    require_visible(&state, &actor, node).await?;
    state.nodes.get(node).await.map_err(ApiError::from)?;
    let network = body
        .map(|Json(request)| request.network)
        .filter(|network| !network.trim().is_empty())
        .unwrap_or_else(|| "default".to_owned());
    state
        .clustering
        .rebuild_dhcp(node, &network)
        .await
        .map_err(|error| node_gateway_error(node, error))?;
    http_core::record_admin_audit(
        &state,
        &actor,
        domain_audit::AuditEvent::AdminNodeDhcpRebuilt,
        domain_audit::AuditSubject::node(node, None),
        Vec::new(),
        serde_json::json!({ "network": network }),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}
fn parse_allocation(text: &str) -> Result<AllocationId, ApiError> {
    text.parse()
        .map_err(|_| ApiError::bad_request("malformed allocation id"))
}

/// Refuse a node outside the actor's role restrictions as if it were absent.
async fn require_visible(state: &AppState, actor: &Actor, node: NodeId) -> Result<(), ApiError> {
    let visible = state
        .access
        .visible_nodes(actor.user_id, &[node])
        .await
        .map_err(ApiError::from)?;
    if visible.contains(&node) {
        Ok(())
    } else {
        Err(leaf_kernel::error::DomainError::not_found("node").into())
    }
}

/// Build the node and allocation routers.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/nodes", route_get(list).post(register))
        // Registered before the `{id}` route so the literal path wins.
        .route("/api/v1/nodes/placement", route_get(placement))
        .route("/api/v1/nodes/deployable", route_get(deployable))
        .route("/api/v1/nodes/{id}/probe", route_get(probe))
        .route("/api/v1/nodes/{id}/overview", route_get(overview))
        .route("/api/v1/nodes/{id}/diagnostics", route_get(diagnostics))
        .route(
            "/api/v1/nodes/{id}/bulk-power",
            axum::routing::post(bulk_power),
        )
        .route(
            "/api/v1/nodes/{id}/terminal",
            axum::routing::post(open_terminal),
        )
        .route("/api/v1/nodes/{id}/terminal/ws", route_get(terminal_socket))
        .route(
            "/api/v1/nodes/{id}/dhcp/rebuild",
            axum::routing::post(rebuild_dhcp),
        )
        .route("/api/v1/nodes/{id}/configuration", route_get(configuration))
        .route("/api/v1/nodes/{id}/deployment", route_get(deployment))
        .route(
            "/api/v1/nodes/{id}/observed-state",
            route_get(observed_state),
        )
        .route("/api/v1/nodes/{id}/config-status", route_get(config_status))
        .route(
            "/api/v1/nodes/{id}/rotate-credential",
            axum::routing::post(rotate_credential),
        )
        .route(
            "/api/v1/nodes/{id}/enrollment-token",
            axum::routing::post(issue_enrollment_token),
        )
        .route("/api/v1/nodes/{id}/enroll", axum::routing::post(enroll))
        .route(
            "/api/v1/node-agent/nodes/{id}/configuration",
            route_get(agent_configuration),
        )
        .route(
            "/api/v1/node-agent/nodes/{id}/reset",
            axum::routing::post(agent_reset),
        )
        .route(
            "/api/v1/nodes/{id}",
            route_get(get).patch(update).delete(remove),
        )
        .route(
            "/api/v1/nodes/{id}/allocations",
            route_get(list_allocations).post(create_allocation),
        )
        .route(
            "/api/v1/nodes/{id}/allocations/bulk",
            axum::routing::post(create_bulk_allocations),
        )
        .route(
            "/api/v1/allocations/available",
            route_get(available_allocations),
        )
        .route(
            "/api/v1/allocations/{id}",
            route_get(get_allocation).delete(remove_allocation),
        )
        .route("/api/v1/nodes/{id}/stats/stream", route_get(stats_stream))
}

/// The `OpenAPI` paths this crate owns.
#[must_use]
pub fn document() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(
        paths(
            list,
            register,
            get,
            update,
            remove,
            placement,
            deployable,
            probe,
            overview,
            diagnostics,
            bulk_power,
            open_terminal,
            rebuild_dhcp,
            list_allocations,
            available_allocations,
            create_allocation,
            create_bulk_allocations,
            get_allocation,
            remove_allocation,
            configuration,
            observed_state,
            config_status,
            agent_configuration,
            agent_reset,
            deployment,
            rotate_credential,
            issue_enrollment_token,
            enroll,
            stats_stream,
            terminal_socket
        ),
        components(schemas(
            NodeView,
            RegisterNode,
            UpdateNode,
            AllocationView,
            AvailableAllocationView,
            CreateAllocation,
            BulkAllocationRequest,
            ProbeView,
            BulkPowerRequest,
            BulkPowerOutcome,
            NodePushView,
            NodeConfigurationView,
            OpenNodeTerminal,
            NodeTerminalSessionView,
            RebuildDhcpRequest,
            NodeDeploymentView,
            NodeCredentialView,
            ObservedStateResponse,
            ObservedSnapshotView,
            NodeCapabilityView,
            ObservedHealthView,
            ObservedDataRootView,
            ObservedFirewallView,
            ObservedAppliedConfigView,
            ObservedInstanceStateView,
            NodeConfigStatusView,
            NodeConfigRevisionView,
            NodeConfigSummaryView,
            EnrollmentTokenView,
            EnrollNode,
            EnrollmentView,
            NodeSystemInfoView,
            UtilizationView,
            NodeOverviewView,
            NodeDiagnosticsView,
        ))
    )]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
}
