//! Platform administration: plans, API credentials, notices, email, recipes,
//! hooks, panel settings, imports, baremetal, load balancers, passthrough
//! devices, node and server groups, and high availability.
use std::collections::BTreeMap;

pub mod panel;
pub mod tools;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{delete, get as route_get, post as route_post, put as route_put};
use axum::{Json, Router};
use domain_access::Permission;
use domain_platform::{
    ApiCredential, ApiCredentialId, BaremetalId, BaremetalServer, CloudSetup, CredentialScope,
    DeviceKind, DiscoveredInstance, EmailSettings, EmailTemplate, EmailTemplateKind,
    HighAvailability, HookPoint, HookRegistration, ImportPlatform, ImportSource, ImportSourceId,
    LoadBalancer, LoadBalancerAlgorithm, LoadBalancerId, LoadBalancerMode, LoadBalancerStats,
    ManagementController, NodeGroup, NodeGroupId, Notice, NoticeAudience, NoticeId, PanelSetting,
    PassthroughDevice, PassthroughDeviceId, PlanFeatures, PlanResources, Recipe, RecipeId,
    ServerGroup, ServerGroupId, UserPlan, UserPlanCaps, VpsPlan, VpsPlanId,
};
use http_core::{
    Actor, ApiError, AppState, CurrentUser, Page, SearchPageQuery, SortDirection, resolve_sort,
    sort_strings, text_filter, text_matches,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use utoipa::{IntoParams, ToSchema};
/// The filters, sort, and page of API credential lists.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct CredentialListQuery {
    /// Only credentials in this scope: `admin` or `end_user`.
    pub scope: Option<String>,
    /// Only credentials whose memo contains this text, ignoring case.
    pub memo: Option<String>,
    /// Sort key: `memo`, `scope`, `key_id`, or `id`; defaults to `memo`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the credential memo or key id.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The filters, sort, and page of notice lists.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct NoticeListQuery {
    /// Only notices whose title contains this text, ignoring case.
    pub title: Option<String>,
    /// Only active (`true`) or inactive (`false`) notices.
    pub active: Option<bool>,
    /// Sort key: `title` or `id`; defaults to `title`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the notice title.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The filters, sort, and page of email template lists.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct EmailTemplateListQuery {
    /// Only templates of this kind.
    pub kind: Option<String>,
    /// Sort key: `kind` or `id`; defaults to `kind`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the template kind.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The filters, sort, and page of import source lists.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ImportSourceListQuery {
    /// Only sources of this platform.
    pub platform: Option<String>,
    /// Only sources whose address contains this text, ignoring case.
    pub address: Option<String>,
    /// Sort key: `platform`, `address`, or `id`; defaults to `platform`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the platform or address.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The filters, sort, and page of passthrough device lists.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PassthroughListQuery {
    /// Only devices of this kind: `gpu`, `usb`, or `other`.
    pub kind: Option<String>,
    /// Only devices whose vendor id contains this text.
    pub vendor_id: Option<String>,
    /// Sort key: `kind`, `vendor_id`, `node_id`, or `id`; defaults to `kind`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the device label fields.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The filters, sort, and page of node group lists.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct NodeGroupListQuery {
    /// Only groups whose name contains this text, ignoring case.
    pub name: Option<String>,
    /// Sort key: `name` or `id`; defaults to `name`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the group name.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The filters, sort, and page of server group lists.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ServerGroupListQuery {
    /// Only groups whose name contains this text, ignoring case.
    pub name: Option<String>,
    /// Sort key: `name` or `id`; defaults to `name`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the group name.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

// --- Plans ------------------------------------------------------------------

/// The resources of a VPS plan.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, ToSchema)]
pub struct ResourcesView {
    /// Virtual CPU cores.
    pub cores: u32,
    /// Memory in megabytes.
    pub memory_mb: u64,
    /// Disk in gigabytes.
    pub disk_gb: u64,
    /// Monthly bandwidth in gigabytes; zero means unlimited.
    pub bandwidth_gb: u64,
}

/// The feature switches of a VPS plan.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each switch is an independent plan entitlement read from the API"
)]
#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, ToSchema)]
pub struct FeaturesView {
    /// ISO images may be attached.
    #[serde(default)]
    pub iso: bool,
    /// Rescue mode may be enabled.
    #[serde(default)]
    pub rescue: bool,
    /// Self-shutdown may be configured.
    #[serde(default)]
    pub self_shutdown: bool,
    /// The OS may be rebuilt.
    #[serde(default)]
    pub rebuild: bool,
    /// VPCs may be created.
    #[serde(default)]
    pub vpc: bool,
}

/// One VPS plan as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct VpsPlanView {
    /// The plan id.
    pub id: String,
    /// The plan name.
    pub name: String,
    /// The resources.
    pub resources: ResourcesView,
    /// The feature switches.
    pub features: FeaturesView,
    /// The OS reinstall limit; zero means unlimited.
    pub reinstall_limit: u32,
    /// The price in cents, when set.
    pub price_cents: Option<u64>,
    /// Whether the plan can be selected at creation.
    pub enabled: bool,
}

/// What an administrator posts to create a VPS plan.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateVpsPlan {
    /// The plan name.
    pub name: String,
    /// The resources.
    pub resources: ResourcesView,
    /// The feature switches.
    #[serde(default)]
    pub features: FeaturesView,
    /// The OS reinstall limit; zero means unlimited.
    #[serde(default)]
    pub reinstall_limit: u32,
    /// Pricing metadata, when set.
    pub price_cents: Option<u64>,
}

/// The caps of a user plan.
#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, ToSchema)]
pub struct CapsView {
    /// Maximum servers; zero means unlimited.
    #[serde(default)]
    pub max_servers: u32,
    /// Maximum total memory in megabytes; zero means unlimited.
    #[serde(default)]
    pub max_memory_mb: u64,
    /// Maximum total disk in gigabytes; zero means unlimited.
    #[serde(default)]
    pub max_disk_gb: u64,
    /// Maximum monthly bandwidth in gigabytes; zero means unlimited.
    #[serde(default)]
    pub max_bandwidth_gb: u64,
    /// Maximum backups; zero means unlimited.
    #[serde(default)]
    pub max_backups: u32,
    /// Maximum VPCs; zero means unlimited.
    #[serde(default)]
    pub max_vpcs: u32,
    /// Whether the user may create servers from plans.
    #[serde(default)]
    pub can_use_plans: bool,
}

/// One user plan as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct UserPlanView {
    /// The plan id.
    pub id: String,
    /// The plan name.
    pub name: String,
    /// The caps.
    pub caps: CapsView,
}

/// What an administrator posts to create a user plan.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateUserPlan {
    /// The plan name.
    pub name: String,
    /// The caps.
    pub caps: CapsView,
}

// --- API credentials --------------------------------------------------------

/// One API credential as the API renders it; the secret is never returned.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CredentialView {
    /// The credential id.
    pub id: String,
    /// The public key id.
    pub key_id: String,
    /// The owner id.
    pub owner_id: String,
    /// `admin` or `end_user`.
    pub scope: String,
    /// The memo.
    pub memo: String,
    /// The allowed source addresses, as IPs or CIDRs; empty allows any.
    pub allowed_ips: Vec<String>,
    /// Whether calls made with the pair are written to the API log.
    pub logging: bool,
    /// Whether the pair is revoked.
    pub revoked: bool,
}

/// What a caller posts to create an API credential.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateCredential {
    /// `admin` or `end_user`.
    #[serde(default = "default_scope")]
    pub scope: String,
    /// An optional memo.
    #[serde(default)]
    pub memo: String,
    /// An optional source address allowlist.
    #[serde(default)]
    pub allowed_ips: Vec<String>,
    /// Whether calls made with the pair are written to the API log.
    #[serde(default = "default_logging")]
    pub logging: bool,
}

fn default_scope() -> String {
    "end_user".to_owned()
}

const fn default_logging() -> bool {
    true
}

/// What a caller changes about an API credential.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct UpdateCredential {
    /// A new memo.
    pub memo: Option<String>,
    /// A replacement source address allowlist.
    pub allowed_ips: Option<Vec<String>>,
    /// Whether calls are written to the API log.
    pub logging: Option<bool>,
}

/// A newly created credential, with the secret shown once.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CreatedCredentialView {
    /// The credential metadata.
    pub credential: CredentialView,
    /// The secret, shown once and never recoverable.
    pub secret: String,
}

// --- Notices, email, recipes, hooks, settings -------------------------------

/// One notice as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NoticeView {
    /// The notice id.
    pub id: String,
    /// The title.
    pub title: String,
    /// The body.
    pub body: String,
    /// Whether the notice is active.
    pub active: bool,
    /// `all`, `admins`, or `users`.
    pub audience: String,
    /// Target account ids for `users`.
    pub users: Vec<String>,
}

/// What an administrator posts to create a notice.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateNotice {
    /// The title.
    pub title: String,
    /// The body.
    pub body: String,
    /// `all`, `admins`, or `users`.
    #[serde(default = "default_all")]
    pub audience: String,
    /// Target account ids for `users`.
    #[serde(default)]
    pub users: Vec<String>,
}

/// What an administrator sends to edit a notice.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct UpdateNotice {
    /// The title.
    pub title: String,
    /// The body.
    pub body: String,
    /// `all`, `admins`, or `users`.
    #[serde(default = "default_all")]
    pub audience: String,
    /// Target account ids for `users`.
    #[serde(default)]
    pub users: Vec<String>,
}

fn default_all() -> String {
    "all".to_owned()
}

/// One email template as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct EmailTemplateView {
    /// The template id.
    pub id: String,
    /// The template kind.
    pub kind: String,
    /// The subject template.
    pub subject: String,
    /// The body template.
    pub body: String,
}

/// What an administrator posts to create an email template.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateEmailTemplate {
    /// The template kind.
    pub kind: String,
    /// The subject template.
    pub subject: String,
    /// The body template.
    pub body: String,
}

/// The mail settings as the API renders them; the password is never returned.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct EmailSettingsView {
    /// `smtp` or `local`.
    pub transport: String,
    /// The SMTP host.
    pub host: String,
    /// The SMTP port.
    pub port: u16,
    /// The SMTP username.
    pub username: String,
    /// Whether a password is stored.
    pub has_password: bool,
    /// The sender address.
    pub from_address: String,
    /// Mail setting keys locked by the process environment.
    pub locked_fields: Vec<String>,
}

/// What an administrator posts to save mail settings.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SaveEmailSettings {
    /// `smtp` or `local`.
    pub transport: String,
    /// The SMTP host.
    #[serde(default)]
    pub host: String,
    /// The SMTP port.
    #[serde(default)]
    pub port: u16,
    /// The SMTP username.
    #[serde(default)]
    pub username: String,
    /// The sender address.
    pub from_address: String,
    /// An encrypted password, when set.
    pub password_ciphertext: Option<String>,
}

/// One recipe as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct RecipeView {
    /// The recipe id.
    pub id: String,
    /// The recipe name.
    pub name: String,
    /// The description.
    pub description: String,
    /// The OS list the recipe supports.
    pub supported_os: Vec<String>,
    /// The bash script.
    pub script: String,
}

/// What an administrator posts to create a recipe.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateRecipe {
    /// The recipe name.
    pub name: String,
    /// The description.
    #[serde(default)]
    pub description: String,
    /// The OS list the recipe supports.
    #[serde(default)]
    pub supported_os: Vec<String>,
    /// The bash script.
    pub script: String,
}

/// One hook registration as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct HookView {
    /// The hook point.
    pub point: String,
    /// The extension name.
    pub extension: String,
    /// The execution priority; lower runs first.
    pub priority: i32,
}

/// What an administrator posts to register a hook.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct RegisterHook {
    /// The hook point.
    pub point: String,
    /// The extension name.
    pub extension: String,
    /// The execution priority; lower runs first.
    #[serde(default)]
    pub priority: i32,
}

/// One panel setting as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SettingView {
    /// The setting key.
    pub key: String,
    /// The setting value.
    pub value: String,
    /// Whether the value is locked by the environment.
    pub read_only: bool,
}

/// What an administrator posts to save a panel setting.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SaveSetting {
    /// The setting value.
    pub value: String,
    /// Whether the value is locked by the environment.
    #[serde(default)]
    pub read_only: bool,
}

// --- Imports, baremetal, load balancers, passthrough ------------------------

/// One discovered instance.
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct DiscoveredInstanceView {
    /// The source platform's identifier.
    pub external_id: String,
    /// The instance name.
    pub name: String,
    /// CPU cores.
    pub cores: u32,
    /// Memory in megabytes.
    pub memory_mb: u64,
    /// Disk in gigabytes.
    pub disk_gb: u64,
    /// The source node placement.
    pub node: String,
}

/// One import source as the API renders it; credentials are never returned.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ImportSourceView {
    /// The source id.
    pub id: String,
    /// The platform.
    pub platform: String,
    /// The source address.
    pub address: String,
    /// Whether credentials are stored.
    pub has_credentials: bool,
    /// The discovered instances.
    pub discovered: Vec<DiscoveredInstanceView>,
}

/// What an administrator posts to register an import source.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateImportSource {
    /// The platform: `solusvm`, `proxmox`, `openvz`, `xen`, `xenserver`, `kvm`,
    /// or `vmware`.
    pub platform: String,
    /// The source address.
    pub address: String,
    /// Encrypted credentials, when needed.
    pub credentials_ciphertext: Option<String>,
}

/// What an administrator posts to record discovered instances.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SetDiscovered {
    /// The discovered instances.
    pub instances: Vec<DiscoveredInstanceView>,
}

/// One baremetal server as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct BaremetalView {
    /// The server id.
    pub id: String,
    /// The name.
    pub name: String,
    /// The hardware profile.
    pub hardware: String,
    /// `ipmi`, `redfish`, or `vendor`.
    pub controller: String,
    /// The management address.
    pub management_address: String,
    /// Whether the server is powered on.
    pub powered_on: bool,
    /// The reported health.
    pub health: String,
}

/// What an administrator posts to register a baremetal server.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateBaremetal {
    /// The name.
    pub name: String,
    /// The hardware profile.
    #[serde(default)]
    pub hardware: String,
    /// `ipmi`, `redfish`, or `vendor`.
    pub controller: String,
    /// The management address.
    pub management_address: String,
}

/// What an administrator posts to power a baremetal server.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct BaremetalPower {
    /// Whether the server is powered on.
    pub on: bool,
}

/// One load balancer member as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct LbMemberView {
    /// The server id.
    pub server_id: String,
    /// The target port.
    pub port: u16,
    /// The weight.
    pub weight: u16,
    /// Whether the member passes its health check.
    pub healthy: bool,
}

/// One load balancer as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct LoadBalancerView {
    /// The balancer id.
    pub id: String,
    /// The name.
    pub name: String,
    /// The listen address.
    pub address: String,
    /// The listen port.
    pub port: u16,
    /// `tcp` or `http`.
    pub mode: String,
    /// `round_robin`, `least_connections`, or `source`.
    pub algorithm: String,
    /// The members.
    pub members: Vec<LbMemberView>,
    /// Requests per second.
    pub requests_per_second: u64,
    /// Active connections.
    pub active_connections: u64,
}

/// What an administrator posts to create a load balancer.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateLoadBalancer {
    /// The name.
    pub name: String,
    /// The listen address.
    pub address: String,
    /// The listen port.
    pub port: u16,
    /// `tcp` or `http`.
    pub mode: String,
    /// `round_robin`, `least_connections`, or `source`.
    pub algorithm: String,
}

/// What an administrator posts to add a member.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct AddLbMember {
    /// The server id.
    pub server_id: String,
    /// The target port.
    pub port: u16,
    /// The weight.
    pub weight: u16,
}

/// What an administrator posts to report load balancer statistics.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ReportLbStats {
    /// Requests per second.
    pub requests_per_second: u64,
    /// Active connections.
    pub active_connections: u64,
}

/// One passthrough device as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PassthroughView {
    /// The device id.
    pub id: String,
    /// The reporting node.
    pub node_id: String,
    /// The vendor id.
    pub vendor_id: String,
    /// The product id.
    pub product_id: String,
    /// `gpu`, `usb`, or `other`.
    pub kind: String,
    /// Whether the device is exposed as a VGA controller.
    pub vga_controller: bool,
    /// The VM the device is assigned to, if any.
    pub assigned_to: Option<String>,
}

/// What an administrator posts to attach a passthrough device.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct AttachPassthrough {
    /// The server id.
    pub server_id: String,
    /// Whether the node supports hot-plug.
    #[serde(default)]
    pub hot_plug: bool,
}

// --- Clustering -------------------------------------------------------------

/// One node group as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NodeGroupView {
    /// The group id.
    pub id: String,
    /// The group name.
    pub name: String,
    /// Member node ids.
    pub nodes: Vec<String>,
}

/// One server group as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ServerGroupView {
    /// The group id.
    pub id: String,
    /// The group name.
    pub name: String,
    /// Member server ids.
    pub members: Vec<String>,
}

/// One HA record as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct HaView {
    /// The server id.
    pub server_id: String,
    /// Whether HA is enabled.
    pub enabled: bool,
    /// The original node.
    pub original_node: String,
    /// The failover node, when any.
    pub failover_node: Option<String>,
}

/// What an administrator posts to create a group.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateGroup {
    /// The group name.
    pub name: String,
}

/// What an administrator posts to add a member to a group.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct AddGroupMember {
    /// The node or server id.
    pub id: String,
}

/// What an administrator posts to set HA.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SetHa {
    /// Whether HA is enabled.
    pub enabled: bool,
    /// Whether the node has shared storage.
    #[serde(default)]
    pub node_has_shared_storage: bool,
}

// --- Handlers: plans --------------------------------------------------------

/// `GET /plans/vps`: every VPS plan.
///
/// # Errors
///
/// Propagates storage failures.
#[utoipa::path(
    get,
    path = "/api/v1/plans/vps",
    operation_id = "listVpsPlans",
    params(SearchPageQuery),
    responses((status = 200, body = http_core::PageOf<VpsPlanView>), (status = 401, description = "no session"))
)]
pub async fn list_vps_plans(
    _user: CurrentUser,
    State(state): State<AppState>,
    query: Query<SearchPageQuery>,
) -> Result<Json<Page<VpsPlanView>>, ApiError> {
    let plans = state
        .platform
        .list_vps_plans()
        .await
        .map_err(ApiError::from)?;
    Ok(Json(query.0.filter_and_paginate(
        plans.iter().map(vps_plan_view).collect(),
        |view| view.name.clone(),
    )))
}

/// `POST /plans/vps`: create a VPS plan.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `409` for a duplicate name, and
/// `422` for invalid fields.
#[utoipa::path(
    post,
    path = "/api/v1/plans/vps",
    operation_id = "createVpsPlan",
    request_body = CreateVpsPlan,
    responses((status = 201, body = VpsPlanView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 409, description = "conflict"), (status = 422, description = "validation"))
)]
pub async fn create_vps_plan(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<CreateVpsPlan>,
) -> Result<(StatusCode, Json<VpsPlanView>), ApiError> {
    actor.require(Permission::PlanCreate)?;
    let resources = PlanResources::new(
        request.resources.cores,
        request.resources.memory_mb,
        request.resources.disk_gb,
        request.resources.bandwidth_gb,
    )
    .map_err(ApiError::from)?;
    let features = PlanFeatures {
        iso: request.features.iso,
        rescue: request.features.rescue,
        self_shutdown: request.features.self_shutdown,
        rebuild: request.features.rebuild,
        vpc: request.features.vpc,
    };
    let plan = state
        .platform
        .create_vps_plan(request.name, resources, features, request.reinstall_limit)
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(vps_plan_view(&plan))))
}

/// `DELETE /plans/vps/{id}`: delete an unused VPS plan.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an unknown plan, and `409`
/// when referenced by servers.
#[utoipa::path(
    delete,
    path = "/api/v1/plans/vps/{id}",
    operation_id = "deleteVpsPlan",
    params(("id" = String, description = "The plan id")),
    responses((status = 204, description = "deleted"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn delete_vps_plan(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::PlanDelete)?;
    let id: VpsPlanId = id.parse().map_err(ApiError::from)?;
    state
        .platform
        .delete_vps_plan(id)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /plans/user`: every user plan.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    get,
    path = "/api/v1/plans/user",
    operation_id = "listUserPlans",
    params(SearchPageQuery),
    responses((status = 200, body = http_core::PageOf<UserPlanView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_user_plans(
    actor: Actor,
    State(state): State<AppState>,
    query: Query<SearchPageQuery>,
) -> Result<Json<Page<UserPlanView>>, ApiError> {
    actor.require(Permission::PlanList)?;
    let plans = state
        .platform
        .list_user_plans()
        .await
        .map_err(ApiError::from)?;
    Ok(Json(query.0.filter_and_paginate(
        plans.iter().map(user_plan_view).collect(),
        |view| view.name.clone(),
    )))
}

/// `POST /plans/user`: create a user plan.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for a blank name.
#[utoipa::path(
    post,
    path = "/api/v1/plans/user",
    operation_id = "createUserPlan",
    request_body = CreateUserPlan,
    responses((status = 201, body = UserPlanView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn create_user_plan(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<CreateUserPlan>,
) -> Result<(StatusCode, Json<UserPlanView>), ApiError> {
    actor.require(Permission::PlanCreate)?;
    let caps = UserPlanCaps {
        max_servers: request.caps.max_servers,
        max_memory_mb: request.caps.max_memory_mb,
        max_disk_gb: request.caps.max_disk_gb,
        max_bandwidth_gb: request.caps.max_bandwidth_gb,
        max_backups: request.caps.max_backups,
        max_vpcs: request.caps.max_vpcs,
        can_use_plans: request.caps.can_use_plans,
    };
    let plan = state
        .platform
        .create_user_plan(request.name, caps)
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(user_plan_view(&plan))))
}

// --- Handlers: API credentials ----------------------------------------------

/// `GET /api-credentials`: the caller's API credentials.
///
/// # Errors
///
/// Propagates storage failures.
#[utoipa::path(
    get,
    path = "/api/v1/api-credentials",
    operation_id = "listApiCredentials",
    params(CredentialListQuery),
    responses((status = 200, body = http_core::PageOf<CredentialView>), (status = 401, description = "no session"))
)]
pub async fn list_credentials(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<CredentialListQuery>,
) -> Result<Json<Page<CredentialView>>, ApiError> {
    let scope = query
        .scope
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty());
    let memo = text_filter(query.memo.as_deref());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "memo",
        &["memo", "scope", "key_id", "id"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let credentials = state
        .platform
        .list_credentials(actor.user_id)
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<CredentialView> = credentials
        .iter()
        .map(credential_view)
        .filter(|view| scope.is_none_or(|scope| view.scope == scope))
        .filter(|view| text_matches(&view.memo, memo.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "scope" => view.scope.clone(),
        "key_id" => view.key_id.clone(),
        "id" => view.id.clone(),
        _ => view.memo.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!("{} {}", view.memo, view.key_id)
    })))
}

/// `POST /api-credentials`: create an API credential pair.
///
/// # Errors
///
/// Returns `403` when a non-administrator requests an administrator pair.
#[utoipa::path(
    post,
    path = "/api/v1/api-credentials",
    operation_id = "createApiCredential",
    request_body = CreateCredential,
    responses((status = 201, body = CreatedCredentialView), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn create_credential(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<CreateCredential>,
) -> Result<(StatusCode, Json<CreatedCredentialView>), ApiError> {
    if state.settings.demo_mode() {
        return Err(ApiError::forbidden());
    }
    let scope = match request.scope.as_str() {
        "admin" => {
            actor.require(Permission::ApiCredentialCreate)?;
            CredentialScope::Admin
        }
        "end_user" => CredentialScope::EndUser,
        other => {
            return Err(
                DomainError::validation("scope", format!("unknown scope `{other}`")).into(),
            );
        }
    };
    let key_id = format!("leaf_{}", uuid::Uuid::now_v7().simple());
    let secret = format!(
        "{}{}",
        uuid::Uuid::now_v7().simple(),
        uuid::Uuid::now_v7().simple()
    );
    let hash = Sha256::digest(secret.as_bytes());
    let secret_hash = hex::encode(hash);
    let credential = state
        .platform
        .create_credential(key_id, actor.user_id, scope, secret_hash)
        .await
        .map_err(ApiError::from)?;
    let credential = state
        .platform
        .update_credential(
            credential.id(),
            Some(request.memo),
            Some(request.allowed_ips),
            Some(request.logging),
        )
        .await
        .map_err(ApiError::from)?;
    Ok((
        StatusCode::CREATED,
        Json(CreatedCredentialView {
            credential: credential_view(&credential),
            secret,
        }),
    ))
}

/// `PATCH /api-credentials/{id}`: edit a credential's memo, allowlist, or
/// logging flag.
///
/// # Errors
///
/// Returns `404` for an unknown credential and `422` for an invalid allowlist.
#[utoipa::path(
    patch,
    path = "/api/v1/api-credentials/{id}",
    operation_id = "updateApiCredential",
    request_body = UpdateCredential,
    params(("id" = String, description = "The credential id")),
    responses((status = 200, body = CredentialView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 422, description = "validation"))
)]
pub async fn update_credential(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<UpdateCredential>,
) -> Result<Json<CredentialView>, ApiError> {
    let id: ApiCredentialId = id.parse().map_err(ApiError::from)?;
    let owned = state
        .platform
        .list_credentials(actor.user_id)
        .await
        .map_err(ApiError::from)?;
    let can_manage = owned.iter().any(|credential| credential.id() == id)
        || actor.allows(Permission::ApiCredentialUpdate);
    if !can_manage {
        return Err(ApiError::from(DomainError::not_found("api credential")));
    }
    let credential = state
        .platform
        .update_credential(id, request.memo, request.allowed_ips, request.logging)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(credential_view(&credential)))
}

/// `DELETE /api-credentials/{id}`: revoke an API credential.
///
/// # Errors
///
/// Returns `404` for an unknown credential.
#[utoipa::path(
    delete,
    path = "/api/v1/api-credentials/{id}",
    operation_id = "revokeApiCredential",
    params(("id" = String, description = "The credential id")),
    responses((status = 200, body = CredentialView), (status = 401, description = "no session"), (status = 404, description = "not found"))
)]
pub async fn revoke_credential(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<CredentialView>, ApiError> {
    let id: ApiCredentialId = id.parse().map_err(ApiError::from)?;
    let owned = state
        .platform
        .list_credentials(actor.user_id)
        .await
        .map_err(ApiError::from)?;
    let can_manage = owned.iter().any(|credential| credential.id() == id)
        || actor.allows(Permission::ApiCredentialDelete);
    if !can_manage {
        return Err(ApiError::from(DomainError::not_found("api credential")));
    }
    let credential = state
        .platform
        .revoke_credential(id)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(credential_view(&credential)))
}

// --- Handlers: notices, email, recipes, hooks, settings ---------------------

/// `GET /notices`: notices visible to the caller.
///
/// # Errors
///
/// Propagates storage failures.
#[utoipa::path(
    get,
    path = "/api/v1/notices",
    operation_id = "listNotices",
    params(NoticeListQuery),
    responses((status = 200, body = http_core::PageOf<NoticeView>), (status = 401, description = "no session"))
)]
pub async fn list_notices(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<NoticeListQuery>,
) -> Result<Json<Page<NoticeView>>, ApiError> {
    let title = text_filter(query.title.as_deref());
    let sort = resolve_sort(query.sort.as_deref(), "title", &["title", "id"])?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let notices = state
        .platform
        .notices_for(actor.user_id, actor.is_admin())
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<NoticeView> = notices
        .iter()
        .map(notice_view)
        .filter(|view| text_matches(&view.title, title.as_deref()))
        .filter(|view| query.active.is_none_or(|active| view.active == active))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "id" => view.id.clone(),
        _ => view.title.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(
        search.filter_and_paginate(views, |view| view.title.clone()),
    ))
}

/// `POST /notices`: create a notice.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for invalid fields.
#[utoipa::path(
    post,
    path = "/api/v1/notices",
    operation_id = "createNotice",
    request_body = CreateNotice,
    responses((status = 201, body = NoticeView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn create_notice(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<CreateNotice>,
) -> Result<(StatusCode, Json<NoticeView>), ApiError> {
    actor.require(Permission::NoticeCreate)?;
    let audience = parse_notice_audience(&request.audience, &request.users)?;
    let notice = state
        .platform
        .create_notice(request.title, request.body, audience)
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(notice_view(&notice))))
}

/// `PATCH /notices/{id}`: edit a notice's title, body, and audience.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an unknown notice, and
/// `422` for invalid fields.
#[utoipa::path(
    patch,
    path = "/api/v1/notices/{id}",
    operation_id = "updateNotice",
    request_body = UpdateNotice,
    params(("id" = String, description = "The notice id")),
    responses((status = 200, body = NoticeView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation"))
)]
pub async fn update_notice(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<UpdateNotice>,
) -> Result<Json<NoticeView>, ApiError> {
    actor.require(Permission::NoticeUpdate)?;
    let id: NoticeId = id.parse().map_err(ApiError::from)?;
    let audience = parse_notice_audience(&request.audience, &request.users)?;
    let notice = state
        .platform
        .update_notice(id, request.title, request.body, audience)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(notice_view(&notice)))
}

/// `POST /notices/{id}/dismiss`: dismiss a notice for the caller.
///
/// # Errors
///
/// Returns `404` for an unknown notice.
#[utoipa::path(
    post,
    path = "/api/v1/notices/{id}/dismiss",
    operation_id = "dismissNotice",
    params(("id" = String, description = "The notice id")),
    responses((status = 200, body = NoticeView), (status = 401, description = "no session"), (status = 404, description = "not found"))
)]
pub async fn dismiss_notice(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<NoticeView>, ApiError> {
    let id: NoticeId = id.parse().map_err(ApiError::from)?;
    let notice = state
        .platform
        .dismiss_notice(id, actor.user_id)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(notice_view(&notice)))
}

/// `DELETE /notices/{id}`: delete a notice.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `404` for an unknown notice.
#[utoipa::path(
    delete,
    path = "/api/v1/notices/{id}",
    operation_id = "deleteNotice",
    params(("id" = String, description = "The notice id")),
    responses((status = 204, description = "deleted"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn delete_notice(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::NoticeDelete)?;
    let id: NoticeId = id.parse().map_err(ApiError::from)?;
    state
        .platform
        .delete_notice(id)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /email/templates`: every email template.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    get,
    path = "/api/v1/email/templates",
    operation_id = "listEmailTemplates",
    params(EmailTemplateListQuery),
    responses((status = 200, body = http_core::PageOf<EmailTemplateView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_email_templates(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<EmailTemplateListQuery>,
) -> Result<Json<Page<EmailTemplateView>>, ApiError> {
    actor.require(Permission::EmailList)?;
    let kind = text_filter(query.kind.as_deref());
    let sort = resolve_sort(query.sort.as_deref(), "kind", &["kind", "id"])?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let templates = state
        .platform
        .list_email_templates()
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<EmailTemplateView> = templates
        .iter()
        .map(email_template_view)
        .filter(|view| text_matches(&view.kind, kind.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "id" => view.id.clone(),
        _ => view.kind.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(
        search.filter_and_paginate(views, |view| view.kind.clone()),
    ))
}

/// `POST /email/templates`: create an email template.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for invalid fields.
#[utoipa::path(
    post,
    path = "/api/v1/email/templates",
    operation_id = "createEmailTemplate",
    request_body = CreateEmailTemplate,
    responses((status = 201, body = EmailTemplateView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn create_email_template(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<CreateEmailTemplate>,
) -> Result<(StatusCode, Json<EmailTemplateView>), ApiError> {
    actor.require(Permission::EmailUpdate)?;
    let kind = parse_email_kind(&request.kind)?;
    let template = state
        .platform
        .create_email_template(kind, request.subject, request.body)
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(email_template_view(&template))))
}

/// `GET /email/settings`: the mail settings.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    get,
    path = "/api/v1/email/settings",
    operation_id = "getEmailSettings",
    responses((status = 200, body = EmailSettingsView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not configured"))
)]
pub async fn get_email_settings(
    actor: Actor,
    State(state): State<AppState>,
) -> Result<Json<EmailSettingsView>, ApiError> {
    actor.require(Permission::EmailView)?;
    let stored = state
        .platform
        .email_settings()
        .await
        .map_err(ApiError::from)?;
    let stored = stored.ok_or_else(|| ApiError::from(DomainError::not_found("email settings")))?;
    let settings = stored
        .apply_overrides(&state.settings.environment().mail_overrides())
        .map_err(ApiError::from)?;
    let locked_fields = locked_mail_fields(&state);
    Ok(Json(email_settings_view(&settings, locked_fields)))
}

/// `PUT /email/settings`: save the mail settings.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for invalid fields.
#[expect(
    clippy::too_many_lines,
    reason = "the handler validates locks, builds the settings, saves, and audits in one flow"
)]
#[utoipa::path(
    put,
    path = "/api/v1/email/settings",
    operation_id = "saveEmailSettings",
    request_body = SaveEmailSettings,
    responses((status = 200, body = EmailSettingsView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn save_email_settings(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<SaveEmailSettings>,
) -> Result<Json<EmailSettingsView>, ApiError> {
    actor.require(Permission::EmailUpdate)?;
    if state.settings.demo_mode() || state.settings.read_only() {
        return Err(ApiError::forbidden());
    }
    let transport = match request.transport.as_str() {
        "smtp" => domain_platform::MailTransport::Smtp,
        "local" => domain_platform::MailTransport::Local,
        other => {
            return Err(DomainError::validation(
                "transport",
                format!("unknown transport `{other}`"),
            )
            .into());
        }
    };
    let locked = locked_mail_fields(&state);
    let overrides = state.settings.environment().mail_overrides();
    let stored = state
        .platform
        .email_settings()
        .await
        .map_err(ApiError::from)?;
    let before = stored
        .as_ref()
        .map_or_else(|| serde_json::json!({}), mail_audit_json);

    let transport_name = match transport {
        domain_platform::MailTransport::Smtp => "smtp",
        domain_platform::MailTransport::Local => "local",
    };
    if let Some(locked) = overrides.get("mail.transport")
        && locked.trim() != transport_name
    {
        return Err(ApiError::forbidden());
    }
    if let Some(locked) = overrides.get("mail.host")
        && locked.trim() != request.host.trim()
    {
        return Err(ApiError::forbidden());
    }
    if let Some(locked) = overrides.get("mail.port")
        && locked.trim() != request.port.to_string()
    {
        return Err(ApiError::forbidden());
    }
    if let Some(locked) = overrides.get("mail.username")
        && locked.trim() != request.username.trim()
    {
        return Err(ApiError::forbidden());
    }
    if let Some(locked) = overrides.get("mail.from_address")
        && locked.trim() != request.from_address.trim()
    {
        return Err(ApiError::forbidden());
    }
    let password_supplied = request
        .password_ciphertext
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty());
    if password_supplied && locked.iter().any(|key| key == "mail.password") {
        return Err(ApiError::forbidden());
    }

    let mut settings = EmailSettings::new(
        transport,
        request.host,
        request.port,
        request.username,
        request.from_address,
    )
    .map_err(ApiError::from)?;
    if let Some(password) = request
        .password_ciphertext
        .filter(|value| !value.trim().is_empty())
    {
        settings.set_password(Some(
            state.cipher.encrypt(&password).map_err(ApiError::from)?,
        ));
    } else {
        settings.set_password(
            stored
                .as_ref()
                .and_then(|settings| settings.password_ciphertext().map(str::to_owned)),
        );
    }
    state
        .platform
        .save_email_settings(actor.audit(), &settings)
        .await
        .map_err(ApiError::from)?;
    let after = mail_audit_json(&settings);
    let _ = http_core::record_admin_audit(
        &state,
        &actor,
        domain_audit::AuditEvent::AdminSettingsUpdated,
        domain_audit::AuditSubject::user(actor.user_id, None),
        domain_audit::field_changes(&before, &after),
        serde_json::json!({}),
    )
    .await;
    Ok(Json(email_settings_view(&settings, locked)))
}

/// `GET /recipes`: every recipe.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    get,
    path = "/api/v1/recipes",
    operation_id = "listRecipes",
    params(SearchPageQuery),
    responses((status = 200, body = http_core::PageOf<RecipeView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_recipes(
    actor: Actor,
    State(state): State<AppState>,
    query: Query<SearchPageQuery>,
) -> Result<Json<Page<RecipeView>>, ApiError> {
    actor.require(Permission::RecipeList)?;
    let recipes = state
        .platform
        .list_recipes()
        .await
        .map_err(ApiError::from)?;
    Ok(Json(query.0.filter_and_paginate(
        recipes.iter().map(recipe_view).collect(),
        |view| format!("{} {}", view.name, view.description),
    )))
}

/// `POST /recipes`: create a recipe.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for invalid fields.
#[utoipa::path(
    post,
    path = "/api/v1/recipes",
    operation_id = "createRecipe",
    request_body = CreateRecipe,
    responses((status = 201, body = RecipeView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn create_recipe(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<CreateRecipe>,
) -> Result<(StatusCode, Json<RecipeView>), ApiError> {
    actor.require(Permission::RecipeCreate)?;
    let recipe = state
        .platform
        .create_recipe(
            request.name,
            request.description,
            request.supported_os,
            request.script,
        )
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(recipe_view(&recipe))))
}

/// `DELETE /recipes/{id}`: delete a recipe.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `404` for an unknown recipe.
#[utoipa::path(
    delete,
    path = "/api/v1/recipes/{id}",
    operation_id = "deleteRecipe",
    params(("id" = String, description = "The recipe id")),
    responses((status = 204, description = "deleted"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn delete_recipe(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::RecipeDelete)?;
    let id: RecipeId = id.parse().map_err(ApiError::from)?;
    state
        .platform
        .delete_recipe(id)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /hooks`: register a hook.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for an unknown hook point.
#[utoipa::path(
    post,
    path = "/api/v1/hooks",
    operation_id = "registerHook",
    request_body = RegisterHook,
    responses((status = 201, body = HookView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn register_hook(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<RegisterHook>,
) -> Result<(StatusCode, Json<HookView>), ApiError> {
    actor.require(Permission::RecipeCreate)?;
    let point: HookPoint = request.point.parse().map_err(ApiError::from)?;
    let registration = state
        .platform
        .register_hook(point, request.extension, request.priority)
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(hook_view(&registration))))
}

/// `GET /hooks`: hooks registered at a point, in priority order.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for an unknown hook point.
#[utoipa::path(
    get,
    path = "/api/v1/hooks",
    operation_id = "listHooks",
    params(HookQuery),
    responses((status = 200, body = http_core::PageOf<HookView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_hooks(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<HookQuery>,
) -> Result<Json<Page<HookView>>, ApiError> {
    actor.require(Permission::RecipeList)?;
    let point = query
        .point
        .as_deref()
        .ok_or_else(|| ApiError::from(DomainError::validation("point", "missing")))?
        .parse::<HookPoint>()
        .map_err(ApiError::from)?;
    let extension = text_filter(query.extension.as_deref());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "priority",
        &["priority", "extension", "point"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let hooks = state
        .platform
        .hooks_at(point)
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<HookView> = hooks
        .iter()
        .map(hook_view)
        .filter(|view| text_matches(&view.extension, extension.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "extension" => view.extension.clone(),
        "point" => view.point.clone(),
        _ => format!("{:012}", view.priority),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!("{} {}", view.point, view.extension)
    })))
}

/// The hook list query.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct HookQuery {
    /// The hook point.
    pub point: Option<String>,
    /// Only hooks whose extension contains this text, ignoring case.
    pub extension: Option<String>,
    /// Sort key: `priority`, `extension`, or `point`; defaults to `priority`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the hook point or extension.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// `DELETE /hooks/{point}/{extension}`: unregister a hook.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for an unknown hook point.
#[utoipa::path(
    delete,
    path = "/api/v1/hooks/{point}/{extension}",
    operation_id = "unregisterHook",
    params(("point" = String, description = "The hook point"), ("extension" = String, description = "The extension name")),
    responses((status = 204, description = "unregistered"), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn unregister_hook(
    actor: Actor,
    State(state): State<AppState>,
    Path((point, extension)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::RecipeDelete)?;
    let point: HookPoint = point.parse().map_err(ApiError::from)?;
    state
        .platform
        .unregister_hook(point, &extension)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /settings/{key}`: read a panel setting.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `404` when unset.
#[utoipa::path(
    get,
    path = "/api/v1/settings/{key}",
    operation_id = "getSetting",
    params(("key" = String, description = "The setting key")),
    responses((status = 200, body = SettingView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn get_setting(
    actor: Actor,
    State(state): State<AppState>,
    Path(key): Path<String>,
) -> Result<Json<SettingView>, ApiError> {
    actor.require(Permission::SettingsView)?;
    let setting = state.platform.setting(&key).await.map_err(ApiError::from)?;
    let setting = setting.ok_or_else(|| ApiError::from(DomainError::not_found("setting")))?;
    Ok(Json(setting_view(&setting)))
}

/// `PUT /settings/{key}`: save a panel setting.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for a blank key.
#[utoipa::path(
    put,
    path = "/api/v1/settings/{key}",
    operation_id = "saveSetting",
    request_body = SaveSetting,
    params(("key" = String, description = "The setting key")),
    responses((status = 200, body = SettingView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn save_setting(
    actor: Actor,
    State(state): State<AppState>,
    Path(key): Path<String>,
    Json(request): Json<SaveSetting>,
) -> Result<Json<SettingView>, ApiError> {
    actor.require(Permission::SettingsUpdate)?;
    let setting = state
        .platform
        .save_setting(actor.audit(), key, request.value, request.read_only)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(setting_view(&setting)))
}

// --- Handlers: imports, baremetal, load balancers, passthrough --------------

/// `GET /imports`: every import source.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    get,
    path = "/api/v1/imports",
    operation_id = "listImportSources",
    params(ImportSourceListQuery),
    responses((status = 200, body = http_core::PageOf<ImportSourceView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_import_sources(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<ImportSourceListQuery>,
) -> Result<Json<Page<ImportSourceView>>, ApiError> {
    actor.require(Permission::ImportList)?;
    let platform = text_filter(query.platform.as_deref());
    let address = text_filter(query.address.as_deref());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "platform",
        &["platform", "address", "id"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let sources = state
        .platform
        .list_import_sources()
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<ImportSourceView> = sources
        .iter()
        .map(import_source_view)
        .filter(|view| text_matches(&view.platform, platform.as_deref()))
        .filter(|view| text_matches(&view.address, address.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "address" => view.address.clone(),
        "id" => view.id.clone(),
        _ => view.platform.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!("{} {}", view.platform, view.address)
    })))
}

/// `POST /imports`: register an import source.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for invalid fields.
#[utoipa::path(
    post,
    path = "/api/v1/imports",
    operation_id = "createImportSource",
    request_body = CreateImportSource,
    responses((status = 201, body = ImportSourceView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn create_import_source(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<CreateImportSource>,
) -> Result<(StatusCode, Json<ImportSourceView>), ApiError> {
    actor.require(Permission::ImportCreate)?;
    let platform = parse_import_platform(&request.platform)?;
    let source = state
        .platform
        .create_import_source(platform, request.address, request.credentials_ciphertext)
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(import_source_view(&source))))
}

/// `PUT /imports/{id}/discovered`: record discovered instances.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `404` for an unknown source.
#[utoipa::path(
    put,
    path = "/api/v1/imports/{id}/discovered",
    operation_id = "setImportDiscovered",
    request_body = SetDiscovered,
    params(("id" = String, description = "The import source id")),
    responses((status = 200, body = ImportSourceView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn set_discovered(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<SetDiscovered>,
) -> Result<Json<ImportSourceView>, ApiError> {
    actor.require(Permission::ImportUpdate)?;
    let id: ImportSourceId = id.parse().map_err(ApiError::from)?;
    let instances = request
        .instances
        .into_iter()
        .map(|instance| DiscoveredInstance {
            external_id: instance.external_id,
            name: instance.name,
            cores: instance.cores,
            memory_mb: instance.memory_mb,
            disk_gb: instance.disk_gb,
            node: instance.node,
        })
        .collect();
    let source = state
        .platform
        .set_discovered(id, instances)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(import_source_view(&source)))
}

/// `GET /baremetal`: every baremetal server.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    get,
    path = "/api/v1/baremetal",
    operation_id = "listBaremetal",
    params(SearchPageQuery),
    responses((status = 200, body = http_core::PageOf<BaremetalView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_baremetal(
    actor: Actor,
    State(state): State<AppState>,
    query: Query<SearchPageQuery>,
) -> Result<Json<Page<BaremetalView>>, ApiError> {
    actor.require(Permission::BaremetalList)?;
    let servers = state
        .platform
        .list_baremetal()
        .await
        .map_err(ApiError::from)?;
    Ok(Json(query.0.filter_and_paginate(
        servers.iter().map(baremetal_view).collect(),
        |view| {
            format!(
                "{} {} {}",
                view.name, view.hardware, view.management_address
            )
        },
    )))
}

/// `POST /baremetal`: register a baremetal server.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for invalid fields.
#[utoipa::path(
    post,
    path = "/api/v1/baremetal",
    operation_id = "createBaremetal",
    request_body = CreateBaremetal,
    responses((status = 201, body = BaremetalView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn create_baremetal(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<CreateBaremetal>,
) -> Result<(StatusCode, Json<BaremetalView>), ApiError> {
    actor.require(Permission::BaremetalCreate)?;
    let controller = match request.controller.as_str() {
        "ipmi" => ManagementController::Ipmi,
        "redfish" => ManagementController::Redfish,
        "vendor" => ManagementController::Vendor,
        other => {
            return Err(DomainError::validation(
                "controller",
                format!("unknown controller `{other}`"),
            )
            .into());
        }
    };
    let server = state
        .platform
        .create_baremetal(
            request.name,
            request.hardware,
            controller,
            request.management_address,
        )
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(baremetal_view(&server))))
}

/// `PUT /baremetal/{id}/power`: power a baremetal server on or off.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `404` for an unknown server.
#[utoipa::path(
    put,
    path = "/api/v1/baremetal/{id}/power",
    operation_id = "setBaremetalPower",
    request_body = BaremetalPower,
    params(("id" = String, description = "The baremetal id")),
    responses((status = 200, body = BaremetalView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn set_baremetal_power(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<BaremetalPower>,
) -> Result<Json<BaremetalView>, ApiError> {
    actor.require(Permission::BaremetalUpdate)?;
    let id: BaremetalId = id.parse().map_err(ApiError::from)?;
    let server = state
        .platform
        .set_baremetal_power(id, request.on)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(baremetal_view(&server)))
}

/// `GET /load-balancers`: every load balancer.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    get,
    path = "/api/v1/load-balancers",
    operation_id = "listLoadBalancers",
    params(SearchPageQuery),
    responses((status = 200, body = http_core::PageOf<LoadBalancerView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_load_balancers(
    actor: Actor,
    State(state): State<AppState>,
    query: Query<SearchPageQuery>,
) -> Result<Json<Page<LoadBalancerView>>, ApiError> {
    actor.require(Permission::LoadBalancerList)?;
    let balancers = state
        .platform
        .list_load_balancers()
        .await
        .map_err(ApiError::from)?;
    Ok(Json(query.0.filter_and_paginate(
        balancers.iter().map(load_balancer_view).collect(),
        |view| format!("{} {}", view.name, view.address),
    )))
}

/// `POST /load-balancers`: create a load balancer.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for invalid fields.
#[utoipa::path(
    post,
    path = "/api/v1/load-balancers",
    operation_id = "createLoadBalancer",
    request_body = CreateLoadBalancer,
    responses((status = 201, body = LoadBalancerView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn create_load_balancer(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<CreateLoadBalancer>,
) -> Result<(StatusCode, Json<LoadBalancerView>), ApiError> {
    actor.require(Permission::LoadBalancerCreate)?;
    let mode = match request.mode.as_str() {
        "tcp" => LoadBalancerMode::Tcp,
        "http" => LoadBalancerMode::Http,
        other => {
            return Err(DomainError::validation("mode", format!("unknown mode `{other}`")).into());
        }
    };
    let algorithm = parse_algorithm(&request.algorithm)?;
    let balancer = state
        .platform
        .create_load_balancer(request.name, request.address, request.port, mode, algorithm)
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(load_balancer_view(&balancer))))
}

/// `POST /load-balancers/{id}/members`: add a member.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an unknown balancer, and
/// `422` for invalid fields.
#[utoipa::path(
    post,
    path = "/api/v1/load-balancers/{id}/members",
    operation_id = "addLoadBalancerMember",
    request_body = AddLbMember,
    params(("id" = String, description = "The balancer id")),
    responses((status = 200, body = LoadBalancerView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation"))
)]
pub async fn add_lb_member(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<AddLbMember>,
) -> Result<Json<LoadBalancerView>, ApiError> {
    actor.require(Permission::LoadBalancerUpdate)?;
    let id: LoadBalancerId = id.parse().map_err(ApiError::from)?;
    let server: ServerId = request
        .server_id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed server id"))?;
    let balancer = state
        .platform
        .add_lb_member(id, server, request.port, request.weight)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(load_balancer_view(&balancer)))
}

/// `POST /load-balancers/{id}/stats`: report live statistics.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `404` for an unknown balancer.
#[utoipa::path(
    post,
    path = "/api/v1/load-balancers/{id}/stats",
    operation_id = "reportLoadBalancerStats",
    request_body = ReportLbStats,
    params(("id" = String, description = "The balancer id")),
    responses((status = 200, body = LoadBalancerView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn report_lb_stats(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<ReportLbStats>,
) -> Result<Json<LoadBalancerView>, ApiError> {
    actor.require(Permission::LoadBalancerUpdate)?;
    let id: LoadBalancerId = id.parse().map_err(ApiError::from)?;
    let balancer = state
        .platform
        .report_lb_stats(
            id,
            LoadBalancerStats {
                requests_per_second: request.requests_per_second,
                active_connections: request.active_connections,
            },
        )
        .await
        .map_err(ApiError::from)?;
    Ok(Json(load_balancer_view(&balancer)))
}

/// `GET /passthrough`: every passthrough device.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    get,
    path = "/api/v1/passthrough",
    operation_id = "listPassthroughDevices",
    params(PassthroughListQuery),
    responses((status = 200, body = http_core::PageOf<PassthroughView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_passthrough(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<PassthroughListQuery>,
) -> Result<Json<Page<PassthroughView>>, ApiError> {
    actor.require(Permission::PassthroughList)?;
    let kind = text_filter(query.kind.as_deref());
    let vendor = text_filter(query.vendor_id.as_deref());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "kind",
        &["kind", "vendor_id", "node_id", "id"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let devices = state
        .platform
        .list_passthrough()
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<PassthroughView> = devices
        .iter()
        .map(passthrough_view)
        .filter(|view| text_matches(&view.kind, kind.as_deref()))
        .filter(|view| text_matches(&view.vendor_id, vendor.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "vendor_id" => view.vendor_id.clone(),
        "node_id" => view.node_id.clone(),
        "id" => view.id.clone(),
        _ => view.kind.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!("{} {}", view.kind, view.vendor_id)
    })))
}

/// `POST /nodes/{id}/passthrough/refresh`: refresh devices reported by a node.
///
/// # Errors
///
/// Returns `403` for a non-administrator and propagates node failures.
#[utoipa::path(
    post,
    path = "/api/v1/nodes/{id}/passthrough/refresh",
    operation_id = "refreshPassthroughDevices",
    params(("id" = String, description = "The node id")),
    responses((status = 204, description = "refreshed"), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn refresh_passthrough(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::PassthroughCreate)?;
    let node: NodeId = id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed node id"))?;
    state
        .platform
        .refresh_passthrough(node)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /passthrough/{id}/attach`: attach a device to a server.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an unknown device or
/// server, and `409` when already attached or hot-plug is refused.
#[utoipa::path(
    post,
    path = "/api/v1/passthrough/{id}/attach",
    operation_id = "attachPassthroughDevice",
    request_body = AttachPassthrough,
    params(("id" = String, description = "The device id")),
    responses((status = 200, body = PassthroughView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn attach_passthrough(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<AttachPassthrough>,
) -> Result<Json<PassthroughView>, ApiError> {
    actor.require(Permission::PassthroughUpdate)?;
    let id: PassthroughDeviceId = id.parse().map_err(ApiError::from)?;
    let server: ServerId = request
        .server_id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed server id"))?;
    let device = state
        .platform
        .attach_passthrough(id, server, request.hot_plug)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(passthrough_view(&device)))
}

// --- Handlers: clustering ---------------------------------------------------

/// `GET /node-groups`: every node group.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    get,
    path = "/api/v1/node-groups",
    operation_id = "listNodeGroups",
    params(NodeGroupListQuery),
    responses((status = 200, body = http_core::PageOf<NodeGroupView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_node_groups(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<NodeGroupListQuery>,
) -> Result<Json<Page<NodeGroupView>>, ApiError> {
    actor.require(Permission::ClusteringList)?;
    let name = text_filter(query.name.as_deref());
    let sort = resolve_sort(query.sort.as_deref(), "name", &["name", "id"])?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let groups = state
        .clustering
        .list_node_groups()
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<NodeGroupView> = groups
        .iter()
        .map(node_group_view)
        .filter(|view| text_matches(&view.name, name.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "id" => view.id.clone(),
        _ => view.name.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(
        search.filter_and_paginate(views, |view| view.name.clone()),
    ))
}

/// `POST /node-groups`: create a node group.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for a blank name.
#[utoipa::path(
    post,
    path = "/api/v1/node-groups",
    operation_id = "createNodeGroup",
    request_body = CreateGroup,
    responses((status = 201, body = NodeGroupView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn create_node_group(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<CreateGroup>,
) -> Result<(StatusCode, Json<NodeGroupView>), ApiError> {
    actor.require(Permission::ClusteringCreate)?;
    let group = state
        .clustering
        .create_node_group(request.name)
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(node_group_view(&group))))
}

/// `POST /node-groups/{id}/nodes`: add a node to a group.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `404` for an unknown group.
#[utoipa::path(
    post,
    path = "/api/v1/node-groups/{id}/nodes",
    operation_id = "addNodeToGroup",
    request_body = AddGroupMember,
    params(("id" = String, description = "The group id")),
    responses((status = 200, body = NodeGroupView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn add_node_to_group(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<AddGroupMember>,
) -> Result<Json<NodeGroupView>, ApiError> {
    actor.require(Permission::ClusteringUpdate)?;
    let id: NodeGroupId = id.parse().map_err(ApiError::from)?;
    let node: NodeId = request
        .id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed node id"))?;
    let group = state
        .clustering
        .add_node_to_group(id, node)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(node_group_view(&group)))
}

/// `DELETE /node-groups/{id}`: delete a node group.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `404` for an unknown group.
#[utoipa::path(
    delete,
    path = "/api/v1/node-groups/{id}",
    operation_id = "deleteNodeGroup",
    params(("id" = String, description = "The group id")),
    responses((status = 204, description = "deleted"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn delete_node_group(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::ClusteringDelete)?;
    let id: NodeGroupId = id.parse().map_err(ApiError::from)?;
    state
        .clustering
        .delete_node_group(id)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /server-groups`: every server group.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    get,
    path = "/api/v1/server-groups",
    operation_id = "listServerGroups",
    params(ServerGroupListQuery),
    responses((status = 200, body = http_core::PageOf<ServerGroupView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_server_groups(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<ServerGroupListQuery>,
) -> Result<Json<Page<ServerGroupView>>, ApiError> {
    actor.require(Permission::ClusteringList)?;
    let name = text_filter(query.name.as_deref());
    let sort = resolve_sort(query.sort.as_deref(), "name", &["name", "id"])?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let groups = state
        .clustering
        .list_server_groups()
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<ServerGroupView> = groups
        .iter()
        .map(server_group_view)
        .filter(|view| text_matches(&view.name, name.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "id" => view.id.clone(),
        _ => view.name.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(
        search.filter_and_paginate(views, |view| view.name.clone()),
    ))
}

/// `POST /server-groups`: create a server group.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for a blank name.
#[utoipa::path(
    post,
    path = "/api/v1/server-groups",
    operation_id = "createServerGroup",
    request_body = CreateGroup,
    responses((status = 201, body = ServerGroupView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn create_server_group(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<CreateGroup>,
) -> Result<(StatusCode, Json<ServerGroupView>), ApiError> {
    actor.require(Permission::ClusteringCreate)?;
    let group = state
        .clustering
        .create_server_group(request.name)
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(server_group_view(&group))))
}

/// `POST /server-groups/{id}/servers`: add a server to a group.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `404` for an unknown group.
#[utoipa::path(
    post,
    path = "/api/v1/server-groups/{id}/servers",
    operation_id = "addServerToGroup",
    request_body = AddGroupMember,
    params(("id" = String, description = "The group id")),
    responses((status = 200, body = ServerGroupView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn add_server_to_group(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<AddGroupMember>,
) -> Result<Json<ServerGroupView>, ApiError> {
    actor.require(Permission::ClusteringUpdate)?;
    let id: ServerGroupId = id.parse().map_err(ApiError::from)?;
    let server: ServerId = request
        .id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed server id"))?;
    let group = state
        .clustering
        .add_server_to_group(id, server)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(server_group_view(&group)))
}

/// `DELETE /server-groups/{id}`: delete a server group.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `404` for an unknown group.
#[utoipa::path(
    delete,
    path = "/api/v1/server-groups/{id}",
    operation_id = "deleteServerGroup",
    params(("id" = String, description = "The group id")),
    responses((status = 204, description = "deleted"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn delete_server_group(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::ClusteringDelete)?;
    let id: ServerGroupId = id.parse().map_err(ApiError::from)?;
    state
        .clustering
        .delete_server_group(id)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `PUT /servers/{id}/ha`: enable or disable high availability.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an unknown server, and
/// `422` when enabling on a node without shared storage.
#[utoipa::path(
    put,
    path = "/api/v1/servers/{id}/ha",
    operation_id = "setServerHa",
    request_body = SetHa,
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = HaView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation"))
)]
pub async fn set_ha(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<SetHa>,
) -> Result<Json<HaView>, ApiError> {
    actor.require(Permission::ClusteringUpdate)?;
    let server: ServerId = id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed server id"))?;
    let record = state
        .clustering
        .set_ha(server, request.enabled, request.node_has_shared_storage)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ha_view(&record)))
}

/// `GET /servers/{id}/ha`: the HA record for a server.
///
/// # Errors
///
/// Returns `404` for an invisible server or missing HA record.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}/ha",
    operation_id = "getServerHa",
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = HaView), (status = 401, description = "no session"), (status = 404, description = "not found"))
)]
pub async fn get_ha(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<HaView>, ApiError> {
    let server: ServerId = id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed server id"))?;
    let _ = user.server_access(&state, server).await?;
    let record = state
        .platform
        .ha_for(server)
        .await
        .map_err(ApiError::from)?;
    let record =
        record.ok_or_else(|| ApiError::from(DomainError::not_found("high availability")))?;
    Ok(Json(ha_view(&record)))
}

// --- Handlers: panel operations ---------------------------------------------

/// The panel's maintenance and update flags.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PanelOperationsView {
    /// Whether maintenance mode is on.
    pub maintenance: bool,
    /// Whether a panel update is running.
    pub update_running: bool,
    /// Whether the dashboard shows update controls.
    pub update_entry_enabled: bool,
}

/// What an administrator posts to toggle maintenance mode.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SetMaintenance {
    /// Whether maintenance mode is on.
    pub enabled: bool,
}

/// What an administrator posts to mark an update as running.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SetUpdateRunning {
    /// Whether a panel update is running.
    pub running: bool,
}

/// `GET /panel/operations`: the maintenance and update flags.
///
/// # Errors
///
/// Returns `403` for a non-root administrator.
#[utoipa::path(
    get,
    path = "/api/v1/panel/operations",
    operation_id = "getPanelOperations",
    responses((status = 200, body = PanelOperationsView), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn panel_operations(
    actor: Actor,
    State(state): State<AppState>,
) -> Result<Json<PanelOperationsView>, ApiError> {
    actor.require(Permission::PanelView)?;
    let operations = state
        .platform
        .panel_operations()
        .await
        .map_err(ApiError::from)?;
    Ok(Json(PanelOperationsView {
        maintenance: operations.maintenance(),
        update_running: operations.update_running(),
        update_entry_enabled: state
            .settings
            .current_panel_settings()
            .dashboard_update_entry(),
    }))
}

/// `PUT /panel/maintenance`: enable or disable maintenance mode.
///
/// # Errors
///
/// Returns `403` for a non-root administrator.
#[utoipa::path(
    put,
    path = "/api/v1/panel/maintenance",
    operation_id = "setMaintenance",
    request_body = SetMaintenance,
    responses((status = 200, body = PanelOperationsView), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn set_maintenance(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<SetMaintenance>,
) -> Result<Json<PanelOperationsView>, ApiError> {
    actor.require(Permission::PanelUpdate)?;
    let operations = state
        .platform
        .set_maintenance(actor.audit(), request.enabled)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(PanelOperationsView {
        maintenance: operations.maintenance(),
        update_running: operations.update_running(),
        update_entry_enabled: state
            .settings
            .current_panel_settings()
            .dashboard_update_entry(),
    }))
}

/// `PUT /panel/update`: mark a panel update as running or finished.
///
/// # Errors
///
/// Returns `403` for a non-root administrator.
#[utoipa::path(
    put,
    path = "/api/v1/panel/update",
    operation_id = "setUpdateRunning",
    request_body = SetUpdateRunning,
    responses((status = 200, body = PanelOperationsView), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn set_update_running(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<SetUpdateRunning>,
) -> Result<Json<PanelOperationsView>, ApiError> {
    actor.require(Permission::PanelUpdate)?;
    let operations = state
        .platform
        .set_update_running(actor.audit(), request.running)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(PanelOperationsView {
        maintenance: operations.maintenance(),
        update_running: operations.update_running(),
        update_entry_enabled: state
            .settings
            .current_panel_settings()
            .dashboard_update_entry(),
    }))
}

// --- Views and parsers ------------------------------------------------------

fn vps_plan_view(plan: &VpsPlan) -> VpsPlanView {
    let resources = plan.resources();
    let features = plan.features();
    VpsPlanView {
        id: plan.id().to_string(),
        name: plan.name().to_owned(),
        resources: ResourcesView {
            cores: resources.cores(),
            memory_mb: resources.memory_mb(),
            disk_gb: resources.disk_gb(),
            bandwidth_gb: resources.bandwidth_gb(),
        },
        features: FeaturesView {
            iso: features.iso,
            rescue: features.rescue,
            self_shutdown: features.self_shutdown,
            rebuild: features.rebuild,
            vpc: features.vpc,
        },
        reinstall_limit: plan.reinstall_limit(),
        price_cents: plan.price_cents(),
        enabled: plan.is_enabled(),
    }
}

fn user_plan_view(plan: &UserPlan) -> UserPlanView {
    let caps = plan.caps();
    UserPlanView {
        id: plan.id().to_string(),
        name: plan.name().to_owned(),
        caps: CapsView {
            max_servers: caps.max_servers,
            max_memory_mb: caps.max_memory_mb,
            max_disk_gb: caps.max_disk_gb,
            max_bandwidth_gb: caps.max_bandwidth_gb,
            max_backups: caps.max_backups,
            max_vpcs: caps.max_vpcs,
            can_use_plans: caps.can_use_plans,
        },
    }
}

fn credential_view(credential: &ApiCredential) -> CredentialView {
    CredentialView {
        id: credential.id().to_string(),
        key_id: credential.key_id().to_owned(),
        owner_id: credential.owner().to_string(),
        scope: match credential.scope() {
            CredentialScope::Admin => "admin",
            CredentialScope::EndUser => "end_user",
        }
        .to_owned(),
        memo: credential.memo().to_owned(),
        allowed_ips: credential.allowed_ips().to_vec(),
        logging: credential.is_logging(),
        revoked: credential.is_revoked(),
    }
}

fn parse_notice_audience(audience: &str, users: &[String]) -> Result<NoticeAudience, ApiError> {
    match audience {
        "all" => Ok(NoticeAudience::All),
        "admins" => Ok(NoticeAudience::Admins),
        "users" => Ok(NoticeAudience::Users(
            users
                .iter()
                .map(|text| {
                    text.parse::<UserId>()
                        .map_err(|_| ApiError::bad_request("malformed user id"))
                })
                .collect::<Result<Vec<_>, _>>()?,
        )),
        other => {
            Err(DomainError::validation("audience", format!("unknown audience `{other}`")).into())
        }
    }
}

fn notice_view(notice: &Notice) -> NoticeView {
    let (audience, users) = match notice.audience() {
        NoticeAudience::All => ("all", Vec::new()),
        NoticeAudience::Admins => ("admins", Vec::new()),
        NoticeAudience::Users(users) => ("users", users.iter().map(ToString::to_string).collect()),
    };
    NoticeView {
        id: notice.id().to_string(),
        title: notice.title().to_owned(),
        body: notice.body().to_owned(),
        active: notice.is_active(),
        audience: audience.to_owned(),
        users,
    }
}

pub(crate) fn email_template_view(template: &EmailTemplate) -> EmailTemplateView {
    EmailTemplateView {
        id: template.id().to_string(),
        kind: template.kind().as_str().to_owned(),
        subject: template.subject().to_owned(),
        body: template.body().to_owned(),
    }
}

fn email_settings_view(settings: &EmailSettings, locked_fields: Vec<String>) -> EmailSettingsView {
    EmailSettingsView {
        transport: match settings.transport() {
            domain_platform::MailTransport::Smtp => "smtp",
            domain_platform::MailTransport::Local => "local",
        }
        .to_owned(),
        host: settings.host().to_owned(),
        port: settings.port(),
        username: settings.username().to_owned(),
        has_password: settings.has_password(),
        from_address: settings.from_address().to_owned(),
        locked_fields,
    }
}

/// The mail setting keys locked by the process environment.
fn locked_mail_fields(state: &AppState) -> Vec<String> {
    state
        .settings
        .environment()
        .overrides()
        .keys()
        .filter(|key| key.starts_with("mail."))
        .cloned()
        .collect()
}

/// The audit representation of mail settings, with the password key marked
/// so the activity log redacts both old and new values.
fn mail_audit_json(settings: &EmailSettings) -> serde_json::Value {
    serde_json::json!({
        "mail.transport": match settings.transport() {
            domain_platform::MailTransport::Smtp => "smtp",
            domain_platform::MailTransport::Local => "local",
        },
        "mail.host": settings.host(),
        "mail.port": settings.port(),
        "mail.username": settings.username(),
        "mail.password": settings.password_ciphertext(),
        "mail.from_address": settings.from_address(),
    })
}

fn recipe_view(recipe: &Recipe) -> RecipeView {
    RecipeView {
        id: recipe.id().to_string(),
        name: recipe.name().to_owned(),
        description: recipe.description().to_owned(),
        supported_os: recipe.supported_os().to_vec(),
        script: recipe.script().to_owned(),
    }
}

fn hook_view(registration: &HookRegistration) -> HookView {
    HookView {
        point: registration.point().as_str().to_owned(),
        extension: registration.extension().to_owned(),
        priority: registration.priority(),
    }
}

fn setting_view(setting: &PanelSetting) -> SettingView {
    SettingView {
        key: setting.key().to_owned(),
        value: setting.value().to_owned(),
        read_only: setting.is_read_only(),
    }
}

fn import_source_view(source: &ImportSource) -> ImportSourceView {
    ImportSourceView {
        id: source.id().to_string(),
        platform: source.platform().as_str().to_owned(),
        address: source.address().to_owned(),
        has_credentials: source.has_credentials(),
        discovered: source
            .discovered()
            .iter()
            .map(|instance| DiscoveredInstanceView {
                external_id: instance.external_id.clone(),
                name: instance.name.clone(),
                cores: instance.cores,
                memory_mb: instance.memory_mb,
                disk_gb: instance.disk_gb,
                node: instance.node.clone(),
            })
            .collect(),
    }
}

fn baremetal_view(server: &BaremetalServer) -> BaremetalView {
    BaremetalView {
        id: server.id().to_string(),
        name: server.name().to_owned(),
        hardware: server.hardware().to_owned(),
        controller: match server.controller() {
            ManagementController::Ipmi => "ipmi",
            ManagementController::Redfish => "redfish",
            ManagementController::Vendor => "vendor",
        }
        .to_owned(),
        management_address: server.management_address().to_owned(),
        powered_on: server.is_powered_on(),
        health: server.health().to_owned(),
    }
}

fn load_balancer_view(balancer: &LoadBalancer) -> LoadBalancerView {
    LoadBalancerView {
        id: balancer.id().to_string(),
        name: balancer.name().to_owned(),
        address: balancer.address().to_owned(),
        port: balancer.port(),
        mode: match balancer.mode() {
            LoadBalancerMode::Tcp => "tcp",
            LoadBalancerMode::Http => "http",
        }
        .to_owned(),
        algorithm: match balancer.algorithm() {
            LoadBalancerAlgorithm::RoundRobin => "round_robin",
            LoadBalancerAlgorithm::LeastConnections => "least_connections",
            LoadBalancerAlgorithm::Source => "source",
        }
        .to_owned(),
        members: balancer
            .members()
            .iter()
            .map(|member| LbMemberView {
                server_id: member.server_id().to_string(),
                port: member.port(),
                weight: member.weight(),
                healthy: member.is_healthy(),
            })
            .collect(),
        requests_per_second: balancer.stats().requests_per_second,
        active_connections: balancer.stats().active_connections,
    }
}

fn passthrough_view(device: &PassthroughDevice) -> PassthroughView {
    PassthroughView {
        id: device.id().to_string(),
        node_id: device.node_id().to_string(),
        vendor_id: device.vendor_id().to_owned(),
        product_id: device.product_id().to_owned(),
        kind: match device.kind() {
            DeviceKind::Gpu => "gpu",
            DeviceKind::Usb => "usb",
            DeviceKind::Other => "other",
        }
        .to_owned(),
        vga_controller: device.is_vga_controller(),
        assigned_to: device.assigned_to().map(|id| id.to_string()),
    }
}

fn node_group_view(group: &NodeGroup) -> NodeGroupView {
    NodeGroupView {
        id: group.id().to_string(),
        name: group.name().to_owned(),
        nodes: group.nodes().iter().map(ToString::to_string).collect(),
    }
}

fn server_group_view(group: &ServerGroup) -> ServerGroupView {
    ServerGroupView {
        id: group.id().to_string(),
        name: group.name().to_owned(),
        members: group.members().iter().map(ToString::to_string).collect(),
    }
}

fn ha_view(record: &HighAvailability) -> HaView {
    HaView {
        server_id: record.server_id().to_string(),
        enabled: record.is_enabled(),
        original_node: record.original_node().to_string(),
        failover_node: record.failover_node().map(|id| id.to_string()),
    }
}

fn parse_email_kind(text: &str) -> Result<EmailTemplateKind, ApiError> {
    for kind in EmailTemplateKind::all() {
        if kind.as_str() == text {
            return Ok(kind);
        }
    }
    Err(DomainError::validation("kind", format!("unknown email template kind `{text}`")).into())
}

fn parse_import_platform(text: &str) -> Result<ImportPlatform, ApiError> {
    for platform in ImportPlatform::all() {
        if platform.as_str() == text {
            return Ok(platform);
        }
    }
    Err(DomainError::validation("platform", format!("unknown import platform `{text}`")).into())
}

fn parse_algorithm(text: &str) -> Result<LoadBalancerAlgorithm, ApiError> {
    match text {
        "round_robin" => Ok(LoadBalancerAlgorithm::RoundRobin),
        "least_connections" => Ok(LoadBalancerAlgorithm::LeastConnections),
        "source" => Ok(LoadBalancerAlgorithm::Source),
        other => {
            Err(DomainError::validation("algorithm", format!("unknown algorithm `{other}`")).into())
        }
    }
}

/// Reference types kept for the cloud setup endpoint.
const _: fn(CloudSetup, BTreeMap<String, String>) = |_, _| {};

/// Build the platform router.
#[expect(
    clippy::too_many_lines,
    reason = "the router lists every platform route in one place"
)]
pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/plans/vps",
            route_get(list_vps_plans).post(create_vps_plan),
        )
        .route("/api/v1/plans/vps/{id}", delete(delete_vps_plan))
        .route(
            "/api/v1/plans/user",
            route_get(list_user_plans).post(create_user_plan),
        )
        .route(
            "/api/v1/api-credentials",
            route_get(list_credentials).post(create_credential),
        )
        .route(
            "/api/v1/api-credentials/{id}",
            axum::routing::patch(update_credential).delete(revoke_credential),
        )
        .route(
            "/api/v1/notices",
            route_get(list_notices).post(create_notice),
        )
        .route(
            "/api/v1/notices/{id}",
            axum::routing::patch(update_notice).delete(delete_notice),
        )
        .route("/api/v1/notices/{id}/dismiss", route_post(dismiss_notice))
        .route(
            "/api/v1/email/templates",
            route_get(list_email_templates).post(create_email_template),
        )
        .route(
            "/api/v1/email/settings",
            route_get(get_email_settings).put(save_email_settings),
        )
        .route(
            "/api/v1/recipes",
            route_get(list_recipes).post(create_recipe),
        )
        .route("/api/v1/recipes/{id}", delete(delete_recipe))
        .route("/api/v1/hooks", route_get(list_hooks).post(register_hook))
        .route("/api/v1/hooks/{point}/{extension}", delete(unregister_hook))
        .route(
            "/api/v1/settings/{key}",
            route_get(get_setting).put(save_setting),
        )
        .route(
            "/api/v1/imports",
            route_get(list_import_sources).post(create_import_source),
        )
        .route("/api/v1/imports/{id}/discovered", route_put(set_discovered))
        .route(
            "/api/v1/baremetal",
            route_get(list_baremetal).post(create_baremetal),
        )
        .route(
            "/api/v1/baremetal/{id}/power",
            route_put(set_baremetal_power),
        )
        .route(
            "/api/v1/load-balancers",
            route_get(list_load_balancers).post(create_load_balancer),
        )
        .route(
            "/api/v1/load-balancers/{id}/members",
            route_post(add_lb_member),
        )
        .route(
            "/api/v1/load-balancers/{id}/stats",
            route_post(report_lb_stats),
        )
        .route("/api/v1/passthrough", route_get(list_passthrough))
        .route(
            "/api/v1/nodes/{id}/passthrough/refresh",
            route_post(refresh_passthrough),
        )
        .route(
            "/api/v1/passthrough/{id}/attach",
            route_post(attach_passthrough),
        )
        .route(
            "/api/v1/node-groups",
            route_get(list_node_groups).post(create_node_group),
        )
        .route("/api/v1/node-groups/{id}", delete(delete_node_group))
        .route(
            "/api/v1/node-groups/{id}/nodes",
            route_post(add_node_to_group),
        )
        .route(
            "/api/v1/server-groups",
            route_get(list_server_groups).post(create_server_group),
        )
        .route("/api/v1/server-groups/{id}", delete(delete_server_group))
        .route(
            "/api/v1/server-groups/{id}/servers",
            route_post(add_server_to_group),
        )
        .route("/api/v1/servers/{id}/ha", route_get(get_ha).put(set_ha))
        .route("/api/v1/panel/operations", route_get(panel_operations))
        .route("/api/v1/panel/maintenance", route_put(set_maintenance))
        .route("/api/v1/panel/update", route_put(set_update_running))
        .merge(panel::router())
        .merge(tools::router())
}

/// The `OpenAPI` paths this crate owns.
#[expect(
    clippy::too_many_lines,
    reason = "the document lists every platform path and schema in one place"
)]
#[must_use]
pub fn document() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(
        paths(
            list_vps_plans,
            create_vps_plan,
            delete_vps_plan,
            list_user_plans,
            create_user_plan,
            list_credentials,
            create_credential,
            update_credential,
            revoke_credential,
            list_notices,
            create_notice,
            update_notice,
            dismiss_notice,
            delete_notice,
            list_email_templates,
            create_email_template,
            get_email_settings,
            save_email_settings,
            list_recipes,
            create_recipe,
            delete_recipe,
            register_hook,
            list_hooks,
            unregister_hook,
            get_setting,
            save_setting,
            list_import_sources,
            create_import_source,
            set_discovered,
            list_baremetal,
            create_baremetal,
            set_baremetal_power,
            list_load_balancers,
            create_load_balancer,
            add_lb_member,
            report_lb_stats,
            list_passthrough,
            refresh_passthrough,
            attach_passthrough,
            list_node_groups,
            create_node_group,
            add_node_to_group,
            delete_node_group,
            list_server_groups,
            create_server_group,
            add_server_to_group,
            delete_server_group,
            set_ha,
            get_ha,
            panel_operations,
            set_maintenance,
            set_update_running,
            panel::get_hostname,
            panel::set_hostname,
            panel::panel_info,
            panel::restart_services,
            panel::check_update,
            panel::apply_update,
            panel::update_status,
            panel::get_certificate,
            panel::install_certificate,
            panel::issue_certificate,
            panel::get_support_access,
            panel::grant_support_access,
            panel::revoke_support_access,
            panel::backup_database,
            panel::restore_database,
            panel::repair_database,
            panel::search,
            panel::get_node_virtualization,
            panel::set_node_virtualization,
            panel::get_license,
            panel::save_license,
            panel::get_cloud_setup,
            panel::save_cloud_setup,
            panel::send_mail,
            panel::test_mail_transport,
            panel::update_email_template,
            panel::reset_email_template,
            tools::get_virtai_settings,
            tools::save_virtai_settings,
            tools::get_virtai_override,
            tools::save_virtai_override,
            tools::get_effective_virtai,
            tools::list_containers,
            tools::list_container_images,
            tools::run_container,
            tools::deploy_compose,
            tools::start_container,
            tools::stop_container,
            tools::remove_container,
            tools::set_restart_policy,
            tools::open_terminal,
            tools::list_files,
            tools::search_files,
            tools::create_directory,
            tools::copy_file,
            tools::compress_files,
            tools::decompress_file,
            tools::pull_file,
            tools::download_file,
            tools::upload_file,
            tools::rename_file,
            tools::chmod_file,
            tools::delete_file,
            tools::get_sftp_credentials,
            tools::create_signed_url,
            tools::download_signed_file,
            tools::upload_signed_file,
            tools::generate_sftp_credentials,
            tools::authenticate_sftp,
            tools::list_installers,
            tools::install_application,
            tools::list_applications,
            tools::terminal_socket
        ),
        components(schemas(
            ResourcesView,
            FeaturesView,
            VpsPlanView,
            CreateVpsPlan,
            CapsView,
            UserPlanView,
            CreateUserPlan,
            CredentialView,
            CreateCredential,
            UpdateCredential,
            CreatedCredentialView,
            NoticeView,
            CreateNotice,
            EmailTemplateView,
            CreateEmailTemplate,
            EmailSettingsView,
            SaveEmailSettings,
            RecipeView,
            CreateRecipe,
            HookView,
            RegisterHook,
            SettingView,
            SaveSetting,
            DiscoveredInstanceView,
            ImportSourceView,
            CreateImportSource,
            SetDiscovered,
            BaremetalView,
            CreateBaremetal,
            BaremetalPower,
            LbMemberView,
            LoadBalancerView,
            CreateLoadBalancer,
            AddLbMember,
            ReportLbStats,
            PassthroughView,
            AttachPassthrough,
            NodeGroupView,
            ServerGroupView,
            HaView,
            CreateGroup,
            AddGroupMember,
            SetHa,
            PanelOperationsView,
            SetMaintenance,
            SetUpdateRunning,
            panel::HostnameView,
            panel::SetHostname,
            panel::ServiceStateView,
            panel::HostInfoView,
            panel::UpdateView,
            panel::UpdateAppliedView,
            panel::UpdateStatusView,
            panel::UpdateStepView,
            panel::CertificateView,
            panel::InstallCertificate,
            panel::IssueCertificate,
            panel::SupportAccessView,
            panel::GrantSupportAccess,
            panel::RepairView,
            panel::SearchHitView,
            panel::VirtualizationView,
            panel::SetVirtualization,
            panel::LicenseView,
            panel::SaveLicense,
            panel::CloudSetupView,
            panel::SaveCloudSetup,
            panel::SendMail,
            panel::MailSentView,
            panel::EditTemplate,
            panel::PanelDatabaseBackupView,
            panel::RestoreDatabase,
            tools::VirtAiSettingsView,
            tools::SaveVirtAi,
            tools::VirtAiOverrideView,
            tools::SaveVirtAiOverride,
            tools::EffectiveVirtAiView,
            tools::PortMappingView,
            tools::ContainerView,
            tools::RunContainer,
            tools::DeployCompose,
            tools::SetRestartPolicy,
            tools::OpenTerminal,
            tools::TerminalSessionView,
            tools::FileEntryView,
            tools::DirectoryRequest,
            tools::CopyFile,
            tools::CompressFiles,
            tools::DecompressFile,
            tools::PullFile,
            tools::DownloadedFileView,
            tools::UploadFile,
            tools::RenameFile,
            tools::ChmodFile,
            tools::SignedUrlRequest,
            tools::SignedUrlView,
            tools::SftpCredentialView,
            tools::SftpLogin,
            tools::InstallerView,
            tools::InstallApplication,
            tools::InstalledApplicationView
        ))
    )]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
}
