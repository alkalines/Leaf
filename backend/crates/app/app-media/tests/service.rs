//! Media use cases: duplicate refusal, visibility, deletion guards, and node
//! availability refresh.

use std::sync::Arc;

use app_media::{MediaService, NewIso, NewTemplate};
use domain_media::fakes::{
    InMemoryDistributionRepository, InMemoryIsoRepository, InMemoryMediaGroupRepository,
    InMemoryTemplateRepository,
};
use domain_media::{
    Architecture, MediaGroupId, MediaSource, TemplateFormat, TemplateId, TemplateKind,
};
use domain_nodes::NodeRepository as _;
use domain_nodes::fakes::FakeNodeGateway;
use domain_nodes::gateway::MediaEntry;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};

fn service() -> (MediaService, Arc<FakeNodeGateway>) {
    let gateway = Arc::new(FakeNodeGateway::answering_for(NodeId::new()));
    let service = MediaService::new(
        Arc::new(InMemoryTemplateRepository::default()),
        Arc::new(InMemoryIsoRepository::default()),
        Arc::new(InMemoryMediaGroupRepository::default()),
        Arc::new(InMemoryDistributionRepository::default()),
        gateway.clone(),
        Arc::new(domain_nodes::fakes::InMemoryNodeRepository::default()),
        Arc::new(domain_operations::fakes::InMemoryTaskRepository::default()),
    );
    (service, gateway)
}

fn new_template(name: &str) -> NewTemplate {
    NewTemplate {
        name: name.to_owned(),
        distribution: "alpine".to_owned(),
        version: "3.22".to_owned(),
        architecture: Architecture::X86_64,
        format: TemplateFormat::Qcow2,
        kind: TemplateKind::Vm,
        source: MediaSource::url("https://example.test/alpine.qcow2".to_owned())
            .expect("valid url"),
        description: String::new(),
        media_group: None,
        distribution_id: None,
    }
}

#[tokio::test]
async fn listing_templates_filters_by_kind() {
    let (service, _) = service();
    service
        .create_template(new_template("ubuntu.qcow2"))
        .await
        .expect("vm template");
    let mut container = new_template("alpine-rootfs.tar");
    container.kind = TemplateKind::Container;
    service
        .create_template(container)
        .await
        .expect("container template");

    let containers = service
        .list_templates(None, None, None, None, Some(TemplateKind::Container))
        .await
        .expect("list");
    assert_eq!(containers.len(), 1);
    assert_eq!(containers[0].name(), "alpine-rootfs.tar");
    assert_eq!(containers[0].kind(), TemplateKind::Container);
}

#[tokio::test]
async fn a_duplicate_template_filename_is_refused() {
    let (service, _) = service();
    service
        .create_template(new_template("alpine-3.22"))
        .await
        .expect("first template");

    let error = service
        .create_template(new_template("alpine-3.22"))
        .await
        .expect_err("duplicate refused");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

#[tokio::test]
async fn a_template_in_use_needs_force_to_delete() {
    let (service, _) = service();
    let template = service
        .create_template(new_template("debian-12"))
        .await
        .expect("template");
    let server = ServerId::new();

    let error = service
        .delete_template(template.id(), &[server], false)
        .await
        .expect_err("in use refused");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");

    service
        .delete_template(template.id(), &[server], true)
        .await
        .expect("forced delete");
}

#[tokio::test]
async fn a_distribution_referenced_by_a_template_is_protected() {
    let (service, _) = service();
    let distribution = service
        .create_distribution(
            "Alpine Linux".to_owned(),
            "3.22".to_owned(),
            "alpine".to_owned(),
            Architecture::X86_64,
        )
        .await
        .expect("distribution");
    let mut template = new_template("alpine-with-dist");
    template.distribution_id = Some(distribution.id());
    service.create_template(template).await.expect("template");

    let error = service
        .delete_distribution(distribution.id())
        .await
        .expect_err("referenced refused");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

#[tokio::test]
async fn a_personal_iso_is_visible_only_to_its_owner() {
    let (service, _) = service();
    let owner = UserId::new();
    let other = UserId::new();
    service
        .create_iso(NewIso {
            name: "tools.iso".to_owned(),
            source: MediaSource::file("/isos/tools.iso".to_owned()).expect("valid file"),
            distribution: "generic".to_owned(),
            architecture: Architecture::X86_64,
            owner: Some(owner),
            media_group: None,
        })
        .await
        .expect("iso");

    assert_eq!(
        service
            .list_isos(Some(owner), false)
            .await
            .expect("owner list")
            .len(),
        1
    );
    assert_eq!(
        service
            .list_isos(Some(other), false)
            .await
            .expect("other list")
            .len(),
        0
    );
    assert_eq!(
        service
            .list_isos(Some(other), true)
            .await
            .expect("admin list")
            .len(),
        1
    );
}

#[tokio::test]
async fn refreshing_availability_confirms_templates_the_node_reports() {
    let node = NodeId::new();
    let gateway = Arc::new(
        FakeNodeGateway::answering_for(node).with_media(vec![MediaEntry {
            id: "alpine-3.22".to_owned(),
            name: "alpine-3.22".to_owned(),
            kind: "template".to_owned(),
            available: true,
            size_bytes: 1024,
        }]),
    );
    let service = MediaService::new(
        Arc::new(InMemoryTemplateRepository::default()),
        Arc::new(InMemoryIsoRepository::default()),
        Arc::new(InMemoryMediaGroupRepository::default()),
        Arc::new(InMemoryDistributionRepository::default()),
        gateway,
        Arc::new(domain_nodes::fakes::InMemoryNodeRepository::default()),
        Arc::new(domain_operations::fakes::InMemoryTaskRepository::default()),
    );
    service
        .create_template(new_template("alpine-3.22"))
        .await
        .expect("template");

    service.refresh_availability(node).await.expect("refresh");

    assert!(
        service
            .available_on(node)
            .await
            .expect("available")
            .contains("alpine-3.22")
    );
}

#[tokio::test]
async fn adding_a_template_url_downloads_it_onto_each_node() {
    use domain_operations::{TaskFilter, TaskRepository as _, TaskStatus, TaskType};
    let node = NodeId::new();
    let nodes = Arc::new(domain_nodes::fakes::InMemoryNodeRepository::default());
    nodes
        .create(
            &domain_nodes::Node::new(
                node,
                "node-a".to_owned(),
                "10.0.0.5".to_owned(),
                7171,
                "rack-a".to_owned(),
                domain_nodes::NodeStatus::Online,
            )
            .expect("a valid node"),
        )
        .await
        .expect("stored");
    let gateway = Arc::new(FakeNodeGateway::answering_for(node));
    let tasks = Arc::new(domain_operations::fakes::InMemoryTaskRepository::default());
    let service = MediaService::new(
        Arc::new(InMemoryTemplateRepository::default()),
        Arc::new(InMemoryIsoRepository::default()),
        Arc::new(InMemoryMediaGroupRepository::default()),
        Arc::new(InMemoryDistributionRepository::default()),
        gateway.clone(),
        nodes,
        tasks.clone(),
    );

    let template = service
        .create_template(new_template("ubuntu-24.qcow2"))
        .await
        .expect("template");

    assert!(
        gateway
            .calls()
            .iter()
            .any(|call| call
                == "download_media template ubuntu-24.qcow2 ubuntu-24.qcow2 https://example.test/alpine.qcow2"),
        "{:?}",
        gateway.calls()
    );

    let recorded = tasks.list(&TaskFilter::default()).await.expect("tasks");
    assert_eq!(recorded.len(), 1, "one download task per template");
    assert_eq!(recorded[0].task_type(), TaskType::TemplateDownload);
    assert_eq!(recorded[0].status(), TaskStatus::Succeeded);
    assert!(
        template.is_available_on(node),
        "the node confirms the downloaded template"
    );
}

#[tokio::test]
async fn a_distribution_in_use_is_found_through_the_repository() {
    let (service, _) = service();
    let distribution = service
        .create_distribution(
            "Debian".to_owned(),
            "12".to_owned(),
            "debian".to_owned(),
            Architecture::X86_64,
        )
        .await
        .expect("distribution");
    let stored = service
        .list_distributions()
        .await
        .expect("list")
        .into_iter()
        .find(|item| item.id() == distribution.id())
        .expect("listed");
    assert_eq!(stored.id(), distribution.id());
}

#[tokio::test]
async fn a_media_group_stores_updates_and_clears_its_artwork() {
    let (service, _) = service();
    let group = service
        .create_group(
            "staff".to_owned(),
            Some("https://example.test/staff.png".to_owned()),
        )
        .await
        .expect("group created");
    assert_eq!(group.artwork(), Some("https://example.test/staff.png"));

    let stored = service
        .list_groups()
        .await
        .expect("list")
        .into_iter()
        .find(|item| item.id() == group.id())
        .expect("listed");
    assert_eq!(stored.artwork(), Some("https://example.test/staff.png"));

    let updated = service
        .update_group(
            group.id(),
            "support".to_owned(),
            Some("https://example.test/support.png".to_owned()),
        )
        .await
        .expect("group updated");
    assert_eq!(updated.name(), "support");
    assert_eq!(updated.artwork(), Some("https://example.test/support.png"));

    let cleared = service
        .update_group(group.id(), "support".to_owned(), None)
        .await
        .expect("artwork cleared");
    assert_eq!(cleared.artwork(), None);

    let stored = service
        .list_groups()
        .await
        .expect("list")
        .into_iter()
        .find(|item| item.id() == group.id())
        .expect("listed");
    assert_eq!(stored.artwork(), None);

    let missing = service
        .update_group(MediaGroupId::new(), "missing".to_owned(), None)
        .await
        .expect_err("unknown group");
    assert!(matches!(missing, DomainError::NotFound { .. }), "{missing}");
}

#[tokio::test]
async fn a_template_media_group_can_be_assigned_and_cleared() {
    let (service, _) = service();
    let template = service
        .create_template(new_template("alpine-3.22"))
        .await
        .expect("template");
    let group = MediaGroupId::new();

    let assigned = service
        .set_template_media_group(template.id(), Some(group))
        .await
        .expect("assigned");
    assert_eq!(assigned.media_group(), Some(group));
    let stored = service.template(template.id()).await.expect("stored");
    assert_eq!(stored.media_group(), Some(group));

    let cleared = service
        .set_template_media_group(template.id(), None)
        .await
        .expect("cleared");
    assert_eq!(cleared.media_group(), None);

    let missing = service
        .set_template_media_group(TemplateId::new(), Some(group))
        .await
        .expect_err("unknown template");
    assert!(matches!(missing, DomainError::NotFound { .. }), "{missing}");
}

#[tokio::test]
async fn an_iso_stores_its_media_group() {
    let (service, _) = service();
    let group = MediaGroupId::new();
    let iso = service
        .create_iso(NewIso {
            name: "tools.iso".to_owned(),
            source: MediaSource::file("/isos/tools.iso".to_owned()).expect("valid file"),
            distribution: "generic".to_owned(),
            architecture: Architecture::X86_64,
            owner: None,
            media_group: Some(group),
        })
        .await
        .expect("iso");

    assert_eq!(iso.media_group(), Some(group));
}
