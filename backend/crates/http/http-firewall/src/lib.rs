//! `/firewall`: plans, application to servers, server rules, and node firewall
//! status.

use app_firewall::{DynamicPortMapping, NewFirewallPlan, PublicPort, ServerFirewallState};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get as route_get, post as route_post, put as route_put};
use axum::{Json, Router};
use domain_access::Permission;
use domain_firewall::{
    BulkApplyReport, FirewallPlan, FirewallPlanId, FirewallRule, NodeFirewall, PlanScope,
    PortRange, Protocol, RuleAction,
};
use http_core::{Actor, ApiError, AppState, CurrentUser, Page, SearchPageQuery};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// One firewall rule on the wire.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RuleView {
    /// `allow` or `deny`.
    pub action: String,
    /// `tcp`, `udp`, `icmp`, or `any`.
    pub protocol: String,
    /// The source address or CIDR.
    pub source: String,
    /// The destination address or CIDR.
    pub destination: String,
    /// The port range: `any`, a single port, or `from-to`.
    pub ports: String,
}

/// One firewall plan as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct FirewallPlanView {
    /// The plan id.
    pub id: String,
    /// The plan name.
    pub name: String,
    /// `admin` or `end_user`.
    pub scope: String,
    /// The owner, when user-owned.
    pub owner_id: Option<String>,
    /// The ordered rules.
    pub rules: Vec<RuleView>,
}

/// What an administrator or user posts to create a firewall plan.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateFirewallPlan {
    /// The plan name.
    pub name: String,
    /// `admin` or `end_user`.
    pub scope: String,
    /// The ordered rules.
    pub rules: Vec<RuleView>,
}

/// What a caller posts to replace a plan's rules.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SetRules {
    /// The ordered rules.
    pub rules: Vec<RuleView>,
}

/// What an administrator posts to apply a plan to a server.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ApplyPlan {
    /// The server id.
    pub server_id: String,
}

/// What an administrator posts to bulk-apply a plan.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct BulkApply {
    /// The server ids.
    pub servers: Vec<String>,
}

/// The outcome of a bulk firewall application.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct BulkApplyView {
    /// Servers that received the rules.
    pub applied: Vec<String>,
    /// Servers that refused, with reasons.
    pub failures: Vec<BulkFailureView>,
}

/// One failure in a bulk application.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct BulkFailureView {
    /// The server id.
    pub server_id: String,
    /// Why it failed.
    pub reason: String,
}

/// One public port the node firewall forwards.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PublicPortView {
    /// `tcp` or `udp`.
    pub protocol: String,
    /// The public port.
    pub port: u16,
}

/// One active dynamic port mapping.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct MappingView {
    /// `tcp` or `udp`.
    pub protocol: String,
    /// Port exposed on the public address.
    pub public_port: u16,
    /// Port on the instance's private address.
    pub private_port: u16,
    /// Human-readable description.
    pub description: String,
    /// Expiry in milliseconds since the Unix epoch.
    pub expires_at_unix_ms: u64,
}

/// One server's firewall as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ServerFirewallView {
    /// The server id.
    pub server_id: String,
    /// The node id.
    pub node_id: String,
    /// The applied plan, when any.
    pub plan_id: Option<String>,
    /// The effective rules, from the node's report when available.
    pub rules: Vec<RuleView>,
    /// Whether the node reports filtering enabled; absent when not reported.
    pub enabled: Option<bool>,
    /// The forwarded public ports the node reports.
    pub forwarded_ports: Vec<PublicPortView>,
    /// The active dynamic mappings the node reports.
    pub mappings: Vec<MappingView>,
    /// The node's last refusal of a rule set, when it rejected one.
    pub refusal: Option<String>,
}

/// One node's firewall as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NodeFirewallView {
    /// The node id.
    pub node_id: String,
    /// `csf`, `native`, or `unsupported`.
    pub kind: String,
    /// Whether it is supported and enabled.
    pub supported: bool,
    /// Whether it is enabled.
    pub enabled: bool,
    /// The node's rules.
    pub rules: Vec<RuleView>,
}

/// What an administrator posts to enable or disable a node firewall.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SetNodeEnabled {
    /// Whether the firewall is enabled.
    pub enabled: bool,
}

/// `GET /firewall/plans`: every firewall plan.
///
/// # Errors
///
/// Propagates storage failures.
#[utoipa::path(
    get,
    path = "/api/v1/firewall/plans",
    operation_id = "listFirewallPlans",
    params(SearchPageQuery),
    responses((status = 200, body = http_core::PageOf<FirewallPlanView>), (status = 401, description = "no session"))
)]
pub async fn list_plans(
    _user: CurrentUser,
    State(state): State<AppState>,
    query: Query<SearchPageQuery>,
) -> Result<Json<Page<FirewallPlanView>>, ApiError> {
    let plans = state.firewall.list_plans().await.map_err(ApiError::from)?;
    Ok(Json(query.0.filter_and_paginate(
        plans.iter().map(plan_view).collect(),
        |view| view.name.clone(),
    )))
}

/// `POST /firewall/plans`: create a firewall plan.
///
/// # Errors
///
/// Returns `409` for a duplicate name and `422` for invalid fields.
#[utoipa::path(
    post,
    path = "/api/v1/firewall/plans",
    operation_id = "createFirewallPlan",
    request_body = CreateFirewallPlan,
    responses((status = 201, body = FirewallPlanView), (status = 401, description = "no session"), (status = 409, description = "conflict"), (status = 422, description = "validation"))
)]
pub async fn create_plan(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<CreateFirewallPlan>,
) -> Result<(StatusCode, Json<FirewallPlanView>), ApiError> {
    let scope = parse_scope(&request.scope)?;
    if scope == PlanScope::Admin {
        actor.require(Permission::FirewallCreate)?;
    }
    let owner = if scope == PlanScope::Admin {
        None
    } else {
        Some(actor.user_id)
    };
    let rules = request
        .rules
        .iter()
        .map(parse_rule)
        .collect::<Result<Vec<_>, _>>()?;
    let plan = state
        .firewall
        .create_plan(NewFirewallPlan {
            name: request.name,
            scope,
            owner,
            rules,
        })
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(plan_view(&plan))))
}

/// `PUT /firewall/plans/{id}/rules`: replace a plan's rules.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an unknown plan, and `422`
/// for an empty or invalid rule list.
#[utoipa::path(
    put,
    path = "/api/v1/firewall/plans/{id}/rules",
    operation_id = "setFirewallPlanRules",
    request_body = SetRules,
    params(("id" = String, description = "The plan id")),
    responses((status = 200, body = FirewallPlanView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation"))
)]
pub async fn set_rules(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<SetRules>,
) -> Result<Json<FirewallPlanView>, ApiError> {
    actor.require(Permission::FirewallUpdate)?;
    let id: FirewallPlanId = id.parse().map_err(ApiError::from)?;
    let rules = request
        .rules
        .iter()
        .map(parse_rule)
        .collect::<Result<Vec<_>, _>>()?;
    let plan = state
        .firewall
        .set_rules(id, rules)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(plan_view(&plan)))
}

/// `DELETE /firewall/plans/{id}`: delete an unused plan.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an unknown plan, and `409`
/// when assigned to a server.
#[utoipa::path(
    delete,
    path = "/api/v1/firewall/plans/{id}",
    operation_id = "deleteFirewallPlan",
    params(("id" = String, description = "The plan id")),
    responses((status = 204, description = "deleted"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn delete_plan(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::FirewallDelete)?;
    let id: FirewallPlanId = id.parse().map_err(ApiError::from)?;
    state
        .firewall
        .delete_plan(id)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /firewall/plans/{id}/apply`: apply a plan to a server.
///
/// # Errors
///
/// Returns `403` when a user applies an administrator plan, `404` for an
/// unknown plan or server, and propagates node failures.
#[utoipa::path(
    post,
    path = "/api/v1/firewall/plans/{id}/apply",
    operation_id = "applyFirewallPlan",
    request_body = ApplyPlan,
    params(("id" = String, description = "The plan id")),
    responses((status = 200, body = ServerFirewallView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn apply_plan(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<ApplyPlan>,
) -> Result<Json<ServerFirewallView>, ApiError> {
    let id: FirewallPlanId = id.parse().map_err(ApiError::from)?;
    let server: ServerId = request
        .server_id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed server id"))?;
    let _ = state
        .firewall
        .apply_plan(id, server, actor.user_id, actor.is_admin())
        .await
        .map_err(ApiError::from)?;
    let view_state = state
        .firewall
        .server_firewall_state(server)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(server_firewall_view(&view_state)))
}

/// `POST /firewall/plans/{id}/bulk-apply`: apply a plan to several servers.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `404` for an unknown plan.
#[utoipa::path(
    post,
    path = "/api/v1/firewall/plans/{id}/bulk-apply",
    operation_id = "bulkApplyFirewallPlan",
    request_body = BulkApply,
    params(("id" = String, description = "The plan id")),
    responses((status = 200, body = BulkApplyView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn bulk_apply(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<BulkApply>,
) -> Result<Json<BulkApplyView>, ApiError> {
    actor.require(Permission::FirewallUpdate)?;
    let id: FirewallPlanId = id.parse().map_err(ApiError::from)?;
    let servers = request
        .servers
        .iter()
        .map(|text| {
            text.parse::<ServerId>()
                .map_err(|_| ApiError::bad_request("malformed server id"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let report = state
        .firewall
        .bulk_apply(id, &servers, actor.user_id, actor.is_admin())
        .await
        .map_err(ApiError::from)?;
    Ok(Json(bulk_view(&report)))
}

/// `GET /servers/{id}/firewall`: the server's firewall state.
///
/// # Errors
///
/// Returns `404` for an invisible server.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}/firewall",
    operation_id = "getServerFirewall",
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = ServerFirewallView), (status = 401, description = "no session"), (status = 404, description = "not found"))
)]
pub async fn server_firewall(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ServerFirewallView>, ApiError> {
    let server = parse_server(&id)?;
    let _ = user.server_access(&state, server).await?;
    let view_state = state
        .firewall
        .server_firewall_state(server)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(server_firewall_view(&view_state)))
}

/// `PUT /servers/{id}/firewall/rules`: replace a server's rules directly.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an unknown server, and
/// propagates node failures.
#[utoipa::path(
    put,
    path = "/api/v1/servers/{id}/firewall/rules",
    operation_id = "setServerFirewallRules",
    request_body = SetRules,
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = ServerFirewallView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn set_server_rules(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<SetRules>,
) -> Result<Json<ServerFirewallView>, ApiError> {
    actor.require(Permission::FirewallUpdate)?;
    let server = parse_server(&id)?;
    let rules = request
        .rules
        .iter()
        .map(parse_rule)
        .collect::<Result<Vec<_>, _>>()?;
    let _ = state
        .firewall
        .set_server_rules(server, rules)
        .await
        .map_err(ApiError::from)?;
    let view_state = state
        .firewall
        .server_firewall_state(server)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(server_firewall_view(&view_state)))
}

/// `DELETE /servers/{id}/firewall`: remove the plan and clear the node's rules.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `404` for an unknown server.
#[utoipa::path(
    delete,
    path = "/api/v1/servers/{id}/firewall",
    operation_id = "removeServerFirewall",
    params(("id" = String, description = "The server id")),
    responses((status = 204, description = "cleared"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn remove_server_firewall(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::FirewallDelete)?;
    state
        .firewall
        .remove_from_server(parse_server(&id)?)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /nodes/{id}/firewall`: the node's firewall state.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    get,
    path = "/api/v1/nodes/{id}/firewall",
    operation_id = "getNodeFirewall",
    params(("id" = String, description = "The node id")),
    responses((status = 200, body = NodeFirewallView), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn node_firewall(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<NodeFirewallView>, ApiError> {
    actor.require(Permission::FirewallView)?;
    let node = parse_node(&id)?;
    let firewall = state
        .firewall
        .node_firewall(node)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(node_firewall_view(&firewall)))
}

/// `PUT /nodes/{id}/firewall`: enable or disable the node firewall.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `503` when the node has no
/// supported firewall.
#[utoipa::path(
    put,
    path = "/api/v1/nodes/{id}/firewall",
    operation_id = "setNodeFirewallEnabled",
    request_body = SetNodeEnabled,
    params(("id" = String, description = "The node id")),
    responses((status = 200, body = NodeFirewallView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 503, description = "unavailable"))
)]
pub async fn set_node_enabled(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<SetNodeEnabled>,
) -> Result<Json<NodeFirewallView>, ApiError> {
    actor.require(Permission::FirewallUpdate)?;
    let node = parse_node(&id)?;
    let firewall = state
        .firewall
        .set_node_enabled(node, request.enabled)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(node_firewall_view(&firewall)))
}

fn parse_node(id: &str) -> Result<NodeId, ApiError> {
    id.parse()
        .map_err(|_| ApiError::bad_request("malformed node id"))
}

fn parse_server(id: &str) -> Result<ServerId, ApiError> {
    id.parse()
        .map_err(|_| ApiError::bad_request("malformed server id"))
}

fn parse_scope(text: &str) -> Result<PlanScope, ApiError> {
    match text {
        "admin" => Ok(PlanScope::Admin),
        "end_user" => Ok(PlanScope::EndUser),
        other => Err(DomainError::validation("scope", format!("unknown scope `{other}`")).into()),
    }
}

fn parse_rule(rule: &RuleView) -> Result<FirewallRule, ApiError> {
    let action = match rule.action.as_str() {
        "allow" => RuleAction::Allow,
        "deny" => RuleAction::Deny,
        other => {
            return Err(
                DomainError::validation("action", format!("unknown action `{other}`")).into(),
            );
        }
    };
    let protocol = match rule.protocol.as_str() {
        "tcp" => Protocol::Tcp,
        "udp" => Protocol::Udp,
        "icmp" => Protocol::Icmp,
        "any" => Protocol::Any,
        other => {
            return Err(
                DomainError::validation("protocol", format!("unknown protocol `{other}`")).into(),
            );
        }
    };
    let ports = match rule.ports.as_str() {
        "any" | "" => PortRange::Any,
        text if text.contains('-') => {
            let (from, to) = text
                .split_once('-')
                .ok_or_else(|| DomainError::validation("ports", "a range is `from-to`"))?;
            let from: u16 = from
                .parse()
                .map_err(|_| DomainError::validation("ports", "not a port"))?;
            let to: u16 = to
                .parse()
                .map_err(|_| DomainError::validation("ports", "not a port"))?;
            PortRange::between(from, to).map_err(ApiError::from)?
        }
        text => {
            let port: u16 = text
                .parse()
                .map_err(|_| DomainError::validation("ports", "not a port"))?;
            PortRange::single(port).map_err(ApiError::from)?
        }
    };
    FirewallRule::new(
        action,
        protocol,
        rule.source.clone(),
        rule.destination.clone(),
        ports,
    )
    .map_err(ApiError::from)
}

fn rule_view(rule: &FirewallRule) -> RuleView {
    RuleView {
        action: rule.action().as_str().to_owned(),
        protocol: rule.protocol().as_str().to_owned(),
        source: rule.source().to_owned(),
        destination: rule.destination().to_owned(),
        ports: match rule.ports() {
            PortRange::Any => "any".to_owned(),
            PortRange::Single(port) => port.to_string(),
            PortRange::Range { from, to } => format!("{from}-{to}"),
        },
    }
}

fn plan_view(plan: &FirewallPlan) -> FirewallPlanView {
    FirewallPlanView {
        id: plan.id().to_string(),
        name: plan.name().to_owned(),
        scope: plan.scope().as_str().to_owned(),
        owner_id: plan.owner().map(|id| id.to_string()),
        rules: plan.rules().iter().map(rule_view).collect(),
    }
}

fn server_firewall_view(state: &ServerFirewallState) -> ServerFirewallView {
    let firewall = &state.firewall;
    let reported = state.reported.as_ref();
    let rules = match reported {
        Some(reported) => reported
            .rules
            .iter()
            .map(|rule| RuleView {
                action: rule.action.clone(),
                protocol: rule.protocol.clone(),
                source: rule.source.clone(),
                destination: rule.destination.clone(),
                ports: rule.ports.clone(),
            })
            .collect(),
        None => firewall.rules().iter().map(rule_view).collect(),
    };
    ServerFirewallView {
        server_id: firewall.server_id().to_string(),
        node_id: firewall.node_id().to_string(),
        plan_id: firewall.plan_id().map(|id| id.to_string()),
        rules,
        enabled: reported.map(|reported| reported.enabled),
        forwarded_ports: reported.map_or_default(|reported| {
            reported.public_ports.iter().map(public_port_view).collect()
        }),
        mappings: reported
            .map_or_default(|reported| reported.mappings.iter().map(mapping_view).collect()),
        refusal: firewall.refusal().map(ToOwned::to_owned),
    }
}

fn public_port_view(port: &PublicPort) -> PublicPortView {
    PublicPortView {
        protocol: port.protocol.clone(),
        port: port.port,
    }
}

fn mapping_view(mapping: &DynamicPortMapping) -> MappingView {
    MappingView {
        protocol: mapping.protocol.clone(),
        public_port: mapping.public_port,
        private_port: mapping.private_port,
        description: mapping.description.clone(),
        expires_at_unix_ms: mapping.expires_at_unix_ms,
    }
}

fn node_firewall_view(firewall: &NodeFirewall) -> NodeFirewallView {
    NodeFirewallView {
        node_id: firewall.node_id().to_string(),
        kind: match firewall.kind() {
            domain_firewall::NodeFirewallKind::Csf => "csf",
            domain_firewall::NodeFirewallKind::Native => "native",
            domain_firewall::NodeFirewallKind::Unsupported => "unsupported",
        }
        .to_owned(),
        supported: firewall.kind().is_supported(),
        enabled: firewall.is_enabled(),
        rules: firewall.rules().iter().map(rule_view).collect(),
    }
}

fn bulk_view(report: &BulkApplyReport) -> BulkApplyView {
    BulkApplyView {
        applied: report.applied.iter().map(ToString::to_string).collect(),
        failures: report
            .failures
            .iter()
            .map(|(server_id, reason)| BulkFailureView {
                server_id: server_id.to_string(),
                reason: reason.clone(),
            })
            .collect(),
    }
}

/// Build the firewall router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/firewall/plans",
            route_get(list_plans).post(create_plan),
        )
        .route(
            "/api/v1/firewall/plans/{id}",
            axum::routing::delete(delete_plan),
        )
        .route("/api/v1/firewall/plans/{id}/rules", route_put(set_rules))
        .route("/api/v1/firewall/plans/{id}/apply", route_post(apply_plan))
        .route(
            "/api/v1/firewall/plans/{id}/bulk-apply",
            route_post(bulk_apply),
        )
        .route(
            "/api/v1/servers/{id}/firewall",
            route_get(server_firewall).delete(remove_server_firewall),
        )
        .route(
            "/api/v1/servers/{id}/firewall/rules",
            route_put(set_server_rules),
        )
        .route(
            "/api/v1/nodes/{id}/firewall",
            route_get(node_firewall).put(set_node_enabled),
        )
}

/// The `OpenAPI` paths this crate owns.
#[must_use]
pub fn document() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(
        paths(
            list_plans,
            create_plan,
            set_rules,
            delete_plan,
            apply_plan,
            bulk_apply,
            server_firewall,
            set_server_rules,
            remove_server_firewall,
            node_firewall,
            set_node_enabled
        ),
        components(schemas(
            RuleView,
            FirewallPlanView,
            CreateFirewallPlan,
            SetRules,
            ApplyPlan,
            BulkApply,
            BulkApplyView,
            BulkFailureView,
            ServerFirewallView,
            PublicPortView,
            MappingView,
            NodeFirewallView,
            SetNodeEnabled
        ))
    )]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
}
