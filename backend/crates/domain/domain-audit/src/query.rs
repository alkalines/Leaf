//! Audit queries, visibility scopes, and cursor pages.

use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ApiKeyId, NodeId, OrganizationId, ServerId, UserId};

use crate::entry::{AuditEntry, SubjectType};
use crate::event::{AuditCategory, AuditEvent, AuditOutcome};

/// The default number of entries returned by an audit query.
pub const DEFAULT_QUERY_LIMIT: usize = 25;

/// The maximum number of entries returned by an audit query.
pub const MAX_QUERY_LIMIT: usize = 200;

/// Filters over the audit ledger.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditQuery {
    /// Only entries of this category.
    pub category: Option<AuditCategory>,
    /// Only entries with this event.
    pub event: Option<AuditEvent>,
    /// Only entries with this outcome.
    pub outcome: Option<AuditOutcome>,
    /// Only entries performed by this user or token owner.
    pub actor_id: Option<UserId>,
    /// Only entries performed through this API token.
    pub token_id: Option<ApiKeyId>,
    /// Only entries for this organization.
    pub organization_id: Option<OrganizationId>,
    /// Only entries for this server.
    pub server_id: Option<ServerId>,
    /// Only entries whose node is in this set.
    pub node_ids: Option<Vec<NodeId>>,
    /// Only entries with a subject of this type.
    pub subject_type: Option<SubjectType>,
    /// Only entries with a subject carrying this identifier.
    pub subject_id: Option<String>,
    /// Only entries whose event, category, outcome, or actor label contains this text.
    pub search: Option<String>,
    /// Only entries at or after this instant.
    pub from: Option<jiff::Timestamp>,
    /// Only entries at or before this instant.
    pub to: Option<jiff::Timestamp>,
    /// Return entries with a sequence strictly below this cursor.
    pub cursor: Option<u64>,
    /// Skip this many matching entries, used by page-numbered views.
    pub offset: Option<u64>,
    /// The maximum number of entries to return.
    pub limit: usize,
}

impl Default for AuditQuery {
    fn default() -> Self {
        Self {
            category: None,
            event: None,
            outcome: None,
            actor_id: None,
            token_id: None,
            organization_id: None,
            server_id: None,
            node_ids: None,
            subject_type: None,
            subject_id: None,
            search: None,
            from: None,
            to: None,
            cursor: None,
            offset: None,
            limit: DEFAULT_QUERY_LIMIT,
        }
    }
}

impl AuditQuery {
    /// An empty query with the default page size.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the page size, bounded by [`MAX_QUERY_LIMIT`].
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the limit is zero or above the
    /// maximum.
    pub fn with_limit(mut self, limit: usize) -> Result<Self, DomainError> {
        if limit == 0 || limit > MAX_QUERY_LIMIT {
            return Err(DomainError::validation("limit", "out of range"));
        }
        self.limit = limit;
        Ok(self)
    }

    /// Whether an entry matches the query filters.
    #[must_use]
    pub fn matches(&self, entry: &AuditEntry) -> bool {
        self.category
            .is_none_or(|category| entry.category() == category)
            && self.event.is_none_or(|event| entry.event() == event)
            && self
                .outcome
                .is_none_or(|outcome| entry.outcome() == outcome)
            && self
                .actor_id
                .is_none_or(|actor| entry.actor().user_id() == Some(actor))
            && self
                .token_id
                .is_none_or(|token| entry.actor().token_id() == Some(token))
            && self
                .organization_id
                .is_none_or(|organization| entry.organization_id() == Some(organization))
            && self
                .server_id
                .is_none_or(|server| entry.server_id() == Some(server))
            && self
                .node_ids
                .as_ref()
                .is_none_or(|nodes| entry.node_id().is_some_and(|node| nodes.contains(&node)))
            && self.subject_type.is_none_or(|kind| {
                entry
                    .subjects()
                    .iter()
                    .any(|subject| subject.kind() == kind)
            })
            && self
                .subject_id
                .as_deref()
                .is_none_or(|id| entry.subjects().iter().any(|subject| subject.id() == id))
            && self.search.as_deref().is_none_or(|search| {
                let term = search.to_lowercase();
                let actor = entry.actor();
                [
                    entry.event().as_str().to_lowercase(),
                    entry.category().as_str().to_lowercase(),
                    entry.outcome().as_str().to_lowercase(),
                    actor.label().to_lowercase(),
                ]
                .iter()
                .any(|value| value.contains(&term))
            })
            && self.from.is_none_or(|from| entry.occurred_at() >= from)
            && self.to.is_none_or(|to| entry.occurred_at() <= to)
    }
}

/// How much of an organization's audit log a member may read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OrganizationAuditRole {
    /// The organization owner sees the full log.
    Owner,
    /// An organization administrator sees the full log.
    Admin,
    /// A regular member sees only entries where they are the actor.
    Member,
}

impl OrganizationAuditRole {
    /// Whether the role reads the full organization log.
    #[must_use]
    pub fn sees_full_log(&self) -> bool {
        matches!(self, Self::Owner | Self::Admin)
    }
}

/// The visibility scope resolved from the authenticated identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuditScope {
    /// The global administrator feed, optionally restricted to nodes.
    Global {
        /// The nodes the administrator may see, or `None` for all nodes.
        allowed_nodes: Option<Vec<NodeId>>,
    },
    /// An organization's audit log, with the caller's role.
    Organization {
        /// The organization being read.
        organization_id: OrganizationId,
        /// The authenticated caller.
        caller_id: UserId,
        /// The caller's role in the organization.
        role: OrganizationAuditRole,
    },
    /// The caller's own activity feed.
    SelfOnly {
        /// The authenticated caller.
        user_id: UserId,
    },
    /// One server's audit feed.
    Server {
        /// The server being read.
        server_id: ServerId,
        /// The authenticated caller.
        caller_id: UserId,
        /// Whether the caller may see every actor's client details.
        sees_client_details: bool,
        /// Actors whose client details remain visible when administrator
        /// client details are hidden; `None` shows every actor's details.
        visible_client_detail_actors: Option<Vec<UserId>>,
    },
    /// An API-token scope confined to its organization or owner.
    Token {
        /// The token owner.
        owner_id: UserId,
        /// The organization the token belongs to, when organization-owned.
        organization_id: Option<OrganizationId>,
        /// The nodes the token may see, or `None` for all nodes.
        allowed_nodes: Option<Vec<NodeId>>,
    },
}

impl AuditScope {
    /// Validate a query against the scope, rejecting cross-organization
    /// filters as not found.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the query names an organization
    /// outside the scope.
    pub fn validate_query(&self, query: &AuditQuery) -> Result<(), DomainError> {
        match self {
            Self::Organization {
                organization_id, ..
            }
            | Self::Token {
                organization_id: Some(organization_id),
                ..
            } => {
                if let Some(requested) = query.organization_id
                    && requested != *organization_id
                {
                    return Err(DomainError::not_found("organization"));
                }
            }
            Self::Token {
                organization_id: None,
                ..
            } => {
                if query.organization_id.is_some() {
                    return Err(DomainError::not_found("organization"));
                }
            }
            Self::Global { .. } | Self::SelfOnly { .. } => {}
            Self::Server { server_id, .. } => {
                if let Some(requested) = query.server_id
                    && requested != *server_id
                {
                    return Err(DomainError::not_found("server"));
                }
            }
        }
        Ok(())
    }

    /// Whether an entry is visible in the scope.
    #[must_use]
    pub fn allows(&self, entry: &AuditEntry) -> bool {
        match self {
            Self::Global { allowed_nodes } => node_allowed(allowed_nodes.as_deref(), entry),
            Self::Organization {
                organization_id,
                caller_id,
                role,
            } => {
                entry.organization_id() == Some(*organization_id)
                    && (role.sees_full_log() || entry.actor().user_id() == Some(*caller_id))
            }
            Self::SelfOnly { user_id } => entry.actor().user_id() == Some(*user_id),
            Self::Server { server_id, .. } => entry.server_id() == Some(*server_id),
            Self::Token {
                owner_id,
                organization_id,
                allowed_nodes,
            } => {
                if !node_allowed(allowed_nodes.as_deref(), entry) {
                    return false;
                }
                match organization_id {
                    Some(organization_id) => entry.organization_id() == Some(*organization_id),
                    None => entry.actor().user_id() == Some(*owner_id),
                }
            }
        }
    }

    /// Whether the scope may see an entry's client address and user agent.
    #[must_use]
    pub fn may_view_client_details(&self, entry: &AuditEntry) -> bool {
        match self {
            Self::Organization {
                caller_id, role, ..
            } if !role.sees_full_log() => entry.actor().user_id() == Some(*caller_id),
            Self::SelfOnly { user_id } => entry.actor().user_id() == Some(*user_id),
            Self::Server {
                caller_id,
                sees_client_details,
                visible_client_detail_actors,
                ..
            } => {
                if *sees_client_details {
                    return true;
                }
                match visible_client_detail_actors {
                    None => true,
                    Some(allowed) => match entry.actor().user_id() {
                        None => true,
                        Some(actor_id) => actor_id == *caller_id || allowed.contains(&actor_id),
                    },
                }
            }
            _ => true,
        }
    }

    /// Return the entry as visible in the scope, hiding client details when
    /// the caller may not see them.
    #[must_use]
    pub fn visible_entry(&self, entry: &AuditEntry) -> AuditEntry {
        if self.may_view_client_details(entry) {
            entry.clone()
        } else {
            entry.redacted_client_details()
        }
    }
}

fn node_allowed(allowed_nodes: Option<&[NodeId]>, entry: &AuditEntry) -> bool {
    match allowed_nodes {
        None => true,
        Some(nodes) => entry.node_id().is_some_and(|node| nodes.contains(&node)),
    }
}

/// A cursor- or page-paginated slice of audit entries, newest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditPage {
    entries: Vec<AuditEntry>,
    next_cursor: Option<u64>,
    total: Option<u64>,
}

impl AuditPage {
    /// Build a page.
    #[must_use]
    pub fn new(entries: Vec<AuditEntry>, next_cursor: Option<u64>) -> Self {
        Self {
            entries,
            next_cursor,
            total: None,
        }
    }

    /// Attach the total number of matching entries for page-numbered views.
    #[must_use]
    pub fn with_total(mut self, total: u64) -> Self {
        self.total = Some(total);
        self
    }

    /// The entries in the page.
    #[must_use]
    pub fn entries(&self) -> &[AuditEntry] {
        &self.entries
    }

    /// Consume the page into its entries.
    #[must_use]
    pub fn into_entries(self) -> Vec<AuditEntry> {
        self.entries
    }

    /// The cursor for the next page, when more entries exist.
    #[must_use]
    pub fn next_cursor(&self) -> Option<u64> {
        self.next_cursor
    }

    /// The total number of matching entries, when the query requested a page.
    #[must_use]
    pub fn total(&self) -> Option<u64> {
        self.total
    }
}
