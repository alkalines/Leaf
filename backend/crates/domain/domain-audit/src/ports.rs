//! Audit repository, sink, and unit-of-work ports and their contract suite.

use std::future::Future;
use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ApiKeyId, AuditEntryId, IntentId, NodeId, OrganizationId, ServerId, UserId};
use serde_json::json;

use crate::entry::{Actor, AuditDraft, AuditEntry, AuditSubject};
use crate::event::{AuditEvent, AuditOutcome, AuditSource, AuthMethod};
use crate::hash::AuditIntegrityReport;
use crate::query::{AuditPage, AuditQuery, AuditScope, OrganizationAuditRole};

/// Storage for the append-only, hash-chained audit ledger.
#[async_trait]
pub trait AuditRepository: Send + Sync {
    /// Append a draft to the ledger.
    ///
    /// Appending is idempotent by `event_id`: a duplicate returns the existing
    /// entry without creating another.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    async fn append(&self, draft: &AuditDraft) -> Result<AuditEntry, DomainError>;

    /// Find one entry by identifier.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    async fn find_by_id(&self, id: AuditEntryId) -> Result<Option<AuditEntry>, DomainError>;

    /// Query entries matching the filters and visibility scope, newest first.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the query names an organization
    /// outside the scope, and propagates storage failures.
    async fn query(&self, query: &AuditQuery, scope: &AuditScope)
    -> Result<AuditPage, DomainError>;

    /// Verify the hash chain and report the first broken entry.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    async fn verify_integrity(&self) -> Result<AuditIntegrityReport, DomainError>;

    /// Entries linked to an intent, in sequence order.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    async fn find_by_intent(&self, intent_id: IntentId) -> Result<Vec<AuditEntry>, DomainError>;

    /// Pending intents older than the cutoff with no outcome entry yet.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    async fn pending_intents(
        &self,
        older_than: jiff::Timestamp,
    ) -> Result<Vec<AuditEntry>, DomainError>;

    /// Query the operational activity feed.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    async fn query_activity(
        &self,
        query: &crate::activity::ActivityQuery,
        scope: &crate::activity::ActivityScope,
    ) -> Result<crate::activity::ActivityPage, DomainError>;

    /// Remove activity records older than the cutoff, returning how many were
    /// removed. Audit ledger entries are never touched.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    async fn prune_activity(&self, older_than: jiff::Timestamp) -> Result<u64, DomainError>;
}

/// A transaction-scoped audit appender.
#[async_trait]
pub trait AuditTransaction: Send {
    /// Append a draft inside this transaction.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    async fn append(&mut self, draft: &AuditDraft) -> Result<AuditEntry, DomainError>;

    /// Append an operational activity record inside this transaction.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    async fn append_activity(
        &mut self,
        activity: &crate::activity::ActivityDraft,
    ) -> Result<crate::activity::ActivityEntry, DomainError>;

    /// Commit the transaction.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    async fn commit(&mut self) -> Result<(), DomainError>;

    /// Roll back the transaction.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    async fn rollback(&mut self) -> Result<(), DomainError>;
}

/// Opens transactions that can append audit entries atomically.
#[async_trait]
pub trait AuditUnitOfWork: Send + Sync {
    /// Begin a transaction.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    async fn begin(&self) -> Result<Box<dyn AuditTransaction>, DomainError>;
}

/// The application-facing audit sink.
#[async_trait]
pub trait AuditSink: Send + Sync {
    /// Append a standalone entry.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    async fn append(&self, draft: &AuditDraft) -> Result<AuditEntry, DomainError>;

    /// Append an entry inside an existing transaction.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    async fn append_in(
        &self,
        transaction: &mut dyn AuditTransaction,
        draft: &AuditDraft,
    ) -> Result<AuditEntry, DomainError>;

    /// Append an entry and an optional activity mirror in one transaction.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    async fn append_with_activity(
        &self,
        draft: &AuditDraft,
        activity: Option<&crate::activity::ActivityDraft>,
    ) -> Result<AuditEntry, DomainError>;

    /// Append an entry and an optional activity mirror inside an existing
    /// transaction.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    async fn append_with_activity_in(
        &self,
        transaction: &mut dyn AuditTransaction,
        draft: &AuditDraft,
        activity: Option<&crate::activity::ActivityDraft>,
    ) -> Result<AuditEntry, DomainError>;

    /// Append an operational activity record on its own.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    async fn append_activity(
        &self,
        activity: &crate::activity::ActivityDraft,
    ) -> Result<crate::activity::ActivityEntry, DomainError>;
}

/// The three ports one audit implementation exposes to the contract suite.
#[derive(Clone)]
pub struct AuditContract {
    /// The repository port.
    pub repository: Arc<dyn AuditRepository>,
    /// The sink port.
    pub sink: Arc<dyn AuditSink>,
    /// The unit-of-work port.
    pub unit_of_work: Arc<dyn AuditUnitOfWork>,
}

/// Run the audit port contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_contract<F, Fut>(build: F)
where
    F: Fn() -> Fut,
    Fut: Future<Output = AuditContract>,
{
    appends_and_finds(build().await).await;
    duplicate_event_id_is_idempotent(build().await).await;
    query_filters_and_cursor_ordering(build().await).await;
    integrity_verification(build().await).await;
    transaction_scoped_append(build().await).await;
    intent_and_outcome(build().await).await;
    activity_feed_and_retention(build().await).await;
}

fn at(seconds: i64) -> jiff::Timestamp {
    jiff::Timestamp::from_second(seconds).expect("valid timestamp")
}

fn user_actor(id: UserId) -> Actor {
    Actor::user(id, "user@example.test", Some("member"), AuthMethod::Session)
}

async fn appends_and_finds(contract: AuditContract) {
    let actor = user_actor(UserId::new());
    let server = ServerId::new();
    let node = NodeId::new();
    let organization = OrganizationId::new();
    let draft = AuditDraft::new(AuditEvent::ServerCreated, actor, at(10))
        .with_organization(organization)
        .with_server(server)
        .with_node(node)
        .with_subject(AuditSubject::server(server, Some("web-1".to_owned())))
        .with_source(AuditSource::Panel)
        .with_properties(json!({ "cores": 2 }));

    let entry = contract.sink.append(&draft).await.expect("append succeeds");

    assert_eq!(entry.id(), draft.id());
    assert_eq!(entry.event_id(), draft.event_id());
    assert_eq!(entry.event(), AuditEvent::ServerCreated);
    assert!(entry.sequence() >= 1);
    assert_ne!(entry.hash().len(), 0);

    let found = contract
        .repository
        .find_by_id(entry.id())
        .await
        .expect("find succeeds");
    assert_eq!(found, Some(entry.clone()));

    let page = contract
        .repository
        .query(
            &AuditQuery::new(),
            &AuditScope::Global {
                allowed_nodes: None,
            },
        )
        .await
        .expect("query succeeds");
    assert_eq!(page.entries(), &[entry]);
}

async fn duplicate_event_id_is_idempotent(contract: AuditContract) {
    let draft = AuditDraft::new(AuditEvent::ServerUpdated, user_actor(UserId::new()), at(10));
    let first = contract
        .sink
        .append(&draft)
        .await
        .expect("first append succeeds");
    let second = contract
        .sink
        .append(&draft)
        .await
        .expect("second append succeeds");

    assert_eq!(first.id(), second.id());
    assert_eq!(first.sequence(), second.sequence());

    let page = contract
        .repository
        .query(
            &AuditQuery::new(),
            &AuditScope::Global {
                allowed_nodes: None,
            },
        )
        .await
        .expect("query succeeds");
    assert_eq!(page.entries().len(), 1);
}

#[expect(
    clippy::too_many_lines,
    reason = "one contract case covers filters, cursor paging, and scopes together"
)]
async fn query_filters_and_cursor_ordering(contract: AuditContract) {
    let u1 = UserId::new();
    let u2 = UserId::new();
    let o1 = OrganizationId::new();
    let o2 = OrganizationId::new();
    let s1 = ServerId::new();
    let n1 = NodeId::new();
    let token = ApiKeyId::new();

    let d1 = AuditDraft::new(AuditEvent::ServerCreated, user_actor(u1), at(10))
        .with_organization(o1)
        .with_server(s1)
        .with_node(n1)
        .with_subject(AuditSubject::server(s1, None))
        .with_client(Some("203.0.113.1".to_owned()), Some("browser".to_owned()));
    let d2 = AuditDraft::new(AuditEvent::ServerUpdated, user_actor(u2), at(20))
        .with_organization(o1)
        .with_server(s1)
        .with_node(n1)
        .with_subject(AuditSubject::server(s1, None))
        .with_client(Some("203.0.113.2".to_owned()), Some("browser".to_owned()));
    let d3 = AuditDraft::new(AuditEvent::SecurityLoginFailed, user_actor(u1), at(30))
        .with_outcome(AuditOutcome::Failure)
        .with_subject(AuditSubject::user(u1, None));
    let d4 = AuditDraft::new(AuditEvent::OrganizationMemberAdded, user_actor(u2), at(40))
        .with_organization(o2)
        .with_subject(AuditSubject::user(u2, None));
    let d5 = AuditDraft::new(
        AuditEvent::ServerDeleted,
        Actor::user_with_token(u1, "user@example.test", Some("member"), token),
        at(50),
    )
    .with_organization(o1)
    .with_server(s1)
    .with_node(n1)
    .with_subject(AuditSubject::server(s1, None));

    let e1 = contract.sink.append(&d1).await.expect("append d1");
    let e2 = contract.sink.append(&d2).await.expect("append d2");
    let e3 = contract.sink.append(&d3).await.expect("append d3");
    let e4 = contract.sink.append(&d4).await.expect("append d4");
    let e5 = contract.sink.append(&d5).await.expect("append d5");

    let global = AuditScope::Global {
        allowed_nodes: None,
    };

    let first_page = contract
        .repository
        .query(
            &AuditQuery::new().with_limit(2).expect("valid limit"),
            &global,
        )
        .await
        .expect("first page");
    assert_eq!(first_page.entries(), &[e5.clone(), e4.clone()]);
    let cursor = first_page.next_cursor().expect("next cursor");

    let mut next_query = AuditQuery::new().with_limit(2).expect("valid limit");
    next_query.cursor = Some(cursor);
    let second_page = contract
        .repository
        .query(&next_query, &global)
        .await
        .expect("second page");
    assert_eq!(second_page.entries(), &[e3.clone(), e2.clone()]);
    let cursor = second_page.next_cursor().expect("next cursor");

    let mut last_query = AuditQuery::new().with_limit(2).expect("valid limit");
    last_query.cursor = Some(cursor);
    let last_page = contract
        .repository
        .query(&last_query, &global)
        .await
        .expect("last page");
    assert_eq!(last_page.entries(), std::slice::from_ref(&e1));
    assert_eq!(last_page.next_cursor(), None);

    let mut query = AuditQuery::new();
    query.category = Some(crate::event::AuditCategory::Server);
    let page = contract
        .repository
        .query(&query, &global)
        .await
        .expect("category");
    assert_eq!(page.entries(), &[e5.clone(), e2.clone(), e1.clone()]);

    let mut query = AuditQuery::new();
    query.event = Some(AuditEvent::ServerUpdated);
    let page = contract
        .repository
        .query(&query, &global)
        .await
        .expect("event");
    assert_eq!(page.entries(), std::slice::from_ref(&e2));

    let mut query = AuditQuery::new();
    query.outcome = Some(AuditOutcome::Failure);
    let page = contract
        .repository
        .query(&query, &global)
        .await
        .expect("outcome");
    assert_eq!(page.entries(), std::slice::from_ref(&e3));

    let mut query = AuditQuery::new();
    query.actor_id = Some(u1);
    let page = contract
        .repository
        .query(&query, &global)
        .await
        .expect("actor");
    assert_eq!(page.entries(), &[e5.clone(), e3.clone(), e1.clone()]);

    let mut query = AuditQuery::new();
    query.token_id = Some(token);
    let page = contract
        .repository
        .query(&query, &global)
        .await
        .expect("token");
    assert_eq!(page.entries(), std::slice::from_ref(&e5));

    let mut query = AuditQuery::new();
    query.organization_id = Some(o1);
    let page = contract
        .repository
        .query(&query, &global)
        .await
        .expect("organization");
    assert_eq!(page.entries(), &[e5.clone(), e2.clone(), e1.clone()]);

    let mut query = AuditQuery::new();
    query.server_id = Some(s1);
    let page = contract
        .repository
        .query(&query, &global)
        .await
        .expect("server");
    assert_eq!(page.entries(), &[e5.clone(), e2.clone(), e1.clone()]);

    let mut query = AuditQuery::new();
    query.subject_type = Some(crate::entry::SubjectType::User);
    query.subject_id = Some(u2.to_string());
    let page = contract
        .repository
        .query(&query, &global)
        .await
        .expect("subject");
    assert_eq!(page.entries(), std::slice::from_ref(&e4));

    let mut query = AuditQuery::new();
    query.from = Some(at(25));
    let page = contract
        .repository
        .query(&query, &global)
        .await
        .expect("from");
    assert_eq!(page.entries(), &[e5.clone(), e4.clone(), e3.clone()]);

    let mut query = AuditQuery::new();
    query.to = Some(at(25));
    let page = contract
        .repository
        .query(&query, &global)
        .await
        .expect("to");
    assert_eq!(page.entries(), &[e2.clone(), e1.clone()]);

    let node_scope = AuditScope::Global {
        allowed_nodes: Some(vec![n1]),
    };
    let page = contract
        .repository
        .query(&AuditQuery::new(), &node_scope)
        .await
        .expect("node scope");
    assert_eq!(page.entries(), &[e5.clone(), e2.clone(), e1.clone()]);

    let member_scope = AuditScope::Organization {
        organization_id: o1,
        caller_id: u1,
        role: OrganizationAuditRole::Member,
    };
    let page = contract
        .repository
        .query(&AuditQuery::new(), &member_scope)
        .await
        .expect("member scope");
    assert_eq!(page.entries(), &[e5.clone(), e1.clone()]);

    let owner_scope = AuditScope::Organization {
        organization_id: o1,
        caller_id: u1,
        role: OrganizationAuditRole::Owner,
    };
    let page = contract
        .repository
        .query(&AuditQuery::new(), &owner_scope)
        .await
        .expect("owner scope");
    assert_eq!(page.entries(), &[e5.clone(), e2.clone(), e1.clone()]);

    let self_scope = AuditScope::SelfOnly { user_id: u2 };
    let page = contract
        .repository
        .query(&AuditQuery::new(), &self_scope)
        .await
        .expect("self scope");
    assert_eq!(page.entries(), &[e4.clone(), e2.clone()]);

    let token_scope = AuditScope::Token {
        owner_id: u1,
        organization_id: None,
        allowed_nodes: None,
    };
    let page = contract
        .repository
        .query(&AuditQuery::new(), &token_scope)
        .await
        .expect("token scope");
    assert_eq!(page.entries(), &[e5.clone(), e3.clone(), e1.clone()]);

    let org_token_scope = AuditScope::Token {
        owner_id: u1,
        organization_id: Some(o1),
        allowed_nodes: None,
    };
    let page = contract
        .repository
        .query(&AuditQuery::new(), &org_token_scope)
        .await
        .expect("org token scope");
    assert_eq!(page.entries(), &[e5.clone(), e2.clone(), e1.clone()]);

    let mut cross = AuditQuery::new();
    cross.organization_id = Some(o2);
    assert_eq!(
        member_scope.validate_query(&cross),
        Err(DomainError::not_found("organization"))
    );

    assert!(!member_scope.may_view_client_details(&e2));
    assert!(member_scope.may_view_client_details(&e1));
    assert_eq!(member_scope.visible_entry(&e2).ip(), None);
    assert_eq!(member_scope.visible_entry(&e1).ip(), Some("203.0.113.1"));
}

async fn integrity_verification(contract: AuditContract) {
    let actor = user_actor(UserId::new());
    contract
        .sink
        .append(&AuditDraft::new(
            AuditEvent::ServerCreated,
            actor.clone(),
            at(10),
        ))
        .await
        .expect("append first");
    contract
        .sink
        .append(&AuditDraft::new(AuditEvent::ServerUpdated, actor, at(20)))
        .await
        .expect("append second");

    let report = contract
        .repository
        .verify_integrity()
        .await
        .expect("verify succeeds");
    assert!(report.is_valid());
    assert_eq!(report.checked(), 2);
    assert_eq!(report.first_broken_sequence(), None);
    assert_eq!(report.head_sequence(), Some(2));
}

async fn transaction_scoped_append(contract: AuditContract) {
    let actor = user_actor(UserId::new());

    let draft = AuditDraft::new(AuditEvent::ServerCreated, actor.clone(), at(10));
    let mut transaction = contract.unit_of_work.begin().await.expect("begin");
    let entry = transaction.append(&draft).await.expect("append in tx");
    transaction.commit().await.expect("commit");

    let page = contract
        .repository
        .query(
            &AuditQuery::new(),
            &AuditScope::Global {
                allowed_nodes: None,
            },
        )
        .await
        .expect("query after commit");
    assert_eq!(page.entries(), &[entry]);

    let rolled_back = AuditDraft::new(AuditEvent::ServerUpdated, actor.clone(), at(20));
    let mut transaction = contract.unit_of_work.begin().await.expect("begin");
    let _ = transaction
        .append(&rolled_back)
        .await
        .expect("append in tx");
    transaction.rollback().await.expect("rollback");

    let page = contract
        .repository
        .query(
            &AuditQuery::new(),
            &AuditScope::Global {
                allowed_nodes: None,
            },
        )
        .await
        .expect("query after rollback");
    assert_eq!(page.entries().len(), 1);

    let through_sink = AuditDraft::new(AuditEvent::ServerDeleted, actor, at(30));
    let mut transaction = contract.unit_of_work.begin().await.expect("begin");
    let entry = contract
        .sink
        .append_in(transaction.as_mut(), &through_sink)
        .await
        .expect("sink append in tx");
    transaction.commit().await.expect("commit");

    let page = contract
        .repository
        .query(
            &AuditQuery::new(),
            &AuditScope::Global {
                allowed_nodes: None,
            },
        )
        .await
        .expect("query after sink commit");
    assert_eq!(page.entries().len(), 2);
    assert_eq!(page.entries()[0].id(), entry.id());
}

async fn intent_and_outcome(contract: AuditContract) {
    let intent_id = IntentId::new();
    let intent = AuditDraft::new(
        AuditEvent::ServerProvisioningRequested,
        Actor::system("worker", None),
        at(10),
    )
    .with_intent(intent_id)
    .with_outcome(AuditOutcome::Pending);

    let entry = contract.sink.append(&intent).await.expect("append intent");
    let linked = contract
        .repository
        .find_by_intent(intent_id)
        .await
        .expect("find by intent");
    assert_eq!(linked.len(), 1);
    assert_eq!(linked[0].id(), entry.id());

    let pending = contract
        .repository
        .pending_intents(at(1000))
        .await
        .expect("pending intents");
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].id(), entry.id());

    let outcome = AuditDraft::new(
        AuditEvent::ServerProvisioningSucceeded,
        Actor::system("worker", None),
        at(20),
    )
    .with_intent(intent_id)
    .with_outcome(AuditOutcome::Success);
    contract
        .sink
        .append(&outcome)
        .await
        .expect("append outcome");

    let linked = contract
        .repository
        .find_by_intent(intent_id)
        .await
        .expect("find by intent after outcome");
    assert_eq!(linked.len(), 2);
    assert_eq!(
        contract
            .repository
            .pending_intents(at(1000))
            .await
            .expect("pending intents after outcome"),
        Vec::new()
    );
}

#[expect(
    clippy::too_many_lines,
    reason = "one contract case covers activity feeds, scopes, and retention together"
)]
async fn activity_feed_and_retention(contract: AuditContract) {
    let user = UserId::new();
    let server = ServerId::new();
    let actor = user_actor(user);
    let audit_draft =
        AuditDraft::new(AuditEvent::ServerCreated, actor.clone(), at(10)).with_server(server);
    let audit_entry = contract
        .sink
        .append(&audit_draft)
        .await
        .expect("audit append");

    let activity =
        crate::activity::ActivityDraft::new(AuditEvent::ServerFileWrite, Some(actor), at(20))
            .with_server(server)
            .with_ip(Some("203.0.113.5".to_owned()))
            .with_subject(AuditSubject::server(server, None))
            .with_properties(json!({ "path": "/tmp/a" }));
    let activity_entry = contract
        .sink
        .append_activity(&activity)
        .await
        .expect("activity append");

    let global = crate::activity::ActivityScope::Global;
    let page = contract
        .repository
        .query_activity(&crate::activity::ActivityQuery::new(), &global)
        .await
        .expect("global activity");
    assert_eq!(page.entries(), std::slice::from_ref(&activity_entry));
    assert!(
        page.entries()
            .iter()
            .all(|entry| entry.id().to_string() != audit_entry.id().to_string())
    );

    let server_scope = crate::activity::ActivityScope::Server {
        server_id: server,
        see_ip: true,
    };
    let page = contract
        .repository
        .query_activity(&crate::activity::ActivityQuery::new(), &server_scope)
        .await
        .expect("server activity");
    assert_eq!(page.entries(), std::slice::from_ref(&activity_entry));
    assert_eq!(page.entries()[0].ip(), Some("203.0.113.5"));

    let hidden_ip = crate::activity::ActivityScope::Server {
        server_id: server,
        see_ip: false,
    };
    let page = contract
        .repository
        .query_activity(&crate::activity::ActivityQuery::new(), &hidden_ip)
        .await
        .expect("server activity without ip");
    assert_eq!(page.entries()[0].ip(), None);

    let other_server = crate::activity::ActivityScope::Server {
        server_id: ServerId::new(),
        see_ip: true,
    };
    let page = contract
        .repository
        .query_activity(&crate::activity::ActivityQuery::new(), &other_server)
        .await
        .expect("foreign server activity");
    assert_eq!(page.entries(), []);

    let account = crate::activity::ActivityScope::Account {
        user_id: user,
        see_ip: true,
    };
    let page = contract
        .repository
        .query_activity(&crate::activity::ActivityQuery::new(), &account)
        .await
        .expect("account activity");
    assert_eq!(page.entries(), std::slice::from_ref(&activity_entry));

    let pruned = contract
        .repository
        .prune_activity(at(25))
        .await
        .expect("prune activity");
    assert_eq!(pruned, 0);
    let page = contract
        .repository
        .query_activity(&crate::activity::ActivityQuery::new(), &global)
        .await
        .expect("global activity after prune");
    assert_eq!(page.entries(), &[activity_entry]);

    assert!(
        contract
            .repository
            .find_by_id(audit_entry.id())
            .await
            .expect("find audit")
            .is_some()
    );
    assert!(
        contract
            .repository
            .verify_integrity()
            .await
            .expect("integrity")
            .is_valid()
    );
}
