//! The panel event handler routes node events to the owning app services.

use std::sync::{Arc, OnceLock};

use agent_client::{NodeEventHandler, PanelNodeEventHandler};
use app_audit::ActivityIngestionService;
use app_servers::reports::NodeReportService;
use app_servers::transfer::{TransferRequest, TransferService};
use app_servers::transfer_relay::NoopTransferRelay;
use domain_audit::{ActivityQuery, ActivityScope, AuditQuery as LedgerQuery, AuditScope};
use domain_backups::fakes::{InMemoryBackupRepository, InMemoryRestoreRepository};
use domain_nodes::fakes::{FakeNodeGateway, InMemoryNodeRepository};
use domain_nodes::{Node, NodeRepository as _, NodeStatus};
use domain_servers::fakes::{
    FakeJobQueue, InMemoryServerRepository, InMemoryTransferBatchRepository,
    InMemoryTransferRepository,
};
use domain_servers::{
    Allocation, Server, ServerKind, ServerOwner, ServerRepository as _, ServerSpec, ServerStatus,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::fakes::FixedClock;
use leaf_kernel::id::{AllocationId, NodeId, ServerId, UserId};
use node_protocol::event::{
    ActivityEventPayload, ContainerStatusEventPayload, InstallLogEventPayload, NodeEventEnvelope,
    TransferStatusEventPayload,
};
use node_protocol::transfer::TransferCallbackPayload;
use node_protocol::tunnel::TunnelInstanceRef;
use serde_json::json;

fn at(seconds: i64) -> jiff::Timestamp {
    jiff::Timestamp::from_second(seconds).expect("a valid instant")
}

fn spec() -> ServerSpec {
    ServerSpec::builder()
        .cores(1)
        .memory_mb(512)
        .disk_gb(5)
        .image("images:alpine/3.22")
        .build()
        .expect("a valid spec")
}

struct Fixture {
    handler: PanelNodeEventHandler,
    audit: domain_audit::AuditContract,
    servers: Arc<InMemoryServerRepository>,
    nodes: Arc<InMemoryNodeRepository>,
    reports: Arc<NodeReportService>,
    transfers: Arc<OnceLock<Arc<TransferService>>>,
    source: NodeId,
    target: NodeId,
}

fn fixture() -> Fixture {
    let audit = domain_audit::fakes::in_memory_contract();
    let servers = Arc::new(InMemoryServerRepository::default());
    let nodes = Arc::new(InMemoryNodeRepository::default());
    let restores = Arc::new(InMemoryRestoreRepository::default());
    let jobs = Arc::new(FakeJobQueue::default());
    let clock = Arc::new(FixedClock::new(at(1_000)));
    let activity = Arc::new(ActivityIngestionService::new(
        audit.sink.clone(),
        servers.clone(),
        clock.clone(),
    ));
    let reports = Arc::new(NodeReportService::new(
        servers.clone(),
        restores,
        jobs.clone(),
        audit.sink.clone(),
        clock.clone(),
    ));
    let transfers = Arc::new(OnceLock::new());
    let handler =
        PanelNodeEventHandler::new(activity, Arc::clone(&reports), Arc::clone(&transfers));
    Fixture {
        handler,
        audit,
        servers,
        nodes,
        reports,
        transfers,
        source: NodeId::new(),
        target: NodeId::new(),
    }
}

async fn store_node(fixture: &Fixture, id: NodeId, name: &str) -> NodeId {
    let node = Node::new(
        id,
        name.to_owned(),
        "10.0.0.5".to_owned(),
        7171,
        "rack-a".to_owned(),
        NodeStatus::Online,
    )
    .expect("a valid node");
    fixture.nodes.create(&node).await.expect("stored");
    id
}

async fn store_server(fixture: &Fixture, node: NodeId, provider_id: &str) -> ServerId {
    let mut server = Server::new(
        ServerId::new(),
        ServerOwner::User(UserId::new()),
        node,
        "web-1".to_owned(),
        ServerKind::Container,
        spec(),
    )
    .expect("a valid server");
    server.set_provider_id(Some(provider_id.to_owned()));
    let id = server.id();
    fixture.servers.create(&server).await.expect("stored");
    id
}

async fn stored_server(fixture: &Fixture, id: ServerId) -> Server {
    fixture
        .servers
        .find_by_id(id)
        .await
        .expect("found")
        .expect("present")
}

fn event(event_id: &str, kind: &str, payload: serde_json::Value) -> NodeEventEnvelope {
    NodeEventEnvelope::new(event_id, kind, payload).expect("a valid event")
}

#[tokio::test]
async fn shim_activity_event_is_stored_once_and_duplicates_are_acknowledged() {
    let fixture = fixture();
    let node = fixture.source;
    let server = store_server(&fixture, node, "instance-a").await;
    let payload = serde_json::to_value(
        ActivityEventPayload::new(
            "server:file.write",
            server.to_string(),
            json!({ "path": "/a" }),
        )
        .with_actor_id(Some(UserId::new().to_string()))
        .with_ip(Some("203.0.113.7".to_owned())),
    )
    .expect("serializes");
    let envelope = event("event-activity", "activity", payload);

    fixture
        .handler
        .handle_event(node, envelope.clone())
        .await
        .expect("applied");
    fixture
        .handler
        .handle_event(node, envelope)
        .await
        .expect("the duplicate is acknowledged");

    let page = fixture
        .audit
        .repository
        .query_activity(&ActivityQuery::new(), &ActivityScope::Global)
        .await
        .expect("query activity");
    assert_eq!(page.entries().len(), 1);
    assert_eq!(page.entries()[0].ip(), Some("203.0.113.7"));
}

#[tokio::test]
async fn foreign_server_activity_is_acknowledged_without_storing() {
    let fixture = fixture();
    let server = store_server(&fixture, fixture.target, "instance-a").await;
    let payload = serde_json::to_value(ActivityEventPayload::new(
        "server:file.write",
        server.to_string(),
        json!({}),
    ))
    .expect("serializes");
    fixture
        .handler
        .handle_event(fixture.source, event("event-foreign", "activity", payload))
        .await
        .expect("acknowledged");

    let page = fixture
        .audit
        .repository
        .query_activity(&ActivityQuery::new(), &ActivityScope::Global)
        .await
        .expect("query activity");
    assert_eq!(page.entries(), []);
}

#[tokio::test]
async fn install_log_and_container_status_events_route_to_server_reports() {
    let fixture = fixture();
    let node = fixture.source;
    let server_id = store_server(&fixture, node, "instance-a").await;
    let mut server = stored_server(&fixture, server_id).await;
    server.start_install().expect("install starts");
    fixture.servers.update(&server).await.expect("updated");

    let install = serde_json::to_value(InstallLogEventPayload::new(
        server_id.to_string(),
        true,
        false,
        Some("installed".to_owned()),
    ))
    .expect("serializes");
    fixture
        .handler
        .handle_event(node, event("event-install", "install_log", install.clone()))
        .await
        .expect("install applied");
    fixture
        .handler
        .handle_event(node, event("event-install", "install_log", install))
        .await
        .expect("the duplicate is acknowledged");
    let updated = stored_server(&fixture, server_id).await;
    assert_eq!(updated.status(), ServerStatus::Running);
    assert!(updated.is_installed());

    let status = serde_json::to_value(ContainerStatusEventPayload::new(
        server_id.to_string(),
        "starting",
        "running",
        "stopped",
    ))
    .expect("serializes");
    fixture
        .handler
        .handle_event(node, event("event-status", "container_status", status))
        .await
        .expect("status applied");
    assert_eq!(
        fixture.reports.effective_status(&updated),
        ServerStatus::Stopped
    );

    let foreign_install = serde_json::to_value(InstallLogEventPayload::new(
        server_id.to_string(),
        false,
        false,
        Some("install-failed".to_owned()),
    ))
    .expect("serializes");
    fixture
        .handler
        .handle_event(
            fixture.target,
            event("event-foreign-install", "install_log", foreign_install),
        )
        .await
        .expect("a foreign report is acknowledged");
    assert_eq!(
        stored_server(&fixture, server_id).await.status(),
        ServerStatus::Running
    );

    let ledger = fixture
        .audit
        .repository
        .query(
            &LedgerQuery::new(),
            &AuditScope::Global {
                allowed_nodes: None,
            },
        )
        .await
        .expect("query audit");
    assert_eq!(ledger.entries().len(), 1);
}

async fn running_transfer(fixture: &Fixture) -> (ServerId, domain_servers::Transfer) {
    store_node(fixture, fixture.source, "node-a").await;
    store_node(fixture, fixture.target, "node-b").await;
    let server_id = store_server(fixture, fixture.source, "instance-a").await;
    let mut server = stored_server(fixture, server_id).await;
    server.mark_running().expect("provisioning runs");
    fixture.servers.update(&server).await.expect("updated");
    let allocation = Allocation::new(
        AllocationId::new(),
        fixture.target,
        "10.0.0.6".parse().expect("a valid address"),
        25565,
    );
    fixture
        .servers
        .create_allocation(&allocation)
        .await
        .expect("stored");
    let gateway = Arc::new(FakeNodeGateway::answering_for(fixture.source));
    gateway.also_answering_for(fixture.target);
    let clock: Arc<dyn leaf_kernel::clock::Clock> = Arc::new(FixedClock::new(at(1_000)));
    let service = Arc::new(TransferService::new(
        fixture.servers.clone(),
        fixture.nodes.clone(),
        Arc::new(InMemoryTransferRepository::default()),
        Arc::new(InMemoryTransferBatchRepository::default()),
        gateway,
        fixture.audit.sink.clone(),
        Arc::new(InMemoryBackupRepository::default()),
        Arc::clone(&clock),
        Arc::new(FakeJobQueue::default()),
        Arc::new(NoopTransferRelay),
    ));
    let _ = fixture.transfers.set(Arc::clone(&service));
    let admin = app_servers::Actor {
        user_id: UserId::new(),
        is_admin: true,
        organizations: Vec::new(),
        allowed_nodes: None,
        server_access: None,
        access_token: None,
        audit: domain_audit::AuditContext::user(UserId::new()),
    };
    let transfer = service
        .start(
            &admin,
            server_id,
            TransferRequest {
                target_node: fixture.target,
                allocations: vec![allocation.id()],
                backups: Vec::new(),
            },
        )
        .await
        .expect("started");
    service.run_transfer(transfer.id()).await.expect("runs");
    (server_id, transfer)
}

#[tokio::test]
async fn transfer_callback_events_route_to_the_transfer_service_and_refuse_the_old_node() {
    let fixture = fixture();
    let (server_id, transfer) = running_transfer(&fixture).await;
    let instance = TunnelInstanceRef::new("container", "instance-a").expect("valid instance");
    let old_success = serde_json::to_value(
        TransferCallbackPayload::completed(transfer.id().to_string(), instance.clone())
            .expect("valid callback"),
    )
    .expect("serializes");
    let refused = fixture
        .handler
        .handle_event(
            fixture.source,
            event("event-old-success", "transfer_callback", old_success),
        )
        .await
        .expect_err("a success report from the old node is refused");
    assert!(matches!(refused, DomainError::Conflict(_)), "{refused}");

    let new_success = serde_json::to_value(
        TransferCallbackPayload::completed(transfer.id().to_string(), instance)
            .expect("valid callback"),
    )
    .expect("serializes");
    fixture
        .handler
        .handle_event(
            fixture.target,
            event(
                "event-new-success",
                "transfer_callback",
                new_success.clone(),
            ),
        )
        .await
        .expect("applied");
    fixture
        .handler
        .handle_event(
            fixture.target,
            event("event-new-success", "transfer_callback", new_success),
        )
        .await
        .expect("the duplicate is acknowledged");
    assert_eq!(
        stored_server(&fixture, server_id).await.node_id(),
        fixture.target
    );
}

#[tokio::test]
async fn a_shim_transfer_status_event_routes_to_the_transfer_service() {
    let fixture = fixture();
    let (server_id, _transfer) = running_transfer(&fixture).await;
    let payload = serde_json::to_value(TransferStatusEventPayload::new(
        server_id.to_string(),
        "success",
        true,
        fixture.source.to_string(),
        fixture.target.to_string(),
    ))
    .expect("serializes");
    let envelope = event("event-shim-transfer", "transfer_callback", payload);
    fixture
        .handler
        .handle_event(fixture.source, envelope.clone())
        .await
        .expect_err("the old node cannot complete the transfer");
    fixture
        .handler
        .handle_event(fixture.target, envelope.clone())
        .await
        .expect("the new node completes the transfer");
    fixture
        .handler
        .handle_event(fixture.target, envelope)
        .await
        .expect("the duplicate is acknowledged");
    assert_eq!(
        stored_server(&fixture, server_id).await.node_id(),
        fixture.target
    );
}
