//! Activity feeds and daemon ingestion.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use domain_access::{Permission, ServerPermission};
use domain_audit::{
    ActivityDraft, ActivityEntry, ActivityQuery as AuditActivityQuery, ActivityScope,
    Actor as AuditActor, AuditEvent, AuditSource, AuthMethod,
};
use http_core::{
    Actor, ApiError, AppState, Page, PageQuery, SearchPageQuery, SortDirection, resolve_sort,
    sort_strings,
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
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the event name or description.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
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
    let event = match parse_event(query.event.as_deref()) {
        ParsedEvent::Any => None,
        ParsedEvent::Only(event) => Some(event),
        ParsedEvent::Invalid => return Ok(Json(empty_page(&query))),
    };
    let scope = ActivityScope::Account {
        user_id: actor.user_id,
        see_ip: true,
    };
    let page = state
        .audit
        .query_activity(
            &AuditActivityQuery {
                event,
                actor_id: Some(actor.user_id),
                ..AuditActivityQuery::default()
            },
            &scope,
        )
        .await
        .map_err(ApiError::from)?;
    paged_views(&actor, &query, page.entries().to_vec(), &scope)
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
    let event = match parse_event(query.event.as_deref()) {
        ParsedEvent::Any => None,
        ParsedEvent::Only(event) => Some(event),
        ParsedEvent::Invalid => return Ok(Json(empty_page(&query))),
    };
    let scope = ActivityScope::Server {
        server_id: server.id(),
        see_ip: true,
    };
    let page = state
        .audit
        .query_activity(
            &AuditActivityQuery {
                event,
                actor_id: query.actor.as_deref().and_then(|id| id.parse().ok()),
                server_id: Some(server.id()),
                ..AuditActivityQuery::default()
            },
            &scope,
        )
        .await
        .map_err(ApiError::from)?;
    let owner_id = match server.owner() {
        domain_servers::ServerOwner::User(owner) => Some(owner),
        domain_servers::ServerOwner::Organization(_) => None,
    };
    let hide_admin = state.hide_admin_activity();
    let mut subuser_cache: std::collections::BTreeMap<UserId, bool> =
        std::collections::BTreeMap::new();
    let mut visible = Vec::with_capacity(page.entries().len());
    for entry in page.entries() {
        let restricted_admin = hide_admin
            && match entry.actor().and_then(AuditActor::user_id) {
                None => false,
                Some(actor_id) if Some(actor_id) == owner_id => false,
                Some(actor_id) => {
                    if let Some(known) = subuser_cache.get(&actor_id) {
                        !*known
                    } else {
                        let is_subuser = state
                            .subusers
                            .subuser_permissions(server.id(), actor_id)
                            .await
                            .map_err(ApiError::from)?
                            .is_some();
                        subuser_cache.insert(actor_id, is_subuser);
                        !is_subuser
                    }
                }
            };
        if restricted_admin {
            visible.push(entry.redacted_ip());
        } else {
            visible.push(entry.clone());
        }
    }
    paged_views(&actor, &query, visible, &scope)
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
    let event = match parse_event(query.event.as_deref()) {
        ParsedEvent::Any => None,
        ParsedEvent::Only(event) => Some(event),
        ParsedEvent::Invalid => return Ok(Json(empty_page(&query))),
    };
    let scope = ActivityScope::Global;
    let page = state
        .audit
        .query_activity(
            &AuditActivityQuery {
                event,
                actor_id: query.actor.as_deref().and_then(|id| id.parse().ok()),
                server_id: query.server.as_deref().and_then(|id| id.parse().ok()),
                ..AuditActivityQuery::default()
            },
            &scope,
        )
        .await
        .map_err(ApiError::from)?;
    paged_views(&actor, &query, page.entries().to_vec(), &scope)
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
    let mut stored = 0;
    for item in batch.events {
        let Ok(server_id) = item.server.parse::<ServerId>() else {
            continue;
        };
        if !servers.iter().any(|server| server.id() == server_id) {
            continue;
        }
        let Ok(event) = item.event.parse::<AuditEvent>() else {
            continue;
        };
        if event.scope() != domain_audit::EventScope::Server {
            continue;
        }
        let (occurred_at, reported_timestamp) = match item.timestamp.as_deref() {
            Some(text) => match text.parse::<jiff::Timestamp>() {
                Ok(at) => (at, None),
                Err(_) => (state.clock.now(), Some(text.to_owned())),
            },
            None => (state.clock.now(), None),
        };
        let actor = item
            .actor_id
            .and_then(|id| id.parse::<UserId>().ok())
            .map(|id| AuditActor::user(id, id.to_string(), None, AuthMethod::Session));
        let mut properties = if item.properties.is_null() {
            serde_json::json!({})
        } else {
            item.properties
        };
        if let Some(timestamp) = reported_timestamp
            && let Some(map) = properties.as_object_mut()
        {
            map.insert(
                "reported_timestamp".to_owned(),
                serde_json::Value::String(timestamp),
            );
        }
        let draft = ActivityDraft::new(event, actor, occurred_at)
            .with_server(server_id)
            .with_node(node)
            .with_source(AuditSource::Agent)
            .with_ip(item.ip)
            .with_description(item.description)
            .with_properties(properties)
            .with_subject(domain_audit::AuditSubject::server(server_id, None));
        state
            .audit
            .record_activity(&draft)
            .await
            .map_err(ApiError::from)?;
        stored += 1;
    }
    Ok(Json(NodeActivityReport { stored }))
}

enum ParsedEvent {
    Any,
    Only(AuditEvent),
    Invalid,
}

fn parse_event(text: Option<&str>) -> ParsedEvent {
    match text {
        None => ParsedEvent::Any,
        Some(text) => match text.parse::<AuditEvent>() {
            Ok(event) => ParsedEvent::Only(event),
            Err(_) => ParsedEvent::Invalid,
        },
    }
}

fn empty_page(query: &ActivityQuery) -> Page<ActivityView> {
    PageQuery {
        page: query.page,
        per_page: query.per_page,
    }
    .paginate(Vec::new())
}

fn paged_views(
    actor: &Actor,
    query: &ActivityQuery,
    records: Vec<ActivityEntry>,
    scope: &ActivityScope,
) -> Result<Json<Page<ActivityView>>, ApiError> {
    let sort = resolve_sort(query.sort.as_deref(), "at", &["at", "event", "id"])?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let mut views = views(actor, records, scope);
    sort_strings(&mut views, direction, |view| match sort {
        "event" => view.event.clone(),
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
        format!(
            "{} {}",
            view.event,
            view.description.clone().unwrap_or_default()
        )
    })))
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
    actor: &Actor,
    mut records: Vec<ActivityEntry>,
    scope: &ActivityScope,
) -> Vec<ActivityView> {
    let sees_ip =
        actor.allows(Permission::LogView) || matches!(scope, ActivityScope::Server { .. });
    records.sort_by_key(ActivityEntry::occurred_at);
    records
        .into_iter()
        .map(|record| {
            let actor_id = record.actor().and_then(AuditActor::user_id);
            let ip = if sees_ip || actor_id == Some(actor.user_id) {
                record.ip().map(str::to_owned)
            } else {
                None
            };
            let entry = if sees_ip || actor_id == Some(actor.user_id) {
                record.clone()
            } else {
                scope.visible_entry(&record)
            };
            ActivityView {
                id: entry.id().to_string(),
                event: entry.event().as_str().to_owned(),
                at: entry.occurred_at().to_string(),
                actor_id: actor_id.map(|id| id.to_string()),
                ip,
                description: entry.description().map(str::to_owned),
                properties: entry.properties().clone(),
                access_token: entry
                    .actor()
                    .and_then(AuditActor::token_id)
                    .map(|id| id.to_string()),
                subjects: entry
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
