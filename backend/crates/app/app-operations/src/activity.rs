//! Activity recording and retention.

use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use async_trait::async_trait;
use domain_operations::{
    ActivityFilter, ActivityId, ActivityRecord, ActivityRepository, ActivitySubject,
    ActivitySubjectKind,
};
use domain_servers::Server;
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ApiKeyId, NodeId, ServerId, UserId};

use crate::webhooks::WebhookService;

/// A request to record one activity event.
#[derive(Debug, Clone)]
pub struct ActivityDraft {
    /// The event name, such as `server:rename`.
    pub event: String,
    /// The account that performed the action, when known.
    pub actor: Option<UserId>,
    /// The client address.
    pub ip: IpAddr,
    /// The optional description.
    pub description: Option<String>,
    /// Event-specific properties.
    pub properties: serde_json::Value,
    /// The API key the action came through, when any.
    pub access_token: Option<ApiKeyId>,
    /// The subjects the event concerns.
    pub subjects: Vec<ActivitySubject>,
}

impl ActivityDraft {
    /// Start a draft for `event` and `subjects`, with loopback and empty
    /// properties.
    #[must_use]
    pub fn new(event: impl Into<String>, subjects: Vec<ActivitySubject>) -> Self {
        Self {
            event: event.into(),
            actor: None,
            ip: IpAddr::V4(std::net::Ipv4Addr::LOCALHOST),
            description: None,
            properties: serde_json::Value::Null,
            access_token: None,
            subjects,
        }
    }

    /// Set the actor.
    #[must_use]
    pub fn with_actor(mut self, actor: UserId) -> Self {
        self.actor = Some(actor);
        self
    }

    /// Set the client address.
    #[must_use]
    pub fn with_ip(mut self, ip: IpAddr) -> Self {
        self.ip = ip;
        self
    }

    /// Set the description.
    #[must_use]
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Set the properties.
    #[must_use]
    pub fn with_properties(mut self, properties: serde_json::Value) -> Self {
        self.properties = properties;
        self
    }

    /// Set the access token.
    #[must_use]
    pub fn with_access_token(mut self, token: ApiKeyId) -> Self {
        self.access_token = Some(token);
        self
    }

    /// Set the access token when the action came through one.
    #[must_use]
    pub fn with_optional_access_token(mut self, token: Option<ApiKeyId>) -> Self {
        self.access_token = token;
        self
    }
}

/// The port services call to record activity.
#[async_trait]
pub trait ActivitySink: Send + Sync {
    /// Record one event.
    ///
    /// # Errors
    ///
    /// Propagates validation and storage failures.
    async fn record(&self, activity: ActivityDraft) -> Result<(), DomainError>;

    /// Record an administrative change with changed fields only and secret
    /// values redacted. Does nothing when nothing changed.
    ///
    /// # Errors
    ///
    /// Propagates validation and storage failures.
    async fn record_admin_change(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        event: &str,
        subject: ActivitySubject,
        before: &serde_json::Value,
        after: &serde_json::Value,
    ) -> Result<(), DomainError> {
        let Some(draft) = admin_change_draft(actor, access_token, event, subject, before, after)
        else {
            return Ok(());
        };
        self.record(draft).await
    }
}

/// Records, lists, and prunes append-only activity records.
pub struct ActivityService {
    repository: Arc<dyn ActivityRepository>,
    clock: Arc<dyn Clock>,
    hide_admin_activity: AtomicBool,
    webhooks: std::sync::OnceLock<Arc<WebhookService>>,
}

impl ActivityService {
    /// Build the service over its repository and clock.
    #[must_use]
    pub fn new(repository: Arc<dyn ActivityRepository>, clock: Arc<dyn Clock>) -> Self {
        Self {
            repository,
            clock,
            hide_admin_activity: AtomicBool::new(false),
            webhooks: std::sync::OnceLock::new(),
        }
    }

    /// Deliver matching webhooks when activity is recorded.
    ///
    /// The hook runs every delivery in the background, so a slow or failing
    /// endpoint never blocks or fails the action that recorded the activity.
    pub fn set_webhooks(&self, webhooks: Arc<WebhookService>) {
        let _ = self.webhooks.set(webhooks);
    }

    /// Whether server feeds hide administrator actions by non-owners.
    #[must_use]
    pub fn hide_admin_activity(&self) -> bool {
        self.hide_admin_activity.load(Ordering::SeqCst)
    }

    /// Set whether server feeds hide administrator actions.
    pub fn set_hide_admin_activity(&self, hide: bool) {
        self.hide_admin_activity.store(hide, Ordering::SeqCst);
    }

    /// Record a batch of daemon events for the reporting node.
    ///
    /// Only `server:` events for servers owned by `node` are kept. A missing
    /// IP defaults to loopback, and an unparseable timestamp is replaced by
    /// the current time while the reported value stays in properties.
    ///
    /// # Errors
    ///
    /// Propagates validation and storage failures.
    pub async fn ingest_node_events(
        &self,
        node: NodeId,
        servers: &[Server],
        events: Vec<NodeActivityEvent>,
    ) -> Result<usize, DomainError> {
        let mut stored = 0;
        for event in events {
            if !event.event.starts_with("server:") {
                continue;
            }
            let Some(server) = servers
                .iter()
                .find(|server| server.id() == event.server_id && server.node_id() == node)
            else {
                continue;
            };
            let mut properties = event.properties;
            let parsed = event
                .timestamp
                .as_deref()
                .map(str::parse::<jiff::Timestamp>);
            let at = if let Some(Ok(at)) = parsed {
                at
            } else {
                if let Some(reported) = &event.timestamp
                    && let Some(map) = properties.as_object_mut()
                {
                    map.insert(
                        "reported_timestamp".to_owned(),
                        serde_json::Value::String(reported.clone()),
                    );
                }
                self.clock.now()
            };
            let record = ActivityRecord::new(
                ActivityId::new(),
                event.event,
                at,
                event.actor,
                event.ip.unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST)),
                event.description,
                properties,
                None,
                vec![ActivitySubject::server(server.id())],
            )?;
            self.repository.append(&record).await?;
            self.notify_webhooks(&record);
            stored += 1;
        }
        Ok(stored)
    }

    /// Record an administrative change with changed fields only and secret
    /// values redacted. Returns `None` when nothing changed.
    ///
    /// # Errors
    ///
    /// Propagates validation and storage failures.
    pub async fn record_admin_change(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        event: &str,
        subject: ActivitySubject,
        before: &serde_json::Value,
        after: &serde_json::Value,
    ) -> Result<Option<ActivityRecord>, DomainError> {
        let Some(draft) = admin_change_draft(actor, access_token, event, subject, before, after)
        else {
            return Ok(None);
        };
        let record = self.record(draft).await?;
        Ok(Some(record))
    }

    /// Record one event at the current clock instant.
    ///
    /// # Errors
    ///
    /// Propagates validation and storage failures.
    pub async fn record(&self, draft: ActivityDraft) -> Result<ActivityRecord, DomainError> {
        let record = ActivityRecord::new(
            ActivityId::new(),
            draft.event,
            self.clock.now(),
            draft.actor,
            draft.ip,
            draft.description,
            draft.properties,
            draft.access_token,
            draft.subjects,
        )?;
        self.repository.append(&record).await?;
        self.notify_webhooks(&record);
        Ok(record)
    }

    fn notify_webhooks(&self, record: &ActivityRecord) {
        let Some(webhooks) = self.webhooks.get() else {
            return;
        };
        let server = record.subjects().iter().find_map(|subject| {
            if subject.kind() != ActivitySubjectKind::Server {
                return None;
            }
            subject.id().parse::<ServerId>().ok()
        });
        let event = record.event().to_owned();
        let properties = record.properties().clone();
        let webhooks = Arc::clone(webhooks);
        tokio::spawn(async move {
            let _ = webhooks.dispatch(&event, server, properties.clone()).await;
            let _ = webhooks
                .dispatch(
                    "activity.logged",
                    server,
                    serde_json::json!({ "event": event, "properties": properties }),
                )
                .await;
        });
    }

    /// List records matching `filter`, oldest first.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list(&self, filter: &ActivityFilter) -> Result<Vec<ActivityRecord>, DomainError> {
        self.repository.list(filter).await
    }

    /// Remove records older than `retention_days`, returning the count.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a non-positive retention and
    /// propagates storage failures.
    pub async fn prune(&self, retention_days: i64) -> Result<u64, DomainError> {
        if retention_days <= 0 {
            return Err(DomainError::validation(
                "activity_retention_days",
                "must be positive",
            ));
        }
        let cutoff =
            self.clock.now() - jiff::SignedDuration::from_hours(retention_days.saturating_mul(24));
        self.repository.prune_before(cutoff).await
    }
}

#[async_trait]
impl ActivitySink for ActivityService {
    async fn record(&self, activity: ActivityDraft) -> Result<(), DomainError> {
        ActivityService::record(self, activity).await.map(|_| ())
    }
}

/// One event reported by a node daemon.
#[derive(Debug, Clone)]
pub struct NodeActivityEvent {
    /// The event name.
    pub event: String,
    /// The server the event concerns.
    pub server_id: ServerId,
    /// The reported timestamp, when present.
    pub timestamp: Option<String>,
    /// The account that performed the action, when reported.
    pub actor: Option<UserId>,
    /// The reported client address, when present.
    pub ip: Option<IpAddr>,
    /// The optional description.
    pub description: Option<String>,
    /// Event-specific properties.
    pub properties: serde_json::Value,
}

const REDACTED: &str = "[redacted]";

fn is_secret_key(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    [
        "password",
        "secret",
        "token",
        "header",
        "endpoint",
        "configuration",
    ]
    .iter()
    .any(|needle| key.contains(needle))
}

fn redact(value: &serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Object(map) => serde_json::Value::Object(
            map.iter()
                .map(|(key, value)| {
                    if is_secret_key(key) {
                        (key.clone(), serde_json::Value::String(REDACTED.to_owned()))
                    } else {
                        (key.clone(), redact(value))
                    }
                })
                .collect(),
        ),
        serde_json::Value::Array(items) => {
            serde_json::Value::Array(items.iter().map(redact).collect())
        }
        other => other.clone(),
    }
}

fn changed_fields(
    before: &serde_json::Value,
    after: &serde_json::Value,
) -> serde_json::Map<String, serde_json::Value> {
    let empty = serde_json::Map::new();
    let before = before.as_object().unwrap_or(&empty);
    let after = after.as_object().unwrap_or(&empty);
    let mut changes = serde_json::Map::new();
    for key in before.keys().chain(after.keys()) {
        if changes.contains_key(key) {
            continue;
        }
        let old = before.get(key);
        let new = after.get(key);
        if old == new {
            continue;
        }
        if is_secret_key(key) {
            changes.insert(
                key.clone(),
                serde_json::json!({ "old": REDACTED, "new": REDACTED }),
            );
            continue;
        }
        let old = old.map_or(serde_json::Value::Null, redact);
        let new = new.map_or(serde_json::Value::Null, redact);
        changes.insert(key.clone(), serde_json::json!({ "old": old, "new": new }));
    }
    changes
}

fn admin_change_draft(
    actor: UserId,
    access_token: Option<ApiKeyId>,
    event: &str,
    subject: ActivitySubject,
    before: &serde_json::Value,
    after: &serde_json::Value,
) -> Option<ActivityDraft> {
    let changes = changed_fields(before, after);
    if changes.is_empty() {
        return None;
    }
    let mut draft = ActivityDraft::new(event, vec![subject])
        .with_actor(actor)
        .with_properties(serde_json::Value::Object(changes));
    if let Some(token) = access_token {
        draft = draft.with_access_token(token);
    }
    Some(draft)
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain_operations::WebhookScope;
    use domain_operations::fakes::InMemoryActivityRepository;
    use leaf_kernel::clock::FixedClock;

    fn service_at(at: &str) -> (ActivityService, Arc<InMemoryActivityRepository>) {
        let repository = Arc::new(InMemoryActivityRepository::default());
        let clock = Arc::new(FixedClock::new(at.parse().expect("valid instant")));
        let service = ActivityService::new(repository.clone(), clock);
        (service, repository)
    }

    #[tokio::test]
    async fn recording_carries_actor_ip_properties_token_and_subjects() {
        let (service, _) = service_at("2026-12-17T12:00:00Z");
        let actor = UserId::new();
        let server = leaf_kernel::id::ServerId::new();
        let token = ApiKeyId::new();
        let draft = ActivityDraft::new("server:rename", vec![ActivitySubject::server(server)])
            .with_actor(actor)
            .with_ip("10.0.0.5".parse().expect("valid ip"))
            .with_description("renamed")
            .with_properties(serde_json::json!({ "old": "a", "new": "b" }))
            .with_access_token(token);

        let record = service.record(draft).await.expect("recorded");

        assert_eq!(record.event(), "server:rename");
        assert_eq!(record.actor(), Some(actor));
        assert_eq!(record.ip(), "10.0.0.5".parse::<IpAddr>().expect("ip"));
        assert_eq!(record.description(), Some("renamed"));
        assert_eq!(record.properties()["new"], "b");
        assert_eq!(record.access_token(), Some(token));
        assert_eq!(record.subjects(), &[ActivitySubject::server(server)]);
    }

    #[tokio::test]
    async fn pruning_keeps_newer_records() {
        let (service, repository) = service_at("2026-12-17T12:00:00Z");
        let server = leaf_kernel::id::ServerId::new();
        let old = ActivityRecord::new(
            ActivityId::new(),
            "server:start".to_owned(),
            "2026-11-01T12:00:00Z".parse().expect("instant"),
            None,
            IpAddr::V4(std::net::Ipv4Addr::LOCALHOST),
            None,
            serde_json::Value::Null,
            None,
            vec![ActivitySubject::server(server)],
        )
        .expect("valid");
        repository.append(&old).await.expect("append old");
        service
            .record(ActivityDraft::new(
                "server:stop",
                vec![ActivitySubject::server(server)],
            ))
            .await
            .expect("recorded");

        let removed = service.prune(30).await.expect("pruned");

        assert_eq!(removed, 1);
        let remaining = service
            .list(&ActivityFilter::default())
            .await
            .expect("list");
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].event(), "server:stop");
    }

    fn server_on(node: NodeId) -> Server {
        Server::new(
            ServerId::new(),
            domain_servers::ServerOwner::User(UserId::new()),
            node,
            "srv".to_owned(),
            domain_servers::ServerKind::Container,
            domain_servers::ServerSpec::builder()
                .cores(1)
                .memory_mb(512)
                .disk_gb(10)
                .image("alpine")
                .build()
                .expect("valid spec"),
        )
        .expect("valid server")
    }

    #[tokio::test]
    async fn node_ingestion_keeps_only_owned_server_events_and_keeps_reported_timestamps() {
        let (service, _) = service_at("2026-12-17T12:00:00Z");
        let node = NodeId::new();
        let own = server_on(node);
        let foreign = server_on(NodeId::new());
        let events = vec![
            NodeActivityEvent {
                event: "server:file.write".to_owned(),
                server_id: own.id(),
                timestamp: Some("2026-12-01T00:00:00Z".to_owned()),
                actor: None,
                ip: None,
                description: None,
                properties: serde_json::json!({}),
            },
            NodeActivityEvent {
                event: "server:file.delete".to_owned(),
                server_id: foreign.id(),
                timestamp: None,
                actor: None,
                ip: None,
                description: None,
                properties: serde_json::json!({}),
            },
            NodeActivityEvent {
                event: "node:heartbeat".to_owned(),
                server_id: own.id(),
                timestamp: None,
                actor: None,
                ip: None,
                description: None,
                properties: serde_json::json!({}),
            },
            NodeActivityEvent {
                event: "server:file.read".to_owned(),
                server_id: own.id(),
                timestamp: Some("not a timestamp".to_owned()),
                actor: None,
                ip: None,
                description: None,
                properties: serde_json::json!({}),
            },
        ];

        let stored = service
            .ingest_node_events(node, &[own.clone(), foreign], events)
            .await
            .expect("ingested");

        assert_eq!(stored, 2);
        let records = service
            .list(&ActivityFilter::default())
            .await
            .expect("list");
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].event(), "server:file.write");
        assert_eq!(records[0].at().to_string(), "2026-12-01T00:00:00Z");
        assert_eq!(records[0].ip(), IpAddr::V4(Ipv4Addr::LOCALHOST));
        assert_eq!(records[1].event(), "server:file.read");
        assert_eq!(records[1].at().to_string(), "2026-12-17T12:00:00Z");
        assert_eq!(
            records[1].properties()["reported_timestamp"],
            "not a timestamp"
        );
    }

    #[tokio::test]
    async fn admin_changes_audit_only_changed_fields_and_redact_secrets() {
        let (service, _) = service_at("2026-12-17T12:00:00Z");
        let actor = UserId::new();
        let before = serde_json::json!({
            "memory": 1024,
            "password": "old-secret",
            "endpoint": "https://old.example",
        });
        let after = serde_json::json!({
            "memory": 2048,
            "password": "new-secret",
            "endpoint": "https://new.example",
        });

        let record = service
            .record_admin_change(
                actor,
                None,
                "admin:node.update",
                ActivitySubject::user(actor),
                &before,
                &after,
            )
            .await
            .expect("recorded")
            .expect("a change");

        assert_eq!(record.properties()["memory"]["old"], 1024);
        assert_eq!(record.properties()["memory"]["new"], 2048);
        assert_eq!(record.properties()["password"]["old"], "[redacted]");
        assert_eq!(record.properties()["password"]["new"], "[redacted]");
        assert_eq!(record.properties()["endpoint"]["new"], "[redacted]");

        let unchanged = service
            .record_admin_change(
                actor,
                None,
                "admin:node.update",
                ActivitySubject::user(actor),
                &after,
                &after,
            )
            .await
            .expect("checked");
        assert!(unchanged.is_none());
    }

    struct ChannelDispatcher {
        tx: tokio::sync::mpsc::UnboundedSender<(String, String)>,
        success: bool,
    }

    #[async_trait]
    impl crate::webhooks::WebhookDispatcher for ChannelDispatcher {
        async fn send(
            &self,
            endpoint: &str,
            _headers: &std::collections::BTreeMap<String, String>,
            body: Vec<u8>,
        ) -> crate::webhooks::SendOutcome {
            let _ = self.tx.send((
                endpoint.to_owned(),
                String::from_utf8_lossy(&body).into_owned(),
            ));
            crate::webhooks::SendOutcome {
                status: Some(if self.success { 204 } else { 500 }),
                success: self.success,
                error: (!self.success).then(|| "status 500".to_owned()),
            }
        }
    }

    fn webhooks_with_channel(
        success: bool,
    ) -> (
        Arc<WebhookService>,
        tokio::sync::mpsc::UnboundedReceiver<(String, String)>,
    ) {
        let repository = Arc::new(domain_operations::fakes::InMemoryWebhookRepository::default());
        let clock = Arc::new(FixedClock::new(
            "2026-12-17T12:00:00Z".parse().expect("instant"),
        ));
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let service = Arc::new(WebhookService::new(
            repository,
            clock,
            Arc::new(ChannelDispatcher { tx, success }),
        ));
        (service, rx)
    }

    async fn register_hook(
        service: &WebhookService,
        event: &str,
        scope: WebhookScope,
        server: Option<ServerId>,
        endpoint: &str,
    ) {
        service
            .create(domain_operations::NewWebhook {
                name: format!("hook-{event}"),
                description: None,
                endpoint: endpoint.to_owned(),
                events: vec![event.to_owned()],
                webhook_type: "generic".to_owned(),
                payload_template: None,
                headers: std::collections::BTreeMap::new(),
                secret: "s3cret".to_owned(),
                scope,
                server_id: server,
            })
            .await
            .expect("webhook created");
    }

    async fn next_attempt(
        rx: &mut tokio::sync::mpsc::UnboundedReceiver<(String, String)>,
    ) -> (String, String) {
        tokio::time::timeout(std::time::Duration::from_secs(2), rx.recv())
            .await
            .expect("a delivery attempt")
            .expect("the channel stays open")
    }

    #[tokio::test]
    async fn panel_activity_dispatches_the_event_and_activity_logged() {
        let (service, _) = service_at("2026-12-17T12:00:00Z");
        let (webhooks, mut rx) = webhooks_with_channel(true);
        let server = ServerId::new();
        register_hook(
            &webhooks,
            "server:power.start",
            WebhookScope::Server,
            Some(server),
            "https://start.example/hook",
        )
        .await;
        register_hook(
            &webhooks,
            "activity.logged",
            WebhookScope::Global,
            None,
            "https://logged.example/hook",
        )
        .await;
        register_hook(
            &webhooks,
            "server:power.stop",
            WebhookScope::Server,
            Some(server),
            "https://stop.example/hook",
        )
        .await;
        service.set_webhooks(webhooks);

        service
            .record(
                ActivityDraft::new("server:power.start", vec![ActivitySubject::server(server)])
                    .with_properties(serde_json::json!({ "force": true })),
            )
            .await
            .expect("recorded");

        let first = next_attempt(&mut rx).await;
        let second = next_attempt(&mut rx).await;
        let attempts = [first, second];
        assert!(attempts.iter().any(|(endpoint, body)| {
            endpoint == "https://start.example/hook"
                && body.contains("\"event\":\"server:power.start\"")
                && body.contains("\"force\":true")
        }));
        assert!(attempts.iter().any(|(endpoint, body)| {
            endpoint == "https://logged.example/hook"
                && body.contains("\"event\":\"activity.logged\"")
                && body.contains("\"event\":\"server:power.start\"")
        }));
        tokio::task::yield_now().await;
        assert!(rx.try_recv().is_err(), "the unwatched webhook is skipped");
    }

    #[tokio::test]
    async fn admin_change_dispatches_and_webhook_failure_does_not_fail_the_action() {
        let (service, repository) = service_at("2026-12-17T12:00:00Z");
        let (webhooks, mut rx) = webhooks_with_channel(false);
        let actor = UserId::new();
        register_hook(
            &webhooks,
            "admin:node.update",
            WebhookScope::Global,
            None,
            "https://admin.example/hook",
        )
        .await;
        service.set_webhooks(webhooks);

        let record = service
            .record_admin_change(
                actor,
                None,
                "admin:node.update",
                ActivitySubject::user(actor),
                &serde_json::json!({ "memory": 1024 }),
                &serde_json::json!({ "memory": 2048 }),
            )
            .await
            .expect("the failed webhook does not fail the action")
            .expect("a change");

        let (endpoint, body) = next_attempt(&mut rx).await;
        assert_eq!(endpoint, "https://admin.example/hook");
        assert!(body.contains("\"new\":2048"));
        assert!(body.contains("\"old\":1024"));
        assert_eq!(
            repository
                .list(&ActivityFilter::default())
                .await
                .expect("list")
                .len(),
            1
        );
        assert_eq!(record.event(), "admin:node.update");
    }

    #[tokio::test]
    async fn daemon_ingestion_dispatches_a_matching_server_webhook() {
        let (service, _) = service_at("2026-12-17T12:00:00Z");
        let (webhooks, mut rx) = webhooks_with_channel(true);
        let node = NodeId::new();
        let server = server_on(node);
        register_hook(
            &webhooks,
            "server:file.delete",
            WebhookScope::Server,
            Some(server.id()),
            "https://files.example/hook",
        )
        .await;
        service.set_webhooks(webhooks);

        service
            .ingest_node_events(
                node,
                std::slice::from_ref(&server),
                vec![NodeActivityEvent {
                    event: "server:file.delete".to_owned(),
                    server_id: server.id(),
                    timestamp: None,
                    actor: None,
                    ip: None,
                    description: None,
                    properties: serde_json::json!({ "path": "/world" }),
                }],
            )
            .await
            .expect("ingested");

        let (endpoint, body) = next_attempt(&mut rx).await;
        assert_eq!(endpoint, "https://files.example/hook");
        assert!(body.contains("\"event\":\"server:file.delete\""));
        assert!(body.contains("\"path\":\"/world\""));
    }
}
