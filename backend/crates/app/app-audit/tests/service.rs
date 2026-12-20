use std::sync::Arc;

use app_audit::{AUDIT_CACHE_CONTROL, AuditCaller, AuditService, interruption_event_id};
use domain_access::{Permission, PermissionSet, Role};
use domain_audit::{
    Actor, AuditContext, AuditContract, AuditDraft, AuditEntry, AuditEvent, AuditOutcome,
    AuditQuery, AuthMethod, SubjectType,
};
use domain_organizations::{
    MemberRole, Membership, Organization, OrganizationRepository,
    fakes::InMemoryOrganizationRepository,
};
use leaf_kernel::clock::Clock as _;
use leaf_kernel::error::DomainError;
use leaf_kernel::fakes::FixedClock;
use leaf_kernel::id::{IntentId, NodeId, OrganizationId, RoleId, ServerId, UserId};

struct Harness {
    service: AuditService,
    contract: AuditContract,
    organizations: Arc<InMemoryOrganizationRepository>,
    clock: Arc<FixedClock>,
}

fn at(seconds: i64) -> jiff::Timestamp {
    jiff::Timestamp::from_second(seconds).expect("valid timestamp")
}

fn permissions(permissions: &[Permission]) -> PermissionSet {
    let role = Role::new(
        RoleId::new(),
        "test-role",
        permissions.iter().copied().collect(),
        None,
    )
    .expect("valid role");
    PermissionSet::from_roles(&[role])
}

fn harness() -> Harness {
    let contract = domain_audit::fakes::in_memory_contract();
    let organizations = Arc::new(InMemoryOrganizationRepository::default());
    let clock = Arc::new(FixedClock::new(at(1000)));
    let service = AuditService::new(
        contract.repository.clone(),
        contract.sink.clone(),
        contract.unit_of_work.clone(),
        organizations.clone(),
        clock.clone(),
    );
    Harness {
        service,
        contract,
        organizations,
        clock,
    }
}

fn context(user_id: UserId, label: &str, role: Option<&str>, ip: &str) -> AuditContext {
    AuditContext::from_actor(Actor::user(user_id, label, role, AuthMethod::Session))
        .with_client(Some(ip.to_owned()), Some("browser/1".to_owned()))
}

async fn record(
    harness: &Harness,
    event: AuditEvent,
    context: &AuditContext,
    organization: Option<OrganizationId>,
    node: Option<NodeId>,
    second: i64,
) -> AuditEntry {
    let mut draft = context
        .draft(event, at(second))
        .with_outcome(AuditOutcome::Success);
    if let Some(organization) = organization {
        draft = draft.with_organization(organization);
    }
    if let Some(node) = node {
        draft = draft.with_node(node);
    }
    harness
        .service
        .record(&draft)
        .await
        .expect("record succeeds")
}

async fn record_for_server(
    harness: &Harness,
    event: AuditEvent,
    context: &AuditContext,
    server: ServerId,
    second: i64,
) -> AuditEntry {
    let draft = context
        .draft(event, at(second))
        .with_outcome(AuditOutcome::Success)
        .with_server(server)
        .with_subject(domain_audit::AuditSubject::server(server, None));
    harness
        .service
        .record(&draft)
        .await
        .expect("record succeeds")
}

async fn create_organization(harness: &Harness, slug: &str) -> Organization {
    let organization =
        Organization::new(OrganizationId::new(), slug, "Example Org", None).expect("valid org");
    harness
        .organizations
        .create(&organization)
        .await
        .expect("organization stored");
    organization
}

async fn add_member(
    harness: &Harness,
    organization_id: OrganizationId,
    user_id: UserId,
    role: MemberRole,
) {
    harness
        .organizations
        .add_member(&Membership::new(organization_id, user_id, role, at(1)))
        .await
        .expect("member stored");
}

#[tokio::test]
async fn global_feed_requires_log_list_and_respects_node_restriction() {
    let harness = harness();
    let user = UserId::new();
    let actor = context(
        user,
        "admin@example.test",
        Some("root admin"),
        "203.0.113.1",
    );
    let first_node = NodeId::new();
    let second_node = NodeId::new();
    let first = record(
        &harness,
        AuditEvent::ServerCreated,
        &actor,
        None,
        Some(first_node),
        10,
    )
    .await;
    let second = record(
        &harness,
        AuditEvent::ServerUpdated,
        &actor,
        None,
        Some(second_node),
        20,
    )
    .await;
    let third = record(
        &harness,
        AuditEvent::ServerDeleted,
        &actor,
        None,
        Some(first_node),
        30,
    )
    .await;

    let denied = AuditCaller::user(user, PermissionSet::empty());
    assert_eq!(
        harness
            .service
            .query_global(&denied, &AuditQuery::new())
            .await,
        Err(DomainError::Forbidden)
    );

    let restricted = AuditCaller::user(user, permissions(&[Permission::LogList]))
        .with_allowed_nodes(Some(vec![first_node]));
    let response = harness
        .service
        .query_global(&restricted, &AuditQuery::new())
        .await
        .expect("restricted query");
    assert_eq!(response.cache_control(), AUDIT_CACHE_CONTROL);
    assert_eq!(response.entries(), &[third.clone(), first.clone()]);

    let unrestricted = AuditCaller::user(user, permissions(&[Permission::LogList]));
    let response = harness
        .service
        .query_global(&unrestricted, &AuditQuery::new())
        .await
        .expect("unrestricted query");
    assert_eq!(response.entries(), &[third, second, first]);
}

#[tokio::test]
async fn organization_scope_allows_owner_full_member_own_and_refuses_outsiders() {
    let harness = harness();
    let organization = create_organization(&harness, "acme").await;
    let owner = UserId::new();
    let member = UserId::new();
    let outsider = UserId::new();
    add_member(&harness, organization.id(), owner, MemberRole::Owner).await;
    add_member(&harness, organization.id(), member, MemberRole::Member).await;

    let owner_context = context(owner, "owner@example.test", Some("owner"), "203.0.113.1");
    let member_context = context(member, "member@example.test", Some("member"), "203.0.113.2");
    let owner_entry = record(
        &harness,
        AuditEvent::OrganizationUpdated,
        &owner_context,
        Some(organization.id()),
        None,
        10,
    )
    .await;
    let member_entry = record(
        &harness,
        AuditEvent::OrganizationMemberAdded,
        &member_context,
        Some(organization.id()),
        None,
        20,
    )
    .await;

    let owner_caller = AuditCaller::user(owner, PermissionSet::empty()).with_context(owner_context);
    let response = harness
        .service
        .query_organization(&owner_caller, organization.id(), &AuditQuery::new())
        .await
        .expect("owner query");
    assert_eq!(
        response.entries(),
        &[member_entry.clone(), owner_entry.clone()]
    );
    assert_eq!(response.entries()[0].ip(), Some("203.0.113.2"));
    assert_eq!(response.entries()[1].ip(), Some("203.0.113.1"));

    let member_caller =
        AuditCaller::user(member, PermissionSet::empty()).with_context(member_context);
    let response = harness
        .service
        .query_organization(&member_caller, organization.id(), &AuditQuery::new())
        .await
        .expect("member query");
    assert_eq!(response.entries(), &[member_entry]);
    assert_eq!(response.entries()[0].ip(), Some("203.0.113.2"));
    assert_eq!(response.entries()[0].user_agent(), Some("browser/1"));

    let outsider_caller = AuditCaller::user(outsider, PermissionSet::empty());
    assert_eq!(
        harness
            .service
            .query_organization(&outsider_caller, organization.id(), &AuditQuery::new())
            .await,
        Err(DomainError::not_found("organization"))
    );

    let other_organization = OrganizationId::new();
    let mut cross = AuditQuery::new();
    cross.organization_id = Some(other_organization);
    assert_eq!(
        harness
            .service
            .query_organization(&owner_caller, organization.id(), &cross)
            .await,
        Err(DomainError::not_found("organization"))
    );
}

#[tokio::test]
async fn self_feed_returns_only_own_entries() {
    let harness = harness();
    let first_user = UserId::new();
    let second_user = UserId::new();
    let first_context = context(first_user, "first@example.test", None, "203.0.113.1");
    let second_context = context(second_user, "second@example.test", None, "203.0.113.2");
    let first = record(
        &harness,
        AuditEvent::SecurityLoginSucceeded,
        &first_context,
        None,
        None,
        10,
    )
    .await;
    let _second = record(
        &harness,
        AuditEvent::SecurityLoginSucceeded,
        &second_context,
        None,
        None,
        20,
    )
    .await;
    let third = record(
        &harness,
        AuditEvent::SecurityLogout,
        &first_context,
        None,
        None,
        30,
    )
    .await;

    let caller = AuditCaller::user(first_user, PermissionSet::empty()).with_context(first_context);
    let response = harness
        .service
        .query_self(&caller, &AuditQuery::new())
        .await
        .expect("self query");
    assert_eq!(response.cache_control(), AUDIT_CACHE_CONTROL);
    assert_eq!(response.entries(), &[third, first]);
}

#[tokio::test]
async fn tokens_are_confined_to_their_organization_or_owner() {
    let harness = harness();
    let first_organization = create_organization(&harness, "first").await;
    let second_organization = create_organization(&harness, "second").await;
    let first_user = UserId::new();
    let second_user = UserId::new();
    add_member(
        &harness,
        first_organization.id(),
        first_user,
        MemberRole::Owner,
    )
    .await;
    add_member(
        &harness,
        second_organization.id(),
        second_user,
        MemberRole::Owner,
    )
    .await;

    let first_context = context(
        first_user,
        "first@example.test",
        Some("owner"),
        "203.0.113.1",
    );
    let second_context = context(
        second_user,
        "second@example.test",
        Some("owner"),
        "203.0.113.2",
    );
    let first_entry = record(
        &harness,
        AuditEvent::OrganizationUpdated,
        &first_context,
        Some(first_organization.id()),
        None,
        10,
    )
    .await;
    let second_entry = record(
        &harness,
        AuditEvent::OrganizationUpdated,
        &second_context,
        Some(second_organization.id()),
        None,
        20,
    )
    .await;

    let org_token = AuditCaller::user(first_user, permissions(&[Permission::LogList]))
        .with_context(first_context.clone())
        .with_token(Some(first_organization.id()));
    let response = harness
        .service
        .query_global(&org_token, &AuditQuery::new())
        .await
        .expect("org token global query");
    assert_eq!(response.entries(), std::slice::from_ref(&first_entry));
    assert_eq!(
        harness
            .service
            .query_organization(&org_token, second_organization.id(), &AuditQuery::new(),)
            .await,
        Err(DomainError::not_found("organization"))
    );
    let response = harness
        .service
        .query_organization(&org_token, first_organization.id(), &AuditQuery::new())
        .await
        .expect("org token organization query");
    assert_eq!(response.entries(), std::slice::from_ref(&first_entry));

    let personal_token = AuditCaller::user(first_user, permissions(&[Permission::LogList]))
        .with_context(first_context)
        .with_token(None);
    let response = harness
        .service
        .query_global(&personal_token, &AuditQuery::new())
        .await
        .expect("personal token global query");
    assert_eq!(response.entries(), &[first_entry]);
    assert_eq!(
        harness
            .service
            .query_organization(
                &personal_token,
                second_organization.id(),
                &AuditQuery::new(),
            )
            .await,
        Err(DomainError::not_found("organization"))
    );
    assert!(second_entry.organization_id().is_some());
}

#[tokio::test]
async fn entry_detail_requires_log_view_and_respects_node_scope() {
    let harness = harness();
    let user = UserId::new();
    let actor = context(
        user,
        "admin@example.test",
        Some("root admin"),
        "203.0.113.1",
    );
    let allowed_node = NodeId::new();
    let entry = record(
        &harness,
        AuditEvent::ServerUpdated,
        &actor,
        None,
        Some(allowed_node),
        10,
    )
    .await;

    let without_view = AuditCaller::user(user, permissions(&[Permission::LogList]));
    assert_eq!(
        harness.service.find_entry(&without_view, entry.id()).await,
        Err(DomainError::Forbidden)
    );

    let allowed = AuditCaller::user(
        user,
        permissions(&[Permission::LogList, Permission::LogView]),
    )
    .with_allowed_nodes(Some(vec![allowed_node]));
    let found = harness
        .service
        .find_entry(&allowed, entry.id())
        .await
        .expect("entry visible");
    assert_eq!(found.id(), entry.id());

    let restricted = AuditCaller::user(
        user,
        permissions(&[Permission::LogList, Permission::LogView]),
    )
    .with_allowed_nodes(Some(vec![NodeId::new()]));
    assert_eq!(
        harness.service.find_entry(&restricted, entry.id()).await,
        Err(DomainError::not_found("audit entry"))
    );
}

#[tokio::test]
async fn reconciliation_appends_interrupted_outcomes_once() {
    let harness = harness();
    let organization = create_organization(&harness, "acme").await;
    let server = ServerId::new();
    let intent_id = IntentId::new();
    let intent = AuditDraft::new(
        AuditEvent::ServerProvisioningRequested,
        Actor::system("worker", None),
        at(10),
    )
    .with_outcome(AuditOutcome::Pending)
    .with_intent(intent_id)
    .with_organization(organization.id())
    .with_server(server)
    .with_subject(domain_audit::AuditSubject::server(
        server,
        Some("web-1".to_owned()),
    ));
    let intent_entry = harness
        .service
        .record(&intent)
        .await
        .expect("intent recorded");
    assert_eq!(
        interruption_event_id(intent_entry.id()),
        interruption_event_id(intent_entry.id())
    );
    assert_ne!(
        interruption_event_id(intent_entry.id()),
        intent_entry.event_id()
    );

    let reconciled = harness
        .service
        .reconcile_interrupted(at(1000))
        .await
        .expect("reconciliation");
    assert_eq!(reconciled.len(), 1);
    let outcome = &reconciled[0];
    assert_eq!(outcome.event(), AuditEvent::SystemOperationInterrupted);
    assert_eq!(outcome.outcome(), AuditOutcome::Interrupted);
    assert_eq!(outcome.intent_id(), Some(intent_id));
    assert_eq!(outcome.actor().kind(), "system");
    assert_eq!(outcome.organization_id(), Some(organization.id()));
    assert_eq!(outcome.server_id(), Some(server));
    assert_eq!(outcome.subjects()[0].kind(), SubjectType::Server);

    let original = harness
        .contract
        .repository
        .find_by_id(intent_entry.id())
        .await
        .expect("find original")
        .expect("original remains");
    assert_eq!(original, intent_entry);

    let reconciled_again = harness
        .service
        .reconcile_interrupted(at(1000))
        .await
        .expect("second reconciliation");
    assert_eq!(reconciled_again, Vec::new());

    let linked = harness
        .contract
        .repository
        .find_by_intent(intent_id)
        .await
        .expect("linked entries");
    assert_eq!(linked.len(), 2);

    let caller = AuditCaller::user(UserId::new(), permissions(&[Permission::LogList]));
    let report = harness
        .service
        .verify_integrity(&caller)
        .await
        .expect("integrity check");
    assert!(report.is_valid(), "{report:?}");
    assert_eq!(report.checked(), 2);
    assert_eq!(harness.clock.now(), at(1000));
}

#[tokio::test]
async fn integrity_requires_log_list_and_refuses_organization_tokens() {
    let harness = harness();
    let user = UserId::new();
    let organization = create_organization(&harness, "org").await;
    let without_list = AuditCaller::user(user, PermissionSet::empty());
    assert_eq!(
        harness.service.verify_integrity(&without_list).await,
        Err(DomainError::Forbidden)
    );

    let org_token = AuditCaller::user(user, permissions(&[Permission::LogList]))
        .with_token(Some(organization.id()));
    assert_eq!(
        harness.service.verify_integrity(&org_token).await,
        Err(DomainError::Forbidden)
    );
}

#[tokio::test]
async fn server_feed_is_scoped_and_redacts_restricted_actors() {
    let harness = harness();
    let owner = UserId::new();
    let other = UserId::new();
    let server = ServerId::new();
    let other_server = ServerId::new();
    let owner_context = context(owner, "owner@example.test", None, "203.0.113.1");
    let other_context = context(other, "other@example.test", None, "203.0.113.2");
    let own = record_for_server(
        &harness,
        AuditEvent::ServerPowerRequested,
        &owner_context,
        server,
        10,
    )
    .await;
    let foreign = record_for_server(
        &harness,
        AuditEvent::ServerPowerRequested,
        &other_context,
        other_server,
        20,
    )
    .await;
    let other_on_server = record_for_server(
        &harness,
        AuditEvent::ServerUpdated,
        &other_context,
        server,
        30,
    )
    .await;

    let caller = AuditCaller::user(owner, PermissionSet::empty());
    let mut query = AuditQuery::new();
    query.server_id = Some(other_server);
    let response = harness
        .service
        .query_server(&caller, server, &query, Some(vec![owner]))
        .await
        .expect("server feed");
    let entries = response.entries();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].id(), other_on_server.id());
    assert_eq!(entries[1].id(), own.id());
    assert!(!entries.iter().any(|entry| entry.id() == foreign.id()));
    assert_eq!(entries[1].ip(), Some("203.0.113.1"));
    assert_eq!(entries[0].ip(), None);

    let response = harness
        .service
        .query_server(&caller, server, &query, None)
        .await
        .expect("server feed without admin redaction");
    assert_eq!(response.entries()[0].ip(), Some("203.0.113.2"));

    let admin = AuditCaller::user(UserId::new(), permissions(&[Permission::LogList]));
    let response = harness
        .service
        .query_server(&admin, server, &AuditQuery::new(), Some(Vec::new()))
        .await
        .expect("admin feed");
    assert_eq!(response.entries()[0].ip(), Some("203.0.113.2"));
}
