//! In-memory doubles for the ports this crate owns, behind the `fakes` feature.

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{
    AllocationId, NodeId, OrganizationId, ScheduleId, ScheduleTaskId, ServerId, TransferBatchId,
    TransferId, UserId,
};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use uuid::Uuid;

use crate::allocation::Allocation;
use crate::console::{ConsoleSession, ConsoleSessionRepository};
use crate::job::{Job, JobQueue};
use crate::owner::ServerOwner;
use crate::power::{PowerAction, PowerActionRecord, PowerActionStatus};
use crate::repository::{PlacementLock, ServerRepository};
use crate::schedule::{Schedule, ScheduleRepository, ScheduleTask};
use crate::server::Server;
use crate::transfer::{Transfer, TransferBatch, TransferBatchRepository, TransferRepository};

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
    placement_locks: Mutex<BTreeMap<NodeId, Arc<tokio::sync::Mutex<()>>>>,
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
        let mut store = self.lock();
        store.servers.retain(|server| server.id() != id);
        for allocation in &mut store.allocations {
            if allocation.server_id() == Some(id) {
                allocation.release();
            }
        }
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

    async fn lock_placement(&self, node: NodeId) -> Result<Box<dyn PlacementLock>, DomainError> {
        let gate = {
            let mut gates = self
                .placement_locks
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            gates.retain(|_, gate| Arc::strong_count(gate) > 1);
            gates
                .entry(node)
                .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
                .clone()
        };
        let guard = gate.lock_owned().await;
        Ok(Box::new(InMemoryPlacementLock { guard: Some(guard) }))
    }
}

struct InMemoryPlacementLock {
    guard: Option<tokio::sync::OwnedMutexGuard<()>>,
}

#[async_trait]
impl PlacementLock for InMemoryPlacementLock {
    async fn release(mut self: Box<Self>) -> Result<(), DomainError> {
        self.guard.take();
        Ok(())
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

    /// Drain every enqueued job, so a test can drive a worker over them.
    #[must_use]
    pub fn take(&self) -> Vec<Job> {
        std::mem::take(&mut *self.lock())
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

/// A [`TransferBatchRepository`] that keeps batches in memory.
#[derive(Debug, Default)]
pub struct InMemoryTransferBatchRepository {
    batches: Mutex<Vec<TransferBatch>>,
}

#[async_trait]
impl TransferBatchRepository for InMemoryTransferBatchRepository {
    async fn create(&self, batch: &TransferBatch) -> Result<(), DomainError> {
        self.batches
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(batch.clone());
        Ok(())
    }

    async fn update(&self, batch: &TransferBatch) -> Result<(), DomainError> {
        let mut batches = self.batches.lock().unwrap_or_else(PoisonError::into_inner);
        let existing = batches
            .iter_mut()
            .find(|item| item.id() == batch.id())
            .ok_or_else(|| DomainError::not_found("transfer batch"))?;
        *existing = batch.clone();
        Ok(())
    }

    async fn find_by_id(&self, id: TransferBatchId) -> Result<Option<TransferBatch>, DomainError> {
        Ok(self
            .batches
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|item| item.id() == id)
            .cloned())
    }

    async fn list(&self) -> Result<Vec<TransferBatch>, DomainError> {
        Ok(self
            .batches
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone())
    }
}

/// The in-memory state behind [`InMemoryScheduleRepository`].
#[derive(Debug, Default)]
struct ScheduleStore {
    schedules: Vec<Schedule>,
    tasks: Vec<ScheduleTask>,
}

/// A [`ScheduleRepository`] that keeps schedules and tasks in memory.
#[derive(Debug, Default)]
pub struct InMemoryScheduleRepository {
    store: Mutex<ScheduleStore>,
}

#[async_trait]
impl ScheduleRepository for InMemoryScheduleRepository {
    async fn create(&self, schedule: &Schedule) -> Result<(), DomainError> {
        self.store
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .schedules
            .push(schedule.clone());
        Ok(())
    }

    async fn update(&self, schedule: &Schedule) -> Result<(), DomainError> {
        let mut store = self.store.lock().unwrap_or_else(PoisonError::into_inner);
        let existing = store
            .schedules
            .iter_mut()
            .find(|item| item.id() == schedule.id())
            .ok_or_else(|| DomainError::not_found("schedule"))?;
        *existing = schedule.clone();
        Ok(())
    }

    async fn find_by_id(&self, id: ScheduleId) -> Result<Option<Schedule>, DomainError> {
        Ok(self
            .store
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .schedules
            .iter()
            .find(|item| item.id() == id)
            .cloned())
    }

    async fn list_by_server(&self, server_id: ServerId) -> Result<Vec<Schedule>, DomainError> {
        Ok(self
            .store
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .schedules
            .iter()
            .filter(|item| item.server_id() == server_id)
            .cloned()
            .collect())
    }

    async fn list_due(&self, now: jiff::Timestamp) -> Result<Vec<Schedule>, DomainError> {
        let mut due: Vec<Schedule> = self
            .store
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .schedules
            .iter()
            .filter(|item| item.next_run_at() <= now)
            .cloned()
            .collect();
        due.sort_by_key(Schedule::next_run_at);
        Ok(due)
    }

    async fn claim_processing(&self, id: ScheduleId) -> Result<bool, DomainError> {
        let mut store = self.store.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(schedule) = store.schedules.iter_mut().find(|item| item.id() == id) else {
            return Ok(false);
        };
        if schedule.is_processing() {
            return Ok(false);
        }
        schedule.begin_processing()?;
        Ok(true)
    }

    async fn delete(&self, id: ScheduleId) -> Result<(), DomainError> {
        let mut store = self.store.lock().unwrap_or_else(PoisonError::into_inner);
        store.schedules.retain(|item| item.id() != id);
        store.tasks.retain(|task| task.schedule_id() != id);
        Ok(())
    }

    async fn create_task(&self, task: &ScheduleTask) -> Result<(), DomainError> {
        self.store
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .tasks
            .push(task.clone());
        Ok(())
    }

    async fn list_tasks(&self, schedule_id: ScheduleId) -> Result<Vec<ScheduleTask>, DomainError> {
        let mut tasks: Vec<ScheduleTask> = self
            .store
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .tasks
            .iter()
            .filter(|task| task.schedule_id() == schedule_id)
            .cloned()
            .collect();
        tasks.sort_by_key(ScheduleTask::sequence);
        Ok(tasks)
    }

    async fn update_task(&self, task: &ScheduleTask) -> Result<(), DomainError> {
        let mut store = self.store.lock().unwrap_or_else(PoisonError::into_inner);
        let existing = store
            .tasks
            .iter_mut()
            .find(|item| item.id() == task.id())
            .ok_or_else(|| DomainError::not_found("task"))?;
        *existing = task.clone();
        Ok(())
    }

    async fn delete_task(&self, id: ScheduleTaskId) -> Result<(), DomainError> {
        self.store
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .tasks
            .retain(|task| task.id() != id);
        Ok(())
    }
}
