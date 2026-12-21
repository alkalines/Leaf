//! `/ip-pools`, `/ipv6-subnets`, `/vpcs`, `/security-groups`: IP and VPC
//! management, peering, NAT gateways, bandwidth metering, and DNS.

pub mod dns;

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use app_networking::{
    NewIpPool, NewIpv6Subnet, UpdateIpPool as UpdatePoolSettings, UpdateIpv6Subnet,
};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get as route_get, post as route_post, put as route_put};
use axum::{Json, Router};
use domain_access::Permission;
use domain_networking::{
    BandwidthRecord, IpAddressId, IpLogEntry, IpPool, IpPoolId, IpState, Ipv6Mode, Ipv6Subnet,
    Ipv6SubnetId, NatGateway, NodeGroupId, Peering, PeeringId, PoolIp, RuleDirection,
    SecurityGroup, SecurityGroupId, SecurityRule, ServerGroupId, Vpc, VpcId, VpcSubnet,
    VpcSubnetId, router_address,
};
use http_core::{
    Actor, ApiError, AppState, CurrentUser, Page, SearchPageQuery, SortDirection, resolve_sort,
    sort_strings, text_filter, text_matches,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

/// One IPv4 pool as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct IpPoolView {
    /// The pool id.
    pub id: String,
    /// The pool name.
    pub name: String,
    /// The subnet in CIDR notation.
    pub cidr: String,
    /// The gateway.
    pub gateway: String,
    /// The netmask.
    pub netmask: String,
    /// DNS servers.
    pub dns_servers: Vec<String>,
    /// Associated node ids.
    pub nodes: Vec<String>,
    /// Associated node group ids.
    pub node_groups: Vec<String>,
    /// Whether reverse DNS is enabled.
    pub reverse_dns: bool,
    /// Number of addresses in the pool.
    pub address_count: usize,
}

/// One address in a pool as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PoolIpView {
    /// The address id.
    pub id: String,
    /// The address.
    pub address: String,
    /// `free`, `assigned`, `locked`, or `reserved`.
    pub state: String,
    /// The server holding it, when assigned.
    pub server_id: Option<String>,
    /// Whether it is the server's primary address.
    pub primary: bool,
    /// The PTR name, when set.
    pub ptr: Option<String>,
}

/// What an administrator posts to create an IP pool.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateIpPool {
    /// The pool name.
    pub name: String,
    /// The subnet in CIDR notation.
    pub cidr: String,
    /// The gateway address inside the subnet.
    pub gateway: String,
    /// DNS servers handed to servers in the pool; at most two.
    #[serde(default)]
    pub dns_servers: Vec<String>,
    /// Node ids the pool serves.
    #[serde(default)]
    pub nodes: Vec<String>,
    /// Node group ids whose member nodes the pool serves.
    #[serde(default)]
    pub node_groups: Vec<String>,
    /// Initial addresses added to the pool as free.
    #[serde(default)]
    pub addresses: Vec<String>,
}

/// What an administrator posts to update an IP pool's editable settings.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct UpdateIpPool {
    /// The pool name.
    pub name: String,
    /// DNS servers handed to servers in the pool; at most two.
    #[serde(default)]
    pub dns_servers: Vec<String>,
    /// Node ids the pool serves.
    #[serde(default)]
    pub nodes: Vec<String>,
    /// Node group ids whose member nodes the pool serves.
    #[serde(default)]
    pub node_groups: Vec<String>,
}

/// What an administrator posts to add an address to a pool.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct AddAddress {
    /// The IPv4 address.
    pub address: String,
}

/// What an administrator posts to add a contiguous address range to a pool.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct AddAddressRange {
    /// First IPv4 address in the range.
    pub first: String,
    /// Last IPv4 address in the range.
    pub last: String,
}

/// What a caller posts to allocate an address.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct AllocateRequest {
    /// The server receiving the address.
    pub server_id: String,
}

/// What a caller posts to set a PTR name.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SetPtr {
    /// The address in the pool.
    pub address: String,
    /// The PTR name.
    pub ptr: String,
}

/// One IPv6 subnet as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Ipv6SubnetView {
    /// The subnet id.
    pub id: String,
    /// The subnet name.
    pub name: String,
    /// The subnet CIDR.
    pub cidr: String,
    /// The gateway.
    pub gateway: String,
    /// The netmask derived from the prefix.
    pub netmask: String,
    /// How the subnet hands public addresses to servers.
    pub mode: String,
    /// DNS servers.
    pub dns_servers: Vec<String>,
    /// Associated node ids.
    pub nodes: Vec<String>,
    /// Associated node group ids.
    pub node_groups: Vec<String>,
    /// Allocated address count.
    pub allocated: usize,
    /// Allocated addresses.
    pub addresses: Vec<String>,
    /// Delegated router prefixes.
    pub router_prefixes: Vec<String>,
}

/// What an administrator posts to create an IPv6 subnet.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateIpv6 {
    /// The subnet name.
    pub name: String,
    /// The subnet CIDR.
    pub cidr: String,
    /// The gateway address.
    pub gateway: String,
    /// The allocation mode: `address`, `router`, or `mixed`; defaults to
    /// `address`.
    #[serde(default)]
    pub mode: String,
    /// DNS servers handed to servers in the subnet; at most two.
    #[serde(default)]
    pub dns_servers: Vec<String>,
    /// Node ids the subnet serves.
    #[serde(default)]
    pub nodes: Vec<String>,
    /// Node group ids whose member nodes the subnet serves.
    #[serde(default)]
    pub node_groups: Vec<String>,
}

/// What an administrator posts to update an IPv6 subnet's editable settings.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct UpdateIpv6 {
    /// The subnet name.
    pub name: String,
    /// The allocation mode: `address`, `router`, or `mixed`; absent keeps the
    /// current mode.
    #[serde(default)]
    pub mode: Option<String>,
    /// DNS servers handed to servers in the subnet; at most two.
    #[serde(default)]
    pub dns_servers: Vec<String>,
    /// Node ids the subnet serves.
    #[serde(default)]
    pub nodes: Vec<String>,
    /// Node group ids whose member nodes the subnet serves.
    #[serde(default)]
    pub node_groups: Vec<String>,
}

/// What an administrator posts to grant a router prefix to a server.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct GrantRouterPrefix {
    /// The server receiving the delegated prefix.
    pub server_id: String,
}

/// One delegated IPv6 router prefix.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Ipv6PrefixView {
    /// The delegated prefix CIDR.
    pub prefix: String,
    /// The router address inside the prefix.
    pub router: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct VpcView {
    /// The VPC id.
    pub id: String,
    /// The VPC name.
    pub name: String,
    /// The owner.
    pub owner_id: String,
    /// The server group.
    pub server_group_id: String,
    /// The subnets.
    pub subnets: Vec<VpcSubnetView>,
    /// The NAT gateway, when enabled.
    pub nat_gateway_id: Option<String>,
}

/// One VPC subnet as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct VpcSubnetView {
    /// The subnet id.
    pub id: String,
    /// The CIDR.
    pub cidr: String,
    /// The gateway.
    pub gateway: String,
    /// Whether DHCP is enabled.
    pub dhcp: bool,
    /// Attached servers.
    pub servers: Vec<String>,
}

/// What a caller posts to create a VPC.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateVpc {
    /// The VPC name.
    pub name: String,
    /// The server group id.
    pub server_group_id: String,
}

/// What a caller posts to add a VPC subnet.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct AddSubnet {
    /// The subnet CIDR.
    pub cidr: String,
    /// The gateway address.
    pub gateway: String,
}

/// What a caller posts to attach a server to a VPC.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct AttachVpcServer {
    /// The server id.
    pub server_id: String,
}

/// What a caller posts to create a NAT gateway.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateNat {
    /// The VPC subnet id.
    pub subnet_id: String,
}

/// What a caller posts to request peering.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct RequestPeering {
    /// The requesting VPC.
    pub requester: String,
    /// The target VPC.
    pub target: String,
}

/// One security group as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SecurityGroupView {
    /// The group id.
    pub id: String,
    /// The group name.
    pub name: String,
    /// The owner, when user-owned.
    pub owner_id: Option<String>,
    /// The rules.
    pub rules: Vec<SecurityRuleView>,
    /// Assigned servers.
    pub servers: Vec<String>,
}

/// One security rule as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SecurityRuleView {
    /// `ingress` or `egress`.
    pub direction: String,
    /// The protocol.
    pub protocol: String,
    /// The CIDR.
    pub cidr: String,
    /// The lowest port.
    pub port_min: u16,
    /// The highest port.
    pub port_max: u16,
    /// Whether traffic is allowed.
    pub allow: bool,
}

/// What a caller posts to create a security group.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateSecurityGroup {
    /// The group name.
    pub name: String,
}

/// What a caller posts to add a security rule.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct AddSecurityRule {
    /// `ingress` or `egress`.
    pub direction: String,
    /// The protocol.
    pub protocol: String,
    /// The CIDR.
    pub cidr: String,
    /// The lowest port.
    pub port_min: u16,
    /// The highest port.
    pub port_max: u16,
    /// Whether traffic is allowed.
    pub allow: bool,
}

/// One IP log entry as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct IpLogView {
    /// The entry id.
    pub id: String,
    /// The server, when any.
    pub server_id: Option<String>,
    /// The address.
    pub address: String,
    /// The actor, when any.
    pub actor_id: Option<String>,
    /// The action.
    pub action: String,
    /// When it happened.
    pub at: String,
}

/// What a caller posts to record bandwidth.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct RecordBandwidth {
    /// The month, `YYYY-MM`.
    pub month: String,
    /// Bytes transferred.
    pub bytes: u64,
}

/// One bandwidth record as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct BandwidthView {
    /// The server id.
    pub server_id: String,
    /// The month.
    pub month: String,
    /// Bytes used.
    pub used_bytes: u64,
    /// The limit in bytes, when set.
    pub limit_bytes: Option<u64>,
}

/// What an administrator posts to replace a server's bandwidth allowance.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SetBandwidthLimit {
    /// The monthly allowance in gigabytes; zero means unmetered.
    pub limit_gb: u64,
}

/// A server's bandwidth state as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ServerBandwidthView {
    /// The monthly allowance in gigabytes; zero means unmetered.
    pub limit_gb: u64,
    /// Bytes used this month.
    pub used_bytes: u64,
    /// Whether overuse suspended the network.
    pub suspended: bool,
}

/// What an administrator posts to apply network speed caps.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SetSpeedCaps {
    /// The upload cap in megabits per second; zero means unlimited.
    pub upload_mbps: u32,
    /// The download cap in megabits per second; zero means unlimited.
    pub download_mbps: u32,
    /// The interface speed in megabits per second; zero means unlimited.
    pub interface_speed_mbps: u32,
}

/// The speed caps a server carries, as the API renders them.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SpeedCapsView {
    /// The upload cap in megabits per second; zero means unlimited.
    pub upload_mbps: u32,
    /// The download cap in megabits per second; zero means unlimited.
    pub download_mbps: u32,
    /// The interface speed in megabits per second; zero means unlimited.
    pub interface_speed_mbps: u32,
}

/// What an administrator posts to reset a server's bandwidth usage.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ResetBandwidth {
    /// The month to reset, `YYYY-MM`.
    pub month: String,
}

/// One bandwidth sample as the API renders it, for charting.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct BandwidthSampleView {
    /// When the sample was taken.
    pub at: String,
    /// Bytes transferred in the sample.
    pub bytes: u64,
}
/// The filters, sort, and page of pool address lists.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PoolAddressQuery {
    /// Only addresses containing this text.
    pub address: Option<String>,
    /// Only addresses in this state.
    pub state: Option<String>,
    /// Sort key: `address`, `state`, or `id`; defaults to `address`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the pool address.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The filters, sort, and page of IP log lists.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct IpLogListQuery {
    /// Only entries whose address contains this text.
    pub address: Option<String>,
    /// Only entries whose action contains this text, ignoring case.
    pub action: Option<String>,
    /// Sort key: `at`, `address`, `action`, or `id`; defaults to `at`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the IP log entry.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The filters, sort, and page of bandwidth record lists.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct BandwidthListQuery {
    /// Only records for this month, `YYYY-MM`.
    pub month: Option<String>,
    /// Sort key: `month`, `used_bytes`, or `server_id`; defaults to `month`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the bandwidth record.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// `GET /ip-pools`: every IPv4 pool.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    get,
    path = "/api/v1/ip-pools",
    operation_id = "listIpPools",
    params(SearchPageQuery),
    responses((status = 200, body = http_core::PageOf<IpPoolView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_pools(
    actor: Actor,
    State(state): State<AppState>,
    query: Query<SearchPageQuery>,
) -> Result<Json<Page<IpPoolView>>, ApiError> {
    actor.require(Permission::IpPoolList)?;
    let pools = state
        .networking
        .list_pools()
        .await
        .map_err(ApiError::from)?;
    Ok(Json(query.0.filter_and_paginate(
        pools.iter().map(pool_view).collect(),
        |view| format!("{} {}", view.name, view.cidr),
    )))
}

/// `POST /ip-pools`: create an IPv4 pool.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for invalid fields.
#[utoipa::path(
    post,
    path = "/api/v1/ip-pools",
    operation_id = "createIpPool",
    request_body = CreateIpPool,
    responses((status = 201, body = IpPoolView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn create_pool(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<CreateIpPool>,
) -> Result<(StatusCode, Json<IpPoolView>), ApiError> {
    actor.require(Permission::IpPoolCreate)?;
    let gateway: Ipv4Addr = request
        .gateway
        .parse()
        .map_err(|_| ApiError::from(DomainError::validation("gateway", "not an ipv4 address")))?;
    let pool = state
        .networking
        .create_pool(NewIpPool {
            name: request.name,
            cidr: request.cidr,
            gateway,
            dns_servers: parse_dns_servers(request.dns_servers)?,
            nodes: parse_nodes(request.nodes)?,
            node_groups: parse_node_groups(request.node_groups)?,
            addresses: parse_addresses(request.addresses)?,
        })
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(pool_view(&pool))))
}

/// `PUT /ip-pools/{id}`: update an IP pool's editable settings.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an unknown pool, and
/// `422` for invalid fields.
#[utoipa::path(
    put,
    path = "/api/v1/ip-pools/{id}",
    operation_id = "updateIpPool",
    request_body = UpdateIpPool,
    params(("id" = String, description = "The pool id")),
    responses((status = 200, body = IpPoolView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation"))
)]
pub async fn update_pool(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<UpdateIpPool>,
) -> Result<Json<IpPoolView>, ApiError> {
    actor.require(Permission::IpPoolUpdate)?;
    let id: IpPoolId = id.parse().map_err(ApiError::from)?;
    let pool = state
        .networking
        .update_pool(
            id,
            UpdatePoolSettings {
                name: request.name,
                dns_servers: parse_dns_servers(request.dns_servers)?,
                nodes: parse_nodes(request.nodes)?,
                node_groups: parse_node_groups(request.node_groups)?,
            },
        )
        .await
        .map_err(ApiError::from)?;
    Ok(Json(pool_view(&pool)))
}

/// `DELETE /ip-pools/{id}/addresses/{address_id}`: remove a free address.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an unknown pool or
/// address, and `409` when the address is assigned to a server.
#[utoipa::path(
    delete,
    path = "/api/v1/ip-pools/{id}/addresses/{address_id}",
    operation_id = "removePoolAddress",
    params(("id" = String, description = "The pool id"), ("address_id" = String, description = "The address id")),
    responses((status = 200, body = IpPoolView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn remove_address(
    actor: Actor,
    State(state): State<AppState>,
    Path((id, address_id)): Path<(String, String)>,
) -> Result<Json<IpPoolView>, ApiError> {
    actor.require(Permission::IpPoolUpdate)?;
    let id: IpPoolId = id.parse().map_err(ApiError::from)?;
    let address: IpAddressId = address_id.parse().map_err(ApiError::from)?;
    let pool = state
        .networking
        .remove_address(id, address)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(pool_view(&pool)))
}

/// `POST /ip-pools/{id}/addresses`: add an address to a pool.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an unknown pool, `409`
/// for a duplicate, and `422` for an address outside the subnet.
#[utoipa::path(
    post,
    path = "/api/v1/ip-pools/{id}/addresses",
    operation_id = "addPoolAddress",
    request_body = AddAddress,
    params(("id" = String, description = "The pool id")),
    responses((status = 200, body = IpPoolView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 409, description = "conflict"), (status = 422, description = "validation"))
)]
pub async fn add_address(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<AddAddress>,
) -> Result<Json<IpPoolView>, ApiError> {
    actor.require(Permission::IpPoolUpdate)?;
    let id: IpPoolId = id.parse().map_err(ApiError::from)?;
    let address: Ipv4Addr = request
        .address
        .parse()
        .map_err(|_| ApiError::from(DomainError::validation("address", "not an ipv4 address")))?;
    let pool = state
        .networking
        .add_address(id, address)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(pool_view(&pool)))
}

/// `POST /ip-pools/{id}/addresses/range`: add a contiguous range of addresses.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an unknown pool, and `422`
/// for a malformed, inverted, out-of-subnet, or oversized range.
#[utoipa::path(
    post,
    path = "/api/v1/ip-pools/{id}/addresses/range",
    operation_id = "addPoolAddressRange",
    request_body = AddAddressRange,
    params(("id" = String, description = "The pool id")),
    responses((status = 200, body = IpPoolView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation"))
)]
pub async fn add_address_range(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<AddAddressRange>,
) -> Result<Json<IpPoolView>, ApiError> {
    actor.require(Permission::IpPoolUpdate)?;
    let id: IpPoolId = id.parse().map_err(ApiError::from)?;
    let first: Ipv4Addr = request
        .first
        .parse()
        .map_err(|_| ApiError::from(DomainError::validation("first", "not an ipv4 address")))?;
    let last: Ipv4Addr = request
        .last
        .parse()
        .map_err(|_| ApiError::from(DomainError::validation("last", "not an ipv4 address")))?;
    let pool = state
        .networking
        .add_address_range(id, first, last)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(pool_view(&pool)))
}

/// `GET /ip-pools/{id}/addresses`: list addresses in a pool.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `404` for an unknown pool.
#[utoipa::path(
    get,
    path = "/api/v1/ip-pools/{id}/addresses",
    operation_id = "listPoolAddresses",
    params(("id" = String, description = "The pool id"), PoolAddressQuery),
    responses((status = 200, body = http_core::PageOf<PoolIpView>), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn list_addresses(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<PoolAddressQuery>,
) -> Result<Json<Page<PoolIpView>>, ApiError> {
    actor.require(Permission::IpPoolView)?;
    let id: IpPoolId = id.parse().map_err(ApiError::from)?;
    let address = text_filter(query.address.as_deref());
    let state_filter = text_filter(query.state.as_deref());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "address",
        &["address", "state", "id"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let pools = state
        .networking
        .list_pools()
        .await
        .map_err(ApiError::from)?;
    let pool = pools
        .into_iter()
        .find(|pool| pool.id() == id)
        .ok_or_else(|| ApiError::from(DomainError::not_found("ip pool")))?;
    let mut views: Vec<PoolIpView> = pool
        .addresses()
        .iter()
        .map(pool_ip_view)
        .filter(|view| text_matches(&view.address, address.as_deref()))
        .filter(|view| text_matches(&view.state, state_filter.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "state" => view.state.clone(),
        "id" => view.id.clone(),
        _ => view.address.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!("{} {}", view.address, view.state)
    })))
}

/// `POST /ip-pools/{id}/allocate`: allocate an address to a server.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an unknown pool, and `409`
/// when the pool is exhausted.
#[utoipa::path(
    post,
    path = "/api/v1/ip-pools/{id}/allocate",
    operation_id = "allocateIp",
    request_body = AllocateRequest,
    params(("id" = String, description = "The pool id")),
    responses((status = 200, body = PoolIpView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn allocate(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<AllocateRequest>,
) -> Result<Json<PoolIpView>, ApiError> {
    actor.require(Permission::IpPoolUpdate)?;
    let id: IpPoolId = id.parse().map_err(ApiError::from)?;
    let server: ServerId = request
        .server_id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed server id"))?;
    let ip = state
        .networking
        .allocate(id, server, Some(actor.user_id), jiff::Timestamp::now())
        .await
        .map_err(ApiError::from)?;
    Ok(Json(pool_ip_view(&ip)))
}

/// `POST /ip-pools/{id}/ptr`: set the PTR name for an address.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an unknown pool or
/// address, and `422` for a blank name.
#[utoipa::path(
    post,
    path = "/api/v1/ip-pools/{id}/ptr",
    operation_id = "setPoolPtr",
    request_body = SetPtr,
    params(("id" = String, description = "The pool id")),
    responses((status = 200, body = IpPoolView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn set_ptr(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<SetPtr>,
) -> Result<Json<IpPoolView>, ApiError> {
    actor.require(Permission::IpPoolUpdate)?;
    let id: IpPoolId = id.parse().map_err(ApiError::from)?;
    let address: Ipv4Addr = request
        .address
        .parse()
        .map_err(|_| ApiError::from(DomainError::validation("address", "not an ipv4 address")))?;
    let pool = state
        .networking
        .set_ptr(id, address, request.ptr, actor.audit())
        .await
        .map_err(ApiError::from)?;
    Ok(Json(pool_view(&pool)))
}

/// `GET /ip-logs`: every IP log entry.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    get,
    path = "/api/v1/ip-logs",
    operation_id = "listIpLogs",
    params(SearchPageQuery),
    responses((status = 200, body = http_core::PageOf<IpLogView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_ip_logs(
    actor: Actor,
    State(state): State<AppState>,
    query: Query<SearchPageQuery>,
) -> Result<Json<Page<IpLogView>>, ApiError> {
    actor.require(Permission::IpPoolList)?;
    let entries = state
        .networking
        .all_ip_logs()
        .await
        .map_err(ApiError::from)?;
    Ok(Json(query.0.filter_and_paginate(
        entries.iter().map(ip_log_view).collect(),
        |view| format!("{} {}", view.address, view.action),
    )))
}

/// `GET /servers/{id}/ip-log`: a server's IP log entries.
///
/// # Errors
///
/// Returns `404` for an invisible server.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}/ip-log",
    operation_id = "listServerIpLog",
    params(("id" = String, description = "The server id"), IpLogListQuery),
    responses((status = 200, body = http_core::PageOf<IpLogView>), (status = 401, description = "no session"), (status = 404, description = "not found"))
)]
pub async fn server_ip_log(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<IpLogListQuery>,
) -> Result<Json<Page<IpLogView>>, ApiError> {
    let server = parse_server(&id)?;
    let _ = user.server_access(&state, server).await?;
    let address = text_filter(query.address.as_deref());
    let action = text_filter(query.action.as_deref());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "at",
        &["at", "address", "action", "id"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let entries = state
        .networking
        .server_ip_log(server)
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<IpLogView> = entries
        .iter()
        .map(ip_log_view)
        .filter(|view| text_matches(&view.address, address.as_deref()))
        .filter(|view| text_matches(&view.action, action.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "address" => view.address.clone(),
        "action" => view.action.clone(),
        "id" => view.id.clone(),
        _ => view.at.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!("{} {}", view.address, view.action)
    })))
}

/// `GET /ipv6-subnets`: every IPv6 subnet.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    get,
    path = "/api/v1/ipv6-subnets",
    operation_id = "listIpv6Subnets",
    params(SearchPageQuery),
    responses((status = 200, body = http_core::PageOf<Ipv6SubnetView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_ipv6(
    actor: Actor,
    State(state): State<AppState>,
    query: Query<SearchPageQuery>,
) -> Result<Json<Page<Ipv6SubnetView>>, ApiError> {
    actor.require(Permission::IpPoolList)?;
    let subnets = state.networking.list_ipv6().await.map_err(ApiError::from)?;
    Ok(Json(query.0.filter_and_paginate(
        subnets.iter().map(ipv6_view).collect(),
        |view| format!("{} {}", view.cidr, view.gateway),
    )))
}

/// `POST /ipv6-subnets`: create an IPv6 subnet.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for invalid fields.
#[utoipa::path(
    post,
    path = "/api/v1/ipv6-subnets",
    operation_id = "createIpv6Subnet",
    request_body = CreateIpv6,
    responses((status = 201, body = Ipv6SubnetView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn create_ipv6(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<CreateIpv6>,
) -> Result<(StatusCode, Json<Ipv6SubnetView>), ApiError> {
    actor.require(Permission::IpPoolCreate)?;
    let gateway: Ipv6Addr = request
        .gateway
        .parse()
        .map_err(|_| ApiError::from(DomainError::validation("gateway", "not an ipv6 address")))?;
    let mode = parse_ipv6_mode(Some(&request.mode), Ipv6Mode::Address)?;
    let subnet = state
        .networking
        .create_ipv6(NewIpv6Subnet {
            name: request.name,
            cidr: request.cidr,
            gateway,
            dns_servers: parse_dns_servers(request.dns_servers)?,
            nodes: parse_nodes(request.nodes)?,
            node_groups: parse_node_groups(request.node_groups)?,
            mode,
        })
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(ipv6_view(&subnet))))
}

/// `PUT /ipv6-subnets/{id}`: update an IPv6 subnet's editable settings.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an unknown subnet, and
/// `422` for invalid fields.
#[utoipa::path(
    put,
    path = "/api/v1/ipv6-subnets/{id}",
    operation_id = "updateIpv6Subnet",
    request_body = UpdateIpv6,
    params(("id" = String, description = "The subnet id")),
    responses((status = 200, body = Ipv6SubnetView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation"))
)]
pub async fn update_ipv6(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<UpdateIpv6>,
) -> Result<Json<Ipv6SubnetView>, ApiError> {
    actor.require(Permission::IpPoolUpdate)?;
    let id: Ipv6SubnetId = id.parse().map_err(ApiError::from)?;
    let mode = request
        .mode
        .as_deref()
        .map(|text| parse_ipv6_mode(Some(text), Ipv6Mode::Address))
        .transpose()?;
    let subnet = state
        .networking
        .update_ipv6(
            id,
            UpdateIpv6Subnet {
                name: request.name,
                dns_servers: parse_dns_servers(request.dns_servers)?,
                nodes: parse_nodes(request.nodes)?,
                node_groups: parse_node_groups(request.node_groups)?,
                mode,
            },
        )
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ipv6_view(&subnet)))
}

/// `POST /ipv6-subnets/{id}/allocate`: allocate an address.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an unknown subnet, and
/// `409` when exhausted.
#[utoipa::path(
    post,
    path = "/api/v1/ipv6-subnets/{id}/allocate",
    operation_id = "allocateIpv6",
    params(("id" = String, description = "The subnet id")),
    responses((status = 200, body = String), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn allocate_ipv6(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<String>, ApiError> {
    actor.require(Permission::IpPoolUpdate)?;
    let id: Ipv6SubnetId = id.parse().map_err(ApiError::from)?;
    let address = state
        .networking
        .allocate_ipv6(id, actor.audit())
        .await
        .map_err(ApiError::from)?;
    Ok(Json(address.to_string()))
}

/// `POST /ipv6-subnets/{id}/router-prefixes`: grant a router prefix to a
/// server.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an unknown subnet or
/// server, `409` when the server already has a prefix or no `/64` block
/// remains, and `422` for a mode or node-scope mismatch.
#[utoipa::path(
    post,
    path = "/api/v1/ipv6-subnets/{id}/router-prefixes",
    operation_id = "allocateIpv6RouterPrefix",
    request_body = GrantRouterPrefix,
    params(("id" = String, description = "The subnet id")),
    responses((status = 201, body = Ipv6PrefixView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 409, description = "conflict"), (status = 422, description = "validation"))
)]
pub async fn allocate_router_prefix(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<GrantRouterPrefix>,
) -> Result<(StatusCode, Json<Ipv6PrefixView>), ApiError> {
    actor.require(Permission::IpPoolUpdate)?;
    let id: Ipv6SubnetId = id.parse().map_err(ApiError::from)?;
    let server: ServerId = request.server_id.parse().map_err(ApiError::from)?;
    let prefix = state
        .networking
        .allocate_router_prefix(id, server, actor.audit())
        .await
        .map_err(ApiError::from)?;
    Ok((
        StatusCode::CREATED,
        Json(Ipv6PrefixView {
            prefix: format!("{}/{}", prefix.network(), prefix.prefix()),
            router: router_address(prefix).to_string(),
        }),
    ))
}

/// `GET /vpcs`: VPCs visible to the caller.
///
/// # Errors
///
/// Propagates storage failures.
#[utoipa::path(
    get,
    path = "/api/v1/vpcs",
    operation_id = "listVpcs",
    params(SearchPageQuery),
    responses((status = 200, body = http_core::PageOf<VpcView>), (status = 401, description = "no session"))
)]
pub async fn list_vpcs(
    actor: Actor,
    State(state): State<AppState>,
    query: Query<SearchPageQuery>,
) -> Result<Json<Page<VpcView>>, ApiError> {
    let vpcs = state
        .networking
        .list_vpcs(actor.user_id, actor.is_admin())
        .await
        .map_err(ApiError::from)?;
    Ok(Json(query.0.filter_and_paginate(
        vpcs.iter().map(vpc_view).collect(),
        |view| view.name.clone(),
    )))
}

/// `POST /vpcs`: create a VPC.
///
/// # Errors
///
/// Returns `409` for a duplicate name and `422` for invalid fields.
#[utoipa::path(
    post,
    path = "/api/v1/vpcs",
    operation_id = "createVpc",
    request_body = CreateVpc,
    responses((status = 201, body = VpcView), (status = 401, description = "no session"), (status = 409, description = "conflict"), (status = 422, description = "validation"))
)]
pub async fn create_vpc(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<CreateVpc>,
) -> Result<(StatusCode, Json<VpcView>), ApiError> {
    let group: ServerGroupId = request
        .server_group_id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed server group id"))?;
    let vpc = state
        .networking
        .create_vpc(request.name, actor.user_id, group)
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(vpc_view(&vpc))))
}

/// `POST /vpcs/{id}/subnets`: add a subnet to a VPC.
///
/// # Errors
///
/// Returns `404` for an unknown VPC and `422` for an invalid or overlapping
/// subnet.
#[utoipa::path(
    post,
    path = "/api/v1/vpcs/{id}/subnets",
    operation_id = "addVpcSubnet",
    request_body = AddSubnet,
    params(("id" = String, description = "The VPC id")),
    responses((status = 200, body = VpcView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 422, description = "validation"))
)]
pub async fn add_subnet(
    _actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<AddSubnet>,
) -> Result<Json<VpcView>, ApiError> {
    let id: VpcId = id.parse().map_err(ApiError::from)?;
    let gateway: Ipv4Addr = request
        .gateway
        .parse()
        .map_err(|_| ApiError::from(DomainError::validation("gateway", "not an ipv4 address")))?;
    let vpc = state
        .networking
        .add_vpc_subnet(id, request.cidr, gateway)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(vpc_view(&vpc)))
}

/// `DELETE /vpcs/{id}`: delete a VPC.
///
/// # Errors
///
/// Returns `404` for an unknown VPC and `409` when servers are attached.
#[utoipa::path(
    delete,
    path = "/api/v1/vpcs/{id}",
    operation_id = "deleteVpc",
    params(("id" = String, description = "The VPC id")),
    responses((status = 204, description = "deleted"), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn delete_vpc(
    _actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let id: VpcId = id.parse().map_err(ApiError::from)?;
    state
        .networking
        .delete_vpc(id)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /vpcs/{id}/servers`: attach a server to a VPC.
///
/// # Errors
///
/// Returns `404` for an unknown VPC and `409` when the subnet is exhausted.
#[utoipa::path(
    post,
    path = "/api/v1/vpcs/{id}/servers",
    operation_id = "attachVpcServer",
    request_body = AttachVpcServer,
    params(("id" = String, description = "The VPC id")),
    responses((status = 200, body = VpcView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn attach_vpc_server(
    _actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<AttachVpcServer>,
) -> Result<Json<VpcView>, ApiError> {
    let id: VpcId = id.parse().map_err(ApiError::from)?;
    let server: ServerId = request
        .server_id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed server id"))?;
    let vpc = state
        .networking
        .attach_vpc_server(id, server)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(vpc_view(&vpc)))
}

/// `POST /vpcs/{id}/nat`: create a NAT gateway.
///
/// # Errors
///
/// Returns `404` for an unknown VPC or subnet.
#[utoipa::path(
    post,
    path = "/api/v1/vpcs/{id}/nat",
    operation_id = "createVpcNat",
    request_body = CreateNat,
    params(("id" = String, description = "The VPC id")),
    responses((status = 201, body = NatView), (status = 401, description = "no session"), (status = 404, description = "not found"))
)]
pub async fn create_nat(
    _actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<CreateNat>,
) -> Result<(StatusCode, Json<NatView>), ApiError> {
    let id: VpcId = id.parse().map_err(ApiError::from)?;
    let subnet: VpcSubnetId = request
        .subnet_id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed subnet id"))?;
    let nat = state
        .networking
        .create_nat(id, subnet)
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(nat_view(&nat))))
}

/// One NAT gateway as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NatView {
    /// The gateway id.
    pub id: String,
    /// The subnet it serves.
    pub subnet_id: String,
    /// Whether it is active.
    pub active: bool,
    /// Bytes in.
    pub bytes_in: u64,
    /// Bytes out.
    pub bytes_out: u64,
}

/// `POST /vpc-peerings`: request peering between two VPCs.
///
/// # Errors
///
/// Returns `422` for a self-peering.
#[utoipa::path(
    post,
    path = "/api/v1/vpc-peerings",
    operation_id = "requestVpcPeering",
    request_body = RequestPeering,
    responses((status = 201, body = PeeringView), (status = 401, description = "no session"), (status = 422, description = "validation"))
)]
pub async fn request_peering(
    _actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<RequestPeering>,
) -> Result<(StatusCode, Json<PeeringView>), ApiError> {
    let requester: VpcId = request
        .requester
        .parse()
        .map_err(|_| ApiError::bad_request("malformed vpc id"))?;
    let target: VpcId = request
        .target
        .parse()
        .map_err(|_| ApiError::bad_request("malformed vpc id"))?;
    let peering = state
        .networking
        .request_peering(requester, target)
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(peering_view(&peering))))
}

/// One peering as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PeeringView {
    /// The peering id.
    pub id: String,
    /// The requesting VPC.
    pub requester: String,
    /// The target VPC.
    pub target: String,
    /// The state.
    pub state: String,
    /// Established tunnels.
    pub tunnels: Vec<String>,
}

/// `POST /vpc-peerings/{id}/accept`: accept a pending peering.
///
/// # Errors
///
/// Returns `404` for an unknown peering and `409` when not pending.
#[utoipa::path(
    post,
    path = "/api/v1/vpc-peerings/{id}/accept",
    operation_id = "acceptVpcPeering",
    params(("id" = String, description = "The peering id")),
    responses((status = 200, body = PeeringView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn accept_peering(
    _actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<PeeringView>, ApiError> {
    let id: PeeringId = id.parse().map_err(ApiError::from)?;
    let peering = state
        .networking
        .accept_peering(id)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(peering_view(&peering)))
}

/// `GET /security-groups`: security groups visible to the caller.
///
/// # Errors
///
/// Propagates storage failures.
#[utoipa::path(
    get,
    path = "/api/v1/security-groups",
    operation_id = "listSecurityGroups",
    params(SearchPageQuery),
    responses((status = 200, body = http_core::PageOf<SecurityGroupView>), (status = 401, description = "no session"))
)]
pub async fn list_security_groups(
    actor: Actor,
    State(state): State<AppState>,
    query: Query<SearchPageQuery>,
) -> Result<Json<Page<SecurityGroupView>>, ApiError> {
    let groups = state
        .networking
        .list_security_groups(actor.user_id, actor.is_admin())
        .await
        .map_err(ApiError::from)?;
    Ok(Json(query.0.filter_and_paginate(
        groups.iter().map(security_group_view).collect(),
        |view| view.name.clone(),
    )))
}

/// `POST /security-groups`: create a security group.
///
/// # Errors
///
/// Returns `422` for a blank name.
#[utoipa::path(
    post,
    path = "/api/v1/security-groups",
    operation_id = "createSecurityGroup",
    request_body = CreateSecurityGroup,
    responses((status = 201, body = SecurityGroupView), (status = 401, description = "no session"), (status = 422, description = "validation"))
)]
pub async fn create_security_group(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<CreateSecurityGroup>,
) -> Result<(StatusCode, Json<SecurityGroupView>), ApiError> {
    let owner = if actor.is_admin() {
        None
    } else {
        Some(actor.user_id)
    };
    let group = state
        .networking
        .create_security_group(request.name, owner)
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(security_group_view(&group))))
}

/// `POST /security-groups/{id}/rules`: add a rule.
///
/// # Errors
///
/// Returns `404` for an unknown group and `422` for an invalid rule.
#[utoipa::path(
    post,
    path = "/api/v1/security-groups/{id}/rules",
    operation_id = "addSecurityRule",
    request_body = AddSecurityRule,
    params(("id" = String, description = "The group id")),
    responses((status = 200, body = SecurityGroupView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 422, description = "validation"))
)]
pub async fn add_security_rule(
    _actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<AddSecurityRule>,
) -> Result<Json<SecurityGroupView>, ApiError> {
    let id: SecurityGroupId = id.parse().map_err(ApiError::from)?;
    let direction = match request.direction.as_str() {
        "ingress" => RuleDirection::Ingress,
        "egress" => RuleDirection::Egress,
        other => {
            return Err(DomainError::validation(
                "direction",
                format!("unknown direction `{other}`"),
            )
            .into());
        }
    };
    let rule = SecurityRule::new(
        direction,
        request.protocol,
        request.cidr,
        request.port_min,
        request.port_max,
        request.allow,
    )
    .map_err(ApiError::from)?;
    let group = state
        .networking
        .add_security_rule(id, rule)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(security_group_view(&group)))
}

/// `DELETE /security-groups/{id}`: delete an unassigned security group.
///
/// # Errors
///
/// Returns `404` for an unknown group and `409` when assigned.
#[utoipa::path(
    delete,
    path = "/api/v1/security-groups/{id}",
    operation_id = "deleteSecurityGroup",
    params(("id" = String, description = "The group id")),
    responses((status = 204, description = "deleted"), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn delete_security_group(
    _actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let id: SecurityGroupId = id.parse().map_err(ApiError::from)?;
    state
        .networking
        .delete_security_group(id)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /servers/{id}/bandwidth`: record a bandwidth sample.
///
/// # Errors
///
/// Returns `404` for an unknown server.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/bandwidth",
    operation_id = "recordServerBandwidth",
    request_body = RecordBandwidth,
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = BandwidthView), (status = 401, description = "no session"), (status = 404, description = "not found"))
)]
pub async fn record_bandwidth(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<RecordBandwidth>,
) -> Result<Json<BandwidthView>, ApiError> {
    actor.require(Permission::IpPoolUpdate)?;
    let server = parse_server(&id)?;
    let record = state
        .networking
        .record_bandwidth(
            server,
            &request.month,
            request.bytes,
            jiff::Timestamp::now(),
        )
        .await
        .map_err(ApiError::from)?;
    Ok(Json(bandwidth_view(&record)))
}

/// `GET /servers/{id}/bandwidth`: bandwidth records for a server.
///
/// # Errors
///
/// Returns `404` for an invisible server.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}/bandwidth",
    operation_id = "listServerBandwidth",
    params(("id" = String, description = "The server id"), BandwidthListQuery),
    responses((status = 200, body = http_core::PageOf<BandwidthView>), (status = 401, description = "no session"), (status = 404, description = "not found"))
)]
pub async fn list_bandwidth(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<BandwidthListQuery>,
) -> Result<Json<Page<BandwidthView>>, ApiError> {
    let server = parse_server(&id)?;
    let _ = user.server_access(&state, server).await?;
    let month = query
        .month
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "month",
        &["month", "used_bytes", "server_id"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let records = state
        .networking
        .bandwidth_records(server)
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<BandwidthView> = records
        .iter()
        .map(bandwidth_view)
        .filter(|view| month.is_none_or(|month| view.month == month))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "used_bytes" => format!("{:020}", view.used_bytes),
        "server_id" => view.server_id.clone(),
        _ => view.month.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!("{} {}", view.month, view.server_id)
    })))
}

/// `POST /servers/{id}/bandwidth/unsuspend`: clear a bandwidth suspension.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `404` for an unknown server.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/bandwidth/unsuspend",
    operation_id = "unsuspendBandwidth",
    params(("id" = String, description = "The server id")),
    responses((status = 204, description = "cleared"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn unsuspend_bandwidth(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let server = parse_server(&id)?;
    let (_, access) = user.server_access(&state, server).await?;
    access.require_full_access().map_err(ApiError::from)?;
    state
        .networking
        .unsuspend_bandwidth(server)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `PUT /servers/{id}/bandwidth/limit`: replace a server's monthly allowance.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `404` for an unknown server.
#[utoipa::path(
    put,
    path = "/api/v1/servers/{id}/bandwidth/limit",
    operation_id = "setServerBandwidthLimit",
    request_body = SetBandwidthLimit,
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = ServerBandwidthView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn set_bandwidth_limit(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<SetBandwidthLimit>,
) -> Result<Json<ServerBandwidthView>, ApiError> {
    actor.require(Permission::IpPoolUpdate)?;
    let server = state
        .networking
        .set_bandwidth_limit(parse_server(&id)?, request.limit_gb)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ServerBandwidthView {
        limit_gb: server.bandwidth_limit().as_gb(),
        used_bytes: server.bandwidth_usage().used_bytes(),
        suspended: server.is_bandwidth_suspended(),
    }))
}

/// `PUT /servers/{id}/bandwidth/caps`: apply network speed caps.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an unknown server, and
/// `422` for caps the domain refuses.
#[utoipa::path(
    put,
    path = "/api/v1/servers/{id}/bandwidth/caps",
    operation_id = "setServerSpeedCaps",
    request_body = SetSpeedCaps,
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = SpeedCapsView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation"))
)]
pub async fn set_speed_caps(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<SetSpeedCaps>,
) -> Result<Json<SpeedCapsView>, ApiError> {
    actor.require(Permission::IpPoolUpdate)?;
    let server = state
        .networking
        .set_speed_caps(
            parse_server(&id)?,
            request.upload_mbps,
            request.download_mbps,
            request.interface_speed_mbps,
        )
        .await
        .map_err(ApiError::from)?;
    let caps = server.speed_caps();
    Ok(Json(SpeedCapsView {
        upload_mbps: caps.upload().as_mbps(),
        download_mbps: caps.download().as_mbps(),
        interface_speed_mbps: caps.interface_speed().as_mbps(),
    }))
}

/// `POST /servers/{id}/bandwidth/reset`: reset a month's usage.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `404` for an unknown server.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/bandwidth/reset",
    operation_id = "resetServerBandwidth",
    request_body = ResetBandwidth,
    params(("id" = String, description = "The server id")),
    responses((status = 204, description = "reset"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn reset_bandwidth(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<ResetBandwidth>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::IpPoolUpdate)?;
    state
        .networking
        .reset_bandwidth(parse_server(&id)?, &request.month)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /servers/{id}/bandwidth/history`: usage samples for charting.
///
/// # Errors
///
/// Returns `404` for an invisible server and `422` for malformed timestamps.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}/bandwidth/history",
    operation_id = "serverBandwidthHistory",
    params(("id" = String, description = "The server id"), BandwidthRange),
    responses((status = 200, body = http_core::PageOf<BandwidthSampleView>), (status = 401, description = "no session"), (status = 404, description = "not found"))
)]
pub async fn bandwidth_history(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(range): Query<BandwidthRange>,
) -> Result<Json<Page<BandwidthSampleView>>, ApiError> {
    let server = parse_server(&id)?;
    let _ = user.server_access(&state, server).await?;
    let now = jiff::Timestamp::now();
    let to = match range.to.as_deref() {
        Some(text) => text
            .parse::<jiff::Timestamp>()
            .map_err(|_| ApiError::bad_request("malformed `to`"))?,
        None => now,
    };
    let from = match range.from.as_deref() {
        Some(text) => text
            .parse::<jiff::Timestamp>()
            .map_err(|_| ApiError::bad_request("malformed `from`"))?,
        None => to - jiff::SignedDuration::from_hours(24 * 30),
    };
    let sort = resolve_sort(range.sort.as_deref(), "at", &["at", "bytes"])?;
    let direction = SortDirection::parse(range.direction.as_deref())?;
    let samples = state
        .networking
        .bandwidth_samples(server, from, to)
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<BandwidthSampleView> = samples
        .iter()
        .map(|sample| BandwidthSampleView {
            at: sample.at.to_string(),
            bytes: sample.bytes,
        })
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "bytes" => format!("{:020}", view.bytes),
        _ => view.at.clone(),
    });
    let search = SearchPageQuery::from_parts(
        range.page,
        range.per_page,
        range.search.as_deref(),
        range.filter.as_deref(),
    );
    Ok(Json(
        search.filter_and_paginate(views, |view| view.at.clone()),
    ))
}

/// The optional range, sort, and page of the bandwidth history.
#[derive(Debug, Clone, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct BandwidthRange {
    /// Start instant, RFC 3339.
    pub from: Option<String>,
    /// End instant, RFC 3339.
    pub to: Option<String>,
    /// Sort key: `at` or `bytes`; defaults to `at`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the sample timestamp.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

fn parse_server(id: &str) -> Result<ServerId, ApiError> {
    id.parse()
        .map_err(|_| ApiError::bad_request("malformed server id"))
}

fn parse_dns_servers(values: Vec<String>) -> Result<Vec<IpAddr>, ApiError> {
    values
        .into_iter()
        .map(|value| {
            value.parse().map_err(|_| {
                ApiError::from(DomainError::validation("dns_servers", "not an ip address"))
            })
        })
        .collect()
}

fn parse_nodes(values: Vec<String>) -> Result<Vec<NodeId>, ApiError> {
    values
        .into_iter()
        .map(|value| {
            value
                .parse()
                .map_err(|_| ApiError::from(DomainError::validation("nodes", "not a node id")))
        })
        .collect()
}

fn parse_node_groups(values: Vec<String>) -> Result<Vec<NodeGroupId>, ApiError> {
    values
        .into_iter()
        .map(|value| {
            value.parse().map_err(|_| {
                ApiError::from(DomainError::validation(
                    "node_groups",
                    "not a node group id",
                ))
            })
        })
        .collect()
}

fn parse_addresses(values: Vec<String>) -> Result<Vec<Ipv4Addr>, ApiError> {
    values
        .into_iter()
        .map(|value| {
            value.parse().map_err(|_| {
                ApiError::from(DomainError::validation("addresses", "not an ipv4 address"))
            })
        })
        .collect()
}

pub(crate) fn pool_view(pool: &IpPool) -> IpPoolView {
    IpPoolView {
        id: pool.id().to_string(),
        name: pool.name().to_owned(),
        cidr: format!("{}/{}", pool.cidr().network(), pool.cidr().prefix()),
        gateway: pool.gateway().to_string(),
        netmask: pool.netmask().to_string(),
        dns_servers: pool.dns_servers().iter().map(ToString::to_string).collect(),
        nodes: pool.nodes().iter().map(ToString::to_string).collect(),
        node_groups: pool.node_groups().iter().map(ToString::to_string).collect(),
        reverse_dns: pool.reverse_dns_enabled(),
        address_count: pool.addresses().len(),
    }
}

fn pool_ip_view(ip: &PoolIp) -> PoolIpView {
    PoolIpView {
        id: ip.id().to_string(),
        address: ip.address().to_string(),
        state: match ip.state() {
            IpState::Free => "free",
            IpState::Assigned(_) => "assigned",
            IpState::Locked => "locked",
            IpState::Reserved => "reserved",
        }
        .to_owned(),
        server_id: match ip.state() {
            IpState::Assigned(server) => Some(server.to_string()),
            _ => None,
        },
        primary: ip.is_primary(),
        ptr: ip.ptr().map(ToOwned::to_owned),
    }
}

fn ip_log_view(entry: &IpLogEntry) -> IpLogView {
    IpLogView {
        id: entry.id().to_string(),
        server_id: entry.server_id().map(|id| id.to_string()),
        address: entry.address().to_string(),
        actor_id: entry.actor().map(|id| id.to_string()),
        action: entry.action().as_str().to_owned(),
        at: entry.at().to_string(),
    }
}

fn ipv6_view(subnet: &Ipv6Subnet) -> Ipv6SubnetView {
    Ipv6SubnetView {
        id: subnet.id().to_string(),
        name: subnet.name().to_owned(),
        cidr: format!("{}/{}", subnet.cidr().network(), subnet.cidr().prefix()),
        gateway: subnet.gateway().to_string(),
        netmask: subnet.netmask().to_string(),
        mode: subnet.mode().as_str().to_owned(),
        dns_servers: subnet
            .dns_servers()
            .iter()
            .map(ToString::to_string)
            .collect(),
        nodes: subnet.nodes().iter().map(ToString::to_string).collect(),
        node_groups: subnet
            .node_groups()
            .iter()
            .map(ToString::to_string)
            .collect(),
        allocated: subnet.allocated().len(),
        addresses: subnet.allocated().iter().map(ToString::to_string).collect(),
        router_prefixes: subnet
            .router_prefixes()
            .values()
            .map(|prefix| format!("{}/{}", prefix.network(), prefix.prefix()))
            .collect(),
    }
}

fn parse_ipv6_mode(text: Option<&str>, default: Ipv6Mode) -> Result<Ipv6Mode, DomainError> {
    match text.map(str::trim) {
        None | Some("") => Ok(default),
        Some(value) => Ipv6Mode::parse(value),
    }
}

fn vpc_view(vpc: &Vpc) -> VpcView {
    VpcView {
        id: vpc.id().to_string(),
        name: vpc.name().to_owned(),
        owner_id: vpc.owner().to_string(),
        server_group_id: vpc.server_group().to_string(),
        subnets: vpc.subnets().iter().map(subnet_view).collect(),
        nat_gateway_id: vpc.nat_gateway().map(|id| id.to_string()),
    }
}

fn subnet_view(subnet: &VpcSubnet) -> VpcSubnetView {
    VpcSubnetView {
        id: subnet.id().to_string(),
        cidr: format!("{}/{}", subnet.cidr().network(), subnet.cidr().prefix()),
        gateway: subnet.gateway().to_string(),
        dhcp: subnet.dhcp_enabled(),
        servers: subnet.servers().iter().map(ToString::to_string).collect(),
    }
}

fn nat_view(nat: &NatGateway) -> NatView {
    let (bytes_in, bytes_out) = nat.traffic();
    NatView {
        id: nat.id().to_string(),
        subnet_id: nat.subnet_id().to_string(),
        active: nat.is_active(),
        bytes_in,
        bytes_out,
    }
}

fn peering_view(peering: &Peering) -> PeeringView {
    PeeringView {
        id: peering.id().to_string(),
        requester: peering.requester().to_string(),
        target: peering.target().to_string(),
        state: match peering.state() {
            domain_networking::PeeringState::Pending => "pending",
            domain_networking::PeeringState::Active => "active",
            domain_networking::PeeringState::Rejected => "rejected",
            domain_networking::PeeringState::Inactive => "inactive",
        }
        .to_owned(),
        tunnels: peering.tunnels().iter().cloned().collect(),
    }
}

fn security_group_view(group: &SecurityGroup) -> SecurityGroupView {
    SecurityGroupView {
        id: group.id().to_string(),
        name: group.name().to_owned(),
        owner_id: group.owner().map(|id| id.to_string()),
        rules: group.rules().iter().map(rule_view).collect(),
        servers: group.servers().iter().map(ToString::to_string).collect(),
    }
}

fn rule_view(rule: &SecurityRule) -> SecurityRuleView {
    SecurityRuleView {
        direction: match rule.direction() {
            RuleDirection::Ingress => "ingress",
            RuleDirection::Egress => "egress",
        }
        .to_owned(),
        protocol: rule.protocol().to_owned(),
        cidr: rule.cidr().to_owned(),
        port_min: rule.port_min(),
        port_max: rule.port_max(),
        allow: rule.is_allow(),
    }
}

fn bandwidth_view(record: &BandwidthRecord) -> BandwidthView {
    BandwidthView {
        server_id: record.server_id.to_string(),
        month: record.month.clone(),
        used_bytes: record.used_bytes,
        limit_bytes: record.limit_bytes,
    }
}

/// Reference `IpAddr` so the import stays used.
const _: fn(IpAddr) = |_| {};

/// Build the networking router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/ip-pools", route_get(list_pools).post(create_pool))
        .route("/api/v1/ip-pools/{id}", route_put(update_pool))
        .route(
            "/api/v1/ip-pools/{id}/addresses",
            route_get(list_addresses).post(add_address),
        )
        .route(
            "/api/v1/ip-pools/{id}/addresses/{address_id}",
            axum::routing::delete(remove_address),
        )
        .route(
            "/api/v1/ip-pools/{id}/addresses/range",
            route_post(add_address_range),
        )
        .route("/api/v1/ip-pools/{id}/allocate", route_post(allocate))
        .route("/api/v1/ip-pools/{id}/ptr", route_post(set_ptr))
        .route("/api/v1/ip-logs", route_get(list_ip_logs))
        .route("/api/v1/servers/{id}/ip-log", route_get(server_ip_log))
        .route(
            "/api/v1/ipv6-subnets",
            route_get(list_ipv6).post(create_ipv6),
        )
        .route("/api/v1/ipv6-subnets/{id}", route_put(update_ipv6))
        .route(
            "/api/v1/ipv6-subnets/{id}/allocate",
            route_post(allocate_ipv6),
        )
        .route("/api/v1/vpcs", route_get(list_vpcs).post(create_vpc))
        .route("/api/v1/vpcs/{id}", axum::routing::delete(delete_vpc))
        .route("/api/v1/vpcs/{id}/subnets", route_post(add_subnet))
        .route("/api/v1/vpcs/{id}/servers", route_post(attach_vpc_server))
        .route("/api/v1/vpcs/{id}/nat", route_post(create_nat))
        .route("/api/v1/vpc-peerings", route_post(request_peering))
        .route(
            "/api/v1/vpc-peerings/{id}/accept",
            route_post(accept_peering),
        )
        .route(
            "/api/v1/security-groups",
            route_get(list_security_groups).post(create_security_group),
        )
        .route(
            "/api/v1/security-groups/{id}",
            axum::routing::delete(delete_security_group),
        )
        .route(
            "/api/v1/security-groups/{id}/rules",
            route_post(add_security_rule),
        )
        .route(
            "/api/v1/servers/{id}/bandwidth",
            route_get(list_bandwidth).post(record_bandwidth),
        )
        .route(
            "/api/v1/servers/{id}/bandwidth/unsuspend",
            route_post(unsuspend_bandwidth),
        )
        .route(
            "/api/v1/servers/{id}/bandwidth/limit",
            route_put(set_bandwidth_limit),
        )
        .route(
            "/api/v1/servers/{id}/bandwidth/caps",
            route_put(set_speed_caps),
        )
        .route(
            "/api/v1/servers/{id}/bandwidth/reset",
            route_post(reset_bandwidth),
        )
        .route(
            "/api/v1/servers/{id}/bandwidth/history",
            route_get(bandwidth_history),
        )
        .route(
            "/api/v1/ipv6-subnets/{id}/router-prefixes",
            route_post(allocate_router_prefix),
        )
        .merge(dns::router())
}

/// The `OpenAPI` paths this crate owns.
#[must_use]
#[expect(
    clippy::too_many_lines,
    reason = "the OpenAPI document enumerates every path and schema this crate owns"
)]
pub fn document() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(
        paths(
            list_pools,
            create_pool,
            update_pool,
            remove_address,
            add_address,
            add_address_range,
            list_addresses,
            allocate,
            set_ptr,
            list_ip_logs,
            server_ip_log,
            list_ipv6,
            create_ipv6,
            update_ipv6,
            allocate_ipv6,
            allocate_router_prefix,
            list_vpcs,
            create_vpc,
            add_subnet,
            delete_vpc,
            attach_vpc_server,
            create_nat,
            request_peering,
            accept_peering,
            list_security_groups,
            create_security_group,
            add_security_rule,
            delete_security_group,
            record_bandwidth,
            list_bandwidth,
            unsuspend_bandwidth,
            set_bandwidth_limit,
            set_speed_caps,
            reset_bandwidth,
            bandwidth_history,
            dns::list_dns_servers,
            dns::create_dns_server,
            dns::delete_dns_server,
            dns::test_dns_server,
            dns::list_dns_zones,
            dns::create_dns_zone,
            dns::delete_dns_zone,
            dns::add_dns_record,
            dns::remove_dns_record,
            dns::enable_reverse_dns,
            dns::set_dns_ptr,
            dns::list_dns_plans,
            dns::create_dns_plan,
            dns::list_domain_forwardings,
            dns::create_domain_forwarding,
            dns::delete_domain_forwarding
        ),
        components(schemas(
            IpPoolView,
            PoolIpView,
            CreateIpPool,
            AddAddress,
            AddAddressRange,
            AllocateRequest,
            SetPtr,
            Ipv6SubnetView,
            CreateIpv6,
            UpdateIpPool,
            UpdateIpv6,
            GrantRouterPrefix,
            Ipv6PrefixView,
            VpcView,
            VpcSubnetView,
            CreateVpc,
            AddSubnet,
            AttachVpcServer,
            CreateNat,
            NatView,
            RequestPeering,
            PeeringView,
            SecurityGroupView,
            SecurityRuleView,
            CreateSecurityGroup,
            AddSecurityRule,
            IpLogView,
            RecordBandwidth,
            BandwidthView,
            SetBandwidthLimit,
            ServerBandwidthView,
            SetSpeedCaps,
            SpeedCapsView,
            ResetBandwidth,
            BandwidthSampleView,
            dns::DnsServerView,
            dns::CreateDnsServer,
            dns::ConnectivityView,
            dns::DnsRecordView,
            dns::DnsZoneView,
            dns::CreateZone,
            dns::CreateRecord,
            dns::DnsPlanView,
            dns::CreateDnsPlan,
            dns::ForwardingView,
            dns::CreateForwarding,
            dns::SetPoolPtr,
            dns::EnableReverseDns
        ))
    )]
    struct Document;
    use utoipa::OpenApi as _;
    Document::openapi()
}
