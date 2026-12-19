//! Mount rules: path validation, associations, applicability, and scoping.

use std::collections::BTreeSet;
use std::sync::Arc;

use domain_mounts::fakes::InMemoryMountRepository;
use domain_mounts::ports::run_mount_contract;
use domain_mounts::{Mount, MountId, MountRepository, MountTarget};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{EggId, NodeId, ServerId};

fn mount(name: &str, source: &str, target: &str) -> Mount {
    Mount::new(
        MountId::new(),
        name.to_owned(),
        Some("shared volume".to_owned()),
        source,
        target,
        false,
        true,
    )
    .expect("a valid mount")
}

#[test]
fn a_mount_keeps_its_paths_and_flags() {
    let created = mount("shared", "/srv/shared", "/mnt/shared");
    assert_eq!(created.name(), "shared");
    assert_eq!(created.description(), Some("shared volume"));
    assert_eq!(created.source(), "/srv/shared");
    assert_eq!(created.target(), "/mnt/shared");
    assert!(!created.read_only());
    assert!(created.user_mountable());
}

#[test]
fn reserved_source_and_target_paths_are_rejected() {
    for path in ["/", "/etc", "/etc/passwd", "/proc", "/var/lib", "/usr/bin"] {
        let error = Mount::new(
            MountId::new(),
            "bad".to_owned(),
            None,
            path,
            "/mnt/shared",
            false,
            false,
        )
        .expect_err("reserved source");
        assert!(matches!(error, DomainError::Validation { .. }), "{path}");
    }

    let error = Mount::new(
        MountId::new(),
        "bad".to_owned(),
        None,
        "/srv/shared",
        "/home/container",
        false,
        false,
    )
    .expect_err("container home");
    assert!(matches!(error, DomainError::Validation { .. }));

    let error = Mount::new(
        MountId::new(),
        "bad".to_owned(),
        None,
        "/srv/shared",
        "/home/container/data",
        false,
        false,
    )
    .expect_err("container home subtree");
    assert!(matches!(error, DomainError::Validation { .. }));

    let error = Mount::new(
        MountId::new(),
        "bad".to_owned(),
        None,
        "srv/shared",
        "/mnt/shared",
        false,
        false,
    )
    .expect_err("relative source");
    assert!(matches!(error, DomainError::Validation { .. }));

    let error = Mount::new(
        MountId::new(),
        "bad".to_owned(),
        None,
        "/srv/../etc",
        "/mnt/shared",
        false,
        false,
    )
    .expect_err("traversal");
    assert!(matches!(error, DomainError::Validation { .. }));
}

#[test]
fn associations_are_idempotent_and_removable() {
    let mut created = mount("shared", "/srv/shared", "/mnt/shared");
    let node = NodeId::new();
    let egg = EggId::new();
    let server = ServerId::new();

    created.add_node(node);
    created.add_node(node);
    created.add_egg(egg);
    created.add_egg(egg);
    created.add_server(server);
    created.add_server(server);

    assert_eq!(created.nodes(), &BTreeSet::from([node]));
    assert_eq!(created.eggs(), &BTreeSet::from([egg]));
    assert_eq!(created.servers(), &BTreeSet::from([server]));

    created.remove_node(node);
    assert!(created.nodes().is_empty());
    assert_eq!(created.eggs(), &BTreeSet::from([egg]));
}

#[test]
fn a_mount_applies_to_matching_nodes_eggs_and_servers() {
    let node = NodeId::new();
    let other_node = NodeId::new();
    let egg = EggId::new();
    let server = ServerId::new();

    let mut for_node = mount("node", "/srv/node", "/mnt/node");
    for_node.add_node(node);

    let mut for_egg = mount("egg", "/srv/egg", "/mnt/egg");
    for_egg.add_egg(egg);

    let mut for_server = mount("server", "/srv/server", "/mnt/server");
    for_server.add_server(server);
    for_server.add_node(other_node);

    let matching = MountTarget {
        server: ServerId::new(),
        node,
        egg: Some(egg),
    };
    assert!(for_node.applies_to(&matching));
    assert!(for_egg.applies_to(&matching));
    assert!(!for_server.applies_to(&matching));

    let other = MountTarget {
        server,
        node: NodeId::new(),
        egg: None,
    };
    assert!(!for_node.applies_to(&other));
    assert!(!for_egg.applies_to(&other));
    assert!(for_server.applies_to(&other));

    let unrestricted = mount("all", "/srv/all", "/mnt/all");
    assert!(unrestricted.applies_to(&other));
}

#[test]
fn a_node_restricted_actor_sees_their_nodes_and_unrestricted_mounts() {
    let mine = NodeId::new();
    let other = NodeId::new();

    let mut on_mine = mount("mine", "/srv/mine", "/mnt/mine");
    on_mine.add_node(mine);
    let mut on_other = mount("other", "/srv/other", "/mnt/other");
    on_other.add_node(other);
    let everywhere = mount("all", "/srv/all", "/mnt/all");

    let allowed = BTreeSet::from([mine]);
    assert!(on_mine.is_visible_to(Some(&allowed)));
    assert!(!on_other.is_visible_to(Some(&allowed)));
    assert!(everywhere.is_visible_to(Some(&allowed)));
    assert!(on_other.is_visible_to(None));
}

#[tokio::test]
async fn in_memory_mount_repository_honours_the_contract() {
    run_mount_contract(|| Arc::new(InMemoryMountRepository::default()) as Arc<dyn MountRepository>)
        .await;
}
