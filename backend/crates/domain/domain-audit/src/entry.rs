//! Audit entries, drafts, actors, subjects, and field changes.

use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use leaf_kernel::id::{
    ApiKeyId, AuditEntryId, AuditEventId, CorrelationId, IntentId, NodeId, OrganizationId,
    ServerId, UserId,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::event::{AuditEvent, AuditOutcome, AuditSource, AuthMethod};
use crate::redaction::{
    DEFAULT_MAX_PROPERTY_BYTES, bound_text, is_secret_key, redact_properties, redact_value,
};

/// The kind of record an audit subject names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubjectType {
    /// An organization.
    Organization,
    /// A panel user.
    User,
    /// A server instance.
    Server,
    /// A compute node.
    Node,
    /// An access-control role.
    Role,
    /// An API key.
    ApiKey,
    /// An organization invitation.
    Invitation,
    /// An IP allocation.
    IpAllocation,
    /// A backup.
    Backup,
    /// A panel setting.
    PanelSetting,
    /// A task.
    Task,
    /// A tracked device session.
    Session,
    /// A server transfer.
    Transfer,
    /// A database.
    Database,
    /// A schedule.
    Schedule,
    /// An egg.
    Egg,
    /// A mount.
    Mount,
    /// A legacy record backfilled from the retired audit log.
    Legacy,
    /// An entry with no primary subject.
    None,
}

impl SubjectType {
    /// The wire form of the subject type.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Organization => "organization",
            Self::User => "user",
            Self::Server => "server",
            Self::Node => "node",
            Self::Role => "role",
            Self::ApiKey => "api_key",
            Self::Invitation => "invitation",
            Self::IpAllocation => "ip_allocation",
            Self::Backup => "backup",
            Self::PanelSetting => "panel_setting",
            Self::Task => "task",
            Self::Session => "session",
            Self::Transfer => "transfer",
            Self::Database => "database",
            Self::Schedule => "schedule",
            Self::Egg => "egg",
            Self::Mount => "mount",
            Self::Legacy => "legacy",
            Self::None => "none",
        }
    }
}
impl fmt::Display for SubjectType {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for SubjectType {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "organization" => Ok(Self::Organization),
            "user" => Ok(Self::User),
            "server" => Ok(Self::Server),
            "node" => Ok(Self::Node),
            "role" => Ok(Self::Role),
            "api_key" => Ok(Self::ApiKey),
            "invitation" => Ok(Self::Invitation),
            "ip_allocation" => Ok(Self::IpAllocation),
            "backup" => Ok(Self::Backup),
            "panel_setting" => Ok(Self::PanelSetting),
            "task" => Ok(Self::Task),
            "session" => Ok(Self::Session),
            "transfer" => Ok(Self::Transfer),
            "database" => Ok(Self::Database),
            "schedule" => Ok(Self::Schedule),
            "egg" => Ok(Self::Egg),
            "mount" => Ok(Self::Mount),
            "legacy" => Ok(Self::Legacy),
            "none" => Ok(Self::None),
            _ => Err(DomainError::validation("subject_type", "unknown")),
        }
    }
}

/// A record affected by an audited operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditSubject {
    kind: SubjectType,
    id: String,
    label: Option<String>,
}

impl AuditSubject {
    /// Build a subject from a type, identifier, and optional display label.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the identifier is blank.
    pub fn new(
        kind: SubjectType,
        id: impl Into<String>,
        label: Option<String>,
    ) -> Result<Self, DomainError> {
        let id = id.into();
        if id.trim().is_empty() {
            return Err(DomainError::validation("subject_id", "blank"));
        }
        Ok(Self { kind, id, label })
    }

    /// Build an organization subject.
    #[must_use]
    pub fn organization(id: OrganizationId, label: Option<String>) -> Self {
        Self {
            kind: SubjectType::Organization,
            id: id.to_string(),
            label,
        }
    }

    /// Build a user subject.
    #[must_use]
    pub fn user(id: UserId, label: Option<String>) -> Self {
        Self {
            kind: SubjectType::User,
            id: id.to_string(),
            label,
        }
    }

    /// Build a server subject.
    #[must_use]
    pub fn server(id: ServerId, label: Option<String>) -> Self {
        Self {
            kind: SubjectType::Server,
            id: id.to_string(),
            label,
        }
    }

    /// Build a node subject.
    #[must_use]
    pub fn node(id: NodeId, label: Option<String>) -> Self {
        Self {
            kind: SubjectType::Node,
            id: id.to_string(),
            label,
        }
    }

    /// The subject kind.
    #[must_use]
    pub fn kind(&self) -> SubjectType {
        self.kind
    }

    /// The subject identifier.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The optional display label.
    #[must_use]
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }
}

/// The actor that performed an audited operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Actor {
    /// A panel user, optionally acting through an API key.
    User {
        /// The user identifier.
        id: UserId,
        /// The display label captured at the time of the action.
        label: String,
        /// The role the user acted with, when known.
        role: Option<String>,
        /// How the user authenticated.
        auth_method: AuthMethod,
        /// The API key used, when the action came through one.
        token_id: Option<ApiKeyId>,
    },
    /// An API token acting on behalf of its owner.
    ApiToken {
        /// The token identifier.
        id: ApiKeyId,
        /// The owner of the token.
        owner_id: UserId,
        /// The creator of the token, when different from the owner.
        creator_id: Option<UserId>,
        /// The token display label.
        label: String,
        /// The role the token carries, when known.
        role: Option<String>,
    },
    /// An automatic panel or worker component.
    System {
        /// The component that made the decision.
        component: String,
        /// The rule or policy that triggered it, when applicable.
        rule: Option<String>,
    },
    /// A node agent reporting an event.
    Agent {
        /// The reporting node.
        node_id: NodeId,
        /// The node display label.
        label: String,
    },
    /// An unidentified caller, such as a failed login attempt.
    Anonymous {
        /// The attempted identifier.
        identifier: String,
    },
}

impl Actor {
    /// Build a user actor.
    #[must_use]
    pub fn user(
        id: UserId,
        label: impl Into<String>,
        role: Option<&str>,
        auth_method: AuthMethod,
    ) -> Self {
        Self::User {
            id,
            label: label.into(),
            role: role.map(str::to_owned),
            auth_method,
            token_id: None,
        }
    }

    /// Build a user actor that authenticated through an API key.
    #[must_use]
    pub fn user_with_token(
        id: UserId,
        label: impl Into<String>,
        role: Option<&str>,
        token_id: ApiKeyId,
    ) -> Self {
        Self::User {
            id,
            label: label.into(),
            role: role.map(str::to_owned),
            auth_method: AuthMethod::ApiKey,
            token_id: Some(token_id),
        }
    }

    /// Build an API token actor.
    #[must_use]
    pub fn api_token(
        id: ApiKeyId,
        owner_id: UserId,
        creator_id: Option<UserId>,
        label: impl Into<String>,
        role: Option<&str>,
    ) -> Self {
        Self::ApiToken {
            id,
            owner_id,
            creator_id,
            label: label.into(),
            role: role.map(str::to_owned),
        }
    }

    /// Build a system actor.
    #[must_use]
    pub fn system(component: impl Into<String>, rule: Option<&str>) -> Self {
        Self::System {
            component: component.into(),
            rule: rule.map(str::to_owned),
        }
    }

    /// Build an agent actor.
    #[must_use]
    pub fn agent(node_id: NodeId, label: impl Into<String>) -> Self {
        Self::Agent {
            node_id,
            label: label.into(),
        }
    }

    /// Build an anonymous actor for an unidentified attempt.
    #[must_use]
    pub fn anonymous(identifier: impl Into<String>) -> Self {
        Self::Anonymous {
            identifier: identifier.into(),
        }
    }

    /// The actor kind wire string.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::User { .. } => "user",
            Self::ApiToken { .. } => "api_token",
            Self::System { .. } => "system",
            Self::Agent { .. } => "agent",
            Self::Anonymous { .. } => "anonymous",
        }
    }

    /// The UUID stored in the actor id column, when the actor has one.
    #[must_use]
    pub fn actor_id(&self) -> Option<Uuid> {
        match self {
            Self::User { id, .. } => Some(id.as_uuid()),
            Self::ApiToken { owner_id, .. } => Some(owner_id.as_uuid()),
            Self::Agent { node_id, .. } => Some(node_id.as_uuid()),
            Self::System { .. } | Self::Anonymous { .. } => None,
        }
    }

    /// The acting user, including the owner of an API token.
    #[must_use]
    pub fn user_id(&self) -> Option<UserId> {
        match self {
            Self::User { id, .. } => Some(*id),
            Self::ApiToken { owner_id, .. } => Some(*owner_id),
            Self::System { .. } | Self::Agent { .. } | Self::Anonymous { .. } => None,
        }
    }

    /// The API token used, when the action came through one.
    #[must_use]
    pub fn token_id(&self) -> Option<ApiKeyId> {
        match self {
            Self::User { token_id, .. } => *token_id,
            Self::ApiToken { id, .. } => Some(*id),
            Self::System { .. } | Self::Agent { .. } | Self::Anonymous { .. } => None,
        }
    }

    /// The reporting node, for an agent actor.
    #[must_use]
    pub fn node_id(&self) -> Option<NodeId> {
        match self {
            Self::Agent { node_id, .. } => Some(*node_id),
            _ => None,
        }
    }

    /// The display label.
    #[must_use]
    pub fn label(&self) -> &str {
        match self {
            Self::User { label, .. } | Self::ApiToken { label, .. } | Self::Agent { label, .. } => {
                label
            }
            Self::System { component, .. } => component,
            Self::Anonymous { identifier } => identifier,
        }
    }

    /// The role or rule the actor acted under.
    #[must_use]
    pub fn role(&self) -> Option<&str> {
        match self {
            Self::User { role, .. } | Self::ApiToken { role, .. } => role.as_deref(),
            Self::System { rule, .. } => rule.as_deref(),
            Self::Agent { .. } | Self::Anonymous { .. } => None,
        }
    }

    /// How the actor authenticated.
    #[must_use]
    pub fn auth_method(&self) -> Option<AuthMethod> {
        match self {
            Self::User { auth_method, .. } => Some(*auth_method),
            Self::ApiToken { .. } => Some(AuthMethod::ApiKey),
            Self::System { .. } => Some(AuthMethod::System),
            Self::Agent { .. } => Some(AuthMethod::Agent),
            Self::Anonymous { .. } => Some(AuthMethod::Anonymous),
        }
    }
}

/// A single changed field with its previous and new values.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldChange {
    field: String,
    previous: Option<Value>,
    current: Option<Value>,
    redacted: bool,
}

impl FieldChange {
    /// Build a field change, redacting secret fields and bounding values.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the field name is blank.
    pub fn new(
        field: impl Into<String>,
        previous: Option<Value>,
        current: Option<Value>,
    ) -> Result<Self, DomainError> {
        let field = field.into();
        if field.trim().is_empty() {
            return Err(DomainError::validation("field", "blank"));
        }

        if is_secret_key(&field) {
            return Ok(Self {
                field,
                previous: None,
                current: None,
                redacted: true,
            });
        }

        Ok(Self {
            field,
            previous: previous.map(|value| redact_value(&value, DEFAULT_MAX_PROPERTY_BYTES)),
            current: current.map(|value| redact_value(&value, DEFAULT_MAX_PROPERTY_BYTES)),
            redacted: false,
        })
    }

    /// Build the change between two values, or `None` when they are equal.
    ///
    /// This is the unchanged-save suppression rule: a save that changes
    /// nothing produces no field change and therefore no audit entry.
    #[must_use]
    pub fn diff(
        field: impl Into<String>,
        previous: Option<Value>,
        current: Option<Value>,
    ) -> Option<Self> {
        if previous == current {
            return None;
        }

        let field = field.into();
        if is_secret_key(&field) {
            return Some(Self {
                field,
                previous: None,
                current: None,
                redacted: true,
            });
        }

        Some(Self {
            field,
            previous: previous.map(|value| redact_value(&value, DEFAULT_MAX_PROPERTY_BYTES)),
            current: current.map(|value| redact_value(&value, DEFAULT_MAX_PROPERTY_BYTES)),
            redacted: false,
        })
    }

    /// The changed field name.
    #[must_use]
    pub fn field(&self) -> &str {
        &self.field
    }

    /// The previous value, omitted for a secret field.
    #[must_use]
    pub fn previous(&self) -> Option<&Value> {
        self.previous.as_ref()
    }

    /// The new value, omitted for a secret field.
    #[must_use]
    pub fn current(&self) -> Option<&Value> {
        self.current.as_ref()
    }

    /// Whether the values were omitted because the field is secret.
    #[must_use]
    pub fn is_redacted(&self) -> bool {
        self.redacted
    }
}

/// Compute the changed fields between two JSON object snapshots.
///
/// Fields that are equal are omitted, secret fields are marked redacted with
/// their values dropped, and the remaining values are bounded.
#[must_use]
pub fn field_changes(before: &Value, after: &Value) -> Vec<FieldChange> {
    let empty = serde_json::Map::new();
    let before = before.as_object().unwrap_or(&empty);
    let after = after.as_object().unwrap_or(&empty);
    let mut keys: Vec<&String> = before.keys().chain(after.keys()).collect();
    keys.sort();
    keys.dedup();
    keys.into_iter()
        .filter_map(|key| {
            FieldChange::diff(
                key.clone(),
                before.get(key).cloned(),
                after.get(key).cloned(),
            )
        })
        .collect()
}

/// The input for appending an audit entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditDraft {
    id: AuditEntryId,
    event_id: AuditEventId,
    occurred_at: jiff::Timestamp,
    event: AuditEvent,
    outcome: AuditOutcome,
    actor: Actor,
    organization_id: Option<OrganizationId>,
    server_id: Option<ServerId>,
    node_id: Option<NodeId>,
    subjects: Vec<AuditSubject>,
    source: AuditSource,
    ip: Option<String>,
    user_agent: Option<String>,
    correlation_id: CorrelationId,
    intent_id: Option<IntentId>,
    changes: Vec<FieldChange>,
    properties: Value,
}

impl AuditDraft {
    /// Start a draft for an event by an actor at a time.
    #[must_use]
    pub fn new(event: AuditEvent, actor: Actor, occurred_at: jiff::Timestamp) -> Self {
        Self {
            id: AuditEntryId::new(),
            event_id: AuditEventId::new(),
            occurred_at: normalize_timestamp(occurred_at),
            event,
            outcome: AuditOutcome::Success,
            actor,
            organization_id: None,
            server_id: None,
            node_id: None,
            subjects: Vec::new(),
            source: AuditSource::Panel,
            ip: None,
            user_agent: None,
            correlation_id: CorrelationId::new(),
            intent_id: None,
            changes: Vec::new(),
            properties: Value::Object(serde_json::Map::new()),
        }
    }

    /// Set the entry identifier.
    #[must_use]
    pub fn with_id(mut self, id: AuditEntryId) -> Self {
        self.id = id;
        self
    }

    /// Set the idempotency key.
    #[must_use]
    pub fn with_event_id(mut self, event_id: AuditEventId) -> Self {
        self.event_id = event_id;
        self
    }

    /// Set the outcome.
    #[must_use]
    pub fn with_outcome(mut self, outcome: AuditOutcome) -> Self {
        self.outcome = outcome;
        self
    }

    /// Set the organization the operation belongs to.
    #[must_use]
    pub fn with_organization(mut self, organization_id: OrganizationId) -> Self {
        self.organization_id = Some(organization_id);
        self
    }

    /// Set the server the operation belongs to.
    #[must_use]
    pub fn with_server(mut self, server_id: ServerId) -> Self {
        self.server_id = Some(server_id);
        self
    }

    /// Set the node the operation belongs to.
    #[must_use]
    pub fn with_node(mut self, node_id: NodeId) -> Self {
        self.node_id = Some(node_id);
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

    /// Set where the entry came from.
    #[must_use]
    pub fn with_source(mut self, source: AuditSource) -> Self {
        self.source = source;
        self
    }

    /// Set the client address and user agent, bounded for storage.
    #[must_use]
    pub fn with_client(mut self, ip: Option<String>, user_agent: Option<String>) -> Self {
        self.ip = ip.map(|value| bound_text(&value, 64));
        self.user_agent = user_agent.map(|value| bound_text(&value, 512));
        self
    }

    /// Set the correlation identifier.
    #[must_use]
    pub fn with_correlation(mut self, correlation_id: CorrelationId) -> Self {
        self.correlation_id = correlation_id;
        self
    }

    /// Set the intent identifier linking an intent to its outcome.
    #[must_use]
    pub fn with_intent(mut self, intent_id: IntentId) -> Self {
        self.intent_id = Some(intent_id);
        self
    }

    /// Replace the changed fields.
    #[must_use]
    pub fn with_changes(mut self, changes: Vec<FieldChange>) -> Self {
        self.changes = changes;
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

    /// The entry identifier.
    #[must_use]
    pub fn id(&self) -> AuditEntryId {
        self.id
    }

    /// The idempotency key.
    #[must_use]
    pub fn event_id(&self) -> AuditEventId {
        self.event_id
    }

    /// When the audited operation occurred.
    #[must_use]
    pub fn occurred_at(&self) -> jiff::Timestamp {
        self.occurred_at
    }

    /// The event name.
    #[must_use]
    pub fn event(&self) -> AuditEvent {
        self.event
    }

    /// The outcome.
    #[must_use]
    pub fn outcome(&self) -> AuditOutcome {
        self.outcome
    }

    /// The actor.
    #[must_use]
    pub fn actor(&self) -> &Actor {
        &self.actor
    }

    /// The organization, when applicable.
    #[must_use]
    pub fn organization_id(&self) -> Option<OrganizationId> {
        self.organization_id
    }

    /// The server, when applicable.
    #[must_use]
    pub fn server_id(&self) -> Option<ServerId> {
        self.server_id
    }

    /// The node, when applicable.
    #[must_use]
    pub fn node_id(&self) -> Option<NodeId> {
        self.node_id
    }

    /// The affected subjects.
    #[must_use]
    pub fn subjects(&self) -> &[AuditSubject] {
        &self.subjects
    }

    /// Where the entry came from.
    #[must_use]
    pub fn source(&self) -> AuditSource {
        self.source
    }

    /// The client address, when recorded.
    #[must_use]
    pub fn ip(&self) -> Option<&str> {
        self.ip.as_deref()
    }

    /// The user agent, when recorded.
    #[must_use]
    pub fn user_agent(&self) -> Option<&str> {
        self.user_agent.as_deref()
    }

    /// The correlation identifier.
    #[must_use]
    pub fn correlation_id(&self) -> CorrelationId {
        self.correlation_id
    }

    /// The intent identifier, when this entry is an intent or outcome.
    #[must_use]
    pub fn intent_id(&self) -> Option<IntentId> {
        self.intent_id
    }

    /// The changed fields.
    #[must_use]
    pub fn changes(&self) -> &[FieldChange] {
        &self.changes
    }

    /// The redacted, bounded properties.
    #[must_use]
    pub fn properties(&self) -> &Value {
        &self.properties
    }

    /// Whether the draft carries no field changes.
    #[must_use]
    pub fn is_unchanged(&self) -> bool {
        self.changes.is_empty()
    }

    /// Replace properties with already-redacted stored values.
    ///
    /// Adapters restoring a persisted entry use this; callers building new
    /// entries use [`AuditDraft::with_properties`] so redaction always runs.
    #[must_use]
    pub fn with_stored_properties(mut self, properties: Value) -> Self {
        self.properties = properties;
        self
    }
}

/// A persisted audit entry in the hash chain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditEntry {
    draft: AuditDraft,
    sequence: u64,
    recorded_at: jiff::Timestamp,
    prev_hash: Option<Vec<u8>>,
    hash: Vec<u8>,
}

impl AuditEntry {
    /// Build a persisted entry and compute its chain hash.
    #[must_use]
    pub fn new(
        draft: AuditDraft,
        sequence: u64,
        recorded_at: jiff::Timestamp,
        prev_hash: Option<Vec<u8>>,
    ) -> Self {
        let recorded_at = normalize_timestamp(recorded_at);
        let hash = crate::hash::compute_hash(prev_hash.as_deref(), &draft, recorded_at);
        Self {
            draft,
            sequence,
            recorded_at,
            prev_hash,
            hash,
        }
    }

    /// The underlying draft fields.
    #[must_use]
    pub fn draft(&self) -> &AuditDraft {
        &self.draft
    }

    /// The entry identifier.
    #[must_use]
    pub fn id(&self) -> AuditEntryId {
        self.draft.id()
    }

    /// The idempotency key.
    #[must_use]
    pub fn event_id(&self) -> AuditEventId {
        self.draft.event_id()
    }

    /// The chain sequence number.
    #[must_use]
    pub fn sequence(&self) -> u64 {
        self.sequence
    }

    /// When the audited operation occurred.
    #[must_use]
    pub fn occurred_at(&self) -> jiff::Timestamp {
        self.draft.occurred_at()
    }

    /// When the entry was recorded.
    #[must_use]
    pub fn recorded_at(&self) -> jiff::Timestamp {
        self.recorded_at
    }

    /// The event name.
    #[must_use]
    pub fn event(&self) -> AuditEvent {
        self.draft.event()
    }

    /// The event category.
    #[must_use]
    pub fn category(&self) -> crate::event::AuditCategory {
        self.draft.event().category()
    }

    /// The outcome.
    #[must_use]
    pub fn outcome(&self) -> AuditOutcome {
        self.draft.outcome()
    }

    /// The actor.
    #[must_use]
    pub fn actor(&self) -> &Actor {
        self.draft.actor()
    }

    /// The acting user, including the owner of an API token.
    #[must_use]
    pub fn actor_user_id(&self) -> Option<UserId> {
        self.draft.actor().user_id()
    }

    /// The organization, when applicable.
    #[must_use]
    pub fn organization_id(&self) -> Option<OrganizationId> {
        self.draft.organization_id()
    }

    /// The server, when applicable.
    #[must_use]
    pub fn server_id(&self) -> Option<ServerId> {
        self.draft.server_id()
    }

    /// The node, when applicable.
    #[must_use]
    pub fn node_id(&self) -> Option<NodeId> {
        self.draft.node_id()
    }

    /// The affected subjects.
    #[must_use]
    pub fn subjects(&self) -> &[AuditSubject] {
        self.draft.subjects()
    }

    /// Where the entry came from.
    #[must_use]
    pub fn source(&self) -> AuditSource {
        self.draft.source()
    }

    /// The client address, when recorded.
    #[must_use]
    pub fn ip(&self) -> Option<&str> {
        self.draft.ip()
    }

    /// The user agent, when recorded.
    #[must_use]
    pub fn user_agent(&self) -> Option<&str> {
        self.draft.user_agent()
    }

    /// The correlation identifier.
    #[must_use]
    pub fn correlation_id(&self) -> CorrelationId {
        self.draft.correlation_id()
    }

    /// The intent identifier, when this entry is an intent or outcome.
    #[must_use]
    pub fn intent_id(&self) -> Option<IntentId> {
        self.draft.intent_id()
    }

    /// The changed fields.
    #[must_use]
    pub fn changes(&self) -> &[FieldChange] {
        self.draft.changes()
    }

    /// The redacted, bounded properties.
    #[must_use]
    pub fn properties(&self) -> &Value {
        self.draft.properties()
    }

    /// The hash of the previous entry, or `None` for the first entry.
    #[must_use]
    pub fn prev_hash(&self) -> Option<&[u8]> {
        self.prev_hash.as_deref()
    }

    /// The entry hash.
    #[must_use]
    pub fn hash(&self) -> &[u8] {
        &self.hash
    }

    /// The entry hash encoded as lowercase hex.
    #[must_use]
    pub fn hash_hex(&self) -> String {
        hex::encode(&self.hash)
    }

    /// Whether this entry's previous hash and hash match the chain rule.
    #[must_use]
    pub fn verify(&self, expected_prev: Option<&[u8]>) -> bool {
        let prev_matches = match (self.prev_hash.as_deref(), expected_prev) {
            (None, None) => true,
            (Some(actual), Some(expected)) => actual == expected,
            _ => false,
        };
        prev_matches
            && crate::hash::compute_hash(self.prev_hash.as_deref(), &self.draft, self.recorded_at)
                == self.hash
    }

    /// A copy with client address and user agent removed for scoped views.
    #[must_use]
    pub fn redacted_client_details(&self) -> Self {
        let mut draft = self.draft.clone();
        draft.ip = None;
        draft.user_agent = None;
        Self::new(
            draft,
            self.sequence,
            self.recorded_at,
            self.prev_hash.clone(),
        )
    }

    /// Rebuild an entry from persisted fields without recomputing its hash.
    ///
    /// Chain verification needs the stored hash to detect tampering.
    #[must_use]
    pub fn from_stored(
        draft: AuditDraft,
        sequence: u64,
        recorded_at: jiff::Timestamp,
        prev_hash: Option<Vec<u8>>,
        hash: Vec<u8>,
    ) -> Self {
        Self {
            draft,
            sequence,
            recorded_at,
            prev_hash,
            hash,
        }
    }
}

/// Truncate an instant to the microsecond precision Postgres stores.
pub(crate) fn normalize_timestamp(timestamp: jiff::Timestamp) -> jiff::Timestamp {
    let nanos = timestamp.as_nanosecond();
    let truncated = nanos.div_euclid(1_000) * 1_000;
    jiff::Timestamp::from_nanosecond(truncated).unwrap_or(timestamp)
}
