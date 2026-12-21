//! Media use cases: duplicate refusal, visibility, deletion guards, and node
//! availability refresh.

use std::sync::Arc;

use app_media::{MediaService, NewIso, NewTemplate};
use domain_media::fakes::{
    InMemoryIsoRepository, InMemoryMediaGroupRepository, InMemoryTemplateRepository,
};
use domain_media::{
    Architecture, MediaGroupId, MediaSource, MediaStatus, TemplateDownloadMode, TemplateFormat,
    TemplateId, TemplateKind,
};
use domain_nodes::NodeRepository as _;
use domain_nodes::fakes::FakeNodeGateway;
use domain_nodes::gateway::MediaEntry;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};

fn service_for(node: NodeId) -> (MediaService, Arc<FakeNodeGateway>) {
    let gateway = Arc::new(FakeNodeGateway::answering_for(node));
    let service = MediaService::new(
        Arc::new(InMemoryTemplateRepository::default()),
        Arc::new(InMemoryIsoRepository::default()),
        Arc::new(InMemoryMediaGroupRepository::default()),
        gateway.clone(),
        Arc::new(domain_nodes::fakes::InMemoryNodeRepository::default()),
        Arc::new(domain_operations::fakes::InMemoryTaskRepository::default()),
    );
    (service, gateway)
}

fn service() -> (MediaService, Arc<FakeNodeGateway>) {
    service_for(NodeId::new())
}

async fn service_on_registered_node() -> (
    NodeId,
    MediaService,
    Arc<FakeNodeGateway>,
    Arc<domain_operations::fakes::InMemoryTaskRepository>,
) {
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
        gateway.clone(),
        nodes,
        tasks.clone(),
    );
    (node, service, gateway, tasks)
}

fn new_os_image(alias: &str) -> domain_nodes::gateway::OsImage {
    domain_nodes::gateway::OsImage {
        alias: alias.to_owned(),
        distribution: "debian".to_owned(),
        release: "12".to_owned(),
        variant: "default".to_owned(),
        architecture: "amd64".to_owned(),
        vm: true,
        container: true,
    }
}

fn new_template(name: &str) -> NewTemplate {
    NewTemplate {
        name: name.to_owned(),
        distribution: "alpine".to_owned(),
        version: "3.22".to_owned(),
        variant: String::new(),
        architecture: Architecture::X86_64,
        format: TemplateFormat::Qcow2,
        kind: TemplateKind::Vm,
        source: MediaSource::url("https://example.test/alpine.qcow2".to_owned())
            .expect("valid url"),
        download_mode: TemplateDownloadMode::AllNodes,
        description: String::new(),
        media_group: None,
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
async fn deleting_a_template_removes_it_from_each_node() {
    let (_node, service, gateway, _tasks) = service_on_registered_node().await;
    let template = service
        .create_template(new_template("alpine-3.22"))
        .await
        .expect("template");

    service
        .delete_template(template.id(), &[], true)
        .await
        .expect("deleted");

    assert!(
        gateway
            .calls()
            .iter()
            .any(|call| call == "delete_media template alpine-3.22"),
        "{:?}",
        gateway.calls()
    );
}

#[tokio::test]
async fn deleting_an_iso_removes_it_from_each_node() {
    let (_node, service, gateway, _tasks) = service_on_registered_node().await;
    let iso = service
        .create_iso(NewIso {
            name: "tools.iso".to_owned(),
            source: MediaSource::url("https://example.test/tools.iso".to_owned())
                .expect("valid url"),
            distribution: "tools".to_owned(),
            architecture: Architecture::X86_64,
            owner: None,
            media_group: None,
        })
        .await
        .expect("iso");

    service.delete_iso(iso.id(), &[]).await.expect("deleted");

    assert!(
        gateway
            .calls()
            .iter()
            .any(|call| call == "delete_media iso tools.iso"),
        "{:?}",
        gateway.calls()
    );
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
        gateway.clone(),
        nodes,
        tasks.clone(),
    );

    let template = service
        .create_template(new_template("ubuntu-24.qcow2"))
        .await
        .expect("template");

    assert!(
        gateway.calls().iter().any(|call| call
            .starts_with("download_media template ubuntu-24.qcow2 ubuntu-24.qcow2 https://example.test/alpine.qcow2 vm")),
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
async fn a_container_template_download_carries_the_container_kind() {
    let (_node, service, gateway, _tasks) = service_on_registered_node().await;
    let mut template = new_template("alpine-rootfs.tar");
    template.kind = TemplateKind::Container;
    template.format = TemplateFormat::Tar;
    template.source = MediaSource::incus("alpine/3.22".to_owned()).expect("valid alias");

    service.create_template(template).await.expect("template");

    assert!(
        gateway.calls().iter().any(|call| call.starts_with(
            "download_media template alpine-rootfs.tar alpine-rootfs.tar alpine/3.22 container"
        )),
        "{:?}",
        gateway.calls()
    );
}

#[tokio::test]
async fn a_dynamic_incus_template_skips_node_downloads_and_is_available_everywhere() {
    use domain_operations::{TaskFilter, TaskRepository as _, TaskStatus, TaskType};
    let (node, service, gateway, tasks) = service_on_registered_node().await;
    let mut template = new_template("debian-12-cloud");
    template.distribution = "debian".to_owned();
    template.version = "12".to_owned();
    template.variant = "cloud".to_owned();
    template.source = MediaSource::incus("debian/12/cloud".to_owned()).expect("valid alias");
    template.download_mode = TemplateDownloadMode::Dynamic;

    let created = service.create_template(template).await.expect("template");

    assert_eq!(created.status(), &MediaStatus::Available);
    assert!(created.is_available_on(node));
    assert!(created.is_available_on(NodeId::new()));
    assert_eq!(created.image_reference(), "images:debian/12/cloud");
    assert!(
        !gateway
            .calls()
            .iter()
            .any(|call| call.starts_with("download_media")),
        "{:?}",
        gateway.calls()
    );
    let recorded = tasks.list(&TaskFilter::default()).await.expect("tasks");
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].task_type(), TaskType::TemplateCreate);
    assert_eq!(recorded[0].status(), TaskStatus::Succeeded);
    assert_eq!(
        recorded[0]
            .result()
            .and_then(|result| result.get("download_mode"))
            .and_then(serde_json::Value::as_str),
        Some("dynamic")
    );
}

#[tokio::test]
async fn a_dynamic_url_template_is_rejected() {
    let (service, _) = service();
    let mut template = new_template("dynamic-url.qcow2");
    template.download_mode = TemplateDownloadMode::Dynamic;

    let error = service
        .create_template(template)
        .await
        .expect_err("url source cannot be dynamic");

    assert!(matches!(
        error,
        DomainError::Validation { field, .. } if field == "download_mode"
    ));
    let templates = service
        .list_templates(None, None, None, None, None)
        .await
        .expect("list");
    assert_eq!(templates.len(), 0);
}

#[tokio::test]
async fn a_file_template_records_a_create_task_without_downloads() {
    use domain_operations::{TaskFilter, TaskRepository as _, TaskStatus, TaskType};
    let (_, service, gateway, tasks) = service_on_registered_node().await;
    let mut template = new_template("alpine-rootfs.tar");
    template.source =
        MediaSource::file("/var/lib/templates/alpine-rootfs.tar".to_owned()).expect("valid file");
    template.kind = TemplateKind::Container;

    let created = service.create_template(template).await.expect("template");

    assert_eq!(created.download_mode(), TemplateDownloadMode::AllNodes);
    assert_eq!(created.image_reference(), "alpine-rootfs.tar");
    assert!(gateway.calls().is_empty(), "{:?}", gateway.calls());
    let recorded = tasks.list(&TaskFilter::default()).await.expect("tasks");
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].task_type(), TaskType::TemplateCreate);
    assert_eq!(recorded[0].status(), TaskStatus::Succeeded);
    assert_eq!(
        recorded[0]
            .result()
            .and_then(|result| result.get("download_mode"))
            .and_then(serde_json::Value::as_str),
        Some("all_nodes")
    );
}

#[tokio::test]
async fn a_media_group_is_created_and_renamed() {
    let (service, _) = service();
    let group = service
        .create_group("staff".to_owned())
        .await
        .expect("group created");
    assert_eq!(group.name(), "staff");

    let stored = service
        .list_groups()
        .await
        .expect("list")
        .into_iter()
        .find(|item| item.id() == group.id())
        .expect("listed");
    assert_eq!(stored.name(), "staff");

    let updated = service
        .update_group(group.id(), "support".to_owned())
        .await
        .expect("group updated");
    assert_eq!(updated.name(), "support");

    let stored = service
        .list_groups()
        .await
        .expect("list")
        .into_iter()
        .find(|item| item.id() == group.id())
        .expect("listed");
    assert_eq!(stored.name(), "support");

    let missing = service
        .update_group(MediaGroupId::new(), "missing".to_owned())
        .await
        .expect_err("unknown group");
    assert!(matches!(missing, DomainError::NotFound { .. }), "{missing}");
}

#[tokio::test]
async fn an_incus_template_stores_its_variant_and_alias() {
    let (service, _) = service();
    let mut template = new_template("debian-12-cloud");
    template.distribution = "debian".to_owned();
    template.version = "12".to_owned();
    template.variant = "cloud".to_owned();
    template.source = MediaSource::incus("images:debian/12/cloud".to_owned()).expect("valid alias");

    let created = service.create_template(template).await.expect("template");
    assert_eq!(created.variant(), "cloud");
    assert_eq!(created.alias(), Some("images:debian/12/cloud"));

    let edited = service
        .edit_template(
            created.id(),
            created.name().to_owned(),
            String::new(),
            "debian".to_owned(),
            "12".to_owned(),
            Architecture::X86_64,
            "cloud".to_owned(),
        )
        .await
        .expect("edited");
    assert_eq!(edited.variant(), "cloud");
    assert_eq!(edited.alias(), Some("images:debian/12/cloud"));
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

#[tokio::test]
async fn os_images_come_from_the_node_catalog() {
    let node = NodeId::new();
    let (service, gateway) = service_for(node);
    let images = vec![new_os_image("debian/12")];
    gateway.set_os_images(images.clone());

    let listed = service.list_os_images(node).await.expect("catalog");
    assert_eq!(listed, images);

    let missing = service
        .list_os_images(NodeId::new())
        .await
        .expect_err("unknown node");
    assert!(matches!(missing, DomainError::NotFound { .. }), "{missing}");
}
