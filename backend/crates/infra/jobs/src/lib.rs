//! `ApalisJobQueue`: the panel's `JobQueue` over apalis-postgres.
//!
//! The panel enqueues and returns; the worker (`bins/worker`, phase 9) dequeues
//! and runs. Jobs are durable: they survive a panel restart, which an in-memory
//! channel would not.

use apalis::prelude::TaskSink;
use apalis_postgres::{PgPool, PostgresStorage};
use async_trait::async_trait;
use domain_servers::job::{Job, JobQueue};
use leaf_kernel::error::DomainError;

/// A [`JobQueue`] backed by the `apalis` schema in Postgres.
pub struct ApalisJobQueue {
    storage: PostgresStorage<Job>,
}

impl ApalisJobQueue {
    /// Build the queue over an existing pool.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when apalis cannot install its own
    /// tables, which is what makes the queue durable.
    pub async fn new(pool: PgPool) -> Result<Self, DomainError> {
        PostgresStorage::<()>::setup(&pool)
            .await
            .map_err(|error| DomainError::unavailable(format!("the job schema: {error}")))?;

        Ok(Self {
            storage: PostgresStorage::new(&pool),
        })
    }
}

#[async_trait]
impl JobQueue for ApalisJobQueue {
    async fn enqueue(&self, job: Job) -> Result<(), DomainError> {
        let mut storage = self.storage.clone();

        storage
            .push(job)
            .await
            .map_err(|error| DomainError::unavailable(format!("enqueueing the job: {error}")))
    }
}
