//! `/dns-servers`, `/dns-zones`, `/dns-plans`, `/domain-forwardings`: DNS
//! servers, zones and records, reverse zones, plans, and domain forwarding.

use std::net::Ipv4Addr;

use app_dns::NewDnsServer;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get as route_get, post as route_post};
use axum::{Json, Router};
use domain_networking::{
    DnsRecord, DnsServer, DnsZone, DomainForwarding, ForwardProtocol, RecordType,
};
use domain_platform::AclResource;
use domain_platform::DnsPlan;
use http_core::{ApiError, AppState, AuthenticatedActor, Page, PageQuery, require_admin_for};
use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// One `PowerDNS` server as the API renders it. The password is never included.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DnsServerView {
    /// The server id.
    pub id: String,
    /// The display name.
    pub name: String,
    /// The address.
    pub address: String,
    /// The database port.
    pub port: u16,
    /// The database name.
    pub database: String,
    /// The database username.
    pub username: String,
    /// Whether a password is stored.
    pub has_credentials: bool,
    /// `primary` or `secondary`.
    pub role: String,
}

/// What an administrator posts to register a `PowerDNS` server.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateDnsServer {
    /// The display name.
    pub name: String,
    /// The address.
    pub address: String,
    /// The database port.
    pub port: u16,
    /// The database name.
    pub database: String,
    /// The database username.
    pub username: String,
    /// The database password.
    pub password: String,
}

/// The result of a connectivity test.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ConnectivityView {
    /// Whether the server answered.
    pub reachable: bool,
    /// Whether the credentials authenticated.
    pub authenticated: bool,
    /// A short detail.
    pub detail: String,
}

/// One record as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DnsRecordView {
    /// The record id.
    pub id: String,
    /// The record name.
    pub name: String,
    /// The record type.
    #[serde(rename = "type")]
    pub kind: String,
    /// The record value.
    pub value: String,
    /// The TTL.
    pub ttl: u32,
}

/// One zone as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DnsZoneView {
    /// The zone id.
    pub id: String,
    /// The server id.
    pub server_id: String,
    /// The domain.
    pub domain: String,
    /// The owner, when user-owned.
    pub owner_id: Option<String>,
    /// The default TTL.
    pub ttl: u32,
    /// Whether this is a reverse zone.
    pub reverse: bool,
    /// The records.
    pub records: Vec<DnsRecordView>,
}

/// What a caller posts to create a zone.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateZone {
    /// The domain name.
    pub domain: String,
    /// The DNS plan, when the caller is on one.
    pub plan_id: Option<String>,
}

/// What a caller posts to add a record.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateRecord {
    /// The record name, `@` for the apex.
    pub name: String,
    /// The record type.
    #[serde(rename = "type")]
    pub kind: String,
    /// The record value.
    pub value: String,
    /// The TTL, when not the zone default.
    pub ttl: Option<u32>,
    /// The DNS plan, when the caller is on one.
    pub plan_id: Option<String>,
}

/// One DNS plan as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DnsPlanView {
    /// The plan id.
    pub id: String,
    /// The plan name.
    pub name: String,
    /// Maximum zones.
    pub max_zones: u32,
    /// Maximum records per domain.
    pub max_records_per_domain: u32,
    /// The default TTL.
    pub default_ttl: u32,
    /// The server id.
    pub server_id: Option<String>,
}

/// What an administrator posts to create a DNS plan.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateDnsPlan {
    /// The plan name.
    pub name: String,
    /// Maximum zones.
    pub max_zones: u32,
    /// Maximum records per domain.
    pub max_records_per_domain: u32,
    /// The default TTL.
    pub default_ttl: u32,
}

/// One forwarding entry as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ForwardingView {
    /// The entry id.
    pub id: String,
    /// The node id.
    pub node_id: String,
    /// The server id.
    pub server_id: String,
    /// The forwarded domain.
    pub domain: String,
    /// `http` or `https`.
    pub protocol: String,
    /// The target port.
    pub port: u16,
    /// The target address.
    pub target: String,
    /// The target URL.
    pub target_url: String,
    /// When the entry was created.
    pub created_at: String,
}

/// What a caller posts to add a forwarding entry.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateForwarding {
    /// The server to forward to.
    pub server_id: String,
    /// The forwarded domain.
    pub domain: String,
    /// `http` or `https`.
    pub protocol: String,
    /// The target port.
    pub port: u16,
    /// The target address.
    pub target: String,
}

/// What a caller posts to set a PTR name.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SetPoolPtr {
    /// The pool id.
    pub pool_id: String,
    /// The address.
    pub address: String,
    /// The PTR name.
    pub ptr: String,
}

/// What an administrator posts to enable reverse DNS for a pool.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct EnableReverseDns {
    /// The pool id.
    pub pool_id: String,
    /// The TTL.
    #[serde(default = "default_ttl")]
    pub ttl: u32,
}

fn default_ttl() -> u32 {
    300
}

fn server_view(server: &DnsServer) -> DnsServerView {
    DnsServerView {
        id: server.id().to_string(),
        name: server.name().to_owned(),
        address: server.address().to_string(),
        port: server.port(),
        database: server.database().to_owned(),
        username: server.username().to_owned(),
        has_credentials: server.has_credentials(),
        role: server.role().as_str().to_owned(),
    }
}

fn record_view(record: &DnsRecord) -> DnsRecordView {
    DnsRecordView {
        id: record.id().to_string(),
        name: record.name().to_owned(),
        kind: record.kind().as_str().to_owned(),
        value: record.value().to_owned(),
        ttl: record.ttl(),
    }
}

fn zone_view(zone: &DnsZone) -> DnsZoneView {
    DnsZoneView {
        id: zone.id().to_string(),
        server_id: zone.server_id().to_string(),
        domain: zone.domain().to_owned(),
        owner_id: zone.owner().map(|id| id.to_string()),
        ttl: zone.ttl(),
        reverse: zone.is_reverse(),
        records: zone.records().iter().map(record_view).collect(),
    }
}

fn plan_view(plan: &DnsPlan) -> DnsPlanView {
    DnsPlanView {
        id: plan.id().to_string(),
        name: plan.name().to_owned(),
        max_zones: plan.max_zones(),
        max_records_per_domain: plan.max_records_per_domain(),
        default_ttl: plan.default_ttl(),
        server_id: plan.server_id().map(|id| id.to_string()),
    }
}

fn forwarding_view(entry: &DomainForwarding) -> ForwardingView {
    ForwardingView {
        id: entry.id().to_string(),
        node_id: entry.node_id().to_string(),
        server_id: entry.server_id().to_string(),
        domain: entry.domain().to_owned(),
        protocol: entry.protocol().as_str().to_owned(),
        port: entry.port(),
        target: entry.target().to_string(),
        target_url: entry.target_url(),
        created_at: entry.created_at().to_string(),
    }
}

/// `GET /dns-servers`: every registered `PowerDNS` server.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    get,
    path = "/api/v1/dns-servers",
    operation_id = "listDnsServers",
    responses((status = 200, body = http_core::PageOf<DnsServerView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_dns_servers(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    query: Query<PageQuery>,
) -> Result<Json<Page<DnsServerView>>, ApiError> {
    require_admin_for(&state, &actor, AclResource::Dns).await?;
    let servers = state.dns.list_servers().await.map_err(ApiError::from)?;
    Ok(Json(
        query.0.paginate(servers.iter().map(server_view).collect()),
    ))
}

/// `POST /dns-servers`: register a `PowerDNS` server.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for invalid fields.
#[utoipa::path(
    post,
    path = "/api/v1/dns-servers",
    operation_id = "createDnsServer",
    request_body = CreateDnsServer,
    responses((status = 201, body = DnsServerView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn create_dns_server(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Json(request): Json<CreateDnsServer>,
) -> Result<(StatusCode, Json<DnsServerView>), ApiError> {
    require_admin_for(&state, &actor, AclResource::Dns).await?;
    let server = state
        .dns
        .register_server(NewDnsServer {
            name: request.name,
            address: request.address,
            port: request.port,
            database: request.database,
            username: request.username,
            password: request.password,
        })
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(server_view(&server))))
}

/// `DELETE /dns-servers/{id}`: remove a `PowerDNS` server.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `404` for an unknown server.
#[utoipa::path(
    delete,
    path = "/api/v1/dns-servers/{id}",
    operation_id = "deleteDnsServer",
    params(("id" = String, description = "The server id")),
    responses((status = 204, description = "deleted"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn delete_dns_server(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    require_admin_for(&state, &actor, AclResource::Dns).await?;
    let id = id.parse().map_err(ApiError::from)?;
    state.dns.delete_server(id).await.map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /dns-servers/{id}/test`: test connectivity and authentication.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `404` for an unknown server.
#[utoipa::path(
    post,
    path = "/api/v1/dns-servers/{id}/test",
    operation_id = "testDnsServer",
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = ConnectivityView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn test_dns_server(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ConnectivityView>, ApiError> {
    require_admin_for(&state, &actor, AclResource::Dns).await?;
    let id = id.parse().map_err(ApiError::from)?;
    let result = state.dns.test_server(id).await.map_err(ApiError::from)?;
    Ok(Json(ConnectivityView {
        reachable: result.reachable,
        authenticated: result.authenticated,
        detail: result.detail,
    }))
}

/// `GET /dns-zones`: zones visible to the caller.
///
/// # Errors
///
/// Propagates storage failures.
#[utoipa::path(
    get,
    path = "/api/v1/dns-zones",
    operation_id = "listDnsZones",
    responses((status = 200, body = http_core::PageOf<DnsZoneView>), (status = 401, description = "no session"))
)]
pub async fn list_dns_zones(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    query: Query<PageQuery>,
) -> Result<Json<Page<DnsZoneView>>, ApiError> {
    let zones = state
        .dns
        .list_zones(actor.user_id(), actor.is_admin())
        .await
        .map_err(ApiError::from)?;
    Ok(Json(
        query.0.paginate(zones.iter().map(zone_view).collect()),
    ))
}

/// `POST /dns-zones`: create a zone.
///
/// # Errors
///
/// Returns `409` when no DNS server is registered or the zone exists, and
/// `422` for invalid fields.
#[utoipa::path(
    post,
    path = "/api/v1/dns-zones",
    operation_id = "createDnsZone",
    request_body = CreateZone,
    responses((status = 201, body = DnsZoneView), (status = 401, description = "no session"), (status = 409, description = "conflict"), (status = 422, description = "validation"))
)]
pub async fn create_dns_zone(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Json(request): Json<CreateZone>,
) -> Result<(StatusCode, Json<DnsZoneView>), ApiError> {
    let plan_id = request
        .plan_id
        .as_deref()
        .map(str::parse)
        .transpose()
        .map_err(ApiError::from)?;
    let zone = state
        .dns
        .create_zone(request.domain, Some(actor.user_id()), plan_id)
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(zone_view(&zone))))
}

/// `DELETE /dns-zones/{id}`: delete a zone.
///
/// # Errors
///
/// Returns `404` for an unknown zone.
#[utoipa::path(
    delete,
    path = "/api/v1/dns-zones/{id}",
    operation_id = "deleteDnsZone",
    params(("id" = String, description = "The zone id")),
    responses((status = 204, description = "deleted"), (status = 401, description = "no session"), (status = 404, description = "not found"))
)]
pub async fn delete_dns_zone(
    AuthenticatedActor { .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let id = id.parse().map_err(ApiError::from)?;
    state.dns.delete_zone(id).await.map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /dns-zones/{id}/records`: add a record to a zone.
///
/// # Errors
///
/// Returns `404` for an unknown zone, `409` for a duplicate or a plan cap, and
/// `422` for an invalid record.
#[utoipa::path(
    post,
    path = "/api/v1/dns-zones/{id}/records",
    operation_id = "addDnsRecord",
    request_body = CreateRecord,
    params(("id" = String, description = "The zone id")),
    responses((status = 201, body = DnsZoneView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"), (status = 422, description = "validation"))
)]
pub async fn add_dns_record(
    AuthenticatedActor { .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<CreateRecord>,
) -> Result<(StatusCode, Json<DnsZoneView>), ApiError> {
    let zone_id = id.parse().map_err(ApiError::from)?;
    let kind: RecordType = request.kind.parse().map_err(ApiError::from)?;
    let plan_id = request
        .plan_id
        .as_deref()
        .map(str::parse)
        .transpose()
        .map_err(ApiError::from)?;
    let zone = state
        .dns
        .add_record(
            zone_id,
            request.name,
            kind,
            request.value,
            request.ttl,
            plan_id,
        )
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(zone_view(&zone))))
}

/// `DELETE /dns-zones/{id}/records/{record_id}`: remove a record.
///
/// # Errors
///
/// Returns `404` for an unknown zone or record.
#[utoipa::path(
    delete,
    path = "/api/v1/dns-zones/{id}/records/{record_id}",
    operation_id = "removeDnsRecord",
    params(("id" = String, description = "The zone id"), ("record_id" = String, description = "The record id")),
    responses((status = 200, body = DnsZoneView), (status = 401, description = "no session"), (status = 404, description = "not found"))
)]
pub async fn remove_dns_record(
    AuthenticatedActor { .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Path((id, record_id)): Path<(String, String)>,
) -> Result<Json<DnsZoneView>, ApiError> {
    let zone_id = id.parse().map_err(ApiError::from)?;
    let record_id = record_id.parse().map_err(ApiError::from)?;
    let zone = state
        .dns
        .remove_record(zone_id, record_id)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(zone_view(&zone)))
}

/// `POST /dns/reverse`: enable reverse DNS for an IP pool.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an unknown pool, and `409`
/// when no DNS server is registered.
#[utoipa::path(
    post,
    path = "/api/v1/dns/reverse",
    operation_id = "enableReverseDns",
    request_body = EnableReverseDns,
    responses((status = 200, body = DnsZoneView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn enable_reverse_dns(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Json(request): Json<EnableReverseDns>,
) -> Result<Json<DnsZoneView>, ApiError> {
    require_admin_for(&state, &actor, AclResource::Dns).await?;
    let pool_id = request.pool_id.parse().map_err(ApiError::from)?;
    let zone = state
        .dns
        .enable_reverse_dns(pool_id, request.ttl)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(zone_view(&zone)))
}

/// `POST /dns/ptr`: set the PTR name for a pool address.
///
/// # Errors
///
/// Returns `404` for an unknown pool or address and `422` for a blank name.
#[utoipa::path(
    post,
    path = "/api/v1/dns/ptr",
    operation_id = "setDnsPtr",
    request_body = SetPoolPtr,
    responses((status = 200, body = crate::IpPoolView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 422, description = "validation"))
)]
pub async fn set_dns_ptr(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Json(request): Json<SetPoolPtr>,
) -> Result<Json<crate::IpPoolView>, ApiError> {
    let pool_id = request.pool_id.parse().map_err(ApiError::from)?;
    let address: Ipv4Addr = request
        .address
        .parse()
        .map_err(|_| ApiError::from(DomainError::validation("address", "not an ipv4 address")))?;
    let pool = state
        .dns
        .set_ptr(pool_id, address, request.ptr)
        .await
        .map_err(ApiError::from)?;
    let _ = actor;
    Ok(Json(crate::pool_view(&pool)))
}

/// `GET /dns-plans`: every DNS plan.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    get,
    path = "/api/v1/dns-plans",
    operation_id = "listDnsPlans",
    responses((status = 200, body = http_core::PageOf<DnsPlanView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_dns_plans(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    query: Query<PageQuery>,
) -> Result<Json<Page<DnsPlanView>>, ApiError> {
    require_admin_for(&state, &actor, AclResource::Dns).await?;
    let plans = state.dns.list_plans().await.map_err(ApiError::from)?;
    Ok(Json(
        query.0.paginate(plans.iter().map(plan_view).collect()),
    ))
}

/// `POST /dns-plans`: create a DNS plan.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `409` when no DNS server is
/// registered or the name is taken, and `422` for invalid fields.
#[utoipa::path(
    post,
    path = "/api/v1/dns-plans",
    operation_id = "createDnsPlan",
    request_body = CreateDnsPlan,
    responses((status = 201, body = DnsPlanView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 409, description = "conflict"), (status = 422, description = "validation"))
)]
pub async fn create_dns_plan(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Json(request): Json<CreateDnsPlan>,
) -> Result<(StatusCode, Json<DnsPlanView>), ApiError> {
    require_admin_for(&state, &actor, AclResource::Dns).await?;
    let plan = state
        .dns
        .create_plan(
            request.name,
            request.max_zones,
            request.max_records_per_domain,
            request.default_ttl,
        )
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(plan_view(&plan))))
}

/// `GET /domain-forwardings`: forwarding entries visible to the caller.
///
/// # Errors
///
/// Propagates storage failures.
#[utoipa::path(
    get,
    path = "/api/v1/domain-forwardings",
    operation_id = "listDomainForwardings",
    responses((status = 200, body = http_core::PageOf<ForwardingView>), (status = 401, description = "no session"))
)]
pub async fn list_domain_forwardings(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    query: Query<PageQuery>,
) -> Result<Json<Page<ForwardingView>>, ApiError> {
    let entries = state
        .dns
        .list_forwardings(actor.user_id(), actor.is_admin())
        .await
        .map_err(ApiError::from)?;
    Ok(Json(
        query
            .0
            .paginate(entries.iter().map(forwarding_view).collect()),
    ))
}

/// `POST /domain-forwardings`: add a forwarding entry.
///
/// # Errors
///
/// Returns `404` for an invisible server, `409` for a duplicate domain and
/// port on the node, and `422` for invalid fields.
#[utoipa::path(
    post,
    path = "/api/v1/domain-forwardings",
    operation_id = "createDomainForwarding",
    request_body = CreateForwarding,
    responses((status = 201, body = ForwardingView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"), (status = 422, description = "validation"))
)]
pub async fn create_domain_forwarding(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Json(request): Json<CreateForwarding>,
) -> Result<(StatusCode, Json<ForwardingView>), ApiError> {
    let server_id = request
        .server_id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed server id"))?;
    let protocol: ForwardProtocol = request.protocol.parse().map_err(ApiError::from)?;
    let target: Ipv4Addr = request
        .target
        .parse()
        .map_err(|_| ApiError::from(DomainError::validation("target", "not an ipv4 address")))?;
    let entry = state
        .dns
        .add_forwarding(
            actor.user_id(),
            actor.is_admin(),
            app_dns::NewForwarding {
                server_id,
                domain: request.domain,
                protocol,
                port: request.port,
                target,
            },
            jiff::Timestamp::now(),
        )
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(forwarding_view(&entry))))
}

/// `DELETE /domain-forwardings/{id}`: remove a forwarding entry.
///
/// # Errors
///
/// Returns `404` for an unknown entry or one the actor may not see.
#[utoipa::path(
    delete,
    path = "/api/v1/domain-forwardings/{id}",
    operation_id = "deleteDomainForwarding",
    params(("id" = String, description = "The entry id")),
    responses((status = 204, description = "deleted"), (status = 401, description = "no session"), (status = 404, description = "not found"))
)]
pub async fn delete_domain_forwarding(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let id = id.parse().map_err(ApiError::from)?;
    state
        .dns
        .remove_forwarding(actor.user_id(), actor.is_admin(), id)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Merge the DNS routes into the networking router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/dns-servers",
            route_get(list_dns_servers).post(create_dns_server),
        )
        .route(
            "/api/v1/dns-servers/{id}",
            axum::routing::delete(delete_dns_server),
        )
        .route("/api/v1/dns-servers/{id}/test", route_post(test_dns_server))
        .route(
            "/api/v1/dns-zones",
            route_get(list_dns_zones).post(create_dns_zone),
        )
        .route(
            "/api/v1/dns-zones/{id}",
            axum::routing::delete(delete_dns_zone),
        )
        .route("/api/v1/dns-zones/{id}/records", route_post(add_dns_record))
        .route(
            "/api/v1/dns-zones/{id}/records/{record_id}",
            axum::routing::delete(remove_dns_record),
        )
        .route("/api/v1/dns/reverse", route_post(enable_reverse_dns))
        .route("/api/v1/dns/ptr", route_post(set_dns_ptr))
        .route(
            "/api/v1/dns-plans",
            route_get(list_dns_plans).post(create_dns_plan),
        )
        .route(
            "/api/v1/domain-forwardings",
            route_get(list_domain_forwardings).post(create_domain_forwarding),
        )
        .route(
            "/api/v1/domain-forwardings/{id}",
            axum::routing::delete(delete_domain_forwarding),
        )
}
