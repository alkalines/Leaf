//! The append-only activity log: records, subjects, filters, and the
//! repository port.
use std::future::Future;

use std::net::IpAddr;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ApiKeyId, NodeId, ServerId, UserId};
use serde::{Deserialize, Serialize};

use crate::task::ActivityId;

/// What an activity subject names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivitySubjectKind {
    /// A server.
    Server,
    /// A user account.
    User,
    /// A node.
    Node,
}

impl ActivitySubjectKind {
    /// The wire and storage form.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Server => "server",
            Self::User => "user",
            Self::Node => "node",
        }
    }
}

/// One subject an activity record concerns.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ActivitySubject {
    kind: ActivitySubjectKind,
    id: String,
}

impl ActivitySubject {
    /// A server subject.
    #[must_use]
    pub fn server(id: ServerId) -> Self {
        Self {
            kind: ActivitySubjectKind::Server,
            id: id.to_string(),
        }
    }

    /// A user subject.
    #[must_use]
    pub fn user(id: UserId) -> Self {
        Self {
            kind: ActivitySubjectKind::User,
            id: id.to_string(),
        }
    }

    /// A node subject.
    #[must_use]
    pub fn node(id: NodeId) -> Self {
        Self {
            kind: ActivitySubjectKind::Node,
            id: id.to_string(),
        }
    }

    /// Build from a stored kind and identifier.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unknown kind or blank id.
    pub fn new(kind: &str, id: String) -> Result<Self, DomainError> {
        let kind = match kind {
            "server" => ActivitySubjectKind::Server,
            "user" => ActivitySubjectKind::User,
            "node" => ActivitySubjectKind::Node,
            other => {
                return Err(DomainError::validation(
                    "subject",
                    format!("unknown subject kind `{other}`"),
                ));
            }
        };
        if id.trim().is_empty() {
            return Err(DomainError::validation("subject", "blank"));
        }
        Ok(Self { kind, id })
    }

    /// The subject kind.
    #[must_use]
    pub fn kind(&self) -> ActivitySubjectKind {
        self.kind
    }

    /// The subject identifier.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }
}

/// One append-only activity record.
///
/// The fields are private and there are no mutators: a correction is a new
/// record, never an edit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityRecord {
    id: ActivityId,
    event: String,
    at: jiff::Timestamp,
    actor: Option<UserId>,
    ip: IpAddr,
    description: Option<String>,
    properties: serde_json::Value,
    access_token: Option<ApiKeyId>,
    subjects: Vec<ActivitySubject>,
}

impl ActivityRecord {
    /// Build an activity record.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the event is blank or there
    /// are no subjects.
    #[expect(
        clippy::too_many_arguments,
        reason = "an activity record carries the full event as one value"
    )]
    pub fn new(
        id: ActivityId,
        event: String,
        at: jiff::Timestamp,
        actor: Option<UserId>,
        ip: IpAddr,
        description: Option<String>,
        properties: serde_json::Value,
        access_token: Option<ApiKeyId>,
        subjects: Vec<ActivitySubject>,
    ) -> Result<Self, DomainError> {
        if event.trim().is_empty() {
            return Err(DomainError::validation("event", "blank"));
        }
        if subjects.is_empty() {
            return Err(DomainError::validation("subjects", "at least one required"));
        }
        Ok(Self {
            id,
            event,
            at,
            actor,
            ip,
            description,
            properties,
            access_token,
            subjects,
        })
    }

    /// The record identifier.
    #[must_use]
    pub fn id(&self) -> ActivityId {
        self.id
    }

    /// The event name, such as `server:rename`.
    #[must_use]
    pub fn event(&self) -> &str {
        &self.event
    }

    /// When the event happened.
    #[must_use]
    pub fn at(&self) -> jiff::Timestamp {
        self.at
    }

    /// The account that performed the action, when known.
    #[must_use]
    pub fn actor(&self) -> Option<UserId> {
        self.actor
    }

    /// The client address.
    #[must_use]
    pub fn ip(&self) -> IpAddr {
        self.ip
    }

    /// The optional description.
    #[must_use]
    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }

    /// Event-specific properties.
    #[must_use]
    pub fn properties(&self) -> &serde_json::Value {
        &self.properties
    }

    /// The API key the action came through, when any.
    #[must_use]
    pub fn access_token(&self) -> Option<ApiKeyId> {
        self.access_token
    }

    /// The subjects the event concerns.
    #[must_use]
    pub fn subjects(&self) -> &[ActivitySubject] {
        &self.subjects
    }
}

/// The filter an activity feed applies.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActivityFilter {
    /// Only records by this actor.
    pub actor: Option<UserId>,
    /// Only records naming this subject.
    pub subject: Option<ActivitySubject>,
    /// Only records with this exact event name.
    pub event: Option<String>,
    /// Only records at or after this instant.
    pub from: Option<jiff::Timestamp>,
    /// Only records at or before this instant.
    pub to: Option<jiff::Timestamp>,
}

impl ActivityFilter {
    /// Whether `record` matches the filter.
    #[must_use]
    pub fn matches(&self, record: &ActivityRecord) -> bool {
        self.actor.is_none_or(|actor| record.actor() == Some(actor))
            && self
                .subject
                .as_ref()
                .is_none_or(|subject| record.subjects().contains(subject))
            && self
                .event
                .as_deref()
                .is_none_or(|event| record.event() == event)
            && self.from.is_none_or(|from| record.at() >= from)
            && self.to.is_none_or(|to| record.at() <= to)
    }
}

/// Storage for append-only activity records.
///
/// `update` and `delete` exist only to reject single-record mutation; retention
/// removes records through [`ActivityRepository::prune_before`].
#[async_trait]
pub trait ActivityRepository: Send + Sync {
    /// Append one record.
    async fn append(&self, record: &ActivityRecord) -> Result<(), DomainError>;

    /// List records matching `filter`, oldest first.
    async fn list(&self, filter: &ActivityFilter) -> Result<Vec<ActivityRecord>, DomainError>;

    /// Remove records older than `cutoff`, returning how many were removed.
    async fn prune_before(&self, cutoff: jiff::Timestamp) -> Result<u64, DomainError>;

    /// Refuse a single-record update; activity is append-only.
    async fn update(&self, _record: &ActivityRecord) -> Result<(), DomainError> {
        Err(DomainError::Forbidden)
    }

    /// Refuse a single-record delete; retention uses [`Self::prune_before`].
    async fn delete(&self, _id: ActivityId) -> Result<(), DomainError> {
        Err(DomainError::Forbidden)
    }
}

/// Run the [`ActivityRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when an implementation violates the contract.
pub async fn run_activity_contract<F, Fut>(build: F)
where
    F: Fn() -> Fut,
    Fut: Future<Output = std::sync::Arc<dyn ActivityRepository>>,
{
    let repository = build().await;
    let actor = UserId::new();
    let server = ServerId::new();
    let at: jiff::Timestamp = "2026-12-17T12:00:00Z".parse().expect("valid instant");
    let record = ActivityRecord::new(
        ActivityId::new(),
        "server:rename".to_owned(),
        at,
        Some(actor),
        "127.0.0.1".parse().expect("valid ip"),
        Some("renamed the server".to_owned()),
        serde_json::json!({ "old": "a", "new": "b" }),
        None,
        vec![ActivitySubject::server(server)],
    )
    .expect("valid record");
    repository.append(&record).await.expect("append");

    let listed = repository
        .list(&ActivityFilter {
            subject: Some(ActivitySubject::server(server)),
            ..ActivityFilter::default()
        })
        .await
        .expect("list");
    assert_eq!(listed, vec![record.clone()]);

    assert_eq!(
        repository.update(&record).await,
        Err(DomainError::Forbidden)
    );
    assert_eq!(
        repository.delete(record.id()).await,
        Err(DomainError::Forbidden)
    );

    let old = ActivityRecord::new(
        ActivityId::new(),
        "server:start".to_owned(),
        at - jiff::SignedDuration::from_hours(24 * 40),
        Some(actor),
        "127.0.0.1".parse().expect("valid ip"),
        None,
        serde_json::Value::Null,
        None,
        vec![ActivitySubject::server(server)],
    )
    .expect("valid record");
    repository.append(&old).await.expect("append old");

    let removed = repository
        .prune_before(at - jiff::SignedDuration::from_hours(24 * 30))
        .await
        .expect("prune");
    assert_eq!(removed, 1);
    let remaining = repository
        .list(&ActivityFilter::default())
        .await
        .expect("list");
    assert_eq!(remaining, vec![record]);
}
