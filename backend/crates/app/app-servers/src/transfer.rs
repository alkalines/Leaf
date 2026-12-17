//! Single-server transfers between nodes.

use std::sync::Arc;

use domain_nodes::NodeGateway;
use domain_nodes::NodeRepository;
use domain_servers::{ServerRepository, ServerStatus, Transfer, TransferRepository};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{AllocationId, NodeId, ServerId, TransferId};

use crate::service::Actor;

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

/// Transfers servers between nodes and handles node reports.
pub struct TransferService {
    servers: Arc<dyn ServerRepository>,
    nodes: Arc<dyn NodeRepository>,
    transfers: Arc<dyn TransferRepository>,
    gateway: Arc<dyn NodeGateway>,
    activity: Arc<dyn app_operations::ActivitySink>,
    clock: Arc<dyn Clock>,
}

impl TransferService {
    /// Build the service over its ports.
    #[must_use]
    pub fn new(
        servers: Arc<dyn ServerRepository>,
        nodes: Arc<dyn NodeRepository>,
        transfers: Arc<dyn TransferRepository>,
        gateway: Arc<dyn NodeGateway>,
        activity: Arc<dyn app_operations::ActivitySink>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            servers,
            nodes,
            transfers,
            gateway,
            activity,
            clock,
        }
    }

    /// Start a transfer of one server to another node.
    ///
    /// # Errors
    ///
    /// Returns `403` for a non-administrator, `404` for an invisible server or
    /// node, `406` when the target lacks capacity, `409` when the server is
    /// busy, and `422` for an invalid target allocation.
    #[expect(
        clippy::too_many_lines,
        reason = "the transfer start validates state, capacity, allocations, and node dispatch in one flow"
    )]
    pub async fn start(
        &self,
        actor: &Actor,
        id: ServerId,
        request: TransferRequest,
    ) -> Result<Transfer, DomainError> {
        if !actor.is_admin {
            return Err(DomainError::Forbidden);
        }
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
            if allocation.node_id() != target.id() || !allocation.is_free() {
                for claimed in &reserved {
                    let _ = self.servers.release_allocation(*claimed).await;
                }
                return Err(DomainError::validation(
                    "allocations",
                    "an allocation is taken or on another node",
                ));
            }
            if let Err(error) = self.servers.bind_allocation(*allocation_id, id).await {
                for claimed in &reserved {
                    let _ = self.servers.release_allocation(*claimed).await;
                }
                return Err(error);
            }
            reserved.push(*allocation_id);
        }

        server.begin_migrate(target.id())?;
        self.servers.update(&server).await?;
        let transfer = Transfer::new(
            TransferId::new(),
            id,
            server.node_id(),
            target.id(),
            request.allocations,
            request.backups,
            self.clock.now(),
        );
        self.transfers.create(&transfer).await?;
        let provider_id = server.provider_id().unwrap_or_default().to_owned();
        let allocation_strings: Vec<String> = transfer
            .allocations()
            .iter()
            .map(ToString::to_string)
            .collect();
        let credential = format!("transfer:{}", transfer.id());
        if let Err(error) = self
            .gateway
            .transfer_instance(
                transfer.source_node(),
                &provider_id,
                target.id(),
                &allocation_strings,
                &credential,
            )
            .await
        {
            let mut failed = transfer.clone();
            failed.fail(error.to_string(), self.clock.now());
            self.transfers.update(&failed).await?;
            for claimed in transfer.allocations() {
                let _ = self.servers.release_allocation(*claimed).await;
            }
            return Err(error);
        }
        self.activity
            .record(
                app_operations::ActivityDraft::new(
                    "server:transfer.start",
                    vec![app_operations::ActivitySubject::server(id)],
                )
                .with_actor(actor.user_id)
                .with_properties(serde_json::json!({
                    "target_node": target.id().to_string(),
                })),
            )
            .await?;
        Ok(transfer)
    }

    /// Handle a success or failure report from a node.
    ///
    /// # Errors
    ///
    /// Returns `409` for a success report from the old node and `404` when the
    /// server is unknown.
    pub async fn report(
        &self,
        id: ServerId,
        from_new_node: bool,
        failure: Option<String>,
    ) -> Result<Transfer, DomainError> {
        let Some(mut transfer) = self.transfers.active_for_server(id).await? else {
            let mut history = self.transfers.list().await?;
            history.retain(|item| item.server_id() == id);
            return history
                .pop()
                .ok_or_else(|| DomainError::not_found("transfer"));
        };
        if failure.is_none() && !from_new_node {
            return Err(DomainError::conflict(
                "a transfer success must come from the new node",
            ));
        }
        if let Some(reason) = failure {
            transfer.fail(reason, self.clock.now());
            self.transfers.update(&transfer).await?;
            for claimed in transfer.allocations() {
                let _ = self.servers.release_allocation(*claimed).await;
            }
            if let Some(mut server) = self.servers.find_by_id(id).await? {
                server.fail_migrate("transfer failed");
                self.servers.update(&server).await?;
            }
            return Ok(transfer);
        }
        let Some(mut server) = self.servers.find_by_id(id).await? else {
            return Err(DomainError::not_found("server"));
        };
        let old_allocations: Vec<AllocationId> = self
            .servers
            .list_allocations(server.node_id())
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
        transfer.succeed(self.clock.now());
        self.transfers.update(&transfer).await?;
        Ok(transfer)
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
        if let Some(server) = self.servers.find_by_id(id).await? {
            let provider_id = server.provider_id().unwrap_or_default().to_owned();
            let _ = self
                .gateway
                .cancel_transfer(transfer.source_node(), &provider_id)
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
        Ok(transfer)
    }
}
