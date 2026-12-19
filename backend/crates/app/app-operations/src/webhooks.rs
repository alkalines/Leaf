//! Webhook configuration, catalogs, delivery, signing, and retries.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use domain_audit::{
    ActivityDraft, ActivityEntry, AuditDraft, AuditEntry, AuditSink, AuditTransaction, EventScope,
};
use domain_extensions::{ExtensionPointRegistry, WebhookTypeDefinition};
use domain_operations::{
    NewWebhook, Webhook, WebhookDelivery, WebhookDeliveryId, WebhookId, WebhookRepository,
    endpoint_host, event_catalog,
};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::ServerId;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebhookType {
    /// The type name.
    pub name: String,
    /// The optional payload template.
    pub payload_template: Option<String>,
    /// How many delivery attempts the type allows.
    pub max_retries: u32,
}

impl WebhookType {
    /// Convert an extension point declaration into a webhook type.
    #[must_use]
    pub fn from_extension(definition: WebhookTypeDefinition) -> Self {
        Self {
            name: definition.name,
            payload_template: definition.payload_template,
            max_retries: definition.max_retries,
        }
    }
}

/// What a dispatcher returns for one attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendOutcome {
    /// The HTTP status, when a response arrived.
    pub status: Option<u16>,
    /// Whether the delivery succeeded.
    pub success: bool,
    /// The failure reason, when it failed.
    pub error: Option<String>,
}

/// The transport that sends one webhook request.
#[async_trait]
pub trait WebhookDispatcher: Send + Sync {
    /// Send one attempt.
    async fn send(
        &self,
        endpoint: &str,
        headers: &BTreeMap<String, String>,
        body: Vec<u8>,
    ) -> SendOutcome;

    /// Apply a delivery timeout to transports that enforce one per request.
    fn set_timeout(&self, _timeout: Duration) {}
}

/// A dispatcher that never succeeds; useful when delivery is disabled.
#[derive(Debug, Default)]
pub struct DisabledDispatcher;

#[async_trait]
impl WebhookDispatcher for DisabledDispatcher {
    async fn send(
        &self,
        _endpoint: &str,
        _headers: &BTreeMap<String, String>,
        _body: Vec<u8>,
    ) -> SendOutcome {
        SendOutcome {
            status: None,
            success: false,
            error: Some("delivery disabled".to_owned()),
        }
    }
}

/// An HTTP dispatcher over `reqwest`.
pub struct HttpWebhookDispatcher {
    client: reqwest::Client,
    timeout_ms: std::sync::atomic::AtomicU64,
}

impl HttpWebhookDispatcher {
    /// Build a dispatcher with the configured timeout.
    ///
    /// The timeout is applied around each request so a later
    /// [`WebhookService::set_timeout`] changes it without rebuilding the client.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the client cannot be built.
    pub fn new(timeout: Duration) -> Result<Self, DomainError> {
        let client = reqwest::Client::builder()
            .build()
            .map_err(|_| DomainError::unavailable("building the webhook client"))?;
        Ok(Self {
            client,
            timeout_ms: std::sync::atomic::AtomicU64::new(millis(timeout)),
        })
    }

    fn timeout(&self) -> Duration {
        Duration::from_millis(self.timeout_ms.load(std::sync::atomic::Ordering::SeqCst))
    }
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

#[async_trait]
impl WebhookDispatcher for HttpWebhookDispatcher {
    async fn send(
        &self,
        endpoint: &str,
        headers: &BTreeMap<String, String>,
        body: Vec<u8>,
    ) -> SendOutcome {
        let mut request = self
            .client
            .post(endpoint)
            .header("content-type", "application/json");
        for (key, value) in headers {
            request = request.header(key, value);
        }
        match tokio::time::timeout(self.timeout(), request.body(body).send()).await {
            Ok(Ok(response)) => {
                let status = response.status().as_u16();
                SendOutcome {
                    status: Some(status),
                    success: response.status().is_success(),
                    error: (!response.status().is_success()).then(|| format!("status {status}")),
                }
            }
            Ok(Err(error)) => SendOutcome {
                status: None,
                success: false,
                error: Some(error.without_url().to_string()),
            },
            Err(_) => SendOutcome {
                status: None,
                success: false,
                error: Some("timed out".to_owned()),
            },
        }
    }

    fn set_timeout(&self, timeout: Duration) {
        self.timeout_ms
            .store(millis(timeout), std::sync::atomic::Ordering::SeqCst);
    }
}

/// Webhook configuration and delivery use cases.
pub struct WebhookService {
    repository: Arc<dyn WebhookRepository>,
    clock: Arc<dyn Clock>,
    dispatcher: Arc<dyn WebhookDispatcher>,
    types: Vec<WebhookType>,
    extension_points: Option<Arc<ExtensionPointRegistry>>,
    timeout: std::sync::atomic::AtomicU64,
    retention_days: std::sync::atomic::AtomicI64,
}

impl WebhookService {
    /// Build the service over its ports.
    #[must_use]
    pub fn new(
        repository: Arc<dyn WebhookRepository>,
        clock: Arc<dyn Clock>,
        dispatcher: Arc<dyn WebhookDispatcher>,
    ) -> Self {
        Self {
            repository,
            clock,
            dispatcher,
            types: vec![
                WebhookType {
                    name: "generic".to_owned(),
                    payload_template: None,
                    max_retries: 3,
                },
                WebhookType {
                    name: "discord".to_owned(),
                    payload_template: Some(
                        r#"{"content":"{{event}}","payload":{{data}}}"#.to_owned(),
                    ),
                    max_retries: 2,
                },
            ],
            extension_points: None,
            timeout: std::sync::atomic::AtomicU64::new(5_000),
            retention_days: std::sync::atomic::AtomicI64::new(30),
        }
    }

    /// Include webhook types registered by enabled extensions.
    #[must_use]
    pub fn with_extension_points(mut self, registry: Arc<ExtensionPointRegistry>) -> Self {
        self.extension_points = Some(registry);
        self
    }

    /// Set the delivery timeout.
    #[must_use]
    pub fn with_timeout(self, timeout: Duration) -> Self {
        self.set_timeout(timeout);
        self
    }

    /// Set the delivery timeout at runtime.
    pub fn set_timeout(&self, timeout: Duration) {
        self.timeout
            .store(millis(timeout), std::sync::atomic::Ordering::SeqCst);
        self.dispatcher.set_timeout(timeout);
    }

    /// The delivery timeout.
    #[must_use]
    pub fn timeout(&self) -> Duration {
        Duration::from_millis(self.timeout.load(std::sync::atomic::Ordering::SeqCst))
    }

    /// Set the delivery retention in days.
    #[must_use]
    pub fn with_retention(self, days: i64) -> Self {
        self.set_retention(days);
        self
    }

    /// Set the delivery retention in days at runtime.
    pub fn set_retention(&self, days: i64) {
        self.retention_days
            .store(days, std::sync::atomic::Ordering::SeqCst);
    }

    /// The delivery retention in days.
    #[must_use]
    pub fn retention_days(&self) -> i64 {
        self.retention_days
            .load(std::sync::atomic::Ordering::SeqCst)
    }

    /// The registered webhook types, built-in first and extension types after.
    #[must_use]
    pub fn types(&self) -> Vec<WebhookType> {
        let mut types = self.types.clone();
        if let Some(registry) = &self.extension_points {
            for kind in registry.webhook_types() {
                if !types.iter().any(|existing| existing.name == kind.name) {
                    types.push(WebhookType::from_extension(kind));
                }
            }
        }
        types
    }

    /// The events a scope may watch.
    #[must_use]
    pub fn events(&self, scope: EventScope) -> Vec<(String, String)> {
        event_catalog(scope)
    }

    fn type_of(&self, name: &str) -> Option<WebhookType> {
        self.types().into_iter().find(|kind| kind.name == name)
    }

    /// Create a webhook configuration.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unknown type or invalid
    /// configuration.
    pub async fn create(&self, new: NewWebhook) -> Result<Webhook, DomainError> {
        if self.type_of(&new.webhook_type).is_none() {
            return Err(DomainError::validation("type", "unknown webhook type"));
        }
        let webhook = Webhook::new(WebhookId::new(), new)?;
        self.repository.create(&webhook).await?;
        Ok(webhook)
    }

    /// List webhook configurations.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list(&self, include_deleted: bool) -> Result<Vec<Webhook>, DomainError> {
        self.repository.list(include_deleted).await
    }

    /// Read one webhook configuration.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when absent.
    pub async fn get(&self, id: WebhookId) -> Result<Webhook, DomainError> {
        self.repository
            .find(id)
            .await?
            .ok_or_else(|| DomainError::not_found("webhook"))
    }

    /// Replace a webhook configuration.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when absent and validation errors
    /// from the new configuration.
    pub async fn update(&self, id: WebhookId, new: NewWebhook) -> Result<Webhook, DomainError> {
        if self.type_of(&new.webhook_type).is_none() {
            return Err(DomainError::validation("type", "unknown webhook type"));
        }
        let mut webhook = self.get(id).await?;
        webhook.update(new)?;
        self.repository.update(&webhook).await?;
        Ok(webhook)
    }

    /// Soft-delete a webhook configuration.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when absent.
    pub async fn delete(&self, id: WebhookId) -> Result<(), DomainError> {
        let mut webhook = self.get(id).await?;
        webhook.delete(self.clock.now());
        self.repository.update(&webhook).await
    }

    /// Restore a soft-deleted configuration.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when absent.
    pub async fn restore(&self, id: WebhookId) -> Result<Webhook, DomainError> {
        let mut webhook = self.get(id).await?;
        webhook.restore();
        self.repository.update(&webhook).await?;
        Ok(webhook)
    }

    /// Replicate a configuration with the same endpoint, events, scope,
    /// type, headers, and template.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the source is absent.
    pub async fn replicate(&self, id: WebhookId) -> Result<Webhook, DomainError> {
        let source = self.get(id).await?;
        let copy = Webhook::new(
            WebhookId::new(),
            NewWebhook {
                name: format!("{} (copy)", source.name()),
                description: source.description().map(str::to_owned),
                endpoint: source.endpoint().to_owned(),
                events: source.events().to_vec(),
                webhook_type: source.webhook_type().to_owned(),
                payload_template: source.payload_template().map(str::to_owned),
                headers: source.headers().clone(),
                secret: source.secret().to_owned(),
                scope: source.scope(),
                server_id: source.server_id(),
            },
        )?;
        self.repository.create(&copy).await?;
        Ok(copy)
    }

    /// Queue a test payload for one configuration.
    ///
    /// The returned delivery is the queued placeholder; the attempt runs in
    /// the background and records its own delivery rows.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when absent.
    pub async fn test_delivery(
        self: &Arc<Self>,
        id: WebhookId,
    ) -> Result<WebhookDelivery, DomainError> {
        let webhook = self.get(id).await?;
        let event = webhook
            .events()
            .first()
            .cloned()
            .unwrap_or_else(|| "test".to_owned());
        let payload = serde_json::json!({
            "event": event,
            "data": { "test": true, "message": "Test delivery" }
        });
        let queued = WebhookDelivery {
            id: WebhookDeliveryId::new(),
            webhook_id: webhook.id(),
            event: event.clone(),
            endpoint_host: endpoint_host(webhook.endpoint()),
            payload: payload.clone(),
            success: false,
            status: None,
            error: Some("queued".to_owned()),
            attempted_at: self.clock.now(),
        };
        let service = Arc::clone(self);
        tokio::spawn(async move {
            service.deliver(&webhook, &event, &payload).await;
        });
        Ok(queued)
    }

    /// Deliver an event to every matching webhook. Failures are recorded and
    /// never propagated.
    ///
    /// # Errors
    ///
    /// Propagates storage failures while loading configurations.
    pub async fn dispatch(
        &self,
        event: &str,
        server: Option<ServerId>,
        data: serde_json::Value,
    ) -> Result<usize, DomainError> {
        let payload = serde_json::json!({ "event": event, "data": data });
        let webhooks = self.repository.list(false).await?;
        let mut delivered = 0;
        for webhook in webhooks {
            if webhook.watches(event, server) {
                self.deliver(&webhook, event, &payload).await;
                delivered += 1;
            }
        }
        Ok(delivered)
    }

    async fn deliver(
        &self,
        webhook: &Webhook,
        event: &str,
        payload: &serde_json::Value,
    ) -> WebhookDelivery {
        let max_retries = self
            .type_of(webhook.webhook_type())
            .map_or(0, |kind| kind.max_retries);
        let type_template = self
            .type_of(webhook.webhook_type())
            .and_then(|kind| kind.payload_template.clone());
        let template = webhook
            .payload_template()
            .map(str::to_owned)
            .or(type_template);
        let body = build_body(template.as_deref(), event, payload);
        let signature = leaf_kernel::webhook::signature(webhook.secret(), body.as_bytes());
        let mut headers = webhook.headers().clone();
        headers.insert("X-Leaf-Signature".to_owned(), format!("sha256={signature}"));

        let mut last = WebhookDelivery {
            id: WebhookDeliveryId::new(),
            webhook_id: webhook.id(),
            event: event.to_owned(),
            endpoint_host: endpoint_host(webhook.endpoint()),
            payload: payload.clone(),
            success: false,
            status: None,
            error: Some("no attempt".to_owned()),
            attempted_at: self.clock.now(),
        };
        for attempt in 0..=max_retries {
            let outcome = self
                .dispatcher
                .send(webhook.endpoint(), &headers, body.as_bytes().to_vec())
                .await;
            last = WebhookDelivery {
                id: WebhookDeliveryId::new(),
                webhook_id: webhook.id(),
                event: event.to_owned(),
                endpoint_host: endpoint_host(webhook.endpoint()),
                payload: payload.clone(),
                success: outcome.success,
                status: outcome.status,
                error: outcome.error,
                attempted_at: self.clock.now(),
            };
            let _ = self.repository.record_delivery(&last).await;
            if outcome.success {
                break;
            }
            if attempt < max_retries {
                let backoff = self
                    .timeout()
                    .min(Duration::from_millis(50 * u64::from(attempt + 1)));
                tokio::time::sleep(backoff).await;
            }
        }
        last
    }

    /// List deliveries for a configuration.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn deliveries(
        &self,
        webhook_id: WebhookId,
    ) -> Result<Vec<WebhookDelivery>, DomainError> {
        self.repository.list_deliveries(webhook_id).await
    }

    /// Prune deliveries older than the configured retention.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn prune(&self) -> Result<u64, DomainError> {
        let cutoff = self.clock.now()
            - jiff::SignedDuration::from_hours(self.retention_days().saturating_mul(24));
        self.repository.prune_deliveries(cutoff).await
    }
}

/// An [`AuditSink`] that dispatches matching webhooks after the inner sink
/// stores an audit or activity entry.
pub struct WebhookAuditSink {
    inner: Arc<dyn AuditSink>,
    webhooks: Arc<WebhookService>,
}

impl WebhookAuditSink {
    /// Wrap `inner`, notifying `webhooks` of each stored entry.
    #[must_use]
    pub fn new(inner: Arc<dyn AuditSink>, webhooks: Arc<WebhookService>) -> Self {
        Self { inner, webhooks }
    }

    fn notify_event(&self, event: &str, server: Option<ServerId>, properties: serde_json::Value) {
        let webhooks = Arc::clone(&self.webhooks);
        let event = event.to_owned();
        tokio::spawn(async move {
            let _ = webhooks.dispatch(&event, server, properties).await;
        });
    }

    fn notify_activity(
        &self,
        event: &str,
        server: Option<ServerId>,
        properties: serde_json::Value,
    ) {
        let webhooks = Arc::clone(&self.webhooks);
        let event = event.to_owned();
        tokio::spawn(async move {
            let _ = webhooks.dispatch(&event, server, properties.clone()).await;
            let _ = webhooks
                .dispatch(
                    "system.activity_logged",
                    server,
                    serde_json::json!({ "event": event, "properties": properties }),
                )
                .await;
        });
    }
}

#[async_trait]
impl AuditSink for WebhookAuditSink {
    async fn append(&self, draft: &AuditDraft) -> Result<AuditEntry, DomainError> {
        let entry = self.inner.append(draft).await?;
        self.notify_event(
            draft.event().as_str(),
            draft.server_id(),
            draft.properties().clone(),
        );
        Ok(entry)
    }

    async fn append_in(
        &self,
        transaction: &mut dyn AuditTransaction,
        draft: &AuditDraft,
    ) -> Result<AuditEntry, DomainError> {
        self.inner.append_in(transaction, draft).await
    }

    async fn append_with_activity(
        &self,
        draft: &AuditDraft,
        activity: Option<&ActivityDraft>,
    ) -> Result<AuditEntry, DomainError> {
        let entry = self.inner.append_with_activity(draft, activity).await?;
        self.notify_event(
            draft.event().as_str(),
            draft.server_id(),
            draft.properties().clone(),
        );
        if let Some(activity) = activity {
            self.notify_activity(
                activity.event().as_str(),
                activity.server_id(),
                activity.properties().clone(),
            );
        }
        Ok(entry)
    }

    async fn append_with_activity_in(
        &self,
        transaction: &mut dyn AuditTransaction,
        draft: &AuditDraft,
        activity: Option<&ActivityDraft>,
    ) -> Result<AuditEntry, DomainError> {
        self.inner
            .append_with_activity_in(transaction, draft, activity)
            .await
    }

    async fn append_activity(
        &self,
        activity: &ActivityDraft,
    ) -> Result<ActivityEntry, DomainError> {
        let entry = self.inner.append_activity(activity).await?;
        self.notify_activity(
            activity.event().as_str(),
            activity.server_id(),
            activity.properties().clone(),
        );
        Ok(entry)
    }
}

fn build_body(template: Option<&str>, event: &str, payload: &serde_json::Value) -> String {
    match template {
        Some(template) => template
            .replace("{{event}}", event)
            .replace("{{data}}", &payload["data"].to_string()),
        None => payload.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain_operations::fakes::InMemoryWebhookRepository;
    use leaf_kernel::clock::FixedClock;
    use std::sync::Mutex;
    type Attempt = (String, BTreeMap<String, String>, String);

    #[derive(Default)]
    struct RecordingDispatcher {
        attempts: Mutex<Vec<Attempt>>,
        fail_first: Mutex<usize>,
    }

    #[async_trait]
    impl WebhookDispatcher for RecordingDispatcher {
        async fn send(
            &self,
            endpoint: &str,
            headers: &BTreeMap<String, String>,
            body: Vec<u8>,
        ) -> SendOutcome {
            self.attempts.lock().expect("lock").push((
                endpoint.to_owned(),
                headers.clone(),
                String::from_utf8(body).expect("utf8"),
            ));
            let mut fail_first = self.fail_first.lock().expect("lock");
            if *fail_first > 0 {
                *fail_first -= 1;
                return SendOutcome {
                    status: Some(500),
                    success: false,
                    error: Some("status 500".to_owned()),
                };
            }
            SendOutcome {
                status: Some(204),
                success: true,
                error: None,
            }
        }
    }

    /// A dispatcher that holds every attempt until the test releases it.
    #[derive(Default)]
    struct GatedDispatcher {
        started: tokio::sync::Notify,
        release: tokio::sync::Notify,
        attempts: std::sync::atomic::AtomicUsize,
    }

    #[async_trait]
    impl WebhookDispatcher for GatedDispatcher {
        async fn send(
            &self,
            _endpoint: &str,
            _headers: &BTreeMap<String, String>,
            _body: Vec<u8>,
        ) -> SendOutcome {
            self.attempts
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.started.notify_waiters();
            self.release.notified().await;
            SendOutcome {
                status: Some(204),
                success: true,
                error: None,
            }
        }
    }

    fn new_webhook(scope: EventScope, server: Option<ServerId>) -> NewWebhook {
        NewWebhook {
            name: "hook".to_owned(),
            description: None,
            endpoint: "https://example.com/hook?token=secret".to_owned(),
            events: vec![if scope == EventScope::Global {
                "system.activity_logged".to_owned()
            } else {
                "server:power.start".to_owned()
            }],
            webhook_type: "generic".to_owned(),
            payload_template: None,
            headers: BTreeMap::new(),
            secret: "s3cret".to_owned(),
            scope,
            server_id: server,
        }
    }

    fn service() -> (
        Arc<WebhookService>,
        Arc<RecordingDispatcher>,
        Arc<InMemoryWebhookRepository>,
    ) {
        let repository = Arc::new(InMemoryWebhookRepository::default());
        let dispatcher = Arc::new(RecordingDispatcher::default());
        let clock = Arc::new(FixedClock::new(
            "2026-12-17T12:00:00Z".parse().expect("instant"),
        ));
        (
            Arc::new(WebhookService::new(
                repository.clone(),
                clock,
                dispatcher.clone(),
            )),
            dispatcher,
            repository,
        )
    }

    #[tokio::test]
    async fn a_delivery_is_signed_and_recorded() {
        let (service, dispatcher, _) = service();
        let webhook = service
            .create(new_webhook(EventScope::Global, None))
            .await
            .expect("created");

        let count = service
            .dispatch("system.activity_logged", None, serde_json::json!({"x": 1}))
            .await
            .expect("dispatched");

        assert_eq!(count, 1);
        {
            let attempts = dispatcher.attempts.lock().expect("lock");
            assert_eq!(attempts.len(), 1);
            let signature = attempts[0]
                .1
                .get("X-Leaf-Signature")
                .expect("signed")
                .clone();
            assert!(signature.starts_with("sha256="));
        }
        let deliveries = service.deliveries(webhook.id()).await.expect("listed");
        assert_eq!(deliveries.len(), 1);
        assert!(deliveries[0].success);
        assert_eq!(deliveries[0].endpoint_host, "example.com");
    }

    #[tokio::test]
    async fn failed_deliveries_retry_and_record_each_attempt() {
        let (service, dispatcher, _) = service();
        *dispatcher.fail_first.lock().expect("lock") = 2;
        let webhook = service
            .create(new_webhook(EventScope::Server, Some(ServerId::new())))
            .await
            .expect("created");

        service.test_delivery(webhook.id()).await.expect("tested");
        wait_for_deliveries(&service, webhook.id(), 3).await;

        assert_eq!(dispatcher.attempts.lock().expect("lock").len(), 3);
        let deliveries = service.deliveries(webhook.id()).await.expect("listed");
        assert_eq!(deliveries.len(), 3);
        assert!(deliveries[2].success);
    }

    #[tokio::test]
    async fn type_template_and_headers_apply() {
        let (service, dispatcher, _) = service();
        let mut new = new_webhook(EventScope::Global, None);
        new.webhook_type = "discord".to_owned();
        new.headers.insert("X-Custom".to_owned(), "yes".to_owned());
        let webhook = service.create(new).await.expect("created");

        service.test_delivery(webhook.id()).await.expect("tested");
        wait_for_deliveries(&service, webhook.id(), 1).await;

        let attempts = dispatcher.attempts.lock().expect("lock");
        assert_eq!(
            attempts[0].1.get("X-Custom").map(String::as_str),
            Some("yes")
        );
        assert!(
            attempts[0]
                .2
                .contains("\"content\":\"system.activity_logged\"")
        );
    }

    #[tokio::test]
    async fn deleted_configurations_keep_history_and_restore() {
        let (service, _, _) = service();
        let webhook = service
            .create(new_webhook(EventScope::Global, None))
            .await
            .expect("created");
        service.test_delivery(webhook.id()).await.expect("tested");
        wait_for_deliveries(&service, webhook.id(), 1).await;

        service.delete(webhook.id()).await.expect("deleted");
        let listed = service.list(false).await.expect("listed");
        assert_eq!(listed.len(), 0);
        assert_eq!(
            service
                .deliveries(webhook.id())
                .await
                .expect("history")
                .len(),
            1
        );

        let restored = service.restore(webhook.id()).await.expect("restored");
        assert!(restored.deleted_at().is_none());
        assert_eq!(service.list(false).await.expect("listed").len(), 1);
    }

    #[tokio::test]
    async fn invalid_configurations_are_rejected() {
        let (service, _, _) = service();
        let mut empty = new_webhook(EventScope::Global, None);
        empty.events.clear();
        assert!(service.create(empty).await.is_err());

        let mut bad_header = new_webhook(EventScope::Global, None);
        bad_header
            .headers
            .insert("X-Bad".to_owned(), "line\nbreak".to_owned());
        assert!(service.create(bad_header).await.is_err());

        assert!(
            service
                .create(new_webhook(EventScope::Server, None))
                .await
                .is_err()
        );

        let mut unknown = new_webhook(EventScope::Global, None);
        unknown.events = vec!["nope".to_owned()];
        assert!(service.create(unknown).await.is_err());
    }

    #[tokio::test]
    async fn extension_registers_a_selectable_webhook_type() {
        let repository = Arc::new(InMemoryWebhookRepository::default());
        let dispatcher = Arc::new(RecordingDispatcher::default());
        let clock = Arc::new(FixedClock::new(
            "2026-12-17T12:00:00Z".parse().expect("instant"),
        ));
        let registry = Arc::new(ExtensionPointRegistry::new());
        registry
            .register(
                "audit",
                domain_extensions::ResolvedExtensionPoints {
                    webhook_types: vec![WebhookTypeDefinition {
                        name: "slack".into(),
                        payload_template: Some(r#"{"text":"{{event}}"}"#.into()),
                        max_retries: 1,
                    }],
                    ..domain_extensions::ResolvedExtensionPoints::default()
                },
            )
            .expect("extension points register");
        let service = Arc::new(
            WebhookService::new(repository, clock, dispatcher.clone())
                .with_extension_points(registry),
        );

        assert!(service.types().iter().any(|kind| kind.name == "slack"));
        let mut new = new_webhook(EventScope::Global, None);
        new.webhook_type = "slack".into();
        let webhook = service
            .create(new)
            .await
            .expect("extension webhook type is selectable");
        service.test_delivery(webhook.id()).await.expect("delivers");
        wait_for_deliveries(&service, webhook.id(), 1).await;

        let attempts = dispatcher.attempts.lock().expect("lock");
        assert!(attempts[0].2.contains(r#""text":"system.activity_logged""#));
    }

    async fn wait_for_deliveries(service: &Arc<WebhookService>, id: WebhookId, count: usize) {
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                let deliveries = service.deliveries(id).await.expect("listed");
                if deliveries.len() >= count {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the delivery is recorded");
    }

    #[tokio::test]
    async fn test_delivery_is_queued_and_returns_before_the_endpoint_answers() {
        let repository = Arc::new(InMemoryWebhookRepository::default());
        let dispatcher = Arc::new(GatedDispatcher::default());
        let clock = Arc::new(FixedClock::new(
            "2026-12-17T12:00:00Z".parse().expect("instant"),
        ));
        let service = Arc::new(WebhookService::new(repository, clock, dispatcher.clone()));
        let webhook = service
            .create(new_webhook(EventScope::Global, None))
            .await
            .expect("created");

        let queued = service.test_delivery(webhook.id()).await.expect("queued");

        assert_eq!(queued.error.as_deref(), Some("queued"));
        tokio::time::timeout(Duration::from_secs(1), dispatcher.started.notified())
            .await
            .expect("the delivery started in the background");
        assert_eq!(
            dispatcher
                .attempts
                .load(std::sync::atomic::Ordering::SeqCst),
            1
        );
        assert_eq!(
            service
                .deliveries(webhook.id())
                .await
                .expect("listed")
                .len(),
            0
        );

        dispatcher.release.notify_one();
        wait_for_deliveries(&service, webhook.id(), 1).await;
        let deliveries = service.deliveries(webhook.id()).await.expect("listed");
        assert!(deliveries[0].success);
    }

    #[tokio::test]
    async fn configured_timeout_bounds_the_http_dispatcher() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("binds");
        let address = listener.local_addr().expect("address");
        let server = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buffer = [0u8; 1024];
                    let _ = tokio::io::AsyncReadExt::read(&mut socket, &mut buffer).await;
                    tokio::time::sleep(Duration::from_secs(5)).await;
                });
            }
        });

        let dispatcher =
            Arc::new(HttpWebhookDispatcher::new(Duration::from_secs(5)).expect("dispatcher"));
        let repository = Arc::new(InMemoryWebhookRepository::default());
        let clock = Arc::new(FixedClock::new(
            "2026-12-17T12:00:00Z".parse().expect("instant"),
        ));
        let service = WebhookService::new(repository, clock, dispatcher);
        service.set_timeout(Duration::from_millis(100));
        let webhook = service
            .create(NewWebhook {
                name: "slow".to_owned(),
                description: None,
                endpoint: format!("http://{address}/hook"),
                events: vec!["system.activity_logged".to_owned()],
                webhook_type: "generic".to_owned(),
                payload_template: None,
                headers: BTreeMap::new(),
                secret: "s3cret".to_owned(),
                scope: EventScope::Global,
                server_id: None,
            })
            .await
            .expect("created");

        tokio::time::timeout(
            Duration::from_secs(2),
            service.dispatch("system.activity_logged", None, serde_json::json!({})),
        )
        .await
        .expect("the configured timeout ends the request")
        .expect("dispatched");

        let deliveries = service.deliveries(webhook.id()).await.expect("listed");
        let first = deliveries.first().expect("a failed delivery");
        assert!(!first.success);
        assert_eq!(first.error.as_deref(), Some("timed out"));
        server.abort();
    }
}
