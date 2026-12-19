//! `AccessService` over the in-memory fakes: role CRUD, assignment,
//! effective permissions, Root Admin protection and node visibility.

use std::collections::BTreeSet;
use std::str::FromStr;
use std::sync::Arc;

use app_access::{AccessService, NewRole, RoleChanges};
use domain_access::fakes::InMemoryRoleRepository;
use domain_access::{Permission, ROOT_ADMIN_ROLE_NAME};
use domain_audit::{
    AuditContract, AuditEntry, AuditEvent, AuditOutcome, AuditQuery, AuditScope, FieldChange,
    SubjectType,
};
use domain_users::fakes::InMemoryUserRepository;
use domain_users::{Email, PasswordHash, User, UserRepository};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, RoleId, UserId};
use serde_json::json;

fn service() -> (AccessService, Arc<InMemoryUserRepository>, AuditContract) {
    let users = Arc::new(InMemoryUserRepository::default());
    let roles = Arc::new(InMemoryRoleRepository::default());
    let audit = domain_audit::fakes::in_memory_contract();
    (
        AccessService::new(roles, users.clone(), audit.sink.clone()),
        users,
        audit,
    )
}

fn actor() -> UserId {
    UserId::new()
}

async fn user(repo: &InMemoryUserRepository, email: &str) -> UserId {
    let user = User::new(
        UserId::new(),
        Email::from_str(email).expect("the test only builds valid addresses"),
        PasswordHash::from_encoded("$argon2id$hash").expect("valid"),
        false,
    );
    repo.create(&user).await.expect("create succeeds");
    user.id()
}

fn new_role(name: &str, permissions: &[Permission]) -> NewRole {
    NewRole {
        name: name.to_owned(),
        permissions: permissions.iter().copied().collect(),
        node_ids: None,
        ..NewRole::default()
    }
}

#[tokio::test]
async fn assigning_a_role_grants_its_permissions_immediately() {
    let (service, users, _audit) = service();
    let account = user(&users, "holder@example.com").await;
    let role = service
        .create_role(
            actor(),
            new_role("operators", &[Permission::NodeList, Permission::NodeView]),
        )
        .await
        .expect("create succeeds");

    service
        .assign_role(actor(), account, role.id())
        .await
        .expect("assign succeeds");

    assert!(
        service
            .has(account, Permission::NodeList)
            .await
            .expect("read")
    );
    assert!(
        service
            .has(account, Permission::NodeView)
            .await
            .expect("read")
    );
    assert!(
        !service
            .has(account, Permission::NodeDelete)
            .await
            .expect("read")
    );
}

#[tokio::test]
async fn the_effective_permissions_are_the_union_of_roles() {
    let (service, users, _audit) = service();
    let account = user(&users, "union@example.com").await;
    let first = service
        .create_role(actor(), new_role("first", &[Permission::NodeList]))
        .await
        .expect("create succeeds");
    let second = service
        .create_role(actor(), new_role("second", &[Permission::ServerCreate]))
        .await
        .expect("create succeeds");
    service
        .assign_role(actor(), account, first.id())
        .await
        .expect("assigns");
    service
        .assign_role(actor(), account, second.id())
        .await
        .expect("assigns");

    let permissions = service
        .permissions_of(account)
        .await
        .expect("permissions resolve");
    assert!(permissions.allows(Permission::NodeList));
    assert!(permissions.allows(Permission::ServerCreate));
    assert!(!permissions.allows(Permission::ServerDelete));
}

#[tokio::test]
async fn deleting_an_assigned_role_is_a_conflict() {
    let (service, users, _audit) = service();
    let account = user(&users, "assigned@example.com").await;
    let role = service
        .create_role(actor(), new_role("held", &[Permission::NodeList]))
        .await
        .expect("create succeeds");
    service
        .assign_role(actor(), account, role.id())
        .await
        .expect("assigns");

    let error = service
        .delete_role(actor(), role.id())
        .await
        .expect_err("an assigned role cannot be deleted");
    assert!(matches!(error, DomainError::Conflict(_)));

    service
        .unassign_role(actor(), account, role.id())
        .await
        .expect("unassigns");
    service
        .delete_role(actor(), role.id())
        .await
        .expect("delete succeeds once free");
}

#[tokio::test]
async fn the_root_admin_role_cannot_be_deleted_renamed_or_regranted() {
    let (service, _users, _audit) = service();
    let root = service
        .ensure_root_admin(RoleId::new())
        .await
        .expect("seed succeeds");

    let error = service
        .delete_role(actor(), root.id())
        .await
        .expect_err("the Root Admin role cannot be deleted");
    assert!(matches!(error, DomainError::Forbidden));

    let error = service
        .update_role(
            actor(),
            root.id(),
            RoleChanges {
                extension_permissions: None,
                name: Some("Superuser".to_owned()),
                permissions: None,
                node_ids: None,
            },
        )
        .await
        .expect_err("the Root Admin role cannot be renamed");
    assert!(matches!(error, DomainError::Forbidden));

    let error = service
        .update_role(
            actor(),
            root.id(),
            RoleChanges {
                name: None,
                permissions: Some(BTreeSet::from([Permission::NodeList])),
                node_ids: None,
                ..RoleChanges::default()
            },
        )
        .await
        .expect_err("the Root Admin grants cannot be changed");
    assert!(matches!(error, DomainError::Forbidden));
}

#[tokio::test]
async fn root_admin_passes_every_check() {
    let (service, users, _audit) = service();
    let account = user(&users, "root@example.com").await;
    let root = service
        .ensure_root_admin(RoleId::new())
        .await
        .expect("seed succeeds");
    service
        .assign_root_admin(actor(), account, root.id())
        .await
        .expect("bootstrap assignment succeeds");

    assert!(service.is_root_admin(account).await.expect("read"));
    assert!(
        service
            .has(account, Permission::ServerDelete)
            .await
            .expect("read")
    );
}

#[tokio::test]
async fn assigning_root_admin_through_the_api_is_refused() {
    let (service, users, _audit) = service();
    let account = user(&users, "sneaky@example.com").await;
    let root = service
        .ensure_root_admin(RoleId::new())
        .await
        .expect("seed succeeds");

    let error = service
        .assign_role(actor(), account, root.id())
        .await
        .expect_err("the API must never assign Root Admin");
    assert!(matches!(error, DomainError::Forbidden));
}

#[tokio::test]
async fn creating_a_role_granting_root_admin_is_refused() {
    let (service, _users, _audit) = service();
    let error = service
        .create_role(actor(), new_role("impostor", &[Permission::RootAdmin]))
        .await
        .expect_err("only the built-in role may grant Root Admin");
    assert!(matches!(error, DomainError::Forbidden));
}

#[tokio::test]
async fn the_last_root_admin_cannot_be_demoted() {
    let (service, users, _audit) = service();
    let sole = user(&users, "sole@example.com").await;
    let second = user(&users, "second@example.com").await;
    let root = service
        .ensure_root_admin(RoleId::new())
        .await
        .expect("seed succeeds");
    service
        .assign_root_admin(actor(), sole, root.id())
        .await
        .expect("assigns");

    let error = service
        .unassign_role(actor(), sole, root.id())
        .await
        .expect_err("the last Root Admin cannot be demoted");
    assert!(matches!(error, DomainError::Forbidden));
    assert_eq!(service.root_admin_count().await.expect("count"), 1);

    service
        .assign_root_admin(actor(), second, root.id())
        .await
        .expect("assigns");
    service
        .unassign_role(actor(), sole, root.id())
        .await
        .expect("demotion succeeds once another holder exists");
    assert_eq!(service.root_admin_count().await.expect("count"), 1);
}

#[tokio::test]
async fn ensure_root_admin_is_idempotent() {
    let (service, _users, _audit) = service();
    let first = service
        .ensure_root_admin(RoleId::new())
        .await
        .expect("seed succeeds");
    let second = service
        .ensure_root_admin(RoleId::new())
        .await
        .expect("second seed succeeds");

    assert_eq!(first.id(), second.id());
    assert_eq!(first.name(), ROOT_ADMIN_ROLE_NAME);
}

#[tokio::test]
async fn a_node_restricted_user_sees_only_their_nodes() {
    let (service, users, _audit) = service();
    let account = user(&users, "restricted@example.com").await;
    let (mine, theirs, spare) = (NodeId::new(), NodeId::new(), NodeId::new());
    let role = service
        .create_role(
            actor(),
            NewRole {
                name: "scoped".to_owned(),
                permissions: BTreeSet::from([Permission::NodeView, Permission::NodeUpdate]),
                extension_permissions: BTreeSet::new(),
                node_ids: Some(BTreeSet::from([mine])),
            },
        )
        .await
        .expect("create succeeds");
    service
        .assign_role(actor(), account, role.id())
        .await
        .expect("assigns");

    let visible = service
        .visible_nodes(account, &[mine, theirs, spare])
        .await
        .expect("visibility resolves");
    assert_eq!(visible, vec![mine]);
    assert_eq!(
        service
            .allowed_node_ids(account)
            .await
            .expect("restriction"),
        Some(BTreeSet::from([mine]))
    );
}

#[tokio::test]
async fn an_unrestricted_role_lifts_the_restriction() {
    let (service, users, _audit) = service();
    let account = user(&users, "wide@example.com").await;
    let (mine, theirs) = (NodeId::new(), NodeId::new());
    let scoped = service
        .create_role(
            actor(),
            NewRole {
                name: "scoped".to_owned(),
                permissions: BTreeSet::from([Permission::NodeView]),
                extension_permissions: BTreeSet::new(),
                node_ids: Some(BTreeSet::from([mine])),
            },
        )
        .await
        .expect("create succeeds");
    let wide = service
        .create_role(actor(), new_role("wide", &[Permission::NodeList]))
        .await
        .expect("create succeeds");
    service
        .assign_role(actor(), account, scoped.id())
        .await
        .expect("assigns");
    service
        .assign_role(actor(), account, wide.id())
        .await
        .expect("assigns");

    assert_eq!(
        service
            .visible_nodes(account, &[mine, theirs])
            .await
            .expect("visibility resolves"),
        vec![mine, theirs]
    );
}

#[tokio::test]
async fn removing_a_node_leaves_the_restriction_intact() {
    let (service, users, _audit) = service();
    let account = user(&users, "orphaned@example.com").await;
    let (gone, present) = (NodeId::new(), NodeId::new());
    let role = service
        .create_role(
            actor(),
            NewRole {
                name: "scoped".to_owned(),
                permissions: BTreeSet::from([Permission::NodeView]),
                extension_permissions: BTreeSet::new(),
                node_ids: Some(BTreeSet::from([gone, present])),
            },
        )
        .await
        .expect("create succeeds");
    service
        .assign_role(actor(), account, role.id())
        .await
        .expect("assigns");

    assert_eq!(
        service
            .visible_nodes(account, &[present])
            .await
            .expect("visibility resolves"),
        vec![present]
    );
    assert_eq!(
        service
            .allowed_node_ids(account)
            .await
            .expect("restriction"),
        Some(BTreeSet::from([gone, present]))
    );
}

#[tokio::test]
async fn updating_a_role_changes_its_grants_and_restriction() {
    let (service, _users, _audit) = service();
    let node = NodeId::new();
    let role = service
        .create_role(actor(), new_role("before", &[Permission::NodeList]))
        .await
        .expect("create succeeds");

    let updated = service
        .update_role(
            actor(),
            role.id(),
            RoleChanges {
                extension_permissions: None,
                name: Some("after".to_owned()),
                permissions: Some(BTreeSet::from([Permission::ServerCreate])),
                node_ids: Some(Some(BTreeSet::from([node]))),
            },
        )
        .await
        .expect("update succeeds");

    assert_eq!(updated.name(), "after");
    assert!(updated.grants(Permission::ServerCreate));
    assert_eq!(updated.node_ids(), Some(&BTreeSet::from([node])));
}

#[tokio::test]
async fn assigning_to_a_missing_user_or_role_is_not_found() {
    let (service, users, _audit) = service();
    let account = user(&users, "known@example.com").await;
    let role = service
        .create_role(actor(), new_role("known", &[Permission::NodeList]))
        .await
        .expect("create succeeds");

    let error = service
        .assign_role(actor(), UserId::new(), role.id())
        .await
        .expect_err("a missing user cannot receive a role");
    assert!(matches!(error, DomainError::NotFound { .. }));

    let error = service
        .assign_role(actor(), account, RoleId::new())
        .await
        .expect_err("a missing role cannot be assigned");
    assert!(matches!(error, DomainError::NotFound { .. }));
}

async fn audit_entries(audit: &AuditContract) -> Vec<AuditEntry> {
    audit
        .repository
        .query(
            &AuditQuery::new(),
            &AuditScope::Global {
                allowed_nodes: None,
            },
        )
        .await
        .expect("audit query succeeds")
        .into_entries()
}

fn has_subject(entry: &AuditEntry, kind: SubjectType, id: &str) -> bool {
    entry
        .subjects()
        .iter()
        .any(|subject| subject.kind() == kind && subject.id() == id)
}

#[tokio::test]
async fn role_create_and_update_record_entries() {
    let (service, users, audit) = service();
    let admin = user(&users, "role-admin@example.com").await;
    let node = NodeId::new();
    let other_node = NodeId::new();
    let created = service
        .create_role(
            admin,
            NewRole {
                name: "operators".to_owned(),
                permissions: BTreeSet::from([Permission::NodeList]),
                extension_permissions: BTreeSet::new(),
                node_ids: Some(BTreeSet::from([node])),
            },
        )
        .await
        .expect("create succeeds");

    let entries = audit_entries(&audit).await;
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.event(), AuditEvent::AdminRoleCreated);
    assert_eq!(entry.outcome(), AuditOutcome::Success);
    assert_eq!(entry.actor_user_id(), Some(admin));
    assert!(has_subject(
        entry,
        SubjectType::Role,
        &created.id().to_string()
    ));
    assert_eq!(entry.properties()["name"], json!("operators"));
    assert_eq!(entry.properties()["permissions"], json!(["node list"]));
    assert_eq!(entry.properties()["node_ids"], json!([node.to_string()]));

    service
        .update_role(
            admin,
            created.id(),
            RoleChanges {
                extension_permissions: None,
                name: Some("renamed".to_owned()),
                permissions: Some(BTreeSet::from([Permission::ServerCreate])),
                node_ids: Some(Some(BTreeSet::from([other_node]))),
            },
        )
        .await
        .expect("update succeeds");
    let entries = audit_entries(&audit).await;
    assert_eq!(entries.len(), 2);
    let entry = &entries[0];
    assert_eq!(entry.event(), AuditEvent::AdminRoleUpdated);
    assert_eq!(entry.outcome(), AuditOutcome::Success);
    assert_eq!(entry.actor_user_id(), Some(admin));
    assert!(has_subject(
        entry,
        SubjectType::Role,
        &created.id().to_string()
    ));
    let fields: Vec<&str> = entry.changes().iter().map(FieldChange::field).collect();
    assert_eq!(fields, vec!["name", "permissions", "node_ids"]);
    let name = entry
        .changes()
        .iter()
        .find(|change| change.field() == "name")
        .expect("name changed");
    assert_eq!(name.previous(), Some(&json!("operators")));
    assert_eq!(name.current(), Some(&json!("renamed")));
    let permissions = entry
        .changes()
        .iter()
        .find(|change| change.field() == "permissions")
        .expect("permissions changed");
    assert_eq!(permissions.previous(), Some(&json!(["node list"])));
    assert_eq!(permissions.current(), Some(&json!(["server create"])));
    let node_ids = entry
        .changes()
        .iter()
        .find(|change| change.field() == "node_ids")
        .expect("node restriction changed");
    assert_eq!(node_ids.previous(), Some(&json!([node.to_string()])));
    assert_eq!(node_ids.current(), Some(&json!([other_node.to_string()])));
}

#[tokio::test]
async fn unchanged_role_update_is_suppressed_and_delete_is_recorded() {
    let (service, users, audit) = service();
    let admin = user(&users, "role-deleter@example.com").await;
    let created = service
        .create_role(admin, new_role("operators", &[Permission::NodeList]))
        .await
        .expect("create succeeds");

    service
        .update_role(admin, created.id(), RoleChanges::default())
        .await
        .expect("unchanged update succeeds");
    assert_eq!(audit_entries(&audit).await.len(), 1);

    service
        .update_role(
            admin,
            created.id(),
            RoleChanges {
                extension_permissions: None,
                name: Some("renamed".to_owned()),
                permissions: None,
                node_ids: None,
            },
        )
        .await
        .expect("rename succeeds");
    assert_eq!(audit_entries(&audit).await.len(), 2);

    service
        .delete_role(admin, created.id())
        .await
        .expect("delete succeeds");
    let entries = audit_entries(&audit).await;
    assert_eq!(entries.len(), 3);
    let deleted = &entries[0];
    assert_eq!(deleted.event(), AuditEvent::AdminRoleDeleted);
    assert_eq!(deleted.outcome(), AuditOutcome::Success);
    assert_eq!(deleted.actor_user_id(), Some(admin));
    assert!(has_subject(
        deleted,
        SubjectType::Role,
        &created.id().to_string()
    ));
    assert_eq!(deleted.properties()["name"], json!("renamed"));
}

#[tokio::test]
async fn role_assignment_and_removal_record_entries() {
    let (service, users, audit) = service();
    let admin = user(&users, "assigner@example.com").await;
    let holder = user(&users, "holder@example.com").await;
    let role = service
        .create_role(admin, new_role("audited", &[Permission::NodeList]))
        .await
        .expect("create succeeds");

    service
        .assign_role(admin, holder, role.id())
        .await
        .expect("assign succeeds");
    let entries = audit_entries(&audit).await;
    assert_eq!(entries.len(), 2);
    let assigned = &entries[0];
    assert_eq!(assigned.event(), AuditEvent::AdminRoleAssigned);
    assert_eq!(assigned.outcome(), AuditOutcome::Success);
    assert_eq!(assigned.actor_user_id(), Some(admin));
    assert!(has_subject(
        assigned,
        SubjectType::Role,
        &role.id().to_string()
    ));
    assert!(has_subject(
        assigned,
        SubjectType::User,
        &holder.to_string()
    ));
    assert_eq!(assigned.properties()["role"], json!("audited"));
    assert_eq!(
        assigned.properties()["role_id"],
        json!(role.id().to_string())
    );

    service
        .unassign_role(admin, holder, role.id())
        .await
        .expect("unassign succeeds");
    let entries = audit_entries(&audit).await;
    assert_eq!(entries.len(), 3);
    let unassigned = &entries[0];
    assert_eq!(unassigned.event(), AuditEvent::AdminRoleUnassigned);
    assert_eq!(unassigned.outcome(), AuditOutcome::Success);
    assert_eq!(unassigned.actor_user_id(), Some(admin));
    assert!(has_subject(
        unassigned,
        SubjectType::Role,
        &role.id().to_string()
    ));
    assert!(has_subject(
        unassigned,
        SubjectType::User,
        &holder.to_string()
    ));
    assert_eq!(unassigned.properties()["role"], json!("audited"));
}

#[tokio::test]
async fn bootstrap_root_admin_assignment_is_recorded() {
    let (service, users, audit) = service();
    let admin = user(&users, "bootstrap@example.com").await;
    let root = service
        .ensure_root_admin(RoleId::new())
        .await
        .expect("seed succeeds");

    service
        .assign_root_admin(admin, admin, root.id())
        .await
        .expect("bootstrap assignment succeeds");
    let entries = audit_entries(&audit).await;
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.event(), AuditEvent::AdminRoleAssigned);
    assert_eq!(entry.outcome(), AuditOutcome::Success);
    assert_eq!(entry.actor_user_id(), Some(admin));
    assert!(has_subject(
        entry,
        SubjectType::Role,
        &root.id().to_string()
    ));
    assert!(has_subject(entry, SubjectType::User, &admin.to_string()));
    assert_eq!(entry.properties()["role"], json!(ROOT_ADMIN_ROLE_NAME));
    assert_eq!(entry.properties()["bootstrap"], json!(true));
}
