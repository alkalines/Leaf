//! Webhook configuration, catalogs, test delivery, and history.

use app_operations::WebhookType;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use domain_access::Permission;
use domain_audit::{AuditEvent, AuditOutcome, EventScope, field_changes};
use domain_operations::{NewWebhook, Webhook, WebhookDelivery, WebhookId};
use http_core::{
    Actor, ApiError, AppState, Page, SearchPageQuery, SortDirection, resolve_sort, sort_strings,
    text_filter, text_matches,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::ServerId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use utoipa::ToSchema;

/// The body that creates or replaces a webhook.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct WebhookRequest {
    /// The display name.
    pub name: String,
    /// The optional description.
    pub description: Option<String>,
    /// The endpoint URL.
    pub endpoint: String,
    /// The watched events.
    pub events: Vec<String>,
    /// The registered type name.
    #[serde(rename = "type", default = "default_type")]
    pub webhook_type: String,
    /// The optional payload template.
    pub payload_template: Option<String>,
    /// Extra request headers.
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// The signing secret.
    pub secret: String,
    /// `global` or `server`.
    pub scope: String,
    /// The server for a server-scoped webhook.
    pub server_id: Option<String>,
}

fn default_type() -> String {
    "generic".to_owned()
}

impl WebhookRequest {
    fn into_new(self) -> Result<NewWebhook, ApiError> {
        let scope = self.scope.parse::<EventScope>().map_err(ApiError::from)?;
        let server_id = match self.server_id {
            Some(id) => Some(id.parse::<ServerId>().map_err(ApiError::from)?),
            None => None,
        };
        Ok(NewWebhook {
            name: self.name,
            description: self.description,
            endpoint: self.endpoint,
            events: self.events,
            webhook_type: self.webhook_type,
            payload_template: self.payload_template,
            headers: self.headers,
            secret: self.secret,
            scope,
            server_id,
        })
    }
}

/// One webhook configuration as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct WebhookView {
    /// The configuration id.
    pub id: String,
    /// The display name.
    pub name: String,
    /// The optional description.
    pub description: Option<String>,
    /// The endpoint URL.
    pub endpoint: String,
    /// The watched events.
    pub events: Vec<String>,
    /// The type name.
    #[serde(rename = "type")]
    pub webhook_type: String,
    /// The optional payload template.
    pub payload_template: Option<String>,
    /// Extra request headers.
    pub headers: BTreeMap<String, String>,
    /// The scope.
    pub scope: String,
    /// The server for a server-scoped webhook.
    pub server_id: Option<String>,
    /// Whether the configuration is soft-deleted.
    pub deleted: bool,
}

impl From<Webhook> for WebhookView {
    fn from(webhook: Webhook) -> Self {
        Self {
            id: webhook.id().to_string(),
            name: webhook.name().to_owned(),
            description: webhook.description().map(str::to_owned),
            endpoint: webhook.endpoint().to_owned(),
            events: webhook.events().to_vec(),
            webhook_type: webhook.webhook_type().to_owned(),
            payload_template: webhook.payload_template().map(str::to_owned),
            headers: webhook.headers().clone(),
            scope: webhook.scope().as_str().to_owned(),
            server_id: webhook.server_id().map(|id| id.to_string()),
            deleted: webhook.deleted_at().is_some(),
        }
    }
}

/// One registered webhook type.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct WebhookTypeView {
    /// The type name.
    pub name: String,
    /// The optional payload template.
    pub payload_template: Option<String>,
    /// How many attempts the type allows.
    pub max_retries: u32,
}

impl From<&WebhookType> for WebhookTypeView {
    fn from(kind: &WebhookType) -> Self {
        Self {
            name: kind.name.clone(),
            payload_template: kind.payload_template.clone(),
            max_retries: kind.max_retries,
        }
    }
}

/// One catalog event.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct EventView {
    /// The event name.
    pub name: String,
    /// The human label.
    pub label: String,
}

/// One delivery attempt.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DeliveryView {
    /// The delivery id.
    pub id: String,
    /// The event.
    pub event: String,
    /// The endpoint host.
    pub endpoint_host: String,
    /// The payload.
    pub payload: serde_json::Value,
    /// Whether it succeeded.
    pub success: bool,
    /// The HTTP status.
    pub status: Option<u16>,
    /// The failure reason.
    pub error: Option<String>,
    /// When it ran.
    pub attempted_at: String,
}

impl From<WebhookDelivery> for DeliveryView {
    fn from(delivery: WebhookDelivery) -> Self {
        Self {
            id: delivery.id.to_string(),
            event: delivery.event,
            endpoint_host: delivery.endpoint_host,
            payload: delivery.payload,
            success: delivery.success,
            status: delivery.status,
            error: delivery.error,
            attempted_at: delivery.attempted_at.to_string(),
        }
    }
}

/// Query for listing configurations.
#[derive(Debug, Clone, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ListWebhooksQuery {
    /// Include soft-deleted configurations.
    #[serde(default)]
    pub include_deleted: bool,
    /// Only configurations whose name contains this text, ignoring case.
    pub name: Option<String>,
    /// Only configurations in this scope: `global` or `server`.
    pub scope: Option<String>,
    /// Sort key: `name`, `id`, `scope`, or `type`; defaults to `name`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the webhook label fields.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// Query for the event catalog.
#[derive(Debug, Clone, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct EventsQuery {
    /// `global` or `server`.
    pub scope: Option<String>,
    /// Only events whose name contains this text, ignoring case.
    pub name: Option<String>,
    /// Sort key: `name` or `label`; defaults to `name`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the event name or label.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// Query for the registered webhook type catalog.
#[derive(Debug, Clone, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct TypesQuery {
    /// Only types whose name contains this text, ignoring case.
    pub name: Option<String>,
    /// Sort key: `name` or `max_retries`; defaults to `name`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the type name.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// Query for a webhook's delivery history.
#[derive(Debug, Clone, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct DeliveriesQuery {
    /// Only deliveries whose event contains this text, ignoring case.
    pub event: Option<String>,
    /// Only successful (`true`) or failed (`false`) deliveries.
    pub success: Option<bool>,
    /// Sort key: `attempted_at`, `event`, or `id`; defaults to `attempted_at`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the delivery event.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// `GET /webhooks/types`.
///
/// # Errors
///
/// Returns `403` without log read permission.
#[utoipa::path(get, path = "/api/v1/webhooks/types", operation_id = "listWebhookTypes", params(TypesQuery), responses((status = 200, body = http_core::PageOf<WebhookTypeView>), (status = 403, description = "refused")))]
pub async fn list_types(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<TypesQuery>,
) -> Result<Json<Page<WebhookTypeView>>, ApiError> {
    actor.require(Permission::LogList)?;
    let filter = text_filter(query.name.as_deref());
    let sort = resolve_sort(query.sort.as_deref(), "name", &["name", "max_retries"])?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let mut views: Vec<WebhookTypeView> = state
        .webhooks
        .types()
        .iter()
        .map(WebhookTypeView::from)
        .filter(|view| text_matches(&view.name, filter.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "max_retries" => format!("{:010}", view.max_retries),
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

/// `GET /webhooks/events`.
///
/// # Errors
///
/// Returns `403` without log read permission and `422` for an unknown scope.
#[utoipa::path(get, path = "/api/v1/webhooks/events", operation_id = "listWebhookEvents", params(EventsQuery), responses((status = 200, body = http_core::PageOf<EventView>), (status = 403, description = "refused"), (status = 422, description = "validation")))]
pub async fn list_events(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<EventsQuery>,
) -> Result<Json<Page<EventView>>, ApiError> {
    actor.require(Permission::LogList)?;
    let scope = match query.scope.as_deref() {
        Some(text) => text.parse::<EventScope>().map_err(ApiError::from)?,
        None => EventScope::Server,
    };
    let filter = text_filter(query.name.as_deref());
    let sort = resolve_sort(query.sort.as_deref(), "name", &["name", "label"])?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let mut views: Vec<EventView> = state
        .webhooks
        .events(scope)
        .into_iter()
        .map(|(name, label)| EventView { name, label })
        .filter(|view| {
            text_matches(&view.name, filter.as_deref())
                || text_matches(&view.label, filter.as_deref())
        })
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "label" => view.label.clone(),
        _ => view.name.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!("{} {}", view.name, view.label)
    })))
}

/// `GET /webhooks`.
///
/// # Errors
///
/// Returns `403` without log read permission.
#[utoipa::path(get, path = "/api/v1/webhooks", operation_id = "listWebhooks", params(ListWebhooksQuery), responses((status = 200, body = http_core::PageOf<WebhookView>), (status = 403, description = "refused")))]
pub async fn list(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<ListWebhooksQuery>,
) -> Result<Json<Page<WebhookView>>, ApiError> {
    actor.require(Permission::LogList)?;
    let filter = text_filter(query.name.as_deref());
    let scope = query
        .scope
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "name",
        &["name", "id", "scope", "type"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let webhooks = state
        .webhooks
        .list(query.include_deleted)
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<WebhookView> = webhooks
        .into_iter()
        .map(WebhookView::from)
        .filter(|view| text_matches(&view.name, filter.as_deref()))
        .filter(|view| scope.is_none_or(|scope| view.scope == scope))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "id" => view.id.clone(),
        "scope" => view.scope.clone(),
        "type" => view.webhook_type.clone(),
        _ => view.name.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!("{} {}", view.name, view.webhook_type)
    })))
}

/// `POST /webhooks`.
///
/// # Errors
///
/// Returns `403` without log read permission and `422` for invalid input.
#[utoipa::path(post, path = "/api/v1/webhooks", operation_id = "createWebhook", request_body = WebhookRequest, responses((status = 201, body = WebhookView), (status = 403, description = "refused"), (status = 422, description = "validation")))]
pub async fn create(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<WebhookRequest>,
) -> Result<(StatusCode, Json<WebhookView>), ApiError> {
    actor.require(Permission::LogList)?;
    let webhook = state
        .webhooks
        .create(request.into_new()?)
        .await
        .map_err(ApiError::from)?;
    let draft = actor
        .audit()
        .draft(AuditEvent::AdminWebhookCreated, state.clock.now())
        .with_outcome(AuditOutcome::Success)
        .with_subject(domain_audit::AuditSubject::user(actor.user_id, None))
        .with_properties(serde_json::json!({
            "webhook": webhook.id().to_string(),
            "name": webhook.name(),
        }));
    state.audit.record(&draft).await.map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(webhook.into())))
}

/// `GET /webhooks/{id}`.
///
/// # Errors
///
/// Returns `403` without log read permission and `404` when absent.
#[utoipa::path(get, path = "/api/v1/webhooks/{id}", operation_id = "getWebhook", params(("id" = String, description = "The webhook id")), responses((status = 200, body = WebhookView), (status = 404, description = "not found")))]
pub async fn get(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<WebhookView>, ApiError> {
    actor.require(Permission::LogList)?;
    let webhook = state
        .webhooks
        .get(parse_id(&id)?)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(webhook.into()))
}

/// `PATCH /webhooks/{id}`.
///
/// # Errors
///
/// Returns `403` without log read permission, `404` when absent, and `422` for
/// invalid input.
#[utoipa::path(patch, path = "/api/v1/webhooks/{id}", operation_id = "updateWebhook", request_body = WebhookRequest, params(("id" = String, description = "The webhook id")), responses((status = 200, body = WebhookView), (status = 404, description = "not found"), (status = 422, description = "validation")))]
pub async fn update(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<WebhookRequest>,
) -> Result<Json<WebhookView>, ApiError> {
    actor.require(Permission::LogList)?;
    let id = parse_id(&id)?;
    let before = state.webhooks.get(id).await.map_err(ApiError::from)?;
    let webhook = state
        .webhooks
        .update(id, request.into_new()?)
        .await
        .map_err(ApiError::from)?;
    let changes = field_changes(&webhook_audit_json(&before), &webhook_audit_json(&webhook));
    if !changes.is_empty() {
        let draft = actor
            .audit()
            .draft(AuditEvent::AdminWebhookUpdated, state.clock.now())
            .with_outcome(AuditOutcome::Success)
            .with_subject(domain_audit::AuditSubject::user(actor.user_id, None))
            .with_changes(changes)
            .with_properties(serde_json::json!({
                "webhook": webhook.id().to_string(),
                "name": webhook.name(),
            }));
        state.audit.record(&draft).await.map_err(ApiError::from)?;
    }
    Ok(Json(webhook.into()))
}

/// `DELETE /webhooks/{id}`.
///
/// # Errors
///
/// Returns `403` without log read permission and `404` when absent.
#[utoipa::path(delete, path = "/api/v1/webhooks/{id}", operation_id = "deleteWebhook", params(("id" = String, description = "The webhook id")), responses((status = 204, description = "deleted"), (status = 404, description = "not found")))]
pub async fn remove(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::LogList)?;
    let id = parse_id(&id)?;
    let webhook = state.webhooks.get(id).await.map_err(ApiError::from)?;
    state.webhooks.delete(id).await.map_err(ApiError::from)?;
    let draft = actor
        .audit()
        .draft(AuditEvent::AdminWebhookDeleted, state.clock.now())
        .with_outcome(AuditOutcome::Success)
        .with_subject(domain_audit::AuditSubject::user(actor.user_id, None))
        .with_properties(serde_json::json!({
            "webhook": id.to_string(),
            "name": webhook.name(),
        }));
    state.audit.record(&draft).await.map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /webhooks/{id}/restore`.
///
/// # Errors
///
/// Returns `403` without log read permission and `404` when absent.
#[utoipa::path(post, path = "/api/v1/webhooks/{id}/restore", operation_id = "restoreWebhook", params(("id" = String, description = "The webhook id")), responses((status = 200, body = WebhookView), (status = 404, description = "not found")))]
pub async fn restore(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<WebhookView>, ApiError> {
    actor.require(Permission::LogList)?;
    let webhook = state
        .webhooks
        .restore(parse_id(&id)?)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(webhook.into()))
}

/// `POST /webhooks/{id}/replicate`.
///
/// # Errors
///
/// Returns `403` without log read permission and `404` when absent.
#[utoipa::path(post, path = "/api/v1/webhooks/{id}/replicate", operation_id = "replicateWebhook", params(("id" = String, description = "The webhook id")), responses((status = 201, body = WebhookView), (status = 404, description = "not found")))]
pub async fn replicate(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<(StatusCode, Json<WebhookView>), ApiError> {
    actor.require(Permission::LogList)?;
    let webhook = state
        .webhooks
        .replicate(parse_id(&id)?)
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(webhook.into())))
}

/// `POST /webhooks/{id}/test`.
///
/// # Errors
///
/// Returns `403` without log read permission and `404` when absent.
#[utoipa::path(post, path = "/api/v1/webhooks/{id}/test", operation_id = "testWebhook", params(("id" = String, description = "The webhook id")), responses((status = 202, body = DeliveryView), (status = 404, description = "not found")))]
pub async fn test_delivery(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<(StatusCode, Json<DeliveryView>), ApiError> {
    actor.require(Permission::LogList)?;
    let delivery = state
        .webhooks
        .test_delivery(parse_id(&id)?)
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::ACCEPTED, Json(delivery.into())))
}

/// `GET /webhooks/{id}/deliveries`.
///
/// # Errors
///
/// Returns `403` without log read permission.
#[utoipa::path(get, path = "/api/v1/webhooks/{id}/deliveries", operation_id = "listWebhookDeliveries", params(("id" = String, description = "The webhook id"), DeliveriesQuery), responses((status = 200, body = http_core::PageOf<DeliveryView>), (status = 403, description = "refused")))]
pub async fn list_deliveries(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<DeliveriesQuery>,
) -> Result<Json<Page<DeliveryView>>, ApiError> {
    actor.require(Permission::LogList)?;
    let filter = text_filter(query.event.as_deref());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "attempted_at",
        &["attempted_at", "event", "id"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let deliveries = state
        .webhooks
        .deliveries(parse_id(&id)?)
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<DeliveryView> = deliveries
        .into_iter()
        .map(DeliveryView::from)
        .filter(|view| text_matches(&view.event, filter.as_deref()))
        .filter(|view| query.success.is_none_or(|success| view.success == success))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "event" => view.event.clone(),
        "id" => view.id.clone(),
        _ => view.attempted_at.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(
        search.filter_and_paginate(views, |view| view.event.clone()),
    ))
}

fn webhook_audit_json(webhook: &Webhook) -> serde_json::Value {
    serde_json::json!({
        "name": webhook.name(),
        "description": webhook.description(),
        "endpoint": webhook.endpoint(),
        "events": webhook.events(),
        "type": webhook.webhook_type(),
        "payload_template": webhook.payload_template(),
        "headers": webhook.headers(),
        "secret": webhook.secret(),
        "scope": webhook.scope().as_str(),
        "server_id": webhook.server_id().map(|id| id.to_string()),
        "deleted": webhook.deleted_at().is_some(),
    })
}

fn parse_id(text: &str) -> Result<WebhookId, ApiError> {
    text.parse::<WebhookId>()
        .map_err(|_| ApiError::from(DomainError::validation("webhook", "not a uuid")))
}
