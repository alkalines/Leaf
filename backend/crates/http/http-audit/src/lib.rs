//! HTTP routes for the immutable audit ledger.

use axum::extract::{Path, Query, State};
use axum::http::header::CACHE_CONTROL;
use axum::response::{IntoResponse, Response};
use axum::routing::get as route_get;
use axum::{Json, Router};
use domain_audit::{
    Actor, AuditCategory, AuditEntry, AuditEvent, AuditIntegrityReport, AuditOutcome, AuditQuery,
    AuditSubject, DEFAULT_QUERY_LIMIT, FieldChange, SubjectType,
};
use domain_servers::ServerOwner;
use http_core::{Actor as HttpActor, ApiError, AppState};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ApiKeyId, AuditEntryId, NodeId, OrganizationId, ServerId, UserId};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::{IntoParams, ToSchema};

/// One actor as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AuditActorView {
    /// The actor kind: user, `api_token`, system, agent, or anonymous.
    pub kind: String,
    /// The actor identifier, when the kind has one.
    pub id: Option<String>,
    /// The display label captured at the time of the action.
    pub label: String,
    /// The role or rule the actor acted under.
    pub role: Option<String>,
    /// The authentication method.
    pub auth_method: Option<String>,
    /// The API token used, when the action came through one.
    pub token_id: Option<String>,
}

/// One subject as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AuditSubjectView {
    /// The subject type.
    pub kind: String,
    /// The subject identifier.
    pub id: String,
    /// The display label.
    pub label: Option<String>,
}

/// One changed field as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AuditChangeView {
    /// The field name.
    pub field: String,
    /// The previous value, omitted for a secret field.
    pub previous: Option<Value>,
    /// The new value, omitted for a secret field.
    pub current: Option<Value>,
    /// Whether the values were omitted because the field is secret.
    pub redacted: bool,
}

/// One audit entry as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AuditEntryView {
    /// The entry identifier.
    pub id: String,
    /// The idempotency key.
    pub event_id: String,
    /// The chain sequence.
    pub sequence: u64,
    /// When the audited operation occurred.
    pub occurred_at: String,
    /// When the entry was recorded.
    pub recorded_at: String,
    /// The event category.
    pub category: String,
    /// The event name.
    pub event: String,
    /// The outcome.
    pub outcome: String,
    /// The actor context.
    pub actor: AuditActorView,
    /// The organization context.
    pub organization_id: Option<String>,
    /// The server context.
    pub server_id: Option<String>,
    /// The node context.
    pub node_id: Option<String>,
    /// The affected subjects.
    pub subjects: Vec<AuditSubjectView>,
    /// The entry source.
    pub source: String,
    /// The client address, when visible and recorded.
    pub ip: Option<String>,
    /// The client user agent, when visible and recorded.
    pub user_agent: Option<String>,
    /// The correlation identifier.
    pub correlation_id: String,
    /// The intent identifier, when this entry is an intent or outcome.
    pub intent_id: Option<String>,
    /// The changed fields.
    pub changes: Vec<AuditChangeView>,
    /// The redacted, bounded properties.
    pub properties: Value,
    /// The previous entry hash as hex.
    pub prev_hash: Option<String>,
    /// The entry hash as hex.
    pub hash: String,
}

/// The pagination metadata of an audit list.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AuditMeta {
    /// The cursor for the next page, when more entries exist.
    pub next_cursor: Option<u64>,
    /// The total number of matching entries when a page-numbered query is used.
    pub total: Option<u64>,
}

/// A cursor-paginated audit list.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AuditListResponse {
    /// The entries, newest first.
    pub data: Vec<AuditEntryView>,
    /// The cursor metadata.
    pub meta: AuditMeta,
}

/// The hash-chain integrity report.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AuditIntegrityView {
    /// Whether the chain verified without a break.
    pub valid: bool,
    /// How many entries were checked.
    pub checked: u64,
    /// The sequence of the first broken entry, when invalid.
    pub first_broken_sequence: Option<u64>,
    /// The identifier of the first broken entry, when available.
    pub first_broken_entry_id: Option<String>,
    /// Why the chain is invalid.
    pub reason: Option<String>,
    /// The sequence of the chain head.
    pub head_sequence: Option<u64>,
    /// The hash of the chain head as hex.
    pub head_hash: Option<String>,
}

/// Filters, cursor, and page-numbered parameters for audit list endpoints.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct AuditQueryParams {
    /// Filter by category.
    pub category: Option<String>,
    /// Filter by event.
    pub event: Option<String>,
    /// Filter by outcome.
    pub outcome: Option<String>,
    /// Filter by acting user id.
    pub actor_id: Option<String>,
    /// Filter by API token id.
    pub token_id: Option<String>,
    /// Filter by organization id.
    pub organization_id: Option<String>,
    /// Filter by server id.
    pub server_id: Option<String>,
    /// Filter by node id.
    pub node_id: Option<String>,
    /// Filter by subject type.
    pub subject_type: Option<String>,
    /// Filter by subject id.
    pub subject_id: Option<String>,
    /// Search event, category, outcome, and actor label text.
    pub search: Option<String>,
    /// Only entries at or after this RFC 3339 instant.
    pub from: Option<String>,
    /// Only entries at or before this RFC 3339 instant.
    pub to: Option<String>,
    /// Return entries with a sequence strictly below this cursor.
    pub cursor: Option<u64>,
    /// The maximum number of entries to return.
    pub limit: Option<usize>,
    /// The 1-based page number for page-numbered views.
    pub page: Option<u64>,
    /// The page size for page-numbered views.
    pub per_page: Option<u64>,
}

impl AuditQueryParams {
    fn into_query(self) -> Result<AuditQuery, ApiError> {
        let mut query = AuditQuery::new();
        query.category = self
            .category
            .as_deref()
            .map(parse_value::<AuditCategory>)
            .transpose()?;
        query.event = self
            .event
            .as_deref()
            .map(parse_value::<AuditEvent>)
            .transpose()?;
        query.outcome = self
            .outcome
            .as_deref()
            .map(parse_value::<AuditOutcome>)
            .transpose()?;
        query.actor_id = self
            .actor_id
            .as_deref()
            .map(parse_value::<UserId>)
            .transpose()?;
        query.token_id = self
            .token_id
            .as_deref()
            .map(parse_value::<ApiKeyId>)
            .transpose()?;
        query.organization_id = self
            .organization_id
            .as_deref()
            .map(parse_value::<OrganizationId>)
            .transpose()?;
        query.server_id = self
            .server_id
            .as_deref()
            .map(parse_value::<ServerId>)
            .transpose()?;
        query.node_ids = self
            .node_id
            .as_deref()
            .map(parse_value::<NodeId>)
            .transpose()?
            .map(|node| vec![node]);
        query.subject_type = self
            .subject_type
            .as_deref()
            .map(parse_value::<SubjectType>)
            .transpose()?;
        query.subject_id = self.subject_id;
        query.search = self
            .search
            .map(|text| text.trim().to_owned())
            .filter(|text| !text.is_empty());
        query.from = self.from.as_deref().map(parse_time).transpose()?;
        query.to = self.to.as_deref().map(parse_time).transpose()?;
        query.cursor = self.cursor;
        if self.page.is_some() || self.per_page.is_some() {
            let page = self.page.unwrap_or(1);
            if page == 0 {
                return Err(ApiError::from(DomainError::validation(
                    "page",
                    "out of range",
                )));
            }
            let per_page = self
                .per_page
                .unwrap_or(u64::try_from(DEFAULT_QUERY_LIMIT).unwrap_or(25));
            let per_page_limit = usize::try_from(per_page)
                .map_err(|_| ApiError::from(DomainError::validation("per_page", "out of range")))?;
            query = query.with_limit(per_page_limit).map_err(ApiError::from)?;
            let offset = (page - 1)
                .checked_mul(per_page)
                .ok_or_else(|| ApiError::from(DomainError::validation("page", "out of range")))?;
            query.offset = Some(offset);
        } else if let Some(limit) = self.limit {
            query = query.with_limit(limit).map_err(ApiError::from)?;
        }
        Ok(query)
    }
}

/// `GET /logs`: the global administrator audit feed.
///
/// # Errors
///
/// Returns `403` without `log list` and `422` for invalid filters.
#[utoipa::path(
    get,
    path = "/api/v1/logs",
    operation_id = "listAuditLogs",
    params(AuditQueryParams),
    responses(
        (status = 200, body = AuditListResponse),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 422, description = "validation")
    )
)]
pub async fn list_logs(
    actor: HttpActor,
    State(state): State<AppState>,
    Query(params): Query<AuditQueryParams>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, &actor).await?;
    let query = params.into_query()?;
    let response = state
        .audit
        .query_global(&caller, &query)
        .await
        .map_err(ApiError::from)?;
    Ok(no_store(list_response(&response)))
}

/// `GET /logs/{id}`: one audit entry.
///
/// # Errors
///
/// Returns `403` without `log view`, `404` outside the caller's scope, and
/// `422` for a malformed id.
#[utoipa::path(
    get,
    path = "/api/v1/logs/{id}",
    operation_id = "getAuditLog",
    params(("id" = String, description = "The resource id")),
    responses(
        (status = 200, body = AuditEntryView),
        (status = 401, description = "no session"),
        (status = 403, description = "refused"),
        (status = 404, description = "not found"),
        (status = 422, description = "validation")
    )
)]
pub async fn get_log(
    actor: HttpActor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, &actor).await?;
    let id = parse_value::<AuditEntryId>(&id)?;
    let entry = state
        .audit
        .find_entry(&caller, id)
        .await
        .map_err(ApiError::from)?;
    Ok(no_store(entry_view(&entry)))
}

/// `GET /logs/integrity`: verify the hash chain.
///
/// # Errors
///
/// Returns `403` without `log list`.
#[utoipa::path(
    get,
    path = "/api/v1/logs/integrity",
    operation_id = "auditLogIntegrity",
    responses(
        (status = 200, body = AuditIntegrityView),
        (status = 401, description = "no session"),
        (status = 403, description = "refused")
    )
)]
pub async fn integrity(
    actor: HttpActor,
    State(state): State<AppState>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, &actor).await?;
    let report = state
        .audit
        .verify_integrity(&caller)
        .await
        .map_err(ApiError::from)?;
    Ok(no_store(integrity_view(&report)))
}

/// `GET /organizations/{id}/audit-logs`: one organization's audit log.
///
/// # Errors
///
/// Returns `404` for a non-member or a token confined to another
/// organization, and `422` for invalid filters.
#[utoipa::path(
    get,
    path = "/api/v1/organizations/{id}/audit-logs",
    operation_id = "listOrganizationAuditLogs",
    params(("id" = String, description = "The organization id"), AuditQueryParams),
    responses(
        (status = 200, body = AuditListResponse),
        (status = 401, description = "no session"),
        (status = 404, description = "not found"),
        (status = 422, description = "validation")
    )
)]
pub async fn list_organization_logs(
    actor: HttpActor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(params): Query<AuditQueryParams>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, &actor).await?;
    let organization_id = parse_value::<OrganizationId>(&id)?;
    let query = params.into_query()?;
    let response = state
        .audit
        .query_organization(&caller, organization_id, &query)
        .await
        .map_err(ApiError::from)?;
    Ok(no_store(list_response(&response)))
}

/// `GET /me/audit-logs`: the caller's own activity feed.
///
/// # Errors
///
/// Returns `422` for invalid filters.
#[utoipa::path(
    get,
    path = "/api/v1/me/audit-logs",
    operation_id = "listMyAuditLogs",
    params(AuditQueryParams),
    responses(
        (status = 200, body = AuditListResponse),
        (status = 401, description = "no session"),
        (status = 422, description = "validation")
    )
)]
pub async fn list_my_logs(
    actor: HttpActor,
    State(state): State<AppState>,
    Query(params): Query<AuditQueryParams>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, &actor).await?;
    let query = params.into_query()?;
    let response = state
        .audit
        .query_self(&caller, &query)
        .await
        .map_err(ApiError::from)?;
    Ok(no_store(list_response(&response)))
}

/// `GET /servers/{id}/audit-logs`: one server's audit feed.
///
/// # Errors
///
/// Returns `404` for a server the caller may not read and `422` for a
/// malformed id or filters.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}/audit-logs",
    operation_id = "listServerAuditLogs",
    params(("id" = String, description = "The server id"), AuditQueryParams),
    responses(
        (status = 200, body = AuditListResponse),
        (status = 401, description = "no session"),
        (status = 404, description = "not found"),
        (status = 422, description = "validation")
    )
)]
pub async fn list_server_logs(
    actor: HttpActor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(params): Query<AuditQueryParams>,
) -> Result<Response, ApiError> {
    let server_id = parse_value::<ServerId>(&id)?;
    let server_actor = http_core::server_actor(&state, &actor).await?;
    let server = state
        .servers
        .get(server_actor, server_id)
        .await
        .map_err(ApiError::from)?;
    let caller = caller(&state, &actor).await?;
    let mut query = params.into_query()?;
    query.server_id = Some(server_id);
    let visible_client_detail_actors = if state.hide_admin_activity() && !actor.is_admin() {
        let mut actors = state
            .subusers
            .subuser_ids(server_id)
            .await
            .map_err(ApiError::from)?;
        if let ServerOwner::User(owner) = server.owner() {
            actors.push(owner);
        }
        Some(actors)
    } else {
        None
    };
    let response = state
        .audit
        .query_server(&caller, server_id, &query, visible_client_detail_actors)
        .await
        .map_err(ApiError::from)?;
    Ok(no_store(list_response(&response)))
}

async fn caller(state: &AppState, actor: &HttpActor) -> Result<app_audit::AuditCaller, ApiError> {
    let allowed_nodes = state
        .access
        .allowed_node_ids(actor.user_id)
        .await
        .map_err(ApiError::from)?;
    let mut caller = app_audit::AuditCaller::user(actor.user_id, actor.permissions.clone())
        .with_context(actor.audit())
        .with_allowed_nodes(allowed_nodes.map(|nodes| nodes.into_iter().collect()));
    if actor.from_api_key {
        caller = caller.with_token(actor.token_organization_id);
    }
    Ok(caller)
}

fn no_store<T: Serialize>(value: T) -> Response {
    ([(CACHE_CONTROL, "no-store")], Json(value)).into_response()
}

fn list_response(response: &app_audit::AuditResponse) -> AuditListResponse {
    AuditListResponse {
        data: response.entries().iter().map(entry_view).collect(),
        meta: AuditMeta {
            next_cursor: response.next_cursor(),
            total: response.total(),
        },
    }
}

fn entry_view(entry: &AuditEntry) -> AuditEntryView {
    AuditEntryView {
        id: entry.id().to_string(),
        event_id: entry.event_id().to_string(),
        sequence: entry.sequence(),
        occurred_at: entry.occurred_at().to_string(),
        recorded_at: entry.recorded_at().to_string(),
        category: entry.category().as_str().to_owned(),
        event: entry.event().as_str().to_owned(),
        outcome: entry.outcome().as_str().to_owned(),
        actor: actor_view(entry.actor()),
        organization_id: entry.organization_id().map(|id| id.to_string()),
        server_id: entry.server_id().map(|id| id.to_string()),
        node_id: entry.node_id().map(|id| id.to_string()),
        subjects: entry.subjects().iter().map(subject_view).collect(),
        source: entry.source().as_str().to_owned(),
        ip: entry.ip().map(ToOwned::to_owned),
        user_agent: entry.user_agent().map(ToOwned::to_owned),
        correlation_id: entry.correlation_id().to_string(),
        intent_id: entry.intent_id().map(|id| id.to_string()),
        changes: entry.changes().iter().map(change_view).collect(),
        properties: entry.properties().clone(),
        prev_hash: entry.prev_hash().map(hex::encode),
        hash: entry.hash_hex(),
    }
}

fn actor_view(actor: &Actor) -> AuditActorView {
    AuditActorView {
        kind: actor.kind().to_owned(),
        id: actor.actor_id().map(|id| id.to_string()),
        label: actor.label().to_owned(),
        role: actor.role().map(ToOwned::to_owned),
        auth_method: actor.auth_method().map(|method| method.as_str().to_owned()),
        token_id: actor.token_id().map(|id| id.to_string()),
    }
}
fn subject_view(subject: &AuditSubject) -> AuditSubjectView {
    AuditSubjectView {
        kind: subject.kind().as_str().to_owned(),
        id: subject.id().to_owned(),
        label: subject.label().map(ToOwned::to_owned),
    }
}

fn change_view(change: &FieldChange) -> AuditChangeView {
    AuditChangeView {
        field: change.field().to_owned(),
        previous: change.previous().cloned(),
        current: change.current().cloned(),
        redacted: change.is_redacted(),
    }
}

fn integrity_view(report: &AuditIntegrityReport) -> AuditIntegrityView {
    AuditIntegrityView {
        valid: report.is_valid(),
        checked: report.checked(),
        first_broken_sequence: report.first_broken_sequence(),
        first_broken_entry_id: report.first_broken_entry_id().map(|id| id.to_string()),
        reason: report.reason().map(ToOwned::to_owned),
        head_sequence: report.head_sequence(),
        head_hash: report.head_hash_hex(),
    }
}

fn parse_value<T: std::str::FromStr>(text: &str) -> Result<T, ApiError>
where
    T::Err: Into<DomainError>,
{
    text.parse::<T>().map_err(|error| {
        let error: DomainError = error.into();
        ApiError::from(error)
    })
}

fn parse_time(text: &str) -> Result<jiff::Timestamp, ApiError> {
    text.parse()
        .map_err(|_| ApiError::from(DomainError::validation("instant", "not a timestamp")))
}

/// Build the audit router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/logs", route_get(list_logs))
        .route("/api/v1/logs/integrity", route_get(integrity))
        .route("/api/v1/logs/{id}", route_get(get_log))
        .route(
            "/api/v1/organizations/{id}/audit-logs",
            route_get(list_organization_logs),
        )
        .route("/api/v1/me/audit-logs", route_get(list_my_logs))
        .route(
            "/api/v1/servers/{id}/audit-logs",
            route_get(list_server_logs),
        )
}

/// The `OpenAPI` paths this crate owns.
#[must_use]
pub fn document() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(
        paths(
            list_logs,
            get_log,
            integrity,
            list_organization_logs,
            list_my_logs,
            list_server_logs
        ),
        components(schemas(
            AuditActorView,
            AuditSubjectView,
            AuditChangeView,
            AuditEntryView,
            AuditMeta,
            AuditListResponse,
            AuditIntegrityView
        ))
    )]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
}
