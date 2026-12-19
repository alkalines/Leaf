//! Webhook configurations, deliveries, catalogs, and the repository port.

use std::collections::BTreeMap;

use async_trait::async_trait;
use domain_audit::{EventScope, parse_webhook_events};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::ServerId;
use serde::{Deserialize, Serialize};

use crate::task::{WebhookDeliveryId, WebhookId};

/// The events a webhook of `scope` may watch, as wire name and label.
#[must_use]
pub fn event_catalog(scope: EventScope) -> Vec<(String, String)> {
    scope
        .catalog()
        .into_iter()
        .map(|event| (event.as_str().to_owned(), event.label()))
        .collect()
}

/// One webhook configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[expect(
    clippy::struct_field_names,
    reason = "webhook_type names the registry type and is part of the API contract"
)]
pub struct Webhook {
    id: WebhookId,
    name: String,
    description: Option<String>,
    endpoint: String,
    events: Vec<String>,
    webhook_type: String,
    payload_template: Option<String>,
    headers: BTreeMap<String, String>,
    secret: String,
    scope: EventScope,
    server_id: Option<ServerId>,
    deleted_at: Option<jiff::Timestamp>,
}

/// The fields needed to build a webhook configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewWebhook {
    /// The display name.
    pub name: String,
    /// The optional description.
    pub description: Option<String>,
    /// The endpoint URL.
    pub endpoint: String,
    /// The watched events.
    pub events: Vec<String>,
    /// The registered type name.
    pub webhook_type: String,
    /// The optional payload template.
    pub payload_template: Option<String>,
    /// Extra request headers.
    pub headers: BTreeMap<String, String>,
    /// The signing secret.
    pub secret: String,
    /// The scope.
    pub scope: EventScope,
    /// The server for a server-scoped webhook.
    pub server_id: Option<ServerId>,
}

impl Webhook {
    /// Build and validate a webhook configuration.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank name, non-http endpoint,
    /// line breaks in headers, empty events, unknown events for the scope, or
    /// a scope/server mismatch.
    pub fn new(id: WebhookId, new: NewWebhook) -> Result<Self, DomainError> {
        if new.name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        let endpoint = new.endpoint.trim();
        if !(endpoint.starts_with("http://") || endpoint.starts_with("https://")) {
            return Err(DomainError::validation("endpoint", "must be http or https"));
        }
        parse_webhook_events(new.scope, &new.events)?;
        for (key, value) in &new.headers {
            if key.contains(['\r', '\n']) || value.contains(['\r', '\n']) {
                return Err(DomainError::validation("headers", "line break"));
            }
        }
        match (new.scope, new.server_id) {
            (EventScope::Server, None) => {
                return Err(DomainError::validation(
                    "server_id",
                    "required for server scope",
                ));
            }
            (EventScope::Global, Some(_)) => {
                return Err(DomainError::validation(
                    "server_id",
                    "must be absent for global scope",
                ));
            }
            _ => {}
        }
        if new.secret.trim().is_empty() {
            return Err(DomainError::validation("secret", "blank"));
        }
        Ok(Self {
            id,
            name: new.name,
            description: new.description,
            endpoint: endpoint.to_owned(),
            events: new.events,
            webhook_type: new.webhook_type,
            payload_template: new.payload_template,
            headers: new.headers,
            secret: new.secret,
            scope: new.scope,
            server_id: new.server_id,
            deleted_at: None,
        })
    }

    /// The configuration id.
    #[must_use]
    pub fn id(&self) -> WebhookId {
        self.id
    }
    /// The display name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
    /// The optional description.
    #[must_use]
    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }
    /// The endpoint URL.
    #[must_use]
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }
    /// The watched events.
    #[must_use]
    pub fn events(&self) -> &[String] {
        &self.events
    }
    /// The registered type name.
    #[must_use]
    pub fn webhook_type(&self) -> &str {
        &self.webhook_type
    }
    /// The optional payload template.
    #[must_use]
    pub fn payload_template(&self) -> Option<&str> {
        self.payload_template.as_deref()
    }
    /// Extra request headers.
    #[must_use]
    pub fn headers(&self) -> &BTreeMap<String, String> {
        &self.headers
    }
    /// The signing secret.
    #[must_use]
    pub fn secret(&self) -> &str {
        &self.secret
    }
    /// The scope.
    #[must_use]
    pub fn scope(&self) -> EventScope {
        self.scope
    }
    /// The server for a server-scoped webhook.
    #[must_use]
    pub fn server_id(&self) -> Option<ServerId> {
        self.server_id
    }
    /// When the configuration was soft-deleted.
    #[must_use]
    pub fn deleted_at(&self) -> Option<jiff::Timestamp> {
        self.deleted_at
    }

    /// Whether this webhook watches `event` for `server`.
    #[must_use]
    pub fn watches(&self, event: &str, server: Option<ServerId>) -> bool {
        if self.deleted_at.is_some() || !self.events.iter().any(|name| name == event) {
            return false;
        }
        match self.scope {
            EventScope::Global => true,
            EventScope::Server => self.server_id.is_some() && self.server_id == server,
        }
    }

    /// Soft-delete the configuration, keeping its history.
    pub fn delete(&mut self, at: jiff::Timestamp) {
        self.deleted_at = Some(at);
    }

    /// Restore a soft-deleted configuration.
    pub fn restore(&mut self) {
        self.deleted_at = None;
    }

    /// Apply replacement fields while preserving the id and deletion state.
    ///
    /// # Errors
    ///
    /// Returns the validation error from [`Webhook::new`].
    pub fn update(&mut self, new: NewWebhook) -> Result<(), DomainError> {
        let deleted_at = self.deleted_at;
        *self = Self::new(self.id, new)?;
        self.deleted_at = deleted_at;
        Ok(())
    }
}

/// One delivery attempt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebhookDelivery {
    /// The delivery id.
    pub id: WebhookDeliveryId,
    /// The webhook configuration id.
    pub webhook_id: WebhookId,
    /// The event delivered.
    pub event: String,
    /// The endpoint host (never the path or query).
    pub endpoint_host: String,
    /// The delivered payload.
    pub payload: serde_json::Value,
    /// Whether the attempt succeeded.
    pub success: bool,
    /// The HTTP status, when received.
    pub status: Option<u16>,
    /// The failure reason, when failed.
    pub error: Option<String>,
    /// When the attempt ran.
    pub attempted_at: jiff::Timestamp,
}

/// Storage for webhook configurations and deliveries.
#[async_trait]
pub trait WebhookRepository: Send + Sync {
    /// Store a new configuration.
    async fn create(&self, webhook: &Webhook) -> Result<(), DomainError>;
    /// Replace an existing configuration.
    async fn update(&self, webhook: &Webhook) -> Result<(), DomainError>;
    /// Find a configuration, including soft-deleted ones.
    async fn find(&self, id: WebhookId) -> Result<Option<Webhook>, DomainError>;
    /// List configurations, including soft-deleted ones when requested.
    async fn list(&self, include_deleted: bool) -> Result<Vec<Webhook>, DomainError>;
    /// Record a delivery attempt.
    async fn record_delivery(&self, delivery: &WebhookDelivery) -> Result<(), DomainError>;
    /// List deliveries for a configuration, oldest first.
    async fn list_deliveries(
        &self,
        webhook_id: WebhookId,
    ) -> Result<Vec<WebhookDelivery>, DomainError>;
    /// Remove deliveries attempted before `cutoff`.
    async fn prune_deliveries(&self, cutoff: jiff::Timestamp) -> Result<u64, DomainError>;
}

/// The host of an endpoint URL, without path or query.
#[must_use]
pub fn endpoint_host(endpoint: &str) -> String {
    endpoint
        .split_once("://")
        .map_or(endpoint, |(_, rest)| rest)
        .split('/')
        .next()
        .unwrap_or(endpoint)
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const EMITTED: &[&str] = &[
        "server:backup.create",
        "server:backup.complete",
        "server:backup.fail",
        "server:backup.restore",
        "server:console.command",
        "server:task.create",
        "server:task.update",
        "server:task.delete",
        "server:startup.update",
        "server:allocation.create",
        "server:allocation.update",
        "server:allocation.delete",
        "server:database.create",
        "server:database.rotate",
        "server:database.delete",
    ];

    #[test]
    fn catalogs_include_the_emitted_events() {
        let server = event_catalog(EventScope::Server);
        let global = event_catalog(EventScope::Global);
        for event in EMITTED {
            assert!(
                server.iter().any(|(name, _)| name == event),
                "server catalog misses {event}"
            );
            assert!(
                global.iter().any(|(name, _)| name == event),
                "global catalog misses {event}"
            );
        }
        assert!(
            !global
                .iter()
                .any(|(name, _)| name == "server:backup.complete.never"),
            "the global catalog lists an event that is never emitted"
        );
    }

    #[test]
    fn a_server_webhook_accepts_every_emitted_event() {
        let webhook = Webhook::new(
            WebhookId::new(),
            NewWebhook {
                name: "all".to_owned(),
                description: None,
                endpoint: "https://example.com/hook".to_owned(),
                events: EMITTED.iter().map(|event| (*event).to_owned()).collect(),
                webhook_type: "generic".to_owned(),
                payload_template: None,
                headers: BTreeMap::new(),
                secret: "secret".to_owned(),
                scope: EventScope::Server,
                server_id: Some(ServerId::new()),
            },
        )
        .expect("the server catalog accepts every emitted event");
        assert_eq!(webhook.events().len(), EMITTED.len());
    }

    #[test]
    fn a_global_webhook_rejects_a_server_only_event() {
        let error = Webhook::new(
            WebhookId::new(),
            NewWebhook {
                name: "bad".to_owned(),
                description: None,
                endpoint: "https://example.com/hook".to_owned(),
                events: vec!["not.an.event".to_owned()],
                webhook_type: "generic".to_owned(),
                payload_template: None,
                headers: BTreeMap::new(),
                secret: "secret".to_owned(),
                scope: EventScope::Global,
                server_id: None,
            },
        )
        .expect_err("unknown event rejected");
        assert!(matches!(error, DomainError::Validation { .. }));
    }
}
