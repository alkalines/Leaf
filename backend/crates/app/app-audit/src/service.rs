//! `AuditService`: recording, scoped queries, integrity, and reconciliation.

use std::sync::Arc;

use domain_access::{Permission, PermissionSet};
use domain_audit::{
    ActivityDraft, ActivityEntry, ActivityPage, ActivityQuery, ActivityScope, Actor, AuditContext,
    AuditDraft, AuditEntry, AuditEvent, AuditIntegrityReport, AuditOutcome, AuditPage, AuditQuery,
    AuditRepository, AuditScope, AuditSink, AuditTransaction, AuditUnitOfWork,
    OrganizationAuditRole,
};
use domain_organizations::{MemberRole, OrganizationRepository};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{AuditEntryId, AuditEventId, NodeId, OrganizationId, ServerId, UserId};

/// The cache-control value every audit query response carries.
pub const AUDIT_CACHE_CONTROL: &str = "no-store";

/// The authenticated caller asking for audit records.
#[derive(Debug, Clone)]
pub struct AuditCaller {
    context: AuditContext,
    permissions: PermissionSet,
    allowed_nodes: Option<Vec<NodeId>>,
    from_api_key: bool,
    token_organization_id: Option<OrganizationId>,
}

impl AuditCaller {
    /// Build a caller for a user session.
    #[must_use]
    pub fn user(user_id: UserId, permissions: PermissionSet) -> Self {
        Self {
            context: AuditContext::user(user_id),
            permissions,
            allowed_nodes: None,
            from_api_key: false,
            token_organization_id: None,
        }
    }

    /// Replace the actor and client context.
    #[must_use]
    pub fn with_context(mut self, context: AuditContext) -> Self {
        self.context = context;
        self
    }

    /// Restrict the caller to a set of nodes.
    #[must_use]
    pub fn with_allowed_nodes(mut self, allowed_nodes: Option<Vec<NodeId>>) -> Self {
        self.allowed_nodes = allowed_nodes;
        self
    }

    /// Mark the caller as an API-token request, confined to the organization
    /// when the token is organization-owned.
    #[must_use]
    pub fn with_token(mut self, token_organization_id: Option<OrganizationId>) -> Self {
        self.from_api_key = true;
        self.token_organization_id = token_organization_id;
        self
    }

    /// The actor context.
    #[must_use]
    pub fn context(&self) -> &AuditContext {
        &self.context
    }

    /// The effective permissions.
    #[must_use]
    pub fn permissions(&self) -> &PermissionSet {
        &self.permissions
    }

    /// Whether the caller came through an API token.
    #[must_use]
    pub fn from_api_key(&self) -> bool {
        self.from_api_key
    }

    /// The organization the token belongs to, when organization-owned.
    #[must_use]
    pub fn token_organization_id(&self) -> Option<OrganizationId> {
        self.token_organization_id
    }
}

/// A query response with the cache metadata HTTP must emit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditResponse {
    page: AuditPage,
    cache_control: &'static str,
}

impl AuditResponse {
    /// The page of entries.
    #[must_use]
    pub fn page(&self) -> &AuditPage {
        &self.page
    }

    /// Consume the response into its page.
    #[must_use]
    pub fn into_page(self) -> AuditPage {
        self.page
    }

    /// The entries in the page.
    #[must_use]
    pub fn entries(&self) -> &[AuditEntry] {
        self.page.entries()
    }

    /// The cursor for the next page.
    #[must_use]
    pub fn next_cursor(&self) -> Option<u64> {
        self.page.next_cursor()
    }

    /// The total number of matching entries, for page-numbered queries.
    #[must_use]
    pub fn total(&self) -> Option<u64> {
        self.page.total()
    }

    /// The `Cache-Control` value for the response.
    #[must_use]
    pub fn cache_control(&self) -> &'static str {
        self.cache_control
    }
}

/// Audit use cases: recording, scoped queries, integrity, and reconciliation.
pub struct AuditService {
    repository: Arc<dyn AuditRepository>,
    sink: Arc<dyn AuditSink>,
    unit_of_work: Arc<dyn AuditUnitOfWork>,
    organizations: Arc<dyn OrganizationRepository>,
    clock: Arc<dyn Clock>,
}

impl AuditService {
    /// Build the service over its ports.
    #[must_use]
    pub fn new(
        repository: Arc<dyn AuditRepository>,
        sink: Arc<dyn AuditSink>,
        unit_of_work: Arc<dyn AuditUnitOfWork>,
        organizations: Arc<dyn OrganizationRepository>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            repository,
            sink,
            unit_of_work,
            organizations,
            clock,
        }
    }

    /// Record a standalone audit entry.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn record(&self, draft: &AuditDraft) -> Result<AuditEntry, DomainError> {
        self.sink.append(draft).await
    }

    /// Record an audit entry and an optional activity mirror in one
    /// transaction.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn record_with_activity(
        &self,
        draft: &AuditDraft,
        activity: Option<&ActivityDraft>,
    ) -> Result<AuditEntry, DomainError> {
        self.sink.append_with_activity(draft, activity).await
    }

    /// Record an operational activity entry on its own.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn record_activity(
        &self,
        activity: &ActivityDraft,
    ) -> Result<ActivityEntry, DomainError> {
        self.sink.append_activity(activity).await
    }

    /// Begin a transaction that can append audit and activity records.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn begin(&self) -> Result<Box<dyn AuditTransaction>, DomainError> {
        self.unit_of_work.begin().await
    }

    /// Query the global administrator feed.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] without `log list`, and
    /// [`DomainError::NotFound`] when a token asks for another organization.
    pub async fn query_global(
        &self,
        caller: &AuditCaller,
        query: &AuditQuery,
    ) -> Result<AuditResponse, DomainError> {
        require(caller, Permission::LogList)?;
        let scope = Self::global_scope(caller)?;
        self.query_in_scope(query, &scope).await
    }

    /// Query one organization's audit log, resolving membership on every
    /// request.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for a non-member or a token confined
    /// to another organization.
    pub async fn query_organization(
        &self,
        caller: &AuditCaller,
        organization_id: OrganizationId,
        query: &AuditQuery,
    ) -> Result<AuditResponse, DomainError> {
        let user_id = caller.context.user_id().ok_or(DomainError::Forbidden)?;
        if caller.from_api_key
            && let Some(token_organization) = caller.token_organization_id
            && token_organization != organization_id
        {
            return Err(DomainError::not_found("organization"));
        }
        let membership = self
            .organizations
            .find_member(organization_id, user_id)
            .await?
            .ok_or_else(|| DomainError::not_found("organization"))?;
        let role = match membership.role() {
            MemberRole::Owner => OrganizationAuditRole::Owner,
            MemberRole::Admin => OrganizationAuditRole::Admin,
            MemberRole::Member => OrganizationAuditRole::Member,
        };
        let scope = AuditScope::Organization {
            organization_id,
            caller_id: user_id,
            role,
        };
        self.query_in_scope(query, &scope).await
    }

    /// Query the caller's own activity feed.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for an actor without a user id.
    pub async fn query_self(
        &self,
        caller: &AuditCaller,
        query: &AuditQuery,
    ) -> Result<AuditResponse, DomainError> {
        let user_id = caller.context.user_id().ok_or(DomainError::Forbidden)?;
        let scope = AuditScope::SelfOnly { user_id };
        self.query_in_scope(query, &scope).await
    }

    /// Query one server's audit feed.
    ///
    /// The query is forced to the path server, so a caller cannot widen the
    /// feed by supplying another server id. Administrators and the caller's
    /// own entries always show client details; otherwise `visible_client_detail_actors`
    /// controls which other actors' client details are visible.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for an actor without a user id and
    /// propagates storage failures.
    pub async fn query_server(
        &self,
        caller: &AuditCaller,
        server_id: ServerId,
        query: &AuditQuery,
        visible_client_detail_actors: Option<Vec<UserId>>,
    ) -> Result<AuditResponse, DomainError> {
        let user_id = caller.context.user_id().ok_or(DomainError::Forbidden)?;
        let scope = AuditScope::Server {
            server_id,
            caller_id: user_id,
            sees_client_details: caller.permissions.is_admin(),
            visible_client_detail_actors,
        };
        let mut scoped = query.clone();
        scoped.server_id = Some(server_id);
        self.query_in_scope(&scoped, &scope).await
    }

    /// Find one entry visible to the caller, requiring `log view`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] without `log view` and
    /// [`DomainError::NotFound`] for an entry outside the caller's scope.
    pub async fn find_entry(
        &self,
        caller: &AuditCaller,
        id: AuditEntryId,
    ) -> Result<AuditEntry, DomainError> {
        require(caller, Permission::LogView)?;
        let scope = Self::global_scope(caller)?;
        let entry = self
            .repository
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("audit entry"))?;
        if !scope.allows(&entry) {
            return Err(DomainError::not_found("audit entry"));
        }
        Ok(scope.visible_entry(&entry))
    }

    /// Verify the hash chain.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] without `log list` or for an
    /// organization-owned token, and propagates storage failures.
    pub async fn verify_integrity(
        &self,
        caller: &AuditCaller,
    ) -> Result<AuditIntegrityReport, DomainError> {
        require(caller, Permission::LogList)?;
        if caller.from_api_key && caller.token_organization_id.is_some() {
            return Err(DomainError::Forbidden);
        }
        self.repository.verify_integrity().await
    }

    /// Query the operational activity feed.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn query_activity(
        &self,
        query: &ActivityQuery,
        scope: &ActivityScope,
    ) -> Result<ActivityPage, DomainError> {
        self.repository.query_activity(query, scope).await
    }

    /// Prune operational activity older than the cutoff.
    ///
    /// Audit ledger entries are never pruned.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn prune_activity(&self, older_than: jiff::Timestamp) -> Result<u64, DomainError> {
        self.repository.prune_activity(older_than).await
    }

    /// Append interrupted outcomes for orphaned intents older than the cutoff.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn reconcile_interrupted(
        &self,
        older_than: jiff::Timestamp,
    ) -> Result<Vec<AuditEntry>, DomainError> {
        let pending = self.repository.pending_intents(older_than).await?;
        let mut appended = Vec::with_capacity(pending.len());
        for intent in pending {
            let draft = self.interruption_draft(&intent);
            appended.push(self.sink.append(&draft).await?);
        }
        Ok(appended)
    }

    async fn query_in_scope(
        &self,
        query: &AuditQuery,
        scope: &AuditScope,
    ) -> Result<AuditResponse, DomainError> {
        let page = self.repository.query(query, scope).await?;
        let total = page.total();
        let entries: Vec<AuditEntry> = page
            .entries()
            .iter()
            .map(|entry| scope.visible_entry(entry))
            .collect();
        let page = AuditPage::new(entries, page.next_cursor());
        let page = if let Some(total) = total {
            page.with_total(total)
        } else {
            page
        };
        Ok(AuditResponse {
            page,
            cache_control: AUDIT_CACHE_CONTROL,
        })
    }

    fn global_scope(caller: &AuditCaller) -> Result<AuditScope, DomainError> {
        let user_id = caller.context.user_id().ok_or(DomainError::Forbidden)?;
        if caller.from_api_key {
            Ok(AuditScope::Token {
                owner_id: user_id,
                organization_id: caller.token_organization_id,
                allowed_nodes: caller.allowed_nodes.clone(),
            })
        } else {
            Ok(AuditScope::Global {
                allowed_nodes: caller.allowed_nodes.clone(),
            })
        }
    }

    fn interruption_draft(&self, intent: &AuditEntry) -> AuditDraft {
        let intent_id = intent.intent_id();
        let mut draft = AuditDraft::new(
            AuditEvent::SystemOperationInterrupted,
            Actor::system("worker", Some("reconciliation")),
            self.clock.now(),
        )
        .with_outcome(AuditOutcome::Interrupted)
        .with_correlation(intent.correlation_id())
        .with_subjects(intent.subjects().to_vec())
        .with_properties(serde_json::json!({
            "intent_event": intent.event().as_str(),
            "intent_entry_id": intent.id().to_string(),
            "reason": "outcome missing",
        }));
        if let Some(intent_id) = intent_id {
            draft = draft
                .with_intent(intent_id)
                .with_event_id(interruption_event_id(intent.id()));
        }
        if let Some(organization_id) = intent.organization_id() {
            draft = draft.with_organization(organization_id);
        }
        if let Some(server_id) = intent.server_id() {
            draft = draft.with_server(server_id);
        }
        if let Some(node_id) = intent.node_id() {
            draft = draft.with_node(node_id);
        }
        draft
    }
}

/// The deterministic event id used for an interruption outcome.
///
/// Retrying reconciliation for the same intent therefore stays idempotent.
#[must_use]
pub fn interruption_event_id(intent_entry_id: AuditEntryId) -> AuditEventId {
    let mut bytes = intent_entry_id.as_uuid().into_bytes();
    bytes[15] ^= 0xFF;
    AuditEventId::from_uuid(uuid::Uuid::from_bytes(bytes))
}

fn require(caller: &AuditCaller, permission: Permission) -> Result<(), DomainError> {
    if caller.permissions.allows(permission) {
        Ok(())
    } else {
        Err(DomainError::Forbidden)
    }
}
