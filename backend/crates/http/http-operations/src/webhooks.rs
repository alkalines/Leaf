//! Webhook configuration, catalogs, test delivery, and history.

use app_operations::WebhookType;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use domain_access::Permission;
use domain_operations::{NewWebhook, Webhook, WebhookDelivery, WebhookId, WebhookScope};
use http_core::{Actor, ApiError, AppState};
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
        let scope = WebhookScope::parse(&self.scope).map_err(ApiError::from)?;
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
}

/// Query for the event catalog.
#[derive(Debug, Clone, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct EventsQuery {
    /// `global` or `server`.
    pub scope: Option<String>,
}

/// `GET /webhooks/types`.
///
/// # Errors
///
/// Returns `403` without log read permission.
#[utoipa::path(get, path = "/api/v1/webhooks/types", operation_id = "listWebhookTypes", responses((status = 200, body = Vec<WebhookTypeView>), (status = 403, description = "refused")))]
pub async fn list_types(
    actor: Actor,
    State(state): State<AppState>,
) -> Result<Json<Vec<WebhookTypeView>>, ApiError> {
    actor.require(Permission::LogList)?;
    Ok(Json(
        state
            .webhooks
            .types()
            .iter()
            .map(WebhookTypeView::from)
            .collect(),
    ))
}

/// `GET /webhooks/events`.
///
/// # Errors
///
/// Returns `403` without log read permission and `422` for an unknown scope.
#[utoipa::path(get, path = "/api/v1/webhooks/events", operation_id = "listWebhookEvents", params(EventsQuery), responses((status = 200, body = Vec<EventView>), (status = 403, description = "refused"), (status = 422, description = "validation")))]
pub async fn list_events(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<EventsQuery>,
) -> Result<Json<Vec<EventView>>, ApiError> {
    actor.require(Permission::LogList)?;
    let scope = match query.scope.as_deref() {
        Some(text) => WebhookScope::parse(text).map_err(ApiError::from)?,
        None => WebhookScope::Server,
    };
    Ok(Json(
        state
            .webhooks
            .events(scope)
            .iter()
            .map(|(name, label)| EventView {
                name: (*name).to_owned(),
                label: (*label).to_owned(),
            })
            .collect(),
    ))
}

/// `GET /webhooks`.
///
/// # Errors
///
/// Returns `403` without log read permission.
#[utoipa::path(get, path = "/api/v1/webhooks", operation_id = "listWebhooks", params(ListWebhooksQuery), responses((status = 200, body = Vec<WebhookView>), (status = 403, description = "refused")))]
pub async fn list(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<ListWebhooksQuery>,
) -> Result<Json<Vec<WebhookView>>, ApiError> {
    actor.require(Permission::LogList)?;
    let webhooks = state
        .webhooks
        .list(query.include_deleted)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(webhooks.into_iter().map(WebhookView::from).collect()))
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
    state
        .activity
        .record(
            actor.attach_token(
                app_operations::ActivityDraft::new(
                    "admin:webhook.create",
                    vec![app_operations::ActivitySubject::user(actor.user_id)],
                )
                .with_actor(actor.user_id)
                .with_properties(serde_json::json!({
                    "webhook": webhook.id().to_string(),
                    "name": webhook.name(),
                })),
            ),
        )
        .await
        .map_err(ApiError::from)?;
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
    state
        .activity
        .record_admin_change(
            actor.user_id,
            actor.access_token,
            "admin:webhook.update",
            app_operations::ActivitySubject::user(actor.user_id),
            &webhook_audit_json(&before),
            &webhook_audit_json(&webhook),
        )
        .await
        .map_err(ApiError::from)?;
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
    state
        .activity
        .record(
            actor.attach_token(
                app_operations::ActivityDraft::new(
                    "admin:webhook.delete",
                    vec![app_operations::ActivitySubject::user(actor.user_id)],
                )
                .with_actor(actor.user_id)
                .with_properties(serde_json::json!({
                    "webhook": id.to_string(),
                    "name": webhook.name(),
                })),
            ),
        )
        .await
        .map_err(ApiError::from)?;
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
#[utoipa::path(get, path = "/api/v1/webhooks/{id}/deliveries", operation_id = "listWebhookDeliveries", params(("id" = String, description = "The webhook id")), responses((status = 200, body = Vec<DeliveryView>), (status = 403, description = "refused")))]
pub async fn list_deliveries(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<DeliveryView>>, ApiError> {
    actor.require(Permission::LogList)?;
    let deliveries = state
        .webhooks
        .deliveries(parse_id(&id)?)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(
        deliveries.into_iter().map(DeliveryView::from).collect(),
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
