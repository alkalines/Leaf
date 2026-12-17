//! Activity recording and retention.

use std::net::IpAddr;
use std::sync::Arc;

use async_trait::async_trait;
use domain_operations::{
    ActivityFilter, ActivityId, ActivityRecord, ActivityRepository, ActivitySubject,
};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ApiKeyId, UserId};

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
}

/// Records, lists, and prunes append-only activity records.
pub struct ActivityService {
    repository: Arc<dyn ActivityRepository>,
    clock: Arc<dyn Clock>,
}

impl ActivityService {
    /// Build the service over its repository and clock.
    #[must_use]
    pub fn new(repository: Arc<dyn ActivityRepository>, clock: Arc<dyn Clock>) -> Self {
        Self { repository, clock }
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
        Ok(record)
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

#[cfg(test)]
mod tests {
    use super::*;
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
}
