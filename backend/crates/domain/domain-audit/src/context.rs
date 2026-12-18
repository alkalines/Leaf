//! Request-scoped actor context passed to audited service operations.

use leaf_kernel::id::{CorrelationId, NodeId, UserId};

use crate::entry::{Actor, AuditDraft};
use crate::event::{AuditEvent, AuditSource, AuthMethod};

/// The actor, client details, and correlation carried into an audit entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditContext {
    actor: Actor,
    ip: Option<String>,
    user_agent: Option<String>,
    correlation_id: CorrelationId,
}

impl AuditContext {
    /// Build a context for a user with fallback display details.
    #[must_use]
    pub fn user(user_id: UserId) -> Self {
        Self::from_actor(Actor::user(
            user_id,
            user_id.to_string(),
            None,
            AuthMethod::Session,
        ))
    }

    /// Build a context around a fully resolved actor.
    #[must_use]
    pub fn from_actor(actor: Actor) -> Self {
        Self {
            actor,
            ip: None,
            user_agent: None,
            correlation_id: CorrelationId::new(),
        }
    }

    /// Build a system context for an automatic decision.
    #[must_use]
    pub fn system(component: impl Into<String>, rule: Option<&str>) -> Self {
        Self::from_actor(Actor::system(component, rule))
    }

    /// Build a context for a node agent report.
    #[must_use]
    pub fn agent(node_id: NodeId, label: impl Into<String>) -> Self {
        Self::from_actor(Actor::agent(node_id, label))
    }

    /// Build a context for an unidentified attempt.
    #[must_use]
    pub fn anonymous(identifier: impl Into<String>) -> Self {
        Self::from_actor(Actor::anonymous(identifier))
    }

    /// Record the client address and user agent.
    #[must_use]
    pub fn with_client(mut self, ip: Option<String>, user_agent: Option<String>) -> Self {
        self.ip = ip;
        self.user_agent = user_agent;
        self
    }

    /// Replace the correlation identifier.
    #[must_use]
    pub fn with_correlation(mut self, correlation_id: CorrelationId) -> Self {
        self.correlation_id = correlation_id;
        self
    }

    /// Replace the actor.
    #[must_use]
    pub fn with_actor(mut self, actor: Actor) -> Self {
        self.actor = actor;
        self
    }

    /// The resolved actor.
    #[must_use]
    pub fn actor(&self) -> &Actor {
        &self.actor
    }

    /// The acting user, including the owner of an API token.
    #[must_use]
    pub fn user_id(&self) -> Option<UserId> {
        self.actor.user_id()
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

    /// Start a draft carrying this context's actor, client, and correlation.
    #[must_use]
    pub fn draft(&self, event: AuditEvent, occurred_at: jiff::Timestamp) -> AuditDraft {
        let source = match self.actor.auth_method() {
            Some(AuthMethod::ApiKey) => AuditSource::Api,
            Some(AuthMethod::Agent) => AuditSource::Agent,
            Some(AuthMethod::System) => AuditSource::System,
            _ => AuditSource::Panel,
        };
        AuditDraft::new(event, self.actor.clone(), occurred_at)
            .with_source(source)
            .with_client(self.ip.clone(), self.user_agent.clone())
            .with_correlation(self.correlation_id)
    }
}

impl From<UserId> for AuditContext {
    fn from(user_id: UserId) -> Self {
        Self::user(user_id)
    }
}
