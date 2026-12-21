//! Transfers and batch transfers: persistence, worker driving, cancellation,
//! timeouts, and backup handling on success.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use app_servers::Actor;
use app_servers::transfer::{
    BatchRequest, TransferCallback, TransferEventId, TransferRequest, TransferService,
};
use app_servers::transfer_relay::{
    TransferCancel, TransferProgressSink, TransferRelay, TransferRelayRequest,
};
use async_trait::async_trait;
use domain_backups::{Backup, BackupId, BackupRepository as _, BackupServerId, BackupType};
use domain_nodes::fakes::{FakeNodeGateway, InMemoryNodeRepository};
use domain_nodes::gateway::InstanceRef;
use domain_nodes::{Node, NodeRepository as _, NodeStatus};
use domain_servers::fakes::{
    FakeJobQueue, InMemoryServerRepository, InMemoryTransferBatchRepository,
    InMemoryTransferRepository,
};
use domain_servers::{
    Allocation, BatchItemStatus, BatchStatus, Server, ServerKind, ServerOwner,
    ServerRepository as _, ServerSpec, ServerStatus, TransferBatch, TransferBatchRepository as _,
    TransferRepository as _, TransferStatus,
};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::fakes::FixedClock;
use leaf_kernel::id::{AllocationId, NodeId, ServerId, TransferBatchId, UserId};

/// A fake relay that records every request the service hands it.
#[derive(Default)]
struct RecordingRelay {
    requests: Mutex<Vec<TransferRelayRequest>>,
}

impl RecordingRelay {
    fn requests(&self) -> Vec<TransferRelayRequest> {
        self.requests
            .lock()
            .expect("the relay lock is not poisoned")
            .clone()
    }
}

#[async_trait]
impl TransferRelay for RecordingRelay {
    async fn relay(
        &self,
        request: TransferRelayRequest,
        _cancel: TransferCancel,
        _progress: Box<dyn TransferProgressSink>,
    ) -> Result<(), DomainError> {
        self.requests
            .lock()
            .expect("the relay lock is not poisoned")
            .push(request);
        Ok(())
    }
}

fn admin() -> Actor {
    Actor {
        user_id: UserId::new(),
        is_admin: true,
        organizations: Vec::new(),
        allowed_nodes: None,
        server_access: None,
        access_token: None,
        audit: domain_audit::AuditContext::user(UserId::new()),
    }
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

fn node(name: &str, hostname: &str) -> Node {
    let mut node = Node::new(
        NodeId::new(),
        name.to_owned(),
        hostname.to_owned(),
        7171,
        "rack-a".to_owned(),
        NodeStatus::Online,
    )
    .expect("a valid node");
    node.set_capacity_details(16, 8192, 200, 0, 0, 0)
        .expect("valid capacity");
    node
}

fn server_on(node: NodeId, provider_id: &str, running: bool) -> Server {
    let mut server = Server::new(
        ServerId::new(),
        ServerOwner::User(UserId::new()),
        node,
        "mine".to_owned(),
        ServerKind::Container,
        spec(),
    )
    .expect("a valid server");
    server.set_provider_id(Some(provider_id.to_owned()));
    server.mark_running().expect("provisioning runs");
    server.set_installed(true, "2026-12-17T12:00:00Z".parse().expect("valid"));
    if !running {
        server.mark_stopped().expect("running stops");
    }
    server
}

struct Fixture {
    nodes: Arc<InMemoryNodeRepository>,
    servers: Arc<InMemoryServerRepository>,
    gateway: Arc<FakeNodeGateway>,
    backups: Arc<domain_backups::fakes::InMemoryBackupRepository>,
    transfers: Arc<InMemoryTransferRepository>,
    batches: Arc<InMemoryTransferBatchRepository>,
    jobs: Arc<FakeJobQueue>,
    clock: Arc<FixedClock>,
    relay: Arc<RecordingRelay>,
    source: NodeId,
    target: NodeId,
    service: TransferService,
}

async fn fixture() -> Fixture {
    let nodes = Arc::new(InMemoryNodeRepository::default());
    let source_node = node("node-a", "10.0.0.5");
    let target_node = node("node-b", "10.0.0.6");
    let source = source_node.id();
    let target = target_node.id();
    nodes.create(&source_node).await.expect("stored");
    nodes.create(&target_node).await.expect("stored");
    let servers = Arc::new(InMemoryServerRepository::default());
    for port in [25565_u16, 25566] {
        let allocation = Allocation::new(
            AllocationId::new(),
            target,
            "10.0.0.6".parse().expect("a valid address"),
            port,
        );
        servers
            .create_allocation(&allocation)
            .await
            .expect("stored");
    }
    let gateway = Arc::new(FakeNodeGateway::answering_for(source));
    gateway.also_answering_for(target);
    let backups = Arc::new(domain_backups::fakes::InMemoryBackupRepository::default());
    let transfers = Arc::new(InMemoryTransferRepository::default());
    let batches = Arc::new(InMemoryTransferBatchRepository::default());
    let jobs = Arc::new(FakeJobQueue::default());
    let clock = Arc::new(FixedClock::new(
        "2026-12-17T12:00:00Z".parse().expect("a valid instant"),
    ));
    let clock_dyn: Arc<dyn leaf_kernel::clock::Clock> = clock.clone();
    let activity = domain_audit::fakes::in_memory_contract().sink;
    let relay = Arc::new(RecordingRelay::default());
    let service = TransferService::new(
        servers.clone(),
        nodes.clone(),
        transfers.clone(),
        batches.clone(),
        gateway.clone(),
        activity,
        backups.clone(),
        Arc::clone(&clock_dyn),
        jobs.clone(),
        relay.clone(),
    );
    Fixture {
        nodes,
        servers,
        gateway,
        backups,
        transfers,
        batches,
        jobs,
        clock,
        relay,
        source,
        target,
        service,
    }
}

fn service_over(fixture: &Fixture) -> TransferService {
    let clock: Arc<dyn leaf_kernel::clock::Clock> = fixture.clock.clone();
    TransferService::new(
        fixture.servers.clone(),
        fixture.nodes.clone(),
        fixture.transfers.clone(),
        fixture.batches.clone(),
        fixture.gateway.clone(),
        domain_audit::fakes::in_memory_contract().sink,
        fixture.backups.clone(),
        Arc::clone(&clock),
        Arc::new(domain_servers::fakes::FakeJobQueue::default()),
        fixture.relay.clone(),
    )
}

fn instance_of(server: &Server) -> InstanceRef {
    InstanceRef::parse(
        server.kind().as_str(),
        server.provider_id().expect("the server has an instance"),
    )
    .expect("a valid instance reference")
}

async fn active_transfer(fixture: &Fixture, server_id: ServerId) -> domain_servers::Transfer {
    fixture
        .transfers
        .active_for_server(server_id)
        .await
        .expect("found")
        .expect("an active transfer")
}

async fn completed_callback(
    fixture: &Fixture,
    server_id: ServerId,
    event_id: &str,
    from_node: NodeId,
) -> TransferCallback {
    let transfer = active_transfer(fixture, server_id).await;
    let server = stored_server(fixture, server_id).await;
    TransferCallback::completed(
        TransferEventId::new(event_id).expect("a valid event id"),
        from_node,
        transfer.id(),
        instance_of(&server),
    )
    .expect("a valid completion callback")
}

async fn failed_callback(
    fixture: &Fixture,
    server_id: ServerId,
    event_id: &str,
    from_node: NodeId,
    reason: &str,
) -> TransferCallback {
    let transfer = active_transfer(fixture, server_id).await;
    let server = stored_server(fixture, server_id).await;
    TransferCallback::failed(
        TransferEventId::new(event_id).expect("a valid event id"),
        from_node,
        transfer.id(),
        instance_of(&server),
        reason,
    )
    .expect("a valid failure callback")
}

/// Run the queued transfer jobs the way the worker does.
async fn drain_jobs(fixture: &Fixture) {
    for job in fixture.jobs.take() {
        if let domain_servers::job::Job::Transfer { transfer_id } = job {
            fixture
                .service
                .run_transfer(transfer_id)
                .await
                .expect("runs the queued transfer");
        }
    }
}

async fn stored_batch(fixture: &Fixture, id: TransferBatchId) -> TransferBatch {
    fixture
        .batches
        .find_by_id(id)
        .await
        .expect("found")
        .expect("present")
}

async fn stored_server(fixture: &Fixture, id: ServerId) -> Server {
    fixture
        .servers
        .find_by_id(id)
        .await
        .expect("found")
        .expect("present")
}

fn called(fixture: &Fixture, expected: &str) -> bool {
    fixture.gateway.calls().iter().any(|call| call == expected)
}

fn batch_request(target: NodeId, servers: Vec<ServerId>) -> BatchRequest {
    BatchRequest {
        target_node: target,
        servers,
        backups: BTreeMap::new(),
    }
}

#[tokio::test]
async fn batches_survive_a_service_rebuild() {
    let fixture = fixture().await;
    let server = server_on(fixture.source, "instance-a", true);
    fixture.servers.create(&server).await.expect("stored");

    let batch = fixture
        .service
        .start_batch(
            &admin(),
            fixture.source,
            batch_request(fixture.target, vec![server.id()]),
        )
        .await
        .expect("started");

    let rebuilt = service_over(&fixture);
    let listed = rebuilt
        .list_batches(Some(fixture.source))
        .await
        .expect("listed");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id(), batch.id());
    assert_eq!(listed[0].items()[0].server_id, server.id());
    assert!(listed[0].items()[0].was_running);
}

#[tokio::test]
async fn worker_drives_a_batch_stops_transfers_and_restarts_running_servers() {
    let fixture = fixture().await;
    let running = server_on(fixture.source, "instance-running", true);
    let stopped = server_on(fixture.source, "instance-stopped", false);
    fixture.servers.create(&running).await.expect("stored");
    fixture.servers.create(&stopped).await.expect("stored");

    let batch = fixture
        .service
        .start_batch(
            &admin(),
            fixture.source,
            batch_request(fixture.target, vec![running.id(), stopped.id()]),
        )
        .await
        .expect("started");

    fixture.service.drive_batches(0).await.expect("first tick");
    let stored = stored_batch(&fixture, batch.id()).await;
    assert_eq!(stored.items()[0].status, BatchItemStatus::Stopping);
    assert_eq!(stored.items()[1].status, BatchItemStatus::Queued);
    assert!(called(&fixture, "power:instance-running:Stop"));
    assert_eq!(
        stored_server(&fixture, running.id()).await.status(),
        ServerStatus::Stopped
    );

    fixture.service.drive_batches(0).await.expect("second tick");
    drain_jobs(&fixture).await;
    let stored = stored_batch(&fixture, batch.id()).await;
    assert_eq!(stored.items()[0].status, BatchItemStatus::Transferring);
    assert!(
        fixture.relay.requests().iter().any(|request| {
            request.instance().id() == "instance-running"
                && request.source_node() == fixture.source
                && request.target_node() == fixture.target
        }),
        "{:?}",
        fixture.relay.requests()
    );

    fixture
        .service
        .apply_callback(
            completed_callback(&fixture, running.id(), "event-running-done", fixture.target).await,
        )
        .await
        .expect("reported");
    let stored = stored_batch(&fixture, batch.id()).await;
    assert_eq!(stored.items()[0].status, BatchItemStatus::Successful);
    assert_eq!(stored.status(), BatchStatus::InProgress);

    fixture.service.drive_batches(0).await.expect("third tick");
    drain_jobs(&fixture).await;
    let stored = stored_batch(&fixture, batch.id()).await;
    assert_eq!(stored.items()[1].status, BatchItemStatus::Transferring);
    assert!(
        !called(&fixture, "power:instance-stopped:Stop"),
        "a stopped server is not stopped again: {:?}",
        fixture.gateway.calls()
    );

    fixture
        .service
        .apply_callback(
            completed_callback(&fixture, stopped.id(), "event-stopped-done", fixture.target).await,
        )
        .await
        .expect("reported");
    let finished = stored_batch(&fixture, batch.id()).await;
    assert_eq!(finished.status(), BatchStatus::Completed);
    assert!(
        finished
            .items()
            .iter()
            .all(|item| item.status == BatchItemStatus::Successful)
    );
    let restarted = stored_server(&fixture, running.id()).await;
    assert_eq!(restarted.node_id(), fixture.target);
    assert_eq!(restarted.status(), ServerStatus::Running);
    let still_stopped = stored_server(&fixture, stopped.id()).await;
    assert_eq!(still_stopped.node_id(), fixture.target);
    assert_eq!(still_stopped.status(), ServerStatus::Stopped);
    assert!(called(&fixture, "power:instance-running:Start"));
}

#[tokio::test]
async fn cancelling_a_batch_aborts_the_active_item_on_the_node() {
    let fixture = fixture().await;
    let first = server_on(fixture.source, "instance-first", false);
    let second = server_on(fixture.source, "instance-second", false);
    fixture.servers.create(&first).await.expect("stored");
    fixture.servers.create(&second).await.expect("stored");

    let batch = fixture
        .service
        .start_batch(
            &admin(),
            fixture.source,
            batch_request(fixture.target, vec![first.id(), second.id()]),
        )
        .await
        .expect("started");
    fixture
        .service
        .drive_batches(0)
        .await
        .expect("drives to transfer");
    let active = fixture
        .transfers
        .active_for_server(first.id())
        .await
        .expect("found")
        .expect("active transfer");
    assert_eq!(active.status(), TransferStatus::InProgress);

    let cancelled = fixture
        .service
        .cancel_batch(&admin(), batch.id())
        .await
        .expect("cancelled");
    assert_eq!(cancelled.status(), BatchStatus::Cancelled);
    assert!(
        cancelled
            .items()
            .iter()
            .all(|item| item.status == BatchItemStatus::Cancelled),
        "{:?}",
        cancelled.items()
    );
    assert!(
        fixture
            .gateway
            .calls()
            .iter()
            .any(|call| call == "cancel_transfer instance-first"),
        "{:?}",
        fixture.gateway.calls()
    );
    assert!(
        fixture
            .transfers
            .active_for_server(first.id())
            .await
            .expect("found")
            .is_none()
    );
    let latest = fixture
        .transfers
        .list()
        .await
        .expect("listed")
        .into_iter()
        .filter(|transfer| transfer.server_id() == first.id())
        .max_by_key(domain_servers::Transfer::created_at)
        .expect("a transfer");
    assert_eq!(latest.status(), TransferStatus::Cancelled);
}

#[tokio::test]
async fn a_timed_out_item_fails_and_the_batch_continues_with_the_rest() {
    let fixture = fixture().await;
    let first = server_on(fixture.source, "instance-first", false);
    let second = server_on(fixture.source, "instance-second", false);
    fixture.servers.create(&first).await.expect("stored");
    fixture.servers.create(&second).await.expect("stored");

    let batch = fixture
        .service
        .start_batch(
            &admin(),
            fixture.source,
            batch_request(fixture.target, vec![first.id(), second.id()]),
        )
        .await
        .expect("started");
    fixture
        .service
        .drive_batches(60)
        .await
        .expect("starts the first item");
    fixture.clock.advance(61 * 60);

    fixture
        .service
        .drive_batches(60)
        .await
        .expect("expires the first item");
    let stored = fixture
        .batches
        .find_by_id(batch.id())
        .await
        .expect("found")
        .expect("present");
    assert_eq!(stored.items()[0].status, BatchItemStatus::Failed);
    assert!(
        stored.items()[0]
            .error
            .as_deref()
            .is_some_and(|error| error.contains("timed out")),
        "{:?}",
        stored.items()[0].error
    );
    assert_eq!(stored.status(), BatchStatus::InProgress);
    assert_eq!(stored.items()[1].status, BatchItemStatus::Transferring);
    assert!(
        fixture
            .gateway
            .calls()
            .iter()
            .any(|call| call == "cancel_transfer instance-first"),
        "{:?}",
        fixture.gateway.calls()
    );

    fixture
        .service
        .apply_callback(
            completed_callback(&fixture, second.id(), "event-second-done", fixture.target).await,
        )
        .await
        .expect("reported");
    let finished = fixture
        .batches
        .find_by_id(batch.id())
        .await
        .expect("found")
        .expect("present");
    assert_eq!(finished.status(), BatchStatus::Completed);
    assert_eq!(finished.items()[1].status, BatchItemStatus::Successful);
}

#[tokio::test]
async fn a_batch_timeout_of_zero_waits_without_limit() {
    let fixture = fixture().await;
    let server = server_on(fixture.source, "instance-a", false);
    fixture.servers.create(&server).await.expect("stored");

    let batch = fixture
        .service
        .start_batch(
            &admin(),
            fixture.source,
            batch_request(fixture.target, vec![server.id()]),
        )
        .await
        .expect("started");
    fixture
        .service
        .drive_batches(0)
        .await
        .expect("starts transfer");
    fixture.clock.advance(365 * 24 * 60 * 60);

    fixture.service.drive_batches(0).await.expect("no timeout");
    let stored = fixture
        .batches
        .find_by_id(batch.id())
        .await
        .expect("found")
        .expect("present");
    assert_eq!(stored.items()[0].status, BatchItemStatus::Transferring);
    assert!(stored.is_active());
}

#[tokio::test]
async fn transfer_success_moves_listed_backups_and_deletes_unlisted_local_ones() {
    let fixture = fixture().await;
    let server = server_on(fixture.source, "instance-a", true);
    fixture.servers.create(&server).await.expect("stored");
    let now = fixture.clock.now();
    let backup = |node: NodeId, name: &str| {
        let mut backup = Backup::new(
            BackupId::new(),
            server.id(),
            None,
            BackupServerId::new(),
            BackupType::Full,
            None,
            now,
        );
        backup.set_node_id(Some(node));
        backup.rename(name.to_owned()).expect("a valid name");
        backup
    };
    let listed_a = backup(fixture.source, "listed-a");
    let listed_b = backup(fixture.source, "listed-b");
    let unlisted_local = backup(fixture.source, "unlisted-local");
    let other_node_id = NodeId::new();
    let on_other_node = backup(other_node_id, "other-node");
    for stored in [&listed_a, &listed_b, &unlisted_local, &on_other_node] {
        fixture.backups.create(stored).await.expect("stored");
    }

    fixture
        .service
        .start(
            &admin(),
            server.id(),
            TransferRequest {
                target_node: fixture.target,
                allocations: Vec::new(),
                backups: vec![listed_a.id().to_string(), listed_b.id().to_string()],
            },
        )
        .await
        .expect("started");
    fixture
        .service
        .apply_callback(
            completed_callback(&fixture, server.id(), "event-transfer-done", fixture.target).await,
        )
        .await
        .expect("reported");

    let moved_a = fixture
        .backups
        .find_by_id(listed_a.id())
        .await
        .expect("found")
        .expect("present");
    assert_eq!(moved_a.node_id(), Some(fixture.target));
    let moved_b = fixture
        .backups
        .find_by_id(listed_b.id())
        .await
        .expect("found")
        .expect("present");
    assert_eq!(moved_b.node_id(), Some(fixture.target));
    assert!(
        fixture
            .backups
            .find_by_id(unlisted_local.id())
            .await
            .expect("found")
            .is_none(),
        "the unlisted backup on the old node is removed"
    );
    let untouched = fixture
        .backups
        .find_by_id(on_other_node.id())
        .await
        .expect("found")
        .expect("present");
    assert_eq!(untouched.node_id(), Some(other_node_id));
    assert!(
        fixture
            .gateway
            .calls()
            .iter()
            .any(|call| call == "delete:instance-a"),
        "the old node is asked to delete its copy: {:?}",
        fixture.gateway.calls()
    );
}

#[tokio::test]
async fn transfer_failure_marks_the_batch_item_failed_and_settles() {
    let fixture = fixture().await;
    let server = server_on(fixture.source, "instance-a", false);
    fixture.servers.create(&server).await.expect("stored");
    let batch = fixture
        .service
        .start_batch(
            &admin(),
            fixture.source,
            batch_request(fixture.target, vec![server.id()]),
        )
        .await
        .expect("started");
    fixture
        .service
        .drive_batches(0)
        .await
        .expect("starts transfer");

    fixture
        .service
        .apply_callback(
            failed_callback(
                &fixture,
                server.id(),
                "event-exploded",
                fixture.source,
                "node exploded",
            )
            .await,
        )
        .await
        .expect("reported");
    let stored = fixture
        .batches
        .find_by_id(batch.id())
        .await
        .expect("found")
        .expect("present");
    assert_eq!(stored.items()[0].status, BatchItemStatus::Failed);
    assert_eq!(stored.items()[0].error.as_deref(), Some("node exploded"));
    assert_eq!(stored.status(), BatchStatus::Completed);
}

#[tokio::test]
async fn a_second_batch_on_the_same_node_is_refused() {
    let fixture = fixture().await;
    let server = server_on(fixture.source, "instance-a", false);
    fixture.servers.create(&server).await.expect("stored");
    fixture
        .service
        .start_batch(
            &admin(),
            fixture.source,
            batch_request(fixture.target, vec![server.id()]),
        )
        .await
        .expect("started");
    let refused = fixture
        .service
        .start_batch(
            &admin(),
            fixture.source,
            batch_request(fixture.target, vec![server.id()]),
        )
        .await
        .expect_err("conflict");
    assert!(matches!(refused, DomainError::Conflict(_)), "{refused}");
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one end-to-end test asserts reservation, dispatch, primary allocation, old allocation release, and backup selection"
)]
async fn batch_reserves_target_allocations_and_moves_selected_backups() {
    let fixture = fixture().await;
    let server = server_on(fixture.source, "instance-a", false);
    fixture.servers.create(&server).await.expect("stored");
    let mut old_allocation = Allocation::new(
        AllocationId::new(),
        fixture.source,
        "10.0.0.5".parse().expect("a valid address"),
        25565,
    );
    old_allocation.bind(server.id()).expect("bound");
    fixture
        .servers
        .create_allocation(&old_allocation)
        .await
        .expect("stored");
    let now = fixture.clock.now();
    let make_backup = |name: &str| {
        let mut backup = Backup::new(
            BackupId::new(),
            server.id(),
            None,
            BackupServerId::new(),
            BackupType::Full,
            None,
            now,
        );
        backup.set_node_id(Some(fixture.source));
        backup.rename(name.to_owned()).expect("a valid name");
        backup
    };
    let listed = make_backup("listed");
    let unlisted = make_backup("unlisted");
    fixture.backups.create(&listed).await.expect("stored");
    fixture.backups.create(&unlisted).await.expect("stored");
    let expected = fixture
        .servers
        .list_allocations(fixture.target)
        .await
        .expect("listed")
        .into_iter()
        .filter(Allocation::is_free)
        .min_by_key(Allocation::port)
        .expect("a free target allocation")
        .id();
    let batch = fixture
        .service
        .start_batch(
            &admin(),
            fixture.source,
            BatchRequest {
                target_node: fixture.target,
                servers: vec![server.id()],
                backups: BTreeMap::from([(server.id(), vec![listed.id().to_string()])]),
            },
        )
        .await
        .expect("started");
    assert_eq!(batch.items()[0].allocations, vec![expected]);
    assert_eq!(batch.items()[0].backups, vec![listed.id().to_string()]);
    let reserved = fixture
        .servers
        .find_allocation(expected)
        .await
        .expect("found")
        .expect("present");
    assert_eq!(reserved.server_id(), Some(server.id()));

    fixture.service.drive_batches(0).await.expect("starts");
    drain_jobs(&fixture).await;
    assert!(
        fixture.relay.requests().iter().any(|request| {
            request.instance().id() == "instance-a"
                && request
                    .allocations()
                    .iter()
                    .any(|allocation| allocation == &expected.to_string())
        }),
        "{:?}",
        fixture.relay.requests()
    );
    fixture
        .service
        .apply_callback(
            completed_callback(&fixture, server.id(), "event-batch-done", fixture.target).await,
        )
        .await
        .expect("reported");
    let moved = stored_server(&fixture, server.id()).await;
    assert_eq!(moved.node_id(), fixture.target);
    let primary = fixture
        .servers
        .find_allocation(expected)
        .await
        .expect("found")
        .expect("present");
    assert_eq!(primary.server_id(), Some(server.id()));
    assert!(
        primary.is_primary(),
        "the reserved allocation becomes primary"
    );
    let old = fixture
        .servers
        .find_allocation(old_allocation.id())
        .await
        .expect("found")
        .expect("present");
    assert!(old.is_free(), "the old allocation is released");
    let moved_backup = fixture
        .backups
        .find_by_id(listed.id())
        .await
        .expect("found")
        .expect("present");
    assert_eq!(moved_backup.node_id(), Some(fixture.target));
    assert!(
        fixture
            .backups
            .find_by_id(unlisted.id())
            .await
            .expect("found")
            .is_none(),
        "an unselected backup on the old node is removed"
    );
}

#[tokio::test]
async fn batch_rolls_back_target_allocations_when_one_cannot_be_reserved() {
    let fixture = fixture().await;
    let first = server_on(fixture.source, "instance-first", false);
    let second = server_on(fixture.source, "instance-second", false);
    fixture.servers.create(&first).await.expect("stored");
    fixture.servers.create(&second).await.expect("stored");
    let target_allocations = fixture
        .servers
        .list_allocations(fixture.target)
        .await
        .expect("listed");
    assert_eq!(target_allocations.len(), 2);
    fixture
        .servers
        .delete_allocation(target_allocations[1].id())
        .await
        .expect("deleted");

    let error = fixture
        .service
        .start_batch(
            &admin(),
            fixture.source,
            batch_request(fixture.target, vec![first.id(), second.id()]),
        )
        .await
        .expect_err("the target lacks free allocations");
    assert!(matches!(error, DomainError::NotAcceptable(_)), "{error}");
    let remaining = fixture
        .servers
        .find_allocation(target_allocations[0].id())
        .await
        .expect("found")
        .expect("present");
    assert!(
        remaining.is_free(),
        "the partial reservation is rolled back"
    );
    assert_eq!(fixture.batches.list().await.expect("listed"), Vec::new());
}

#[tokio::test]
async fn a_queued_batch_item_is_not_expired_before_it_starts() {
    let fixture = fixture().await;
    let server = server_on(fixture.source, "instance-a", false);
    fixture.servers.create(&server).await.expect("stored");
    let batch = fixture
        .service
        .start_batch(
            &admin(),
            fixture.source,
            batch_request(fixture.target, vec![server.id()]),
        )
        .await
        .expect("started");
    let allocation = batch.items()[0].allocations[0];
    fixture.clock.advance(61 * 60);
    let expired = fixture.service.expire_batches(60).await.expect("expired");
    assert!(expired.is_empty(), "a queued item has not started");
    let stored = stored_batch(&fixture, batch.id()).await;
    assert_eq!(stored.items()[0].status, BatchItemStatus::Queued);
    assert!(stored.is_active());

    fixture.service.drive_batches(0).await.expect("starts");
    fixture.clock.advance(61 * 60);
    let expired = fixture.service.expire_batches(60).await.expect("expired");
    assert_eq!(expired.len(), 1);
    let stored = stored_batch(&fixture, batch.id()).await;
    assert_eq!(stored.items()[0].status, BatchItemStatus::Failed);
    let released = fixture
        .servers
        .find_allocation(allocation)
        .await
        .expect("found")
        .expect("present");
    assert!(released.is_free(), "the reservation is released on timeout");
}

#[tokio::test]
async fn a_retried_transfer_job_does_not_duplicate_the_node_request() {
    let fixture = fixture().await;
    let server = server_on(fixture.source, "instance-a", false);
    fixture.servers.create(&server).await.expect("stored");
    let transfer = fixture
        .service
        .start(
            &admin(),
            server.id(),
            TransferRequest {
                target_node: fixture.target,
                allocations: Vec::new(),
                backups: Vec::new(),
            },
        )
        .await
        .expect("started");

    fixture
        .service
        .run_transfer(transfer.id())
        .await
        .expect("runs");
    fixture
        .service
        .run_transfer(transfer.id())
        .await
        .expect("the retry is a no-op");

    let calls = fixture
        .relay
        .requests()
        .iter()
        .filter(|request| request.instance().id() == "instance-a")
        .count();
    assert_eq!(calls, 1, "{:?}", fixture.relay.requests());
    let stored = fixture
        .transfers
        .find_by_id(transfer.id())
        .await
        .expect("found")
        .expect("present");
    assert!(stored.is_dispatched());
}

#[tokio::test]
async fn success_from_the_old_node_is_refused_and_keeps_the_transfer_in_progress() {
    let fixture = fixture().await;
    let server = server_on(fixture.source, "instance-a", false);
    fixture.servers.create(&server).await.expect("stored");
    let transfer = fixture
        .service
        .start(
            &admin(),
            server.id(),
            TransferRequest {
                target_node: fixture.target,
                allocations: Vec::new(),
                backups: Vec::new(),
            },
        )
        .await
        .expect("started");
    fixture
        .service
        .run_transfer(transfer.id())
        .await
        .expect("runs");

    let callback =
        completed_callback(&fixture, server.id(), "event-old-success", fixture.source).await;
    let refused = fixture
        .service
        .apply_callback(callback)
        .await
        .expect_err("a success report from the old node is refused");
    assert!(matches!(refused, DomainError::Conflict(_)), "{refused}");
    let stored = fixture
        .transfers
        .find_by_id(transfer.id())
        .await
        .expect("found")
        .expect("present");
    assert_eq!(stored.status(), TransferStatus::InProgress);
    let moved = stored_server(&fixture, server.id()).await;
    assert_eq!(moved.node_id(), fixture.source);
}

#[tokio::test]
async fn a_late_failure_after_success_does_not_modify_the_completed_transfer() {
    let fixture = fixture().await;
    let server = server_on(fixture.source, "instance-a", false);
    fixture.servers.create(&server).await.expect("stored");
    let transfer = fixture
        .service
        .start(
            &admin(),
            server.id(),
            TransferRequest {
                target_node: fixture.target,
                allocations: Vec::new(),
                backups: Vec::new(),
            },
        )
        .await
        .expect("started");
    fixture
        .service
        .run_transfer(transfer.id())
        .await
        .expect("runs");
    fixture
        .service
        .apply_callback(
            completed_callback(&fixture, server.id(), "event-new-success", fixture.target).await,
        )
        .await
        .expect("completed");

    let server = stored_server(&fixture, server.id()).await;
    let late = TransferCallback::failed(
        TransferEventId::new("event-late-failure").expect("valid event id"),
        fixture.target,
        transfer.id(),
        instance_of(&server),
        "the node failed after completion",
    )
    .expect("valid callback");
    fixture
        .service
        .apply_callback(late)
        .await
        .expect("late failure is ignored");

    let stored = fixture
        .transfers
        .find_by_id(transfer.id())
        .await
        .expect("found")
        .expect("present");
    assert_eq!(stored.status(), TransferStatus::Successful);
    assert_eq!(
        stored_server(&fixture, server.id()).await.node_id(),
        fixture.target
    );
}

#[tokio::test]
async fn a_duplicate_callback_event_id_is_applied_once() {
    let fixture = fixture().await;
    let server = server_on(fixture.source, "instance-a", false);
    fixture.servers.create(&server).await.expect("stored");
    let transfer = fixture
        .service
        .start(
            &admin(),
            server.id(),
            TransferRequest {
                target_node: fixture.target,
                allocations: Vec::new(),
                backups: Vec::new(),
            },
        )
        .await
        .expect("started");
    fixture
        .service
        .run_transfer(transfer.id())
        .await
        .expect("runs");
    let callback = completed_callback(&fixture, server.id(), "event-once", fixture.target).await;
    fixture
        .service
        .apply_callback(callback.clone())
        .await
        .expect("first application");
    fixture
        .service
        .apply_callback(callback)
        .await
        .expect("the duplicate is acknowledged");

    let deletes = fixture
        .gateway
        .calls()
        .iter()
        .filter(|call| call.as_str() == "delete:instance-a")
        .count();
    assert_eq!(deletes, 1, "the completion is applied only once");
}

#[tokio::test]
async fn failure_releases_reserved_target_allocations() {
    let fixture = fixture().await;
    let server = server_on(fixture.source, "instance-a", false);
    fixture.servers.create(&server).await.expect("stored");
    let allocation = fixture
        .servers
        .list_allocations(fixture.target)
        .await
        .expect("listed")
        .into_iter()
        .find(Allocation::is_free)
        .expect("a free target allocation");
    let transfer = fixture
        .service
        .start(
            &admin(),
            server.id(),
            TransferRequest {
                target_node: fixture.target,
                allocations: vec![allocation.id()],
                backups: Vec::new(),
            },
        )
        .await
        .expect("started");
    fixture
        .service
        .run_transfer(transfer.id())
        .await
        .expect("runs");
    fixture
        .service
        .apply_callback(
            failed_callback(
                &fixture,
                server.id(),
                "event-failure",
                fixture.target,
                "the import failed",
            )
            .await,
        )
        .await
        .expect("failed");

    let stored = fixture
        .transfers
        .find_by_id(transfer.id())
        .await
        .expect("found")
        .expect("present");
    assert_eq!(stored.status(), TransferStatus::Failed);
    let released = fixture
        .servers
        .find_allocation(allocation.id())
        .await
        .expect("found")
        .expect("present");
    assert!(released.is_free(), "the reservation is freed on failure");
}

#[tokio::test]
async fn a_shim_transfer_report_succeeds_only_from_the_target_node() {
    let fixture = fixture().await;
    let server = server_on(fixture.source, "instance-a", false);
    fixture.servers.create(&server).await.expect("stored");
    let transfer = fixture
        .service
        .start(
            &admin(),
            server.id(),
            TransferRequest {
                target_node: fixture.target,
                allocations: Vec::new(),
                backups: Vec::new(),
            },
        )
        .await
        .expect("started");
    fixture
        .service
        .run_transfer(transfer.id())
        .await
        .expect("runs");

    let refused = fixture
        .service
        .apply_shim_transfer_report(fixture.source, server.id(), true, "shim-event-old")
        .await
        .expect_err("a success report from the old node is refused");
    assert!(matches!(refused, DomainError::Conflict(_)), "{refused}");
    let stored = fixture
        .transfers
        .find_by_id(transfer.id())
        .await
        .expect("found")
        .expect("present");
    assert_eq!(stored.status(), TransferStatus::InProgress);

    fixture
        .service
        .apply_shim_transfer_report(fixture.target, server.id(), true, "shim-event-new")
        .await
        .expect("completed");
    fixture
        .service
        .apply_shim_transfer_report(fixture.target, server.id(), true, "shim-event-new")
        .await
        .expect("the duplicate is acknowledged");
    let deletes = fixture
        .gateway
        .calls()
        .iter()
        .filter(|call| call.as_str() == "delete:instance-a")
        .count();
    assert_eq!(deletes, 1, "the completion is applied only once");

    fixture
        .service
        .apply_shim_transfer_report(fixture.target, server.id(), false, "shim-event-late")
        .await
        .expect("a late failure is ignored");
    let stored = fixture
        .transfers
        .find_by_id(transfer.id())
        .await
        .expect("found")
        .expect("present");
    assert_eq!(stored.status(), TransferStatus::Successful);
    assert_eq!(
        stored_server(&fixture, server.id()).await.node_id(),
        fixture.target
    );
}
