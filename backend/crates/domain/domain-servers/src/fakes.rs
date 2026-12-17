//! In-memory doubles for the ports this crate owns, behind the `fakes` feature.

use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{AllocationId, NodeId, OrganizationId, ServerId, TransferId, UserId};
use uuid::Uuid;

use crate::allocation::Allocation;
use crate::console::{ConsoleSession, ConsoleSessionRepository};
use crate::job::{Job, JobQueue};
use crate::owner::ServerOwner;
use crate::power::{PowerAction, PowerActionRecord, PowerActionStatus};
use crate::repository::ServerRepository;
use crate::server::Server;
use crate::transfer::{Transfer, TransferRepository};

/// The records the fake keeps, so one lock guards one consistent snapshot.
#[derive(Debug, Default)]
struct Store {
    servers: Vec<Server>,
    allocations: Vec<Allocation>,
    power_actions: Vec<PowerActionRecord>,
}

/// A [`ServerRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryServerRepository {
    store: Mutex<Store>,
}

impl InMemoryServerRepository {
    /// A poisoned lock still holds valid records, so the fake recovers it
    /// instead of panicking: a panicking test must not turn into a panicking
    /// fake.
    fn lock(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl ServerRepository for InMemoryServerRepository {
    async fn create(&self, server: &Server) -> Result<(), DomainError> {
        let mut store = self.lock();

        if store
            .servers
            .iter()
            .any(|stored| stored.id() == server.id())
        {
            return Err(DomainError::conflict("server already exists"));
        }

        store.servers.push(server.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: ServerId) -> Result<Option<Server>, DomainError> {
        Ok(self
            .lock()
            .servers
            .iter()
            .find(|server| server.id() == id)
            .cloned())
    }

    async fn update(&self, server: &Server) -> Result<(), DomainError> {
        let mut store = self.lock();

        let stored = store
            .servers
            .iter_mut()
            .find(|stored| stored.id() == server.id())
            .ok_or_else(|| DomainError::not_found("server"))?;

        *stored = server.clone();
        Ok(())
    }

    async fn delete(&self, id: ServerId) -> Result<(), DomainError> {
        self.lock().servers.retain(|server| server.id() != id);
        Ok(())
    }

    async fn list_by_node(&self, node: NodeId) -> Result<Vec<Server>, DomainError> {
        Ok(self
            .lock()
            .servers
            .iter()
            .filter(|server| server.node_id() == node)
            .cloned()
            .collect())
    }

    async fn list_by_owner(&self, owner: UserId) -> Result<Vec<Server>, DomainError> {
        Ok(self
            .lock()
            .servers
            .iter()
            .filter(|server| server.owner() == ServerOwner::User(owner))
            .cloned()
            .collect())
    }

    async fn list_by_organization(
        &self,
        organization: OrganizationId,
    ) -> Result<Vec<Server>, DomainError> {
        Ok(self
            .lock()
            .servers
            .iter()
            .filter(|server| server.owner() == ServerOwner::Organization(organization))
            .cloned()
            .collect())
    }

    async fn list(&self) -> Result<Vec<Server>, DomainError> {
        Ok(self.lock().servers.clone())
    }

    async fn create_allocation(&self, allocation: &Allocation) -> Result<(), DomainError> {
        let mut store = self.lock();

        if store
            .allocations
            .iter()
            .any(|stored| stored.id() == allocation.id())
        {
            return Err(DomainError::conflict("allocation already exists"));
        }

        store.allocations.push(allocation.clone());
        Ok(())
    }

    async fn find_allocation(&self, id: AllocationId) -> Result<Option<Allocation>, DomainError> {
        Ok(self
            .lock()
            .allocations
            .iter()
            .find(|allocation| allocation.id() == id)
            .cloned())
    }

    async fn bind_allocation(
        &self,
        id: AllocationId,
        server_id: ServerId,
    ) -> Result<(), DomainError> {
        let mut store = self.lock();

        let allocation = store
            .allocations
            .iter_mut()
            .find(|allocation| allocation.id() == id)
            .ok_or_else(|| DomainError::not_found("allocation"))?;

        allocation.bind(server_id)
    }

    async fn release_allocation(&self, id: AllocationId) -> Result<(), DomainError> {
        let mut state = self.lock();
        let allocation = state
            .allocations
            .iter_mut()
            .find(|allocation| allocation.id() == id)
            .ok_or_else(|| DomainError::not_found("allocation"))?;
        allocation.release();
        Ok(())
    }

    async fn update_allocation(&self, allocation: &Allocation) -> Result<(), DomainError> {
        let mut state = self.lock();
        let existing = state
            .allocations
            .iter_mut()
            .find(|item| item.id() == allocation.id())
            .ok_or_else(|| DomainError::not_found("allocation"))?;
        *existing = allocation.clone();
        Ok(())
    }

    async fn delete_allocation(&self, id: AllocationId) -> Result<(), DomainError> {
        let mut state = self.lock();
        let before = state.allocations.len();
        state.allocations.retain(|allocation| allocation.id() != id);
        if state.allocations.len() == before {
            return Err(DomainError::not_found("allocation"));
        }
        Ok(())
    }

    async fn list_allocations(&self, node: NodeId) -> Result<Vec<Allocation>, DomainError> {
        Ok(self
            .lock()
            .allocations
            .iter()
            .filter(|allocation| allocation.node_id() == node)
            .cloned()
            .collect())
    }

    async fn record_power_action(&self, record: &PowerActionRecord) -> Result<(), DomainError> {
        self.lock().power_actions.push(record.clone());
        Ok(())
    }

    async fn complete_power_action(
        &self,
        server_id: ServerId,
        action: PowerAction,
        outcome: &PowerActionRecord,
    ) -> Result<bool, DomainError> {
        let mut state = self.lock();
        let pending = state.power_actions.iter_mut().rev().find(|record| {
            record.server_id() == server_id
                && record.action() == action
                && record.status() == PowerActionStatus::Requested
        });

        let Some(record) = pending else {
            return Ok(false);
        };

        *record = outcome.clone();
        Ok(true)
    }

    async fn list_power_actions(
        &self,
        server_id: ServerId,
    ) -> Result<Vec<PowerActionRecord>, DomainError> {
        Ok(self
            .lock()
            .power_actions
            .iter()
            .filter(|record| record.server_id() == server_id)
            .cloned()
            .collect())
    }
}

/// A [`JobQueue`] that records what it was given.
#[derive(Debug, Default)]
pub struct FakeJobQueue {
    jobs: Mutex<Vec<Job>>,
}

impl FakeJobQueue {
    /// Everything enqueued so far, in order.
    #[must_use]
    pub fn enqueued(&self) -> Vec<Job> {
        self.lock().clone()
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Job>> {
        self.jobs.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl JobQueue for FakeJobQueue {
    async fn enqueue(&self, job: Job) -> Result<(), DomainError> {
        self.lock().push(job);
        Ok(())
    }
}

/// A [`ConsoleSessionRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryConsoleSessionRepository {
    sessions: Mutex<Vec<ConsoleSession>>,
}

#[async_trait]
impl ConsoleSessionRepository for InMemoryConsoleSessionRepository {
    async fn create(&self, session: &ConsoleSession) -> Result<(), DomainError> {
        self.sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(session.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: Uuid) -> Result<Option<ConsoleSession>, DomainError> {
        Ok(self
            .sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|session| session.id() == id)
            .cloned())
    }

    async fn finish(&self, id: Uuid, at: jiff::Timestamp) -> Result<(), DomainError> {
        let mut sessions = self.sessions.lock().unwrap_or_else(PoisonError::into_inner);
        let stored = sessions
            .iter_mut()
            .find(|session| session.id() == id)
            .ok_or_else(|| DomainError::not_found("console session"))?;
        stored.finish(at);
        Ok(())
    }

    async fn list_by_server(
        &self,
        server_id: ServerId,
    ) -> Result<Vec<ConsoleSession>, DomainError> {
        Ok(self
            .sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|session| session.server_id() == server_id)
            .cloned()
            .collect())
    }
}

/// A [`TransferRepository`] that keeps transfers in memory.
#[derive(Debug, Default)]
pub struct InMemoryTransferRepository {
    transfers: Mutex<Vec<Transfer>>,
}

#[async_trait]
impl TransferRepository for InMemoryTransferRepository {
    async fn create(&self, transfer: &Transfer) -> Result<(), DomainError> {
        self.transfers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(transfer.clone());
        Ok(())
    }

    async fn update(&self, transfer: &Transfer) -> Result<(), DomainError> {
        let mut transfers = self
            .transfers
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let existing = transfers
            .iter_mut()
            .find(|item| item.id() == transfer.id())
            .ok_or_else(|| DomainError::not_found("transfer"))?;
        *existing = transfer.clone();
        Ok(())
    }

    async fn find_by_id(&self, id: TransferId) -> Result<Option<Transfer>, DomainError> {
        Ok(self
            .transfers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|item| item.id() == id)
            .cloned())
    }

    async fn active_for_server(&self, server: ServerId) -> Result<Option<Transfer>, DomainError> {
        Ok(self
            .transfers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|item| item.server_id() == server && item.is_active())
            .cloned())
    }

    async fn list(&self) -> Result<Vec<Transfer>, DomainError> {
        Ok(self
            .transfers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone())
    }
}
