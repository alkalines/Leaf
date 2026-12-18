//! Activity feeds and daemon ingestion.

use app_operations::NodeActivityEvent;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use domain_access::{Permission, ServerPermission};
use domain_operations::{ActivityFilter, ActivityRecord, ActivitySubject};
use http_core::{
    Actor, ApiError, AppState, Page, PageQuery, SortDirection, resolve_sort, sort_strings,
};
use leaf_kernel::id::{NodeId, ServerId, UserId};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

/// One activity record as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ActivityView {
    /// The record id.
    pub id: String,
    /// The event name.
    pub event: String,
    /// When it happened, RFC 3339.
    pub at: String,
    /// The actor, when known.
    pub actor_id: Option<String>,
    /// The client address, present only when the caller may see it.
    pub ip: Option<String>,
    /// The optional description.
    pub description: Option<String>,
    /// Event-specific properties.
    pub properties: serde_json::Value,
    /// The access token, when the action came through one.
    pub access_token: Option<String>,
    /// The subjects the event concerns.
    pub subjects: Vec<ActivitySubjectView>,
}

/// One subject of an activity record.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ActivitySubjectView {
    /// `server` or `user`.
    pub kind: String,
    /// The subject id.
    pub id: String,
}

/// The filters, sort, and page of an activity feed.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ActivityQuery {
    /// Only this event name.
    pub event: Option<String>,
    /// Only records by this actor.
    pub actor: Option<String>,
    /// Only records naming this server.
    pub server: Option<String>,
    /// Sort key: `at`, `event`, or `id`; defaults to `at`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 100.
    pub per_page: Option<u64>,
}

/// One daemon-reported activity event.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct NodeActivityItem {
    /// The event name.
    pub event: String,
    /// The server the event concerns.
    pub server: String,
    /// The reported timestamp.
    pub timestamp: Option<String>,
    /// The reported actor.
    pub actor_id: Option<String>,
    /// The reported client address.
    pub ip: Option<String>,
    /// The optional description.
    pub description: Option<String>,
    /// Event-specific properties.
    #[serde(default)]
    pub properties: serde_json::Value,
}

/// A batch of daemon-reported events.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct NodeActivityBatch {
    /// The reported events.
    pub events: Vec<NodeActivityItem>,
}

/// The result of ingesting a batch.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct NodeActivityReport {
    /// How many events were stored.
    pub stored: usize,
}

/// `GET /activity`: the caller's account feed.
///
/// # Errors
///
/// Propagates storage failures.
#[utoipa::path(get, path = "/api/v1/activity", operation_id = "listAccountActivity", params(ActivityQuery), responses((status = 200, body = http_core::PageOf<ActivityView>), (status = 401, description = "no session")))]
pub async fn list_account_activity(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<ActivityQuery>,
) -> Result<Json<Page<ActivityView>>, ApiError> {
    let mut by_actor = state
        .activity
        .list(&ActivityFilter {
            actor: Some(actor.user_id),
            event: query.event.clone(),
            ..ActivityFilter::default()
        })
        .await
        .map_err(ApiError::from)?;
    let by_subject = state
        .activity
        .list(&ActivityFilter {
            subject: Some(ActivitySubject::user(actor.user_id)),
            event: query.event.clone(),
            ..ActivityFilter::default()
        })
        .await
        .map_err(ApiError::from)?;
    by_actor.extend(by_subject);
    by_actor.retain(|record| !record.event().starts_with("admin:"));
    paged_views(&state, &actor, &query, by_actor, true)
}

/// `GET /servers/{id}/activity`: one server's feed.
///
/// # Errors
///
/// Returns `404` for an invisible server and `403` without activity read.
#[utoipa::path(get, path = "/api/v1/servers/{id}/activity", operation_id = "listServerActivity", params(("id" = String, description = "The server id"), ActivityQuery), responses((status = 200, body = http_core::PageOf<ActivityView>), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn list_server_activity(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<ActivityQuery>,
) -> Result<Json<Page<ActivityView>>, ApiError> {
    let id = id.parse::<ServerId>().map_err(ApiError::from)?;
    let (server, access) = state
        .server_access(actor.user_id, &actor.permissions, id)
        .await?;
    if !(access.admin_allows(Permission::LogList) || access.allows(ServerPermission::ActivityRead))
    {
        return Err(ApiError::forbidden());
    }
    let records = state
        .activity
        .list(&ActivityFilter {
            subject: Some(ActivitySubject::server(server.id())),
            event: query.event.clone(),
            actor: query.actor.clone().and_then(|id| id.parse().ok()),
            ..ActivityFilter::default()
        })
        .await
        .map_err(ApiError::from)?;
    let owner_id = match server.owner() {
        domain_servers::ServerOwner::User(owner) => Some(owner),
        domain_servers::ServerOwner::Organization(_) => None,
    };
    let hide_admin = state.activity.hide_admin_activity();
    let mut subuser_cache: std::collections::BTreeMap<UserId, bool> =
        std::collections::BTreeMap::new();
    let mut visible = Vec::with_capacity(records.len());
    for record in records {
        if record.event().starts_with("admin:") {
            continue;
        }
        let keep = if hide_admin {
            match record.actor() {
                None => true,
                Some(actor_id) if Some(actor_id) == owner_id => true,
                Some(actor_id) => {
                    if let Some(known) = subuser_cache.get(&actor_id) {
                        *known
                    } else {
                        let is_subuser = state
                            .subusers
                            .subuser_permissions(server.id(), actor_id)
                            .await
                            .map_err(ApiError::from)?
                            .is_some();
                        subuser_cache.insert(actor_id, is_subuser);
                        is_subuser
                    }
                }
            }
        } else {
            true
        };
        if keep {
            visible.push(record);
        }
    }
    paged_views(&state, &actor, &query, visible, false)
}

/// `GET /admin/activity`: the global administrator feed.
///
/// # Errors
///
/// Returns `403` without log read permission.
#[utoipa::path(get, path = "/api/v1/admin/activity", operation_id = "listAdminActivity", params(ActivityQuery), responses((status = 200, body = http_core::PageOf<ActivityView>), (status = 401, description = "no session"), (status = 403, description = "refused")))]
pub async fn list_admin_activity(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<ActivityQuery>,
) -> Result<Json<Page<ActivityView>>, ApiError> {
    actor.require(Permission::LogList)?;
    let records = state
        .activity
        .list(&ActivityFilter {
            event: query.event.clone(),
            actor: query.actor.clone().and_then(|id| id.parse().ok()),
            subject: query
                .server
                .clone()
                .and_then(|id| id.parse().ok())
                .map(ActivitySubject::server),
            ..ActivityFilter::default()
        })
        .await
        .map_err(ApiError::from)?;
    paged_views(&state, &actor, &query, records, true)
}

/// `POST /nodes/{id}/activity`: ingest a daemon activity batch.
///
/// The node authenticates with its own credential, sent as a bearer token; a
/// panel session is not accepted here.
///
/// # Errors
///
/// Returns `403` without a valid node credential for this node and `422` for
/// a malformed id.
#[utoipa::path(post, path = "/api/v1/nodes/{id}/activity", operation_id = "ingestNodeActivity", request_body = NodeActivityBatch, params(("id" = String, description = "The reporting node id")), responses((status = 200, body = NodeActivityReport), (status = 403, description = "refused"), (status = 422, description = "validation")))]
pub async fn ingest_node_activity(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(batch): Json<NodeActivityBatch>,
) -> Result<Json<NodeActivityReport>, ApiError> {
    let node = id.parse::<NodeId>().map_err(ApiError::from)?;
    let token = bearer_token(&headers).ok_or_else(ApiError::forbidden)?;
    state
        .nodes
        .verify_credential(node, token)
        .await
        .map_err(|_| ApiError::forbidden())?;
    let servers = state
        .servers
        .servers()
        .list_by_node(node)
        .await
        .map_err(ApiError::from)?;
    let mut events = Vec::with_capacity(batch.events.len());
    for item in batch.events {
        events.push(NodeActivityEvent {
            event: item.event,
            server_id: item.server.parse::<ServerId>().map_err(ApiError::from)?,
            timestamp: item.timestamp,
            actor: item.actor_id.and_then(|id| id.parse::<UserId>().ok()),
            ip: item.ip.and_then(|ip| ip.parse().ok()),
            description: item.description,
            properties: if item.properties.is_null() {
                serde_json::json!({})
            } else {
                item.properties
            },
        });
    }
    let stored = state
        .activity
        .ingest_node_events(node, &servers, events)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(NodeActivityReport { stored }))
}
fn paged_views(
    state: &AppState,
    actor: &Actor,
    query: &ActivityQuery,
    records: Vec<ActivityRecord>,
    account_feed: bool,
) -> Result<Json<Page<ActivityView>>, ApiError> {
    let sort = resolve_sort(query.sort.as_deref(), "at", &["at", "event", "id"])?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let mut views = views(state, actor, records, account_feed);
    sort_strings(&mut views, direction, |view| match sort {
        "event" => view.event.clone(),
        "id" => view.id.clone(),
        _ => view.at.clone(),
    });
    Ok(Json(
        PageQuery {
            page: query.page,
            per_page: query.per_page,
        }
        .paginate(views),
    ))
}

/// The bearer token of a request, when the authorization header carries one.
fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(axum::http::header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
}

fn views(
    _state: &AppState,
    actor: &Actor,
    records: Vec<ActivityRecord>,
    _account_feed: bool,
) -> Vec<ActivityView> {
    let sees_ip = actor.allows(Permission::LogView);
    let mut records = records;
    records.sort_by_key(ActivityRecord::at);
    records
        .into_iter()
        .map(|record| {
            let ip = if sees_ip || record.actor() == Some(actor.user_id) {
                Some(record.ip().to_string())
            } else {
                None
            };
            ActivityView {
                id: record.id().to_string(),
                event: record.event().to_owned(),
                at: record.at().to_string(),
                actor_id: record.actor().map(|id| id.to_string()),
                ip,
                description: record.description().map(str::to_owned),
                properties: record.properties().clone(),
                access_token: record.access_token().map(|id| id.to_string()),
                subjects: record
                    .subjects()
                    .iter()
                    .map(|subject| ActivitySubjectView {
                        kind: subject.kind().as_str().to_owned(),
                        id: subject.id().to_owned(),
                    })
                    .collect(),
            }
        })
        .collect()
}
