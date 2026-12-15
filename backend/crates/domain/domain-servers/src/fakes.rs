//! In-memory doubles for the ports this crate owns, behind the `fakes` feature.

use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};

use crate::job::{Job, JobQueue};
use crate::repository::ServerRepository;
use crate::server::Server;

/// A [`ServerRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryServerRepository {
    servers: Mutex<Vec<Server>>,
}

impl InMemoryServerRepository {
    /// A poisoned lock still holds valid records, so the fake recovers it
    /// instead of panicking: a panicking test must not turn into a panicking
    /// fake.
    fn lock(&self) -> MutexGuard<'_, Vec<Server>> {
        self.servers.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl ServerRepository for InMemoryServerRepository {
    async fn create(&self, server: &Server) -> Result<(), DomainError> {
        let mut servers = self.lock();

        if servers.iter().any(|stored| stored.id() == server.id()) {
            return Err(DomainError::conflict("server already exists"));
        }

        servers.push(server.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: ServerId) -> Result<Option<Server>, DomainError> {
        Ok(self.lock().iter().find(|server| server.id() == id).cloned())
    }

    async fn update(&self, server: &Server) -> Result<(), DomainError> {
        let mut servers = self.lock();

        let stored = servers
            .iter_mut()
            .find(|stored| stored.id() == server.id())
            .ok_or_else(|| DomainError::not_found("server"))?;

        *stored = server.clone();
        Ok(())
    }

    async fn delete(&self, id: ServerId) -> Result<(), DomainError> {
        self.lock().retain(|server| server.id() != id);
        Ok(())
    }

    async fn list_by_node(&self, node: NodeId) -> Result<Vec<Server>, DomainError> {
        Ok(self
            .lock()
            .iter()
            .filter(|server| server.node_id() == node)
            .cloned()
            .collect())
    }

    async fn list_by_owner(&self, owner: UserId) -> Result<Vec<Server>, DomainError> {
        Ok(self
            .lock()
            .iter()
            .filter(|server| server.owner_id() == owner)
            .cloned()
            .collect())
    }

    async fn list(&self) -> Result<Vec<Server>, DomainError> {
        Ok(self.lock().clone())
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
