//! The job queue port: what the panel enqueues and the worker executes.
//!
//! Creating, deleting and powering a server all return to the caller before the
//! node has done anything; the work goes through this port so the HTTP layer
//! never talks to an agent.

use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ScheduleId, ServerId, TransferId, UserId};
use serde::{Deserialize, Serialize};

use crate::power::PowerAction;
use crate::server::Server;

/// Work the worker performs against a node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[expect(
    clippy::large_enum_variant,
    reason = "Provision carries the whole server and callers construct it directly"
)]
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
    /// Reinstall a server's OS from a template.
    Rebuild {
        /// The server being rebuilt.
        server_id: ServerId,
        /// The OS template name to install.
        template: String,
        /// The new root password.
        root_password: String,
        /// The optional new hostname.
        hostname: Option<String>,
    },
    /// Resize a server's resources.
    Resize {
        /// The server being resized.
        server_id: ServerId,
        /// The target resource spec.
        spec: crate::spec::ServerSpec,
    },
    /// Migrate a server to another node.
    Migrate {
        /// The server being moved.
        server_id: ServerId,
        /// Whether the instance stays running during the move.
        live: bool,
    },
    /// Restore a server from a backup.
    Restore {
        /// The server being restored.
        server_id: ServerId,
        /// The backup record to mark restored on success, when known.
        backup_id: Option<uuid::Uuid>,
        /// The backup archive to restore.
        archive: String,
    },
    /// Install a control panel or application inside a server.
    InstallApplication {
        /// The server to install on.
        server_id: ServerId,
        /// The installer slug.
        installer: String,
        /// The shell command the node runs.
        command: String,
    },
    /// Run a schedule's tasks immediately, regardless of its active flag.
    RunSchedule {
        /// The schedule to run.
        schedule_id: ScheduleId,
    },
    /// Recover interrupted work after a node restart.
    NodeReset {
        /// The node that restarted.
        node_id: leaf_kernel::id::NodeId,
    },
    /// Run a hosted backup on its node.
    Backup {
        /// The backup record to run.
        backup_id: uuid::Uuid,
    },
    /// Restore a hosted backup into its server.
    RestoreHosted {
        /// The restore record to run.
        restore_id: uuid::Uuid,
        /// The user who requested the restore, for activity records.
        actor: UserId,
    },
    /// Ask the source node to start moving a server.
    Transfer {
        /// The transfer record to dispatch.
        transfer_id: TransferId,
    },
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
        crate::owner::ServerOwner::User(UserId::new()),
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
        Job::Rebuild {
            server_id: ServerId::new(),
            template: "alpine-3.22".to_owned(),
            root_password: "s3cret-pass".to_owned(),
            hostname: Some("web-1".to_owned()),
        },
        Job::Resize {
            server_id: ServerId::new(),
            spec: server().spec().clone(),
        },
        Job::Migrate {
            server_id: ServerId::new(),
            live: true,
        },
        Job::Restore {
            server_id: ServerId::new(),
            backup_id: Some(uuid::Uuid::now_v7()),
            archive: "/backups/s1.tar.zst".to_owned(),
        },
        Job::InstallApplication {
            server_id: ServerId::new(),
            installer: "cpanel".to_owned(),
            command: "sh install.sh".to_owned(),
        },
        Job::RunSchedule {
            schedule_id: ScheduleId::new(),
        },
        Job::NodeReset {
            node_id: leaf_kernel::id::NodeId::new(),
        },
        Job::Backup {
            backup_id: uuid::Uuid::now_v7(),
        },
        Job::RestoreHosted {
            restore_id: uuid::Uuid::now_v7(),
            actor: UserId::new(),
        },
        Job::Transfer {
            transfer_id: TransferId::new(),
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
