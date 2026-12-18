//! Mount use cases: CRUD, validation, associations, scoping, resolution, and
//! server attach/detach.

use std::collections::BTreeSet;
use std::sync::Arc;

use app_mounts::{MountChanges, MountService, NewMount};
use domain_mounts::fakes::InMemoryMountRepository;
use domain_mounts::{AppliedMount, Mount, MountId, MountRepository, MountTarget};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{EggId, NodeId, ServerId};

fn new(name: &str, source: &str, target: &str) -> NewMount {
    NewMount {
        name: name.to_owned(),
        description: Some("shared volume".to_owned()),
        source: source.to_owned(),
        target: target.to_owned(),
        read_only: false,
        user_mountable: true,
    }
}

fn changes(name: &str, source: &str, target: &str) -> MountChanges {
    MountChanges {
        name: name.to_owned(),
        description: None,
        source: source.to_owned(),
        target: target.to_owned(),
        read_only: true,
        user_mountable: false,
    }
}

fn service() -> (MountService, Arc<InMemoryMountRepository>) {
    let repository = Arc::new(InMemoryMountRepository::default());
    let service = MountService::new(repository.clone());
    (service, repository)
}

async fn created(service: &MountService, name: &str, source: &str, target: &str) -> Mount {
    service
        .create(new(name, source, target), None)
        .await
        .expect("creates")
}

#[tokio::test]
async fn a_mount_is_created_listed_updated_and_deleted() {
    let (service, _) = service();
    let created = created(&service, "shared", "/srv/shared", "/mnt/shared").await;
    assert_eq!(created.source(), "/srv/shared");
    assert_eq!(created.target(), "/mnt/shared");
    assert!(created.user_mountable());

    assert_eq!(
        service.list(None).await.expect("lists"),
        vec![created.clone()]
    );
    assert_eq!(
        service.find(created.id(), None).await.expect("finds"),
        created
    );

    let updated = service
        .update(
            created.id(),
            changes("shared", "/srv/shared", "/mnt/updated"),
            None,
        )
        .await
        .expect("updates");
    assert_eq!(updated.target(), "/mnt/updated");
    assert!(updated.read_only());
    assert!(!updated.user_mountable());

    service.delete(created.id(), None).await.expect("deletes");
    assert!(matches!(
        service.find(created.id(), None).await,
        Err(DomainError::NotFound { .. })
    ));
}

#[tokio::test]
async fn a_duplicate_name_is_a_conflict() {
    let (service, _) = service();
    created(&service, "shared", "/srv/shared", "/mnt/shared").await;
    let error = service
        .create(new("shared", "/srv/other", "/mnt/other"), None)
        .await
        .expect_err("duplicate");
    assert!(matches!(error, DomainError::Conflict(_)));
}

#[tokio::test]
async fn reserved_paths_and_the_container_home_are_rejected() {
    let (service, _) = service();
    let reserved = service
        .create(new("bad", "/etc/shared", "/mnt/shared"), None)
        .await
        .expect_err("reserved source");
    assert!(matches!(reserved, DomainError::Validation { .. }));

    let container = service
        .create(new("bad", "/srv/shared", "/home/container"), None)
        .await
        .expect_err("container home");
    assert!(matches!(container, DomainError::Validation { .. }));
}

#[tokio::test]
async fn associations_are_stored_and_removed() {
    let (service, _) = service();
    let mount = created(&service, "shared", "/srv/shared", "/mnt/shared").await;
    let node = NodeId::new();
    let egg = EggId::new();
    let server = ServerId::new();

    service
        .add_node(mount.id(), node, None)
        .await
        .expect("node");
    service.add_egg(mount.id(), egg, None).await.expect("egg");
    service
        .add_server(mount.id(), server, None)
        .await
        .expect("server");

    let stored = service.find(mount.id(), None).await.expect("finds");
    assert!(stored.nodes().contains(&node));
    assert!(stored.eggs().contains(&egg));
    assert!(stored.servers().contains(&server));

    service
        .remove_node(mount.id(), node, None)
        .await
        .expect("removes node");
    let stored = service.find(mount.id(), None).await.expect("finds");
    assert!(!stored.nodes().contains(&node));
    assert!(stored.eggs().contains(&egg));
}

#[tokio::test]
async fn a_node_restricted_administrator_sees_and_chooses_only_their_nodes() {
    let (service, _) = service();
    let mine = NodeId::new();
    let other = NodeId::new();

    let on_mine = created(&service, "mine", "/srv/mine", "/mnt/mine").await;
    service
        .add_node(on_mine.id(), mine, None)
        .await
        .expect("node");
    let on_other = created(&service, "other", "/srv/other", "/mnt/other").await;
    service
        .add_node(on_other.id(), other, None)
        .await
        .expect("node");
    let everywhere = created(&service, "all", "/srv/all", "/mnt/all").await;

    let allowed = BTreeSet::from([mine]);
    let listed = service.list(Some(&allowed)).await.expect("lists");
    let names: Vec<&str> = listed.iter().map(Mount::name).collect();
    assert!(names.contains(&"mine"));
    assert!(names.contains(&"all"));
    assert!(!names.contains(&"other"));

    assert!(matches!(
        service.find(on_other.id(), Some(&allowed)).await,
        Err(DomainError::NotFound { .. })
    ));
    assert!(service.find(everywhere.id(), Some(&allowed)).await.is_ok());

    let refused = service
        .add_node(everywhere.id(), other, Some(&allowed))
        .await
        .expect_err("cannot choose an inaccessible node");
    assert_eq!(refused, DomainError::Forbidden);
}

#[tokio::test]
async fn applicable_mounts_match_node_egg_and_server_associations() {
    let (service, _) = service();
    let node = NodeId::new();
    let other_node = NodeId::new();
    let egg = EggId::new();
    let server = ServerId::new();

    let for_node_and_egg = created(&service, "node-egg", "/srv/a", "/mnt/a").await;
    service
        .add_node(for_node_and_egg.id(), node, None)
        .await
        .expect("node");
    service
        .add_egg(for_node_and_egg.id(), egg, None)
        .await
        .expect("egg");

    let for_other_node = created(&service, "other-node", "/srv/b", "/mnt/b").await;
    service
        .add_node(for_other_node.id(), other_node, None)
        .await
        .expect("node");

    let for_server = created(&service, "server", "/srv/c", "/mnt/c").await;
    service
        .add_node(for_server.id(), other_node, None)
        .await
        .expect("node");
    service
        .add_server(for_server.id(), server, None)
        .await
        .expect("server");

    let everywhere = created(&service, "all", "/srv/d", "/mnt/d").await;

    let target = MountTarget {
        server,
        node,
        egg: Some(egg),
    };
    let applied = service.applicable_mounts(&target).await.expect("resolves");
    assert_eq!(
        applied,
        vec![
            AppliedMount {
                source: "/srv/d".to_owned(),
                target: "/mnt/d".to_owned(),
                read_only: false,
            },
            AppliedMount {
                source: "/srv/a".to_owned(),
                target: "/mnt/a".to_owned(),
                read_only: false,
            },
            AppliedMount {
                source: "/srv/c".to_owned(),
                target: "/mnt/c".to_owned(),
                read_only: false,
            },
        ]
    );

    let without_egg = MountTarget {
        server: ServerId::new(),
        node,
        egg: None,
    };
    let applied = service
        .applicable_mounts(&without_egg)
        .await
        .expect("resolves");
    let sources: Vec<&str> = applied.iter().map(|mount| mount.source.as_str()).collect();
    assert_eq!(sources, vec!["/srv/d"]);
    assert_eq!(
        everywhere.id(),
        service.list(None).await.expect("lists")[3].id()
    );
}

#[tokio::test]
async fn a_user_mountable_mount_is_attached_and_detached() {
    let (service, _) = service();
    let mount = created(&service, "shared", "/srv/shared", "/mnt/shared").await;
    let server = ServerId::new();

    let attached = service
        .attach_to_server(mount.id(), server)
        .await
        .expect("attaches");
    assert!(attached.servers().contains(&server));
    assert_eq!(
        service.attached_to_server(server).await.expect("lists"),
        vec![attached]
    );

    let detached = service
        .detach_from_server(mount.id(), server)
        .await
        .expect("detaches");
    assert!(!detached.servers().contains(&server));
}

#[tokio::test]
async fn a_non_mountable_mount_cannot_be_attached() {
    let (service, _) = service();
    let mut request = new("private", "/srv/private", "/mnt/private");
    request.user_mountable = false;
    let mount = service.create(request, None).await.expect("creates");

    let error = service
        .attach_to_server(mount.id(), ServerId::new())
        .await
        .expect_err("refused");
    assert_eq!(error, DomainError::Forbidden);
}

#[tokio::test]
async fn deleting_a_mount_removes_its_associations() {
    let (service, repository) = service();
    let mount = created(&service, "shared", "/srv/shared", "/mnt/shared").await;
    service
        .add_node(mount.id(), NodeId::new(), None)
        .await
        .expect("node");
    service.delete(mount.id(), None).await.expect("deletes");
    assert!(
        repository
            .find_by_id(MountId::from_uuid(mount.id().as_uuid()))
            .await
            .expect("lookup")
            .is_none()
    );
}
