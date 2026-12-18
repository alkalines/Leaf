//! Webhook configurations, deliveries, catalogs, and the repository port.

use std::collections::BTreeMap;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::ServerId;
use serde::{Deserialize, Serialize};

use crate::task::{WebhookDeliveryId, WebhookId};

/// The events a server-scoped webhook may watch.
pub const SERVER_EVENTS: &[(&str, &str)] = &[
    ("server:create", "Server created"),
    ("server:delete", "Server deleted"),
    ("server:rebuild", "Server rebuilt"),
    ("server:clone", "Server cloned"),
    ("server:lock", "Server locked"),
    ("server:unlock", "Server unlocked"),
    ("server:archive", "Server archived"),
    ("server:rescue.enable", "Rescue mode enabled"),
    ("server:rescue.disable", "Rescue mode disabled"),
    ("server:power.start", "Server started"),
    ("server:power.stop", "Server stopped"),
    ("server:power.restart", "Server restarted"),
    ("server:power.kill", "Server killed"),
    ("server:command", "Console command sent"),
    ("server:file.write", "File written"),
    ("server:file.delete", "File deleted"),
    ("server:file.read", "File read"),
    ("server:install.complete", "Server installed"),
    ("server:install.fail", "Server install failed"),
    ("server:reinstall.complete", "Server reinstalled"),
    ("server:rename", "Server renamed"),
    ("server:image.update", "Server image updated"),
    ("server:hostname.update", "Server hostname updated"),
    (
        "server:root_password.update",
        "Server root password updated",
    ),
    ("server:notes.update", "Server notes updated"),
    ("server:advanced.update", "Server advanced settings updated"),
    ("server:startup.update", "Startup updated"),
    ("server:settings.update", "Settings updated"),
    ("server:egg.change", "Server egg changed"),
    ("server:transfer.start", "Server transfer started"),
    ("server:transfer.complete", "Server transfer completed"),
    ("server:transfer.fail", "Server transfer failed"),
    ("server:transfer.cancel", "Server transfer cancelled"),
    ("server:migrate.complete", "Server migration completed"),
    ("server:migrate.fail", "Server migration failed"),
    ("server:vnc.keymap", "VNC keymap updated"),
    ("server:vnc.password", "VNC password updated"),
    ("backup:create", "Backup created"),
    ("backup:complete", "Backup completed"),
    ("backup:fail", "Backup failed"),
    ("backup:restore", "Backup restored"),
    ("backup:delete", "Backup deleted"),
    ("backup:rename", "Backup renamed"),
    ("backup:lock", "Backup locked"),
    ("backup:unlock", "Backup unlocked"),
    ("server:subuser.create", "Subuser added"),
    ("server:subuser.update", "Subuser updated"),
    ("server:subuser.delete", "Subuser removed"),
    ("server:schedule.create", "Schedule created"),
    ("server:schedule.update", "Schedule updated"),
    ("server:schedule.delete", "Schedule deleted"),
    ("server:schedule.execute", "Schedule executed"),
    ("server:schedule.task.create", "Schedule task created"),
    ("server:schedule.task.update", "Schedule task updated"),
    ("server:schedule.task.delete", "Schedule task deleted"),
    ("server:allocation.create", "Allocation created"),
    ("server:allocation.update", "Allocation updated"),
    ("server:allocation.delete", "Allocation deleted"),
    ("server:database.create", "Database created"),
    ("server:database.rotate", "Database password rotated"),
    ("server:database.delete", "Database deleted"),
    ("server:sftp.deny", "SFTP access denied"),
    ("server:file.list", "Files listed"),
    ("server:file.search", "Files searched"),
    ("server:file.create", "File created"),
    ("server:file.rename", "File renamed"),
    ("server:file.copy", "File copied"),
    ("server:file.chmod", "File permissions changed"),
    ("server:file.compress", "Files compressed"),
    ("server:file.decompress", "Files decompressed"),
    ("server:file.pull", "File pulled"),
    ("server:file.download", "File downloaded"),
    ("server:file.upload", "File uploaded"),
    ("server:reinstall", "Server reinstall started"),
    ("server:resize", "Server resized"),
    ("server:plan.update", "Server plan updated"),
    ("server:migrate", "Server migrated"),
    ("server:disk.migrate", "Server disk migrated"),
    ("server:template.create", "Server template created"),
    ("server:iso.attach", "ISO attached"),
    ("server:iso.detach", "ISO detached"),
    ("server:self_shutdown.update", "Self shutdown updated"),
    ("server:suspend", "Server suspended"),
    ("server:unsuspend", "Server unsuspended"),
    ("server:description.update", "Server description updated"),
    ("server:icon.update", "Server icon updated"),
    ("server:icon.delete", "Server icon deleted"),
    ("server:transfer", "Server transferred"),
    ("server:transfer.batch", "Server batch transfer"),
    (
        "server:transfer.batch.cancel",
        "Server batch transfer cancelled",
    ),
    ("server:database.backup", "Database backed up"),
    ("backup:skip", "Backup skipped"),
    ("backup:download", "Backup downloaded"),
    ("backup:restore.complete", "Backup restore completed"),
    ("backup:restore.fail", "Backup restore failed"),
];

/// The events a global webhook may watch.
pub const GLOBAL_EVENTS: &[(&str, &str)] = &[
    ("activity.logged", "Activity logged"),
    ("admin:node.update", "Node updated"),
    ("server:create", "Server created"),
    ("server:delete", "Server deleted"),
    ("server:rebuild", "Server rebuilt"),
    ("server:clone", "Server cloned"),
    ("server:lock", "Server locked"),
    ("server:unlock", "Server unlocked"),
    ("server:archive", "Server archived"),
    ("server:rescue.enable", "Rescue mode enabled"),
    ("server:rescue.disable", "Rescue mode disabled"),
    ("server:power.start", "Server started"),
    ("server:power.stop", "Server stopped"),
    ("server:power.restart", "Server restarted"),
    ("server:power.kill", "Server killed"),
    ("server:command", "Console command sent"),
    ("server:file.write", "File written"),
    ("server:file.delete", "File deleted"),
    ("server:file.read", "File read"),
    ("server:install.complete", "Server installed"),
    ("server:install.fail", "Server install failed"),
    ("server:reinstall.complete", "Server reinstalled"),
    ("server:rename", "Server renamed"),
    ("server:image.update", "Server image updated"),
    ("server:hostname.update", "Server hostname updated"),
    (
        "server:root_password.update",
        "Server root password updated",
    ),
    ("server:notes.update", "Server notes updated"),
    ("server:advanced.update", "Server advanced settings updated"),
    ("server:startup.update", "Startup updated"),
    ("server:settings.update", "Settings updated"),
    ("server:egg.change", "Server egg changed"),
    ("server:transfer.start", "Server transfer started"),
    ("server:transfer.complete", "Server transfer completed"),
    ("server:transfer.fail", "Server transfer failed"),
    ("server:transfer.cancel", "Server transfer cancelled"),
    ("server:migrate.complete", "Server migration completed"),
    ("server:migrate.fail", "Server migration failed"),
    ("server:vnc.keymap", "VNC keymap updated"),
    ("server:vnc.password", "VNC password updated"),
    ("backup:create", "Backup created"),
    ("backup:complete", "Backup completed"),
    ("backup:fail", "Backup failed"),
    ("backup:restore", "Backup restored"),
    ("backup:delete", "Backup deleted"),
    ("backup:rename", "Backup renamed"),
    ("backup:lock", "Backup locked"),
    ("backup:unlock", "Backup unlocked"),
    ("server:subuser.create", "Subuser added"),
    ("server:subuser.update", "Subuser updated"),
    ("server:subuser.delete", "Subuser removed"),
    ("server:schedule.create", "Schedule created"),
    ("server:schedule.update", "Schedule updated"),
    ("server:schedule.delete", "Schedule deleted"),
    ("server:schedule.execute", "Schedule executed"),
    ("server:schedule.task.create", "Schedule task created"),
    ("server:schedule.task.update", "Schedule task updated"),
    ("server:schedule.task.delete", "Schedule task deleted"),
    ("server:allocation.create", "Allocation created"),
    ("server:allocation.update", "Allocation updated"),
    ("server:allocation.delete", "Allocation deleted"),
    ("server:database.create", "Database created"),
    ("server:database.rotate", "Database password rotated"),
    ("server:database.delete", "Database deleted"),
    ("server:sftp.deny", "SFTP access denied"),
    ("server:file.list", "Files listed"),
    ("server:file.search", "Files searched"),
    ("server:file.create", "File created"),
    ("server:file.rename", "File renamed"),
    ("server:file.copy", "File copied"),
    ("server:file.chmod", "File permissions changed"),
    ("server:file.compress", "Files compressed"),
    ("server:file.decompress", "Files decompressed"),
    ("server:file.pull", "File pulled"),
    ("server:file.download", "File downloaded"),
    ("server:file.upload", "File uploaded"),
    ("server:reinstall", "Server reinstall started"),
    ("server:resize", "Server resized"),
    ("server:plan.update", "Server plan updated"),
    ("server:migrate", "Server migrated"),
    ("server:disk.migrate", "Server disk migrated"),
    ("server:template.create", "Server template created"),
    ("server:iso.attach", "ISO attached"),
    ("server:iso.detach", "ISO detached"),
    ("server:self_shutdown.update", "Self shutdown updated"),
    ("server:suspend", "Server suspended"),
    ("server:unsuspend", "Server unsuspended"),
    ("server:description.update", "Server description updated"),
    ("server:icon.update", "Server icon updated"),
    ("server:icon.delete", "Server icon deleted"),
    ("server:transfer", "Server transferred"),
    ("server:transfer.batch", "Server batch transfer"),
    (
        "server:transfer.batch.cancel",
        "Server batch transfer cancelled",
    ),
    ("server:database.backup", "Database backed up"),
    ("backup:skip", "Backup skipped"),
    ("backup:download", "Backup downloaded"),
    ("backup:restore.complete", "Backup restore completed"),
    ("backup:restore.fail", "Backup restore failed"),
];

/// Whether a webhook watches one server or the whole panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebhookScope {
    /// The whole panel.
    Global,
    /// One server.
    Server,
}

impl WebhookScope {
    /// The wire and storage form.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Global => "global",
            Self::Server => "server",
        }
    }

    /// Parse the wire form.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unknown scope.
    pub fn parse(text: &str) -> Result<Self, DomainError> {
        match text {
            "global" => Ok(Self::Global),
            "server" => Ok(Self::Server),
            other => Err(DomainError::validation(
                "scope",
                format!("unknown scope `{other}`"),
            )),
        }
    }

    /// The events a webhook of this scope may watch.
    #[must_use]
    pub fn catalog(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Global => GLOBAL_EVENTS,
            Self::Server => SERVER_EVENTS,
        }
    }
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
    scope: WebhookScope,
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
    pub scope: WebhookScope,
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
        if new.events.is_empty() {
            return Err(DomainError::validation("events", "at least one required"));
        }
        for event in &new.events {
            if !new.scope.catalog().iter().any(|(name, _)| name == event) {
                return Err(DomainError::validation(
                    "events",
                    format!("unknown event `{event}` for scope"),
                ));
            }
        }
        for (key, value) in &new.headers {
            if key.contains(['\r', '\n']) || value.contains(['\r', '\n']) {
                return Err(DomainError::validation("headers", "line break"));
            }
        }
        match (new.scope, new.server_id) {
            (WebhookScope::Server, None) => {
                return Err(DomainError::validation(
                    "server_id",
                    "required for server scope",
                ));
            }
            (WebhookScope::Global, Some(_)) => {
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
    pub fn scope(&self) -> WebhookScope {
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
            WebhookScope::Global => true,
            WebhookScope::Server => self.server_id.is_some() && self.server_id == server,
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
        "backup:create",
        "backup:complete",
        "backup:fail",
        "backup:restore",
        "server:command",
        "server:schedule.task.create",
        "server:schedule.task.update",
        "server:schedule.task.delete",
        "server:rename",
        "server:image.update",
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
        for event in EMITTED {
            assert!(
                SERVER_EVENTS.iter().any(|(name, _)| name == event),
                "server catalog misses {event}"
            );
            assert!(
                GLOBAL_EVENTS.iter().any(|(name, _)| name == event),
                "global catalog misses {event}"
            );
        }
        assert!(
            !GLOBAL_EVENTS
                .iter()
                .any(|(name, _)| *name == "server:backup.complete"),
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
                scope: WebhookScope::Server,
                server_id: Some(ServerId::new()),
            },
        )
        .expect("the server catalog accepts every emitted event");
        assert_eq!(webhook.events().len(), EMITTED.len());
    }
}
