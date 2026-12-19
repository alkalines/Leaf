//! `PgWebhookRepository`: webhook configurations and deliveries in Postgres.

use std::collections::BTreeMap;

use async_trait::async_trait;
use db_entities::webhook::{configuration as webhook, webhook_delivery};
use domain_audit::EventScope;
use domain_operations::{
    NewWebhook, Webhook, WebhookDelivery, WebhookDeliveryId, WebhookId, WebhookRepository,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::ServerId;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder, Set,
};

use crate::timestamp::{from_db, to_db};

/// Stores webhook configurations and deliveries in Postgres.
#[derive(Debug, Clone)]
pub struct PgWebhookRepository {
    connection: DatabaseConnection,
}

impl PgWebhookRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl WebhookRepository for PgWebhookRepository {
    async fn create(&self, webhook: &Webhook) -> Result<(), DomainError> {
        let model = to_active(webhook);
        model
            .insert(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn update(&self, webhook: &Webhook) -> Result<(), DomainError> {
        let model: webhook::ActiveModel = to_active(webhook);
        model
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn find(&self, id: WebhookId) -> Result<Option<Webhook>, DomainError> {
        webhook::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .map(row_to_webhook)
            .transpose()
    }

    async fn list(&self, include_deleted: bool) -> Result<Vec<Webhook>, DomainError> {
        let mut query = webhook::Entity::find().order_by_asc(webhook::Column::Name);
        if !include_deleted {
            query = query.filter(webhook::Column::DeletedAt.is_null());
        }
        query
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .into_iter()
            .map(row_to_webhook)
            .collect()
    }

    async fn record_delivery(&self, delivery: &WebhookDelivery) -> Result<(), DomainError> {
        webhook_delivery::ActiveModel {
            id: Set(delivery.id.as_uuid()),
            webhook_id: Set(delivery.webhook_id.as_uuid()),
            event: Set(delivery.event.clone()),
            endpoint_host: Set(delivery.endpoint_host.clone()),
            payload: Set(delivery.payload.clone()),
            success: Set(delivery.success),
            status: Set(delivery.status.map(i32::from)),
            error: Set(delivery.error.clone()),
            attempted_at: Set(to_db(delivery.attempted_at)),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn list_deliveries(
        &self,
        webhook_id: WebhookId,
    ) -> Result<Vec<WebhookDelivery>, DomainError> {
        let rows = webhook_delivery::Entity::find()
            .filter(webhook_delivery::Column::WebhookId.eq(webhook_id.as_uuid()))
            .order_by_asc(webhook_delivery::Column::AttemptedAt)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(rows
            .into_iter()
            .map(|row| WebhookDelivery {
                id: WebhookDeliveryId::from_uuid(row.id),
                webhook_id: WebhookId::from_uuid(row.webhook_id),
                event: row.event,
                endpoint_host: row.endpoint_host,
                payload: row.payload,
                success: row.success,
                status: row.status.and_then(|status| u16::try_from(status).ok()),
                error: row.error,
                attempted_at: from_db(row.attempted_at),
            })
            .collect())
    }

    async fn prune_deliveries(&self, cutoff: jiff::Timestamp) -> Result<u64, DomainError> {
        let result = webhook_delivery::Entity::delete_many()
            .filter(webhook_delivery::Column::AttemptedAt.lt(to_db(cutoff)))
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(result.rows_affected)
    }
}

fn to_active(webhook: &Webhook) -> webhook::ActiveModel {
    webhook::ActiveModel {
        id: Set(webhook.id().as_uuid()),
        name: Set(webhook.name().to_owned()),
        description: Set(webhook.description().map(str::to_owned)),
        endpoint: Set(webhook.endpoint().to_owned()),
        events: Set(serde_json::to_value(webhook.events()).unwrap_or(serde_json::Value::Null)),
        webhook_type: Set(webhook.webhook_type().to_owned()),
        payload_template: Set(webhook.payload_template().map(str::to_owned)),
        headers: Set(serde_json::to_value(webhook.headers()).unwrap_or(serde_json::Value::Null)),
        secret: Set(webhook.secret().to_owned()),
        scope: Set(webhook.scope().as_str().to_owned()),
        server_id: Set(webhook.server_id().map(|id| id.as_uuid())),
        deleted_at: Set(webhook.deleted_at().map(to_db)),
    }
}

fn row_to_webhook(row: webhook::Model) -> Result<Webhook, DomainError> {
    let events: Vec<String> = serde_json::from_value(row.events)
        .map_err(|_| DomainError::validation("events", "malformed stored events"))?;
    let headers: BTreeMap<String, String> = serde_json::from_value(row.headers)
        .map_err(|_| DomainError::validation("headers", "malformed stored headers"))?;
    let scope: EventScope = row.scope.parse()?;
    let mut webhook = Webhook::new(
        WebhookId::from_uuid(row.id),
        NewWebhook {
            name: row.name,
            description: row.description,
            endpoint: row.endpoint,
            events,
            webhook_type: row.webhook_type,
            payload_template: row.payload_template,
            headers,
            secret: row.secret,
            scope,
            server_id: row.server_id.map(ServerId::from_uuid),
        },
    )?;
    if let Some(at) = row.deleted_at {
        webhook.delete(from_db(at));
    }
    Ok(webhook)
}
