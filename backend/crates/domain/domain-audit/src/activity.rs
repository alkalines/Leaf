//! Operational activity records for the Pelican-parity per-server feed.

use leaf_kernel::id::{ActivityEntryId, NodeId, OrganizationId, ServerId, UserId};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::context::AuditContext;
use crate::entry::{Actor, AuditDraft, AuditEntry, AuditSubject, normalize_timestamp};
use crate::event::{AuditEvent, AuditOutcome, AuditSource, AuthMethod, EventScope};
use crate::redaction::{DEFAULT_MAX_PROPERTY_BYTES, bound_text, redact_properties};

/// The input for appending an operational activity record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityDraft {
    id: ActivityEntryId,
    occurred_at: jiff::Timestamp,
    event: AuditEvent,
    actor: Option<Actor>,
    ip: Option<String>,
    description: Option<String>,
    properties: Value,
    subjects: Vec<AuditSubject>,
    server_id: Option<ServerId>,
    #[serde(default)]
    node_id: Option<NodeId>,
    organization_id: Option<OrganizationId>,
    source: AuditSource,
    #[serde(default = "default_activity_outcome")]
    outcome: AuditOutcome,
}

impl ActivityDraft {
    /// Start an activity draft for an event at a time.
    #[must_use]
    pub fn new(event: AuditEvent, actor: Option<Actor>, occurred_at: jiff::Timestamp) -> Self {
        Self {
            id: ActivityEntryId::new(),
            occurred_at: normalize_timestamp(occurred_at),
            event,
            actor,
            ip: None,
            description: None,
            properties: Value::Object(serde_json::Map::new()),
            subjects: Vec::new(),
            server_id: None,
            node_id: None,
            organization_id: None,
            source: AuditSource::Panel,
            outcome: AuditOutcome::Success,
        }
    }

    /// Set the activity identifier.
    #[must_use]
    pub fn with_id(mut self, id: ActivityEntryId) -> Self {
        self.id = id;
        self
    }

    /// Set the client address, bounded for storage.
    #[must_use]
    pub fn with_ip(mut self, ip: Option<String>) -> Self {
        self.ip = ip.map(|value| bound_text(&value, 64));
        self
    }

    /// Set the optional human description, bounded for storage.
    #[must_use]
    pub fn with_description(mut self, description: Option<String>) -> Self {
        self.description = description.map(|value| bound_text(&value, 1024));
        self
    }

    /// Set the properties, redacted and bounded.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "builder methods take owned values so call chains read naturally"
    )]
    #[must_use]
    pub fn with_properties(mut self, properties: Value) -> Self {
        self.properties = redact_properties(&properties, DEFAULT_MAX_PROPERTY_BYTES);
        self
    }

    /// Add one affected subject.
    #[must_use]
    pub fn with_subject(mut self, subject: AuditSubject) -> Self {
        self.subjects.push(subject);
        self
    }

    /// Replace the affected subjects.
    #[must_use]
    pub fn with_subjects(mut self, subjects: Vec<AuditSubject>) -> Self {
        self.subjects = subjects;
        self
    }

    /// Set the server the activity belongs to.
    #[must_use]
    pub fn with_server(mut self, server_id: ServerId) -> Self {
        self.server_id = Some(server_id);
        self
    }

    /// Set the organization the activity belongs to.
    #[must_use]
    pub fn with_organization(mut self, organization_id: OrganizationId) -> Self {
        self.organization_id = Some(organization_id);
        self
    }

    /// Set the node the activity belongs to.
    #[must_use]
    pub fn with_node(mut self, node_id: NodeId) -> Self {
        self.node_id = Some(node_id);
        self
    }

    /// Set the outcome of the activity.
    #[must_use]
    pub fn with_outcome(mut self, outcome: AuditOutcome) -> Self {
        self.outcome = outcome;
        self
    }

    /// Set where the activity came from.
    #[must_use]
    pub fn with_source(mut self, source: AuditSource) -> Self {
        self.source = source;
        self
    }

    /// The activity identifier.
    #[must_use]
    pub fn id(&self) -> ActivityEntryId {
        self.id
    }

    /// When the activity occurred.
    #[must_use]
    pub fn occurred_at(&self) -> jiff::Timestamp {
        self.occurred_at
    }

    /// The event name.
    #[must_use]
    pub fn event(&self) -> AuditEvent {
        self.event
    }

    /// The actor, when known.
    #[must_use]
    pub fn actor(&self) -> Option<&Actor> {
        self.actor.as_ref()
    }

    /// The client address, when recorded.
    #[must_use]
    pub fn ip(&self) -> Option<&str> {
        self.ip.as_deref()
    }

    /// The optional description.
    #[must_use]
    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }

    /// The redacted, bounded properties.
    #[must_use]
    pub fn properties(&self) -> &Value {
        &self.properties
    }

    /// The affected subjects.
    #[must_use]
    pub fn subjects(&self) -> &[AuditSubject] {
        &self.subjects
    }

    /// The server, when applicable.
    #[must_use]
    pub fn server_id(&self) -> Option<ServerId> {
        self.server_id
    }

    /// The organization, when applicable.
    #[must_use]
    pub fn organization_id(&self) -> Option<OrganizationId> {
        self.organization_id
    }

    /// The node, when applicable.
    #[must_use]
    pub fn node_id(&self) -> Option<NodeId> {
        self.node_id
    }

    /// The outcome of the activity.
    #[must_use]
    pub fn outcome(&self) -> AuditOutcome {
        self.outcome
    }

    /// Where the activity came from.
    #[must_use]
    pub fn source(&self) -> AuditSource {
        self.source
    }

    /// Convert this activity into an audit draft stored in the audit ledger.
    #[must_use]
    pub fn to_audit_draft(&self) -> AuditDraft {
        let actor = self.actor.clone().unwrap_or_else(|| match self.source {
            AuditSource::Agent => Actor::system("node", Some("agent")),
            AuditSource::System => Actor::system("panel", None),
            AuditSource::Api | AuditSource::Panel => Actor::system("panel", Some("activity")),
        });
        let mut properties = self.properties.clone();
        if let Some(description) = &self.description {
            match properties.as_object_mut() {
                Some(map) => {
                    map.entry("description".to_owned())
                        .or_insert_with(|| Value::String(description.clone()));
                }
                None => {
                    properties = serde_json::json!({
                        "description": description,
                        "value": properties,
                    });
                }
            }
        }
        let mut draft = AuditDraft::new(self.event, actor, self.occurred_at)
            .with_outcome(self.outcome)
            .with_subjects(self.subjects.clone())
            .with_source(self.source)
            .with_properties(properties);
        if let Some(ip) = &self.ip {
            draft = draft.with_client(Some(ip.clone()), None);
        }
        if let Some(server_id) = self.server_id {
            draft = draft.with_server(server_id);
        }
        if let Some(node_id) = self.node_id {
            draft = draft.with_node(node_id);
        }
        if let Some(organization_id) = self.organization_id {
            draft = draft.with_organization(organization_id);
        }
        draft
    }
}

fn default_activity_outcome() -> AuditOutcome {
    AuditOutcome::Success
}

impl From<&ActivityDraft> for AuditDraft {
    fn from(draft: &ActivityDraft) -> Self {
        draft.to_audit_draft()
    }
}

impl From<&AuditEntry> for ActivityEntry {
    fn from(entry: &AuditEntry) -> Self {
        let mut properties = entry.properties().clone();
        let description = properties
            .as_object_mut()
            .and_then(|map| map.remove("description"))
            .and_then(|value| value.as_str().map(str::to_owned));
        let mut draft = ActivityDraft::new(
            entry.event(),
            Some(entry.actor().clone()),
            entry.occurred_at(),
        )
        .with_id(ActivityEntryId::from_uuid(entry.id().as_uuid()))
        .with_outcome(entry.outcome())
        .with_subjects(entry.subjects().to_vec())
        .with_source(entry.source())
        .with_properties(properties);
        if let Some(ip) = entry.ip() {
            draft = draft.with_ip(Some(ip.to_owned()));
        }
        if let Some(description) = description {
            draft = draft.with_description(Some(description));
        }
        if let Some(server_id) = entry.server_id() {
            draft = draft.with_server(server_id);
        }
        if let Some(node_id) = entry.node_id() {
            draft = draft.with_node(node_id);
        }
        if let Some(organization_id) = entry.organization_id() {
            draft = draft.with_organization(organization_id);
        }
        Self::new(draft)
    }
}

/// A persisted operational activity record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityEntry {
    draft: ActivityDraft,
}

impl ActivityEntry {
    /// Build a persisted activity record.
    #[must_use]
    pub fn new(draft: ActivityDraft) -> Self {
        Self { draft }
    }

    /// The underlying draft fields.
    #[must_use]
    pub fn draft(&self) -> &ActivityDraft {
        &self.draft
    }

    /// The activity identifier.
    #[must_use]
    pub fn id(&self) -> ActivityEntryId {
        self.draft.id()
    }

    /// When the activity occurred.
    #[must_use]
    pub fn occurred_at(&self) -> jiff::Timestamp {
        self.draft.occurred_at()
    }

    /// The event name.
    #[must_use]
    pub fn event(&self) -> AuditEvent {
        self.draft.event()
    }

    /// The actor, when known.
    #[must_use]
    pub fn actor(&self) -> Option<&Actor> {
        self.draft.actor()
    }

    /// The client address, when recorded.
    #[must_use]
    pub fn ip(&self) -> Option<&str> {
        self.draft.ip()
    }

    /// The optional description.
    #[must_use]
    pub fn description(&self) -> Option<&str> {
        self.draft.description()
    }

    /// The redacted, bounded properties.
    #[must_use]
    pub fn properties(&self) -> &Value {
        self.draft.properties()
    }

    /// The affected subjects.
    #[must_use]
    pub fn subjects(&self) -> &[AuditSubject] {
        self.draft.subjects()
    }

    /// The server, when applicable.
    #[must_use]
    pub fn server_id(&self) -> Option<ServerId> {
        self.draft.server_id()
    }

    /// The organization, when applicable.
    #[must_use]
    pub fn organization_id(&self) -> Option<OrganizationId> {
        self.draft.organization_id()
    }

    /// The node, when applicable.
    #[must_use]
    pub fn node_id(&self) -> Option<NodeId> {
        self.draft.node_id()
    }

    /// The outcome of the activity.
    #[must_use]
    pub fn outcome(&self) -> AuditOutcome {
        self.draft.outcome()
    }

    /// Where the activity came from.
    #[must_use]
    pub fn source(&self) -> AuditSource {
        self.draft.source()
    }

    /// A copy with the client address hidden.
    #[must_use]
    pub fn redacted_ip(&self) -> Self {
        let mut draft = self.draft.clone();
        draft.ip = None;
        Self::new(draft)
    }
}

/// The default number of activity records returned by a feed query.
pub const DEFAULT_ACTIVITY_LIMIT: usize = 50;

/// Filters over the operational activity feed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivityQuery {
    /// Only records with this event.
    pub event: Option<AuditEvent>,
    /// Only records by this user.
    pub actor_id: Option<UserId>,
    /// Only records for this server.
    pub server_id: Option<ServerId>,
    /// Only records for this organization.
    pub organization_id: Option<OrganizationId>,
    /// Only records at or after this instant.
    pub from: Option<jiff::Timestamp>,
    /// Only records at or before this instant.
    pub to: Option<jiff::Timestamp>,
    /// The maximum number of records to return.
    pub limit: usize,
}

impl Default for ActivityQuery {
    fn default() -> Self {
        Self {
            event: None,
            actor_id: None,
            server_id: None,
            organization_id: None,
            from: None,
            to: None,
            limit: DEFAULT_ACTIVITY_LIMIT,
        }
    }
}

impl ActivityQuery {
    /// An empty query with the default page size.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether a record matches the filters.
    #[must_use]
    pub fn matches(&self, entry: &ActivityEntry) -> bool {
        self.event.is_none_or(|event| entry.event() == event)
            && self
                .actor_id
                .is_none_or(|actor| entry.actor().and_then(Actor::user_id) == Some(actor))
            && self
                .server_id
                .is_none_or(|server| entry.server_id() == Some(server))
            && self
                .organization_id
                .is_none_or(|organization| entry.organization_id() == Some(organization))
            && self.from.is_none_or(|from| entry.occurred_at() >= from)
            && self.to.is_none_or(|to| entry.occurred_at() <= to)
    }
}

/// The visibility scope for an activity feed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityScope {
    /// The administrator global activity feed.
    Global,
    /// One server's activity feed.
    Server {
        /// The server being read.
        server_id: ServerId,
        /// Whether client addresses are visible.
        see_ip: bool,
    },
    /// One account's activity feed.
    Account {
        /// The account being read.
        user_id: UserId,
        /// Whether client addresses are visible.
        see_ip: bool,
    },
}

impl ActivityScope {
    /// Whether a record is visible in the scope.
    ///
    /// All activity feeds expose only operational `server:` events, so
    /// administrative, organization, system, security, and status audit
    /// entries never appear there.
    #[must_use]
    pub fn allows(&self, entry: &ActivityEntry) -> bool {
        match self {
            Self::Global => entry.event().scope() == EventScope::Server,
            Self::Server { server_id, .. } => {
                entry.server_id() == Some(*server_id) && entry.event().scope() == EventScope::Server
            }
            Self::Account { user_id, .. } => {
                entry.actor().and_then(Actor::user_id) == Some(*user_id)
                    && entry.event().scope() == EventScope::Server
            }
        }
    }

    /// Whether the scope may see client addresses.
    #[must_use]
    pub fn sees_ip(&self) -> bool {
        match self {
            Self::Global => true,
            Self::Server { see_ip, .. } | Self::Account { see_ip, .. } => *see_ip,
        }
    }

    /// Return the record as visible in the scope, hiding the client address
    /// when the scope may not see it.
    #[must_use]
    pub fn visible_entry(&self, entry: &ActivityEntry) -> ActivityEntry {
        if self.sees_ip() {
            entry.clone()
        } else {
            entry.redacted_ip()
        }
    }
}

/// One page of operational activity records, newest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivityPage {
    entries: Vec<ActivityEntry>,
}

impl ActivityPage {
    /// Build a page.
    #[must_use]
    pub fn new(entries: Vec<ActivityEntry>) -> Self {
        Self { entries }
    }

    /// The records in the page.
    #[must_use]
    pub fn entries(&self) -> &[ActivityEntry] {
        &self.entries
    }
}

/// One activity record reported by a node daemon, matching the Wings shape.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaemonActivityRecord {
    /// The user id that performed the action, when known.
    #[serde(default)]
    pub user: Option<String>,
    /// The server id the event concerns.
    #[serde(default)]
    pub server: Option<String>,
    /// The event name.
    #[serde(default)]
    pub event: String,
    /// Event-specific metadata.
    #[serde(default)]
    pub metadata: Value,
    /// The client address, when reported.
    #[serde(default)]
    pub ip: Option<String>,
    /// The reported RFC 3339 timestamp.
    #[serde(default)]
    pub timestamp: Option<String>,
}

impl AuditContext {
    /// Start an operational activity draft carrying this context's actor,
    /// client address, and source.
    #[must_use]
    pub fn activity(&self, event: AuditEvent, occurred_at: jiff::Timestamp) -> ActivityDraft {
        let source = match self.actor().auth_method() {
            Some(AuthMethod::ApiKey) => AuditSource::Api,
            Some(AuthMethod::Agent) => AuditSource::Agent,
            Some(AuthMethod::System) => AuditSource::System,
            _ => AuditSource::Panel,
        };
        ActivityDraft::new(event, Some(self.actor().clone()), occurred_at)
            .with_ip(self.ip().map(str::to_owned))
            .with_source(source)
    }
}
