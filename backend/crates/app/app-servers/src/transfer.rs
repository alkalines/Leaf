//! Single-server transfers between nodes.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use domain_audit::{AuditContext, AuditEvent, AuditSink, AuditSubject};
use domain_backups::BackupRepository;
use domain_nodes::NodeGateway;
use domain_nodes::NodeRepository;
use domain_nodes::gateway::InstanceRef;
use domain_servers::job::{Job, JobQueue};
use domain_servers::{
    Allocation, BatchItem, BatchItemStatus, ServerRepository, ServerStatus, Transfer,
    TransferBatch, TransferBatchRepository, TransferRepository, TransferStatus,
};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{
    AllocationId, ApiKeyId, NodeId, ServerId, TransferBatchId, TransferId, UserId,
};

use crate::service::Actor;
use crate::transfer_relay::{
    NoopTransferProgress, TransferBytePath, TransferCancel, TransferRelay, TransferRelayRequest,
};

/// What a caller supplies to transfer a server to another node.
#[derive(Debug, Clone, Default)]
pub struct TransferRequest {
    /// Target node.
    pub target_node: NodeId,
    /// Target allocations to reserve.
    pub allocations: Vec<AllocationId>,
    /// Backup identifiers to move.
    pub backups: Vec<String>,
}

/// What a caller supplies to start a batch transfer.
#[derive(Debug, Clone, Default)]
pub struct BatchRequest {
    /// Target node.
    pub target_node: NodeId,
    /// Servers to move.
    pub servers: Vec<ServerId>,
    /// Backups chosen to move for each server.
    pub backups: BTreeMap<ServerId, Vec<String>>,
}

/// A unique callback event id a node reports over its authenticated channel.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TransferEventId(String);

impl TransferEventId {
    /// Validate an event id from the node channel.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the id is blank, longer than
    /// 128 bytes, or contains whitespace or control characters.
    pub fn new(value: impl Into<String>) -> Result<Self, DomainError> {
        let value = value.into();
        if value.trim().is_empty() {
            return Err(DomainError::validation("event_id", "blank"));
        }
        if value.len() > 128 {
            return Err(DomainError::validation("event_id", "too long"));
        }
        if value
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
        {
            return Err(DomainError::validation(
                "event_id",
                "contains whitespace or control characters",
            ));
        }
        Ok(Self(value))
    }

    /// The id as it travels on the node channel.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for TransferEventId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// The phase of one transfer callback a node reported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferCallbackPhase {
    /// The node made progress on its part of the transfer.
    Progress {
        /// The reported percentage, when known.
        percent: Option<u32>,
        /// The progress message, when reported.
        message: Option<String>,
    },
    /// The destination node finished importing the instance.
    Completed,
    /// The node's part of the transfer failed.
    Failed {
        /// The failure reason.
        reason: String,
    },
}

/// One transfer callback a node delivered over the authenticated node channel.
///
/// `from_node` is the identity the channel authenticated, never a payload
/// field, so a node cannot claim to be the other node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferCallback {
    event_id: TransferEventId,
    from_node: NodeId,
    transfer_id: TransferId,
    instance: InstanceRef,
    phase: TransferCallbackPhase,
}

impl TransferCallback {
    /// Build a callback bound to one transfer, instance, node, and event id.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a failure reason is blank.
    pub fn new(
        event_id: TransferEventId,
        from_node: NodeId,
        transfer_id: TransferId,
        instance: InstanceRef,
        phase: TransferCallbackPhase,
    ) -> Result<Self, DomainError> {
        if let TransferCallbackPhase::Failed { reason } = &phase
            && reason.trim().is_empty()
        {
            return Err(DomainError::validation("reason", "blank"));
        }
        Ok(Self {
            event_id,
            from_node,
            transfer_id,
            instance,
            phase,
        })
    }

    /// Build a progress callback.
    ///
    /// # Errors
    ///
    /// Propagates the callback validation failure.
    pub fn progress(
        event_id: TransferEventId,
        from_node: NodeId,
        transfer_id: TransferId,
        instance: InstanceRef,
        percent: Option<u32>,
        message: Option<String>,
    ) -> Result<Self, DomainError> {
        Self::new(
            event_id,
            from_node,
            transfer_id,
            instance,
            TransferCallbackPhase::Progress { percent, message },
        )
    }

    /// Build the destination node's completion callback.
    ///
    /// # Errors
    ///
    /// Propagates the callback validation failure.
    pub fn completed(
        event_id: TransferEventId,
        from_node: NodeId,
        transfer_id: TransferId,
        instance: InstanceRef,
    ) -> Result<Self, DomainError> {
        Self::new(
            event_id,
            from_node,
            transfer_id,
            instance,
            TransferCallbackPhase::Completed,
        )
    }

    /// Build a failure callback.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the reason is blank.
    pub fn failed(
        event_id: TransferEventId,
        from_node: NodeId,
        transfer_id: TransferId,
        instance: InstanceRef,
        reason: impl Into<String>,
    ) -> Result<Self, DomainError> {
        Self::new(
            event_id,
            from_node,
            transfer_id,
            instance,
            TransferCallbackPhase::Failed {
                reason: reason.into(),
            },
        )
    }

    /// The unique event id used for acknowledgement and deduplication.
    #[must_use]
    pub fn event_id(&self) -> &TransferEventId {
        &self.event_id
    }

    /// The authenticated node the callback came from.
    #[must_use]
    pub fn from_node(&self) -> NodeId {
        self.from_node
    }

    /// The transfer the callback concerns.
    #[must_use]
    pub fn transfer_id(&self) -> TransferId {
        self.transfer_id
    }

    /// The instance the callback concerns.
    #[must_use]
    pub fn instance(&self) -> &InstanceRef {
        &self.instance
    }

    /// The callback phase.
    #[must_use]
    pub fn phase(&self) -> &TransferCallbackPhase {
        &self.phase
    }
}

/// Transfers servers between nodes and handles node callbacks.
pub struct TransferService {
    servers: Arc<dyn ServerRepository>,
    nodes: Arc<dyn NodeRepository>,
    transfers: Arc<dyn TransferRepository>,
    batches: Arc<dyn TransferBatchRepository>,
    gateway: Arc<dyn NodeGateway>,
    audit: Arc<dyn AuditSink>,
    backups: Arc<dyn BackupRepository>,
    clock: Arc<dyn Clock>,
    jobs: Arc<dyn JobQueue>,
    relay: Arc<dyn TransferRelay>,
    seen_events: Mutex<BTreeSet<TransferEventId>>,
    cancels: Mutex<BTreeMap<TransferId, TransferCancel>>,
}

impl TransferService {
    /// Build the service over its ports.
    #[expect(
        clippy::too_many_arguments,
        reason = "the transfer service composes its repositories, gateway, audit sink, and clock in one place"
    )]
    #[must_use]
    pub fn new(
        servers: Arc<dyn ServerRepository>,
        nodes: Arc<dyn NodeRepository>,
        transfers: Arc<dyn TransferRepository>,
        batches: Arc<dyn TransferBatchRepository>,
        gateway: Arc<dyn NodeGateway>,
        audit: Arc<dyn AuditSink>,
        backups: Arc<dyn BackupRepository>,
        clock: Arc<dyn Clock>,
        jobs: Arc<dyn JobQueue>,
        relay: Arc<dyn TransferRelay>,
    ) -> Self {
        Self {
            servers,
            nodes,
            transfers,
            batches,
            gateway,
            audit,
            backups,
            clock,
            jobs,
            relay,
            seen_events: Mutex::new(BTreeSet::new()),
            cancels: Mutex::new(BTreeMap::new()),
        }
    }

    async fn record_activity(
        &self,
        actor: Option<UserId>,
        access_token: Option<ApiKeyId>,
        event: AuditEvent,
        subjects: Vec<AuditSubject>,
        properties: serde_json::Value,
    ) -> Result<(), DomainError> {
        let context = match (actor, access_token) {
            (Some(user), Some(token)) => AuditContext::from_actor(
                domain_audit::Actor::user_with_token(user, user.to_string(), None, token),
            ),
            (Some(user), None) => AuditContext::user(user),
            (None, _) => AuditContext::system("transfer", None),
        };
        let draft = context
            .activity(event, self.clock.now())
            .with_subjects(subjects)
            .with_properties(properties);
        self.audit.append_activity(&draft).await.map(|_| ())
    }

    /// Start a transfer of one server to another node.
    ///
    /// # Errors
    ///
    /// Returns `403` for a non-administrator, `404` for an invisible server or
    /// node, `406` when the target lacks capacity, `409` when the server is
    /// busy, and `422` for an invalid target allocation.
    pub async fn start(
        &self,
        actor: &Actor,
        id: ServerId,
        request: TransferRequest,
    ) -> Result<Transfer, DomainError> {
        if !actor.is_admin {
            return Err(DomainError::Forbidden);
        }
        self.begin_transfer(Some(actor.user_id), actor.access_token, id, request)
            .await
    }

    #[expect(
        clippy::too_many_lines,
        reason = "the transfer start validates state, capacity, allocations, and node dispatch in one flow"
    )]
    async fn begin_transfer(
        &self,
        actor: Option<UserId>,
        access_token: Option<ApiKeyId>,
        id: ServerId,
        request: TransferRequest,
    ) -> Result<Transfer, DomainError> {
        let mut server = self
            .servers
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        if !server.is_installed()
            || server.is_suspended()
            || server.status() == ServerStatus::RestoringBackup
        {
            return Err(DomainError::conflict(
                "the server cannot be transferred in its current state",
            ));
        }
        if self.transfers.active_for_server(id).await?.is_some() {
            return Err(DomainError::conflict("a transfer is already active"));
        }
        let target = self
            .nodes
            .find_by_id(request.target_node)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;
        let residents = self.servers.list_by_node(target.id()).await?;
        let allocated_cpu: u32 = residents.iter().map(|s| s.spec().cores()).sum();
        let allocated_memory: u64 = residents.iter().map(|s| s.spec().memory_mb()).sum();
        let allocated_disk: u64 = residents.iter().map(|s| s.spec().disk_gb()).sum();
        if !target.viable_for(
            server.spec().cores(),
            server.spec().memory_mb(),
            server.spec().disk_gb(),
            allocated_cpu,
            allocated_memory,
            allocated_disk,
        ) {
            return Err(DomainError::not_acceptable(
                "the target node lacks capacity",
            ));
        }

        let mut reserved = Vec::new();
        for allocation_id in &request.allocations {
            let allocation = self
                .servers
                .find_allocation(*allocation_id)
                .await?
                .ok_or_else(|| DomainError::not_found("allocation"))?;
            let already_bound_to_server = allocation.server_id() == Some(id);
            if allocation.node_id() != target.id()
                || (!allocation.is_free() && !already_bound_to_server)
            {
                self.release_allocations(&reserved).await;
                return Err(DomainError::validation(
                    "allocations",
                    "an allocation is taken or on another node",
                ));
            }
            if let Err(error) = self.servers.bind_allocation(*allocation_id, id).await {
                self.release_allocations(&reserved).await;
                return Err(error);
            }
            reserved.push(*allocation_id);
        }

        if let Err(error) = server.begin_migrate(target.id()) {
            self.release_allocations(&reserved).await;
            return Err(error);
        }
        if let Err(error) = self.servers.update(&server).await {
            self.release_allocations(&reserved).await;
            return Err(error);
        }
        let transfer = Transfer::new(
            TransferId::new(),
            id,
            server.node_id(),
            target.id(),
            request.allocations,
            request.backups,
            self.clock.now(),
        );
        if let Err(error) = self.transfers.create(&transfer).await {
            self.release_allocations(&reserved).await;
            server.fail_migrate("transfer failed");
            let _ = self.servers.update(&server).await;
            return Err(error);
        }

        if let Err(error) = self
            .jobs
            .enqueue(Job::Transfer {
                transfer_id: transfer.id(),
            })
            .await
        {
            let mut failed = transfer.clone();
            failed.fail(error.to_string(), self.clock.now());
            self.transfers.update(&failed).await?;
            for claimed in transfer.allocations() {
                let _ = self.servers.release_allocation(*claimed).await;
            }
            server.fail_migrate("transfer failed");
            self.servers.update(&server).await?;
            return Err(error);
        }
        let context = match (actor, access_token) {
            (Some(user), Some(token)) => AuditContext::from_actor(
                domain_audit::Actor::user_with_token(user, user.to_string(), None, token),
            ),
            (Some(user), None) => AuditContext::user(user),
            (None, _) => AuditContext::system("transfer", None),
        };
        let draft = context
            .activity(AuditEvent::ServerTransferStart, self.clock.now())
            .with_subjects(vec![AuditSubject::server(id, None)])
            .with_properties(serde_json::json!({
                "target_node": target.id().to_string(),
            }));
        self.audit.append_activity(&draft).await?;
        Ok(transfer)
    }

    /// Start a queued transfer through the panel relay.
    ///
    /// Idempotent: a retried job for a transfer that is no longer in progress
    /// does nothing. Completion and failure callbacks arrive over the node
    /// channel and are applied by [`apply_callback`](Self::apply_callback).
    ///
    /// # Errors
    ///
    /// Propagates storage failures; a relay failure is recorded on the
    /// transfer and the server.
    pub async fn run_transfer(&self, id: TransferId) -> Result<(), DomainError> {
        let Some(mut transfer) = self.transfers.find_by_id(id).await? else {
            return Ok(());
        };
        if transfer.status() != TransferStatus::InProgress {
            return Ok(());
        }
        if transfer.is_dispatched() {
            return Ok(());
        }
        let Some(server) = self.servers.find_by_id(transfer.server_id()).await? else {
            return Ok(());
        };
        let provider_id = server.provider_id().unwrap_or_default().to_owned();
        let instance = InstanceRef::parse(server.kind().as_str(), &provider_id)?;
        let allocation_strings: Vec<String> = transfer
            .allocations()
            .iter()
            .map(ToString::to_string)
            .collect();
        let request = TransferRelayRequest::new(
            transfer.id(),
            transfer.server_id(),
            instance,
            transfer.source_node(),
            transfer.target_node(),
            allocation_strings,
            TransferBytePath::PanelRelay,
        )?;
        transfer.mark_dispatched(self.clock.now());
        self.transfers.update(&transfer).await?;
        let cancel = TransferCancel::new();
        self.cancels
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(transfer.id(), cancel.clone());
        let result = self
            .relay
            .relay(request, cancel, Box::new(NoopTransferProgress))
            .await;
        self.cancels
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&transfer.id());
        if let Err(error) = result {
            // A callback or an administrator may already have finished the
            // transfer while the relay unwound; never overwrite that outcome.
            if let Some(current) = self.transfers.find_by_id(id).await?
                && current.is_active()
            {
                self.fail_transfer(current, error.to_string()).await?;
            }
        }
        Ok(())
    }

    /// Apply one transfer callback a node reported over the authenticated node
    /// channel.
    ///
    /// Each event id is applied once: a repeated id is acknowledged without
    /// re-applying it. Only the destination node's completion succeeds the
    /// transfer; a failure from either node fails it and frees its reserved
    /// allocations; a failure after the transfer finished is ignored.
    ///
    /// # Errors
    ///
    /// Returns `404` for an unknown transfer or server, `403` for a callback
    /// from a node that does not own the transfer or an instance that does not
    /// match, and `409` for a success report from the source node.
    pub async fn apply_callback(
        &self,
        callback: TransferCallback,
    ) -> Result<Transfer, DomainError> {
        let first_application = {
            let mut seen = self
                .seen_events
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            seen.insert(callback.event_id().clone())
        };
        if !first_application {
            return self
                .transfers
                .find_by_id(callback.transfer_id())
                .await?
                .ok_or_else(|| DomainError::not_found("transfer"));
        }
        let result = self.apply_callback_once(&callback).await;
        if result.is_err() {
            self.seen_events
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(callback.event_id());
        }
        result
    }

    /// Apply a Wings shim transfer status report for `server_id`.
    ///
    /// The shim names the server, not the transfer, so the active transfer is
    /// looked up by server. A report with no active transfer is a late report
    /// and is ignored; an old-node success is refused by [`Self::apply_callback`].
    ///
    /// # Errors
    ///
    /// Returns the same refusals as [`Self::apply_callback`] and propagates
    /// storage failures.
    pub async fn apply_shim_transfer_report(
        &self,
        node: NodeId,
        server_id: ServerId,
        successful: bool,
        event_id: &str,
    ) -> Result<(), DomainError> {
        let Some(transfer) = self.transfers.active_for_server(server_id).await? else {
            return Ok(());
        };
        let server = self
            .servers
            .find_by_id(server_id)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        let instance = InstanceRef::parse(
            server.kind().as_str(),
            server.provider_id().unwrap_or_default(),
        )?;
        let event_id = TransferEventId::new(event_id)?;
        let phase = if successful {
            TransferCallbackPhase::Completed
        } else {
            TransferCallbackPhase::Failed {
                reason: "transfer failed".to_owned(),
            }
        };
        let callback = TransferCallback::new(event_id, node, transfer.id(), instance, phase)?;
        self.apply_callback(callback).await.map(|_| ())
    }

    async fn apply_callback_once(
        &self,
        callback: &TransferCallback,
    ) -> Result<Transfer, DomainError> {
        let transfer = self
            .transfers
            .find_by_id(callback.transfer_id())
            .await?
            .ok_or_else(|| DomainError::not_found("transfer"))?;
        if callback.from_node() != transfer.source_node()
            && callback.from_node() != transfer.target_node()
        {
            return Err(DomainError::Forbidden);
        }
        let server = self
            .servers
            .find_by_id(transfer.server_id())
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        let provider_id = server.provider_id().unwrap_or_default();
        if server.kind().as_str() != callback.instance().kind().as_str()
            || provider_id != callback.instance().id()
        {
            return Err(DomainError::Forbidden);
        }
        match callback.phase() {
            TransferCallbackPhase::Progress { .. } => Ok(transfer),
            TransferCallbackPhase::Completed => {
                if callback.from_node() != transfer.target_node() {
                    return Err(DomainError::conflict(
                        "a transfer success must come from the new node",
                    ));
                }
                if !transfer.is_active() {
                    return Ok(transfer);
                }
                self.complete_transfer(transfer, server).await
            }
            TransferCallbackPhase::Failed { reason } => {
                if !transfer.is_active() {
                    return Ok(transfer);
                }
                self.fail_transfer(transfer, reason.clone()).await
            }
        }
    }

    async fn complete_transfer(
        &self,
        mut transfer: Transfer,
        mut server: domain_servers::Server,
    ) -> Result<Transfer, DomainError> {
        let id = transfer.server_id();
        let old_node = server.node_id();
        let old_allocations: Vec<AllocationId> = self
            .servers
            .list_allocations(old_node)
            .await?
            .into_iter()
            .filter(|allocation| allocation.server_id() == Some(id))
            .map(|allocation| allocation.id())
            .collect();
        server.complete_migrate()?;
        self.servers.update(&server).await?;
        for allocation in old_allocations {
            if !transfer.allocations().contains(&allocation) {
                let _ = self.servers.release_allocation(allocation).await;
            }
        }
        if let Some(primary) = transfer.allocations().first()
            && let Some(mut allocation) = self.servers.find_allocation(*primary).await?
        {
            allocation.set_primary(true);
            self.servers.update_allocation(&allocation).await?;
        }
        self.settle_backups(&transfer, id, old_node).await?;
        if let Some(provider_id) = server.provider_id() {
            let instance = InstanceRef::parse(server.kind().as_str(), provider_id)?;
            let _ = self.gateway.delete_instance(old_node, &instance).await;
        }
        transfer.succeed(self.clock.now());
        self.transfers.update(&transfer).await?;
        self.record_activity(
            None,
            None,
            AuditEvent::ServerTransferComplete,
            vec![AuditSubject::server(id, None)],
            serde_json::json!({}),
        )
        .await?;
        self.finish_batch_item_for_server(id, true, None).await?;
        Ok(transfer)
    }

    async fn fail_transfer(
        &self,
        mut transfer: Transfer,
        reason: String,
    ) -> Result<Transfer, DomainError> {
        let id = transfer.server_id();
        let reason_text = reason.clone();
        transfer.fail(reason, self.clock.now());
        self.transfers.update(&transfer).await?;
        for claimed in transfer.allocations() {
            let _ = self.servers.release_allocation(*claimed).await;
        }
        if let Some(mut server) = self.servers.find_by_id(id).await? {
            server.fail_migrate("transfer failed");
            self.servers.update(&server).await?;
        }
        self.record_activity(
            None,
            None,
            AuditEvent::ServerTransferFail,
            vec![AuditSubject::server(id, None)],
            serde_json::json!({ "reason": reason_text.clone() }),
        )
        .await?;
        self.finish_batch_item_for_server(id, false, Some(reason_text))
            .await?;
        Ok(transfer)
    }

    fn cancel_relay(&self, id: TransferId) {
        let cancel = self
            .cancels
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&id)
            .cloned();
        if let Some(cancel) = cancel {
            cancel.cancel();
        }
    }

    /// Move listed backups to the target node and drop unlisted backups held
    /// by the old node; backups on other nodes stay untouched.
    async fn settle_backups(
        &self,
        transfer: &Transfer,
        server_id: ServerId,
        old_node: NodeId,
    ) -> Result<(), DomainError> {
        let listed = transfer.backups();
        for mut backup in self.backups.list_by_server(server_id).await? {
            if backup.node_id() != Some(old_node) {
                continue;
            }
            if listed.iter().any(|id| *id == backup.id().to_string()) {
                backup.set_node_id(Some(transfer.target_node()));
                self.backups.update(&backup).await?;
            } else {
                self.backups.delete(backup.id()).await?;
            }
        }
        Ok(())
    }

    /// Fail every active transfer involving `node` and release its reserved
    /// allocations.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn fail_for_node(
        &self,
        node: NodeId,
        reason: &str,
    ) -> Result<Vec<Transfer>, DomainError> {
        let mut failed = Vec::new();
        for mut transfer in self.transfers.list().await? {
            if !transfer.is_active()
                || (transfer.source_node() != node && transfer.target_node() != node)
            {
                continue;
            }
            self.cancel_relay(transfer.id());
            transfer.fail(reason.to_owned(), self.clock.now());
            self.transfers.update(&transfer).await?;
            for claimed in transfer.allocations() {
                let _ = self.servers.release_allocation(*claimed).await;
            }
            if let Some(mut server) = self.servers.find_by_id(transfer.server_id()).await? {
                server.fail_migrate(reason);
                self.servers.update(&server).await?;
            }
            self.record_activity(
                None,
                None,
                AuditEvent::ServerTransferFail,
                vec![AuditSubject::server(transfer.server_id(), None)],
                serde_json::json!({ "reason": reason }),
            )
            .await?;
            failed.push(transfer);
        }
        Ok(failed)
    }

    /// Cancel an active transfer.
    ///
    /// # Errors
    ///
    /// Returns `406` when no transfer is active and propagates node failures.
    pub async fn cancel(&self, actor: &Actor, id: ServerId) -> Result<Transfer, DomainError> {
        if !actor.is_admin {
            return Err(DomainError::Forbidden);
        }
        let Some(mut transfer) = self.transfers.active_for_server(id).await? else {
            return Err(DomainError::not_acceptable("no active transfer"));
        };
        self.cancel_relay(transfer.id());
        if let Some(server) = self.servers.find_by_id(id).await? {
            let provider_id = server.provider_id().unwrap_or_default().to_owned();
            let instance = InstanceRef::parse(server.kind().as_str(), &provider_id)?;
            let _ = self
                .gateway
                .cancel_transfer(transfer.source_node(), &instance)
                .await;
            if let Some(mut server) = self.servers.find_by_id(id).await? {
                server.fail_migrate("transfer cancelled");
                self.servers.update(&server).await?;
            }
        }
        for claimed in transfer.allocations() {
            let _ = self.servers.release_allocation(*claimed).await;
        }
        transfer.cancel(self.clock.now());
        self.transfers.update(&transfer).await?;
        self.record_activity(
            Some(actor.user_id),
            actor.access_token,
            AuditEvent::ServerTransferCancel,
            vec![AuditSubject::server(id, None)],
            serde_json::json!({}),
        )
        .await?;
        Ok(transfer)
    }

    /// Start a batch transfer between two nodes.
    ///
    /// # Errors
    ///
    /// Returns `403` for a non-administrator, `406` without aggregate target
    /// capacity or free target allocations, and `409` when a node already runs
    /// a batch.
    #[expect(
        clippy::too_many_lines,
        reason = "the batch start validates state, capacity, and allocations, then persists the batch"
    )]
    pub async fn start_batch(
        &self,
        actor: &Actor,
        source_node: NodeId,
        request: BatchRequest,
    ) -> Result<TransferBatch, DomainError> {
        if !actor.is_admin {
            return Err(DomainError::Forbidden);
        }
        let BatchRequest {
            target_node,
            servers,
            backups,
        } = request;
        if source_node == target_node {
            return Err(DomainError::validation(
                "target_node",
                "source and target must differ",
            ));
        }
        if self.batches.list().await?.iter().any(|batch| {
            batch.is_active()
                && [batch.source_node(), batch.target_node()]
                    .iter()
                    .any(|node| *node == source_node || *node == target_node)
        }) {
            return Err(DomainError::conflict(
                "a batch transfer is already running on one of the nodes",
            ));
        }
        let target = self
            .nodes
            .find_by_id(target_node)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;
        let residents = self.servers.list_by_node(target_node).await?;
        let mut allocated_cpu: u32 = residents.iter().map(|s| s.spec().cores()).sum();
        let mut allocated_memory: u64 = residents.iter().map(|s| s.spec().memory_mb()).sum();
        let mut allocated_disk: u64 = residents.iter().map(|s| s.spec().disk_gb()).sum();
        let mut items = Vec::new();
        for id in servers {
            let server = self
                .servers
                .find_by_id(id)
                .await?
                .ok_or_else(|| DomainError::not_found("server"))?;
            if server.node_id() != source_node {
                return Err(DomainError::validation(
                    "servers",
                    "every server must be on the source node",
                ));
            }
            allocated_cpu = allocated_cpu.saturating_add(server.spec().cores());
            allocated_memory = allocated_memory.saturating_add(server.spec().memory_mb());
            allocated_disk = allocated_disk.saturating_add(server.spec().disk_gb());
            items.push(BatchItem {
                server_id: id,
                status: BatchItemStatus::Queued,
                was_running: server.status() == ServerStatus::Running,
                error: None,
                started_at: None,
                allocations: Vec::new(),
                backups: backups.get(&id).cloned().unwrap_or_default(),
            });
        }
        if !target.viable_for(0, 0, 0, allocated_cpu, allocated_memory, allocated_disk) {
            return Err(DomainError::not_acceptable(
                "the target node lacks aggregate capacity",
            ));
        }
        let mut free: Vec<Allocation> = self
            .servers
            .list_allocations(target_node)
            .await?
            .into_iter()
            .filter(Allocation::is_free)
            .collect();
        free.sort_by_key(Allocation::port);
        let mut reserved = Vec::new();
        if let Err(error) = self
            .reserve_batch_allocations(&mut items, &free, &mut reserved)
            .await
        {
            self.release_allocations(&reserved).await;
            return Err(error);
        }
        let batch = TransferBatch::new(
            TransferBatchId::new(),
            source_node,
            target_node,
            items,
            self.clock.now(),
        );
        if let Err(error) = self.batches.create(&batch).await {
            self.release_allocations(&reserved).await;
            return Err(error);
        }
        if let Err(error) = self
            .record_activity(
                Some(actor.user_id),
                actor.access_token,
                AuditEvent::ServerTransferBatch,
                batch_subjects(&batch),
                serde_json::json!({
                    "batch": batch.id().to_string(),
                    "source_node": source_node.to_string(),
                    "target_node": target_node.to_string(),
                }),
            )
            .await
        {
            let mut cancelled = batch.clone();
            cancelled.cancel(self.clock.now());
            let _ = self.batches.update(&cancelled).await;
            self.release_allocations(&reserved).await;
            return Err(error);
        }
        Ok(batch)
    }

    async fn reserve_batch_allocations(
        &self,
        items: &mut [BatchItem],
        free: &[Allocation],
        reserved: &mut Vec<AllocationId>,
    ) -> Result<(), DomainError> {
        let mut candidates = free.iter();
        for item in items {
            let Some(allocation) = candidates.next() else {
                return Err(DomainError::not_acceptable(
                    "the target node lacks free allocations",
                ));
            };
            self.servers
                .bind_allocation(allocation.id(), item.server_id)
                .await?;
            reserved.push(allocation.id());
            item.allocations.push(allocation.id());
        }
        Ok(())
    }

    async fn release_allocations(&self, allocations: &[AllocationId]) {
        for allocation in allocations {
            let _ = self.servers.release_allocation(*allocation).await;
        }
    }

    async fn release_item_allocations(&self, server_id: ServerId, allocations: &[AllocationId]) {
        for allocation_id in allocations {
            let Ok(Some(allocation)) = self.servers.find_allocation(*allocation_id).await else {
                continue;
            };
            if allocation.server_id() == Some(server_id) {
                let _ = self.servers.release_allocation(*allocation_id).await;
            }
        }
    }

    /// Cancel a batch transfer, aborting its active item on the node.
    ///
    /// # Errors
    ///
    /// Returns `406` when the batch is not active and `404` when unknown.
    pub async fn cancel_batch(
        &self,
        actor: &Actor,
        id: TransferBatchId,
    ) -> Result<TransferBatch, DomainError> {
        if !actor.is_admin {
            return Err(DomainError::Forbidden);
        }
        let mut batch = self
            .batches
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("transfer batch"))?;
        if !batch.is_active() {
            return Err(DomainError::not_acceptable("the batch is not active"));
        }
        if let Some(active) = batch
            .items()
            .iter()
            .find(|item| {
                matches!(
                    item.status,
                    BatchItemStatus::Stopping | BatchItemStatus::Transferring
                )
            })
            .cloned()
        {
            self.abort_item_on_node(&batch, active.server_id, false)
                .await?;
        }
        batch.cancel(self.clock.now());
        let cancelled: Vec<(ServerId, Vec<AllocationId>)> = batch
            .items()
            .iter()
            .filter(|item| item.status != BatchItemStatus::Successful)
            .map(|item| (item.server_id, item.allocations.clone()))
            .collect();
        for (server_id, allocations) in cancelled {
            self.release_item_allocations(server_id, &allocations).await;
        }
        self.batches.update(&batch).await?;
        self.restart_running_servers(&batch).await?;
        self.record_activity(
            Some(actor.user_id),
            actor.access_token,
            AuditEvent::ServerTransferBatchCancel,
            batch_subjects(&batch),
            serde_json::json!({ "batch": id.to_string() }),
        )
        .await?;
        Ok(batch)
    }

    /// Ask the source node to stop the active item and release its transfer.
    async fn abort_item_on_node(
        &self,
        batch: &TransferBatch,
        server_id: ServerId,
        timed_out: bool,
    ) -> Result<(), DomainError> {
        let Some(server) = self.servers.find_by_id(server_id).await? else {
            return Ok(());
        };
        let provider_id = server.provider_id().unwrap_or_default().to_owned();
        let instance = InstanceRef::parse(server.kind().as_str(), &provider_id)?;
        let _ = self
            .gateway
            .cancel_transfer(batch.source_node(), &instance)
            .await;
        if let Some(mut transfer) = self.transfers.active_for_server(server_id).await? {
            self.cancel_relay(transfer.id());
            let now = self.clock.now();
            let reason = if timed_out {
                "transfer timed out".to_owned()
            } else {
                "transfer cancelled".to_owned()
            };
            if timed_out {
                transfer.fail(reason.clone(), now);
            } else {
                transfer.cancel(now);
            }
            self.transfers.update(&transfer).await?;
            for claimed in transfer.allocations() {
                let _ = self.servers.release_allocation(*claimed).await;
            }
            if let Some(mut server) = self.servers.find_by_id(server_id).await? {
                server.fail_migrate(reason);
                self.servers.update(&server).await?;
            }
        }
        Ok(())
    }

    /// List transfer batches, optionally only those touching a node.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_batches(
        &self,
        node: Option<NodeId>,
    ) -> Result<Vec<TransferBatch>, DomainError> {
        Ok(self
            .batches
            .list()
            .await?
            .into_iter()
            .filter(|batch| {
                node.is_none_or(|node| batch.source_node() == node || batch.target_node() == node)
            })
            .collect())
    }

    /// Mark a batch item complete, settle the batch when done, and restart
    /// servers that were running before the batch.
    ///
    /// # Errors
    ///
    /// Returns `404` for an unknown batch.
    pub async fn finish_batch_item(
        &self,
        id: TransferBatchId,
        server_id: ServerId,
        success: bool,
        error: Option<String>,
    ) -> Result<TransferBatch, DomainError> {
        let mut batch = self
            .batches
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("transfer batch"))?;
        let mut released = Vec::new();
        if let Some(item) = batch
            .items_mut()
            .iter_mut()
            .find(|item| item.server_id == server_id)
        {
            item.status = if success {
                BatchItemStatus::Successful
            } else {
                BatchItemStatus::Failed
            };
            item.error = error;
            if !success {
                released = item.allocations.clone();
            }
        }
        self.release_item_allocations(server_id, &released).await;
        batch.settle(self.clock.now());
        self.batches.update(&batch).await?;
        if !batch.is_active() {
            self.restart_running_servers(&batch).await?;
        }
        Ok(batch)
    }

    async fn finish_batch_item_for_server(
        &self,
        server_id: ServerId,
        success: bool,
        error: Option<String>,
    ) -> Result<(), DomainError> {
        let Some(batch) = self.batches.list().await?.into_iter().find(|batch| {
            batch.is_active()
                && batch.items().iter().any(|item| {
                    item.server_id == server_id
                        && matches!(
                            item.status,
                            BatchItemStatus::Stopping | BatchItemStatus::Transferring
                        )
                })
        }) else {
            return Ok(());
        };
        let _ = self
            .finish_batch_item(batch.id(), server_id, success, error)
            .await?;
        Ok(())
    }

    /// Restart every server that was running before the batch and is stopped
    /// now that the batch settled.
    async fn restart_running_servers(&self, batch: &TransferBatch) -> Result<(), DomainError> {
        for item in batch.items() {
            if !item.was_running {
                continue;
            }
            let Some(mut server) = self.servers.find_by_id(item.server_id).await? else {
                continue;
            };
            if server.status() != ServerStatus::Stopped {
                continue;
            }
            let Some(provider_id) = server.provider_id().map(ToOwned::to_owned) else {
                continue;
            };
            let Ok(instance) = InstanceRef::parse(server.kind().as_str(), &provider_id) else {
                continue;
            };
            let started = self
                .gateway
                .power_instance(
                    server.node_id(),
                    &instance,
                    domain_nodes::gateway::PowerAction::Start,
                )
                .await
                .is_ok();
            if started && server.mark_running().is_ok() {
                self.servers.update(&server).await?;
            }
        }
        Ok(())
    }

    /// Drive every active batch one step: expire timed-out items, start queued
    /// items, and advance items whose transfer finished.
    ///
    /// # Errors
    ///
    /// Propagates storage and node failures.
    pub async fn drive_batches(&self, timeout_minutes: u32) -> Result<(), DomainError> {
        let _ = self.expire_batches(timeout_minutes).await?;
        for batch in self.batches.list().await? {
            if batch.is_active() {
                self.advance_batch(batch).await?;
            }
        }
        Ok(())
    }

    async fn advance_batch(&self, mut batch: TransferBatch) -> Result<(), DomainError> {
        if let Some(index) = batch.items().iter().position(|item| {
            matches!(
                item.status,
                BatchItemStatus::Stopping | BatchItemStatus::Transferring
            )
        }) {
            return match batch.items()[index].status {
                BatchItemStatus::Stopping => self.begin_item_transfer(batch, index).await,
                BatchItemStatus::Transferring => self.check_item_transfer(batch, index).await,
                _ => Ok(()),
            };
        }
        let Some(index) = batch
            .items()
            .iter()
            .position(|item| item.status == BatchItemStatus::Queued)
        else {
            batch.settle(self.clock.now());
            if !batch.is_active() {
                self.batches.update(&batch).await?;
                self.restart_running_servers(&batch).await?;
            }
            return Ok(());
        };
        self.start_batch_item(batch, index).await
    }

    async fn start_batch_item(
        &self,
        mut batch: TransferBatch,
        index: usize,
    ) -> Result<(), DomainError> {
        let server_id = batch.items()[index].server_id;
        let was_running = batch.items()[index].was_running;
        let Some(mut server) = self.servers.find_by_id(server_id).await? else {
            return self
                .fail_batch_item(batch, index, "the server no longer exists".to_owned())
                .await;
        };
        let Some(provider_id) = server.provider_id().map(ToOwned::to_owned) else {
            return self
                .fail_batch_item(
                    batch,
                    index,
                    "the server has no instance on its node".to_owned(),
                )
                .await;
        };
        let Ok(instance) = InstanceRef::parse(server.kind().as_str(), &provider_id) else {
            return self
                .fail_batch_item(
                    batch,
                    index,
                    "the server instance reference is invalid".to_owned(),
                )
                .await;
        };
        if was_running && server.status() == ServerStatus::Running {
            if let Err(error) = self
                .gateway
                .power_instance(
                    batch.source_node(),
                    &instance,
                    domain_nodes::gateway::PowerAction::Stop,
                )
                .await
            {
                return self.fail_batch_item(batch, index, error.to_string()).await;
            }
            server.mark_stopped()?;
            self.servers.update(&server).await?;
            let now = self.clock.now();
            let item = &mut batch.items_mut()[index];
            item.status = BatchItemStatus::Stopping;
            item.started_at = Some(now);
            self.batches.update(&batch).await?;
            return Ok(());
        }
        self.begin_item_transfer(batch, index).await
    }

    async fn begin_item_transfer(
        &self,
        mut batch: TransferBatch,
        index: usize,
    ) -> Result<(), DomainError> {
        let server_id = batch.items()[index].server_id;
        let item = &batch.items()[index];
        let request = TransferRequest {
            target_node: batch.target_node(),
            allocations: item.allocations.clone(),
            backups: item.backups.clone(),
        };
        match self.begin_transfer(None, None, server_id, request).await {
            Ok(_) => {
                let now = self.clock.now();
                let item = &mut batch.items_mut()[index];
                item.status = BatchItemStatus::Transferring;
                item.started_at.get_or_insert(now);
                self.batches.update(&batch).await?;
                Ok(())
            }
            Err(error) => self.fail_batch_item(batch, index, error.to_string()).await,
        }
    }

    async fn check_item_transfer(
        &self,
        batch: TransferBatch,
        index: usize,
    ) -> Result<(), DomainError> {
        let server_id = batch.items()[index].server_id;
        if self.transfers.active_for_server(server_id).await?.is_some() {
            return Ok(());
        }
        let latest = self
            .transfers
            .list()
            .await?
            .into_iter()
            .filter(|transfer| transfer.server_id() == server_id)
            .max_by_key(Transfer::created_at);
        let (success, error) = match latest {
            Some(transfer) if transfer.status() == TransferStatus::Successful => (true, None),
            Some(transfer) => (
                false,
                Some(transfer.error().map_or_else(
                    || "the transfer did not complete".to_owned(),
                    ToOwned::to_owned,
                )),
            ),
            None => (false, Some("the transfer record is missing".to_owned())),
        };
        let _ = self
            .finish_batch_item(batch.id(), server_id, success, error)
            .await?;
        Ok(())
    }

    async fn fail_batch_item(
        &self,
        mut batch: TransferBatch,
        index: usize,
        reason: String,
    ) -> Result<(), DomainError> {
        let server_id = batch.items()[index].server_id;
        let allocations = batch.items()[index].allocations.clone();
        self.release_item_allocations(server_id, &allocations).await;
        let item = &mut batch.items_mut()[index];
        item.status = BatchItemStatus::Failed;
        item.error = Some(reason);
        batch.settle(self.clock.now());
        self.batches.update(&batch).await?;
        if !batch.is_active() {
            self.restart_running_servers(&batch).await?;
        }
        Ok(())
    }

    /// Mark unfinished items of batches waiting longer than `timeout_minutes`
    /// as failed and continue the remaining items.
    ///
    /// A timeout of zero waits without limit.
    ///
    /// # Errors
    ///
    /// Propagates storage and node failures.
    pub async fn expire_batches(
        &self,
        timeout_minutes: u32,
    ) -> Result<Vec<TransferBatch>, DomainError> {
        if timeout_minutes == 0 {
            return Ok(Vec::new());
        }
        let now = self.clock.now();
        let timeout = jiff::SignedDuration::from_secs(i64::from(timeout_minutes) * 60);
        let mut expired = Vec::new();
        for mut batch in self.batches.list().await? {
            if !batch.is_active() {
                continue;
            }
            let Some((index, started_at)) =
                batch.items().iter().enumerate().find_map(|(index, item)| {
                    matches!(
                        item.status,
                        BatchItemStatus::Stopping | BatchItemStatus::Transferring
                    )
                    .then_some(item.started_at)
                    .flatten()
                    .map(|started_at| (index, started_at))
                })
            else {
                continue;
            };
            if now - started_at < timeout {
                continue;
            }
            let server_id = batch.items()[index].server_id;
            let allocations = batch.items()[index].allocations.clone();
            self.abort_item_on_node(&batch, server_id, true).await?;
            self.release_item_allocations(server_id, &allocations).await;
            let item = &mut batch.items_mut()[index];
            item.status = BatchItemStatus::Failed;
            item.error = Some("timed out waiting".to_owned());
            batch.settle(now);
            self.batches.update(&batch).await?;
            if !batch.is_active() {
                self.restart_running_servers(&batch).await?;
            }
            expired.push(batch);
        }
        Ok(expired)
    }
}

fn batch_subjects(batch: &TransferBatch) -> Vec<AuditSubject> {
    let mut subjects: Vec<AuditSubject> = batch
        .items()
        .iter()
        .map(|item| AuditSubject::server(item.server_id, None))
        .collect();
    if subjects.is_empty() {
        subjects.push(AuditSubject::node(batch.source_node(), None));
    }
    subjects
}
