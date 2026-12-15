//! The job queue port: what the panel enqueues and the worker executes.
//!
//! Creating, deleting and powering a server all return to the caller before the
//! node has done anything; the work goes through this port so the HTTP layer
//! never talks to an agent.

use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::ServerId;
use serde::{Deserialize, Serialize};

use crate::server::Server;

/// Work the worker performs against a node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Job {
    /// Create the instance on its node and drive it to `running`.
    Provision {
        /// The server to create, with the spec and image to use.
        server: Server,
    },
    /// Remove the instance from its node.
    Delete {
        /// The server being removed.
        server_id: ServerId,
    },
    /// Change the power state of an existing instance.
    Power {
        /// The server whose power changes.
        server_id: ServerId,
        /// What to do to it.
        action: PowerAction,
    },
}

/// The power operations a user can request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PowerAction {
    /// Power on.
    Start,
    /// Power off, waiting for the instance to shut down.
    Stop,
    /// Reboot.
    Restart,
    /// Power off immediately.
    Kill,
}

/// Where the panel hands work to the worker.
#[async_trait]
pub trait JobQueue: Send + Sync {
    /// Enqueue one job for execution.
    async fn enqueue(&self, job: Job) -> Result<(), DomainError>;
}

/// Run the [`JobQueue`] contract against one implementation.
pub async fn run_contract(build: impl Fn() -> Arc<dyn JobQueue>) {
    enqueues_a_job(build().as_ref()).await;
    enqueues_every_job_shape(build().as_ref()).await;
}

fn server() -> Server {
    use leaf_kernel::id::{NodeId, UserId};

    use crate::kind::ServerKind;
    use crate::spec::ServerSpec;

    let spec = ServerSpec::builder()
        .cores(1)
        .memory_mb(512)
        .disk_gb(5)
        .image("images:alpine/3.22")
        .build()
        .expect("the suite only builds valid specs");

    Server::new(
        ServerId::new(),
        UserId::new(),
        NodeId::new(),
        "job-target".to_owned(),
        ServerKind::Container,
        spec,
    )
    .expect("the suite only builds valid servers")
}

async fn enqueues_a_job(queue: &dyn JobQueue) {
    queue
        .enqueue(Job::Delete {
            server_id: ServerId::new(),
        })
        .await
        .expect("the queue accepts a job");
}

async fn enqueues_every_job_shape(queue: &dyn JobQueue) {
    let jobs = [
        Job::Provision { server: server() },
        Job::Delete {
            server_id: ServerId::new(),
        },
        Job::Power {
            server_id: ServerId::new(),
            action: PowerAction::Restart,
        },
    ];

    for job in jobs {
        queue
            .enqueue(job)
            .await
            .expect("the queue accepts every job shape");
    }
}

#[cfg(feature = "fakes")]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::FakeJobQueue;

    #[tokio::test]
    async fn fake_queue_honours_the_contract() {
        run_contract(|| Arc::new(FakeJobQueue::default())).await;
    }

    #[tokio::test]
    async fn fake_queue_keeps_what_it_was_given() {
        let queue = FakeJobQueue::default();
        let job = Job::Power {
            server_id: ServerId::new(),
            action: PowerAction::Stop,
        };

        queue.enqueue(job.clone()).await.expect("enqueue succeeds");

        assert_eq!(queue.enqueued(), vec![job]);
    }
}
