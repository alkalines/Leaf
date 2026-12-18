//! `AccessService` over the in-memory fakes: role CRUD, assignment,
//! effective permissions, Root Admin protection and node visibility.

use std::collections::BTreeSet;
use std::str::FromStr;
use std::sync::Arc;

use app_access::{AccessService, NewRole, RoleChanges};
use domain_access::fakes::InMemoryRoleRepository;
use domain_access::{Permission, ROOT_ADMIN_ROLE_NAME};
use domain_users::fakes::InMemoryUserRepository;
use domain_users::{Email, PasswordHash, User, UserRepository};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, RoleId, UserId};

fn admin() -> UserId {
    UserId::new()
}

fn service() -> (AccessService, Arc<InMemoryUserRepository>) {
    let users = Arc::new(InMemoryUserRepository::default());
    let roles = Arc::new(InMemoryRoleRepository::default());
    let activity = Arc::new(app_operations::ActivityService::new(
        Arc::new(domain_operations::fakes::InMemoryActivityRepository::default()),
        Arc::new(leaf_kernel::clock::SystemClock),
    ));
    (AccessService::new(roles, users.clone(), activity), users)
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
    let (service, users) = service();
    let account = user(&users, "holder@example.com").await;
    let role = service
        .create_role(
            admin(),
            None,
            new_role("operators", &[Permission::NodeList, Permission::NodeView]),
        )
        .await
        .expect("create succeeds");

    service
        .assign_role(admin(), None, account, role.id())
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
    let (service, users) = service();
    let account = user(&users, "union@example.com").await;
    let first = service
        .create_role(admin(), None, new_role("first", &[Permission::NodeList]))
        .await
        .expect("create succeeds");
    let second = service
        .create_role(
            admin(),
            None,
            new_role("second", &[Permission::ServerCreate]),
        )
        .await
        .expect("create succeeds");
    service
        .assign_role(admin(), None, account, first.id())
        .await
        .expect("assigns");
    service
        .assign_role(admin(), None, account, second.id())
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
    let (service, users) = service();
    let account = user(&users, "assigned@example.com").await;
    let role = service
        .create_role(admin(), None, new_role("held", &[Permission::NodeList]))
        .await
        .expect("create succeeds");
    service
        .assign_role(admin(), None, account, role.id())
        .await
        .expect("assigns");

    let error = service
        .delete_role(admin(), None, role.id())
        .await
        .expect_err("an assigned role cannot be deleted");
    assert!(matches!(error, DomainError::Conflict(_)));

    service
        .unassign_role(admin(), None, account, role.id())
        .await
        .expect("unassigns");
    service
        .delete_role(admin(), None, role.id())
        .await
        .expect("delete succeeds once free");
}

#[tokio::test]
async fn the_root_admin_role_cannot_be_deleted_renamed_or_regranted() {
    let (service, _users) = service();
    let root = service
        .ensure_root_admin(RoleId::new())
        .await
        .expect("seed succeeds");

    let error = service
        .delete_role(admin(), None, root.id())
        .await
        .expect_err("the Root Admin role cannot be deleted");
    assert!(matches!(error, DomainError::Forbidden));

    let error = service
        .update_role(
            admin(),
            None,
            root.id(),
            RoleChanges {
                name: Some("Superuser".to_owned()),
                permissions: None,
                node_ids: None,
                ..RoleChanges::default()
            },
        )
        .await
        .expect_err("the Root Admin role cannot be renamed");
    assert!(matches!(error, DomainError::Forbidden));

    let error = service
        .update_role(
            admin(),
            None,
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
    let (service, users) = service();
    let account = user(&users, "root@example.com").await;
    let root = service
        .ensure_root_admin(RoleId::new())
        .await
        .expect("seed succeeds");
    service
        .assign_root_admin(account, root.id())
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
    let (service, users) = service();
    let account = user(&users, "sneaky@example.com").await;
    let root = service
        .ensure_root_admin(RoleId::new())
        .await
        .expect("seed succeeds");

    let error = service
        .assign_role(admin(), None, account, root.id())
        .await
        .expect_err("the API must never assign Root Admin");
    assert!(matches!(error, DomainError::Forbidden));
}

#[tokio::test]
async fn creating_a_role_granting_root_admin_is_refused() {
    let (service, _users) = service();
    let error = service
        .create_role(
            admin(),
            None,
            new_role("impostor", &[Permission::RootAdmin]),
        )
        .await
        .expect_err("only the built-in role may grant Root Admin");
    assert!(matches!(error, DomainError::Forbidden));
}

#[tokio::test]
async fn the_last_root_admin_cannot_be_demoted() {
    let (service, users) = service();
    let sole = user(&users, "sole@example.com").await;
    let second = user(&users, "second@example.com").await;
    let root = service
        .ensure_root_admin(RoleId::new())
        .await
        .expect("seed succeeds");
    service
        .assign_root_admin(sole, root.id())
        .await
        .expect("assigns");

    let error = service
        .unassign_role(admin(), None, sole, root.id())
        .await
        .expect_err("the last Root Admin cannot be demoted");
    assert!(matches!(error, DomainError::Forbidden));
    assert_eq!(service.root_admin_count().await.expect("count"), 1);

    service
        .assign_root_admin(second, root.id())
        .await
        .expect("assigns");
    service
        .unassign_role(admin(), None, sole, root.id())
        .await
        .expect("demotion succeeds once another holder exists");
    assert_eq!(service.root_admin_count().await.expect("count"), 1);
}

#[tokio::test]
async fn ensure_root_admin_is_idempotent() {
    let (service, _users) = service();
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
    let (service, users) = service();
    let account = user(&users, "restricted@example.com").await;
    let (mine, theirs, spare) = (NodeId::new(), NodeId::new(), NodeId::new());
    let role = service
        .create_role(
            admin(),
            None,
            NewRole {
                name: "scoped".to_owned(),
                permissions: BTreeSet::from([Permission::NodeView, Permission::NodeUpdate]),
                node_ids: Some(BTreeSet::from([mine])),
                ..NewRole::default()
            },
        )
        .await
        .expect("create succeeds");
    service
        .assign_role(admin(), None, account, role.id())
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
    let (service, users) = service();
    let account = user(&users, "wide@example.com").await;
    let (mine, theirs) = (NodeId::new(), NodeId::new());
    let scoped = service
        .create_role(
            admin(),
            None,
            NewRole {
                name: "scoped".to_owned(),
                permissions: BTreeSet::from([Permission::NodeView]),
                node_ids: Some(BTreeSet::from([mine])),
                ..NewRole::default()
            },
        )
        .await
        .expect("create succeeds");
    let wide = service
        .create_role(admin(), None, new_role("wide", &[Permission::NodeList]))
        .await
        .expect("create succeeds");
    service
        .assign_role(admin(), None, account, scoped.id())
        .await
        .expect("assigns");
    service
        .assign_role(admin(), None, account, wide.id())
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
    let (service, users) = service();
    let account = user(&users, "orphaned@example.com").await;
    let (gone, present) = (NodeId::new(), NodeId::new());
    let role = service
        .create_role(
            admin(),
            None,
            NewRole {
                name: "scoped".to_owned(),
                permissions: BTreeSet::from([Permission::NodeView]),
                node_ids: Some(BTreeSet::from([gone, present])),
                ..NewRole::default()
            },
        )
        .await
        .expect("create succeeds");
    service
        .assign_role(admin(), None, account, role.id())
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
    let (service, _users) = service();
    let node = NodeId::new();
    let role = service
        .create_role(admin(), None, new_role("before", &[Permission::NodeList]))
        .await
        .expect("create succeeds");

    let updated = service
        .update_role(
            admin(),
            None,
            role.id(),
            RoleChanges {
                name: Some("after".to_owned()),
                permissions: Some(BTreeSet::from([Permission::ServerCreate])),
                node_ids: Some(Some(BTreeSet::from([node]))),
                ..RoleChanges::default()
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
    let (service, users) = service();
    let account = user(&users, "known@example.com").await;
    let role = service
        .create_role(admin(), None, new_role("known", &[Permission::NodeList]))
        .await
        .expect("create succeeds");

    let error = service
        .assign_role(admin(), None, UserId::new(), role.id())
        .await
        .expect_err("a missing user cannot receive a role");
    assert!(matches!(error, DomainError::NotFound { .. }));

    let error = service
        .assign_role(admin(), None, account, RoleId::new())
        .await
        .expect_err("a missing role cannot be assigned");
    assert!(matches!(error, DomainError::NotFound { .. }));
}

#[tokio::test]
async fn role_changes_record_activity_with_actor_and_subjects() {
    use domain_operations::{ActivityFilter, ActivityRepository as _};

    let users = Arc::new(InMemoryUserRepository::default());
    let roles = Arc::new(InMemoryRoleRepository::default());
    let activity = Arc::new(domain_operations::fakes::InMemoryActivityRepository::default());
    let service = AccessService::new(
        roles,
        users.clone(),
        Arc::new(app_operations::ActivityService::new(
            activity.clone(),
            Arc::new(leaf_kernel::clock::SystemClock),
        )),
    );
    let actor = admin();
    let account = user(&users, "target@example.com").await;
    let role = service
        .create_role(actor, None, new_role("audited", &[Permission::NodeList]))
        .await
        .expect("created");
    service
        .assign_role(actor, None, account, role.id())
        .await
        .expect("assigned");
    service
        .unassign_role(actor, None, account, role.id())
        .await
        .expect("unassigned");

    let records = activity
        .list(&ActivityFilter::default())
        .await
        .expect("listed");
    assert_eq!(records.len(), 3);
    assert_eq!(records[0].event(), "admin:role.create");
    assert_eq!(records[0].actor(), Some(actor));
    assert_eq!(
        records[0].subjects(),
        &[domain_operations::ActivitySubject::user(actor)]
    );
    assert_eq!(records[1].event(), "admin:role.assign");
    assert_eq!(records[1].actor(), Some(actor));
    assert_eq!(
        records[1].subjects(),
        &[domain_operations::ActivitySubject::user(account)]
    );
    assert_eq!(records[2].event(), "admin:role.unassign");
}

#[tokio::test]
async fn updating_a_role_audits_only_changed_fields_and_skips_unchanged_saves() {
    use domain_operations::{ActivityFilter, ActivityRepository as _};

    let users = Arc::new(InMemoryUserRepository::default());
    let roles = Arc::new(InMemoryRoleRepository::default());
    let activity = Arc::new(domain_operations::fakes::InMemoryActivityRepository::default());
    let service = AccessService::new(
        roles,
        users,
        Arc::new(app_operations::ActivityService::new(
            activity.clone(),
            Arc::new(leaf_kernel::clock::SystemClock),
        )),
    );
    let actor = admin();
    let role = service
        .create_role(actor, None, new_role("audited", &[Permission::NodeList]))
        .await
        .expect("created");

    service
        .update_role(
            actor,
            None,
            role.id(),
            RoleChanges {
                name: None,
                permissions: Some(
                    [Permission::NodeList, Permission::NodeView]
                        .into_iter()
                        .collect(),
                ),
                node_ids: None,
                ..RoleChanges::default()
            },
        )
        .await
        .expect("updated");
    service
        .update_role(
            actor,
            None,
            role.id(),
            RoleChanges {
                name: None,
                permissions: Some(
                    [Permission::NodeList, Permission::NodeView]
                        .into_iter()
                        .collect(),
                ),
                node_ids: None,
                ..RoleChanges::default()
            },
        )
        .await
        .expect("unchanged");

    let records = activity
        .list(&ActivityFilter {
            event: Some("admin:role.update".to_owned()),
            ..ActivityFilter::default()
        })
        .await
        .expect("listed");
    assert_eq!(records.len(), 1);
    let properties = records[0].properties();
    assert!(properties.get("permissions").is_some());
    assert!(properties.get("name").is_none());
}
