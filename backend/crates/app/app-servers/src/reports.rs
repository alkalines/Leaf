//! Node-reported install, archive, reset, and container status handling.
//!
//! A node reports these outcomes over the authenticated node channel. Every
//! report is scoped to the reporting node: a server owned by another node is
//! ignored and acknowledged, never mutated.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use domain_audit::{AuditContext, AuditEvent, AuditSink, AuditSubject};
use domain_backups::{RestoreRepository, RestoreStatus};
use domain_servers::job::{Job, JobQueue};
use domain_servers::{Server, ServerRepository, ServerStatus};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId};

/// How long a daemon-reported container status stays authoritative, in seconds.
pub const REPORTED_STATUS_FRESHNESS_SECS: i64 = 30;

/// Applies node-reported server state through the panel's own ports.
pub struct NodeReportService {
    servers: Arc<dyn ServerRepository>,
    restores: Arc<dyn RestoreRepository>,
    jobs: Arc<dyn JobQueue>,
    audit: Arc<dyn AuditSink>,
    clock: Arc<dyn Clock>,
    reported: Mutex<BTreeMap<ServerId, (ServerStatus, jiff::Timestamp)>>,
}

impl NodeReportService {
    /// Build the report service over its ports.
    #[must_use]
    pub fn new(
        servers: Arc<dyn ServerRepository>,
        restores: Arc<dyn RestoreRepository>,
        jobs: Arc<dyn JobQueue>,
        audit: Arc<dyn AuditSink>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            servers,
            restores,
            jobs,
            audit,
            clock,
            reported: Mutex::new(BTreeMap::new()),
        }
    }

    /// The status the panel reports for a server: a fresh daemon report wins
    /// over the stored state and a stale one is discarded.
    #[must_use]
    pub fn effective_status(&self, server: &Server) -> ServerStatus {
        let now = self.clock.now();
        let reported = self.reported.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((status, at)) = reported.get(&server.id())
            && *at + jiff::SignedDuration::from_secs(REPORTED_STATUS_FRESHNESS_SECS) >= now
        {
            return *status;
        }
        server.status()
    }

    /// Record a container status a node reported for one of its servers.
    ///
    /// A report for a server the node does not own is ignored.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn report_container_status(
        &self,
        node: NodeId,
        id: ServerId,
        status: ServerStatus,
    ) -> Result<(), DomainError> {
        if self.owned_server(node, id).await?.is_none() {
            return Ok(());
        }
        let now = self.clock.now();
        self.reported
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id, (status, now));
        Ok(())
    }

    /// Apply a node's install or reinstall completion report.
    ///
    /// A report for a server the node does not own is ignored. A repeated
    /// report for a server no longer installing only refreshes the installed
    /// flag and does not append another audit entry.
    ///
    /// # Errors
    ///
    /// Propagates storage and queue failures.
    pub async fn report_install(
        &self,
        node: NodeId,
        id: ServerId,
        successful: bool,
        reinstall: bool,
    ) -> Result<(), DomainError> {
        let Some(mut server) = self.owned_server(node, id).await? else {
            return Ok(());
        };
        let now = self.clock.now();
        if successful {
            let was_installing = server.status() == ServerStatus::Installing;
            if was_installing {
                server.finish_install()?;
            }
            server.set_installed(true, now);
            self.servers.update(&server).await?;
            if was_installing {
                let event = if reinstall {
                    AuditEvent::ServerReinstallComplete
                } else {
                    AuditEvent::ServerInstallComplete
                };
                let draft = AuditContext::system("node", None)
                    .activity(event, now)
                    .with_server(id)
                    .with_subject(AuditSubject::server(id, Some(server.name().to_owned())))
                    .with_properties(serde_json::json!({ "reinstall": reinstall }));
                self.audit.append_activity(&draft).await?;
                self.start_pending_restore(&mut server).await?;
            }
        } else if server.status() == ServerStatus::Installing {
            let _ = server.fail_install_marked(reinstall, "the node reported a failed install");
            self.servers.update(&server).await?;
            let draft = AuditContext::system("node", None)
                .activity(AuditEvent::ServerInstallFail, now)
                .with_server(id)
                .with_subject(AuditSubject::server(id, Some(server.name().to_owned())))
                .with_properties(serde_json::json!({ "reinstall": reinstall }));
            self.audit.append_activity(&draft).await?;
        }
        Ok(())
    }

    /// Record a node's archive report.
    ///
    /// A report for a server the node does not own is ignored.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn report_archive(
        &self,
        node: NodeId,
        id: ServerId,
        successful: bool,
    ) -> Result<(), DomainError> {
        if self.owned_server(node, id).await?.is_none() {
            return Ok(());
        }
        let draft = AuditContext::system("node", None)
            .activity(AuditEvent::ServerArchive, self.clock.now())
            .with_server(id)
            .with_properties(serde_json::json!({ "successful": successful }));
        self.audit.append_activity(&draft).await.map(|_| ())
    }

    /// Clear transient states for a node's servers after the node restarted.
    ///
    /// Installing servers return to their prior state, restoring servers fail
    /// their restore with the node-restart reason and return to their prior
    /// state, and every in-progress restore record for the node is failed.
    /// Suspended and failed install states remain.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn reset_node(&self, node: NodeId) -> Result<(), DomainError> {
        let now = self.clock.now();
        for mut server in self.servers.list_by_node(node).await? {
            let mut changed = false;
            match server.status() {
                ServerStatus::Installing => {
                    if server.finish_install().is_ok() {
                        changed = true;
                    }
                }
                ServerStatus::RestoringBackup => {
                    changed = server
                        .fail_restore("the node restarted during the restore")
                        .is_ok();
                }
                _ => {}
            }
            if changed {
                self.servers.update(&server).await?;
            }
            for mut restore in self.restores.list_by_server(server.id()).await? {
                if restore.is_in_progress() {
                    let _ = restore.fail("the node restarted during the restore", now);
                    self.restores.update(&restore).await?;
                }
            }
        }
        Ok(())
    }

    async fn owned_server(
        &self,
        node: NodeId,
        id: ServerId,
    ) -> Result<Option<Server>, DomainError> {
        let Some(server) = self.servers.find_by_id(id).await? else {
            return Ok(None);
        };
        if server.node_id() != node {
            return Ok(None);
        }
        Ok(Some(server))
    }

    /// Start the server's pending restore, if it has one, after an install.
    async fn start_pending_restore(&self, server: &mut Server) -> Result<(), DomainError> {
        let Some(mut restore) = self
            .restores
            .list_by_server(server.id())
            .await?
            .into_iter()
            .rev()
            .find(|record| record.status() == RestoreStatus::Pending)
        else {
            return Ok(());
        };
        let now = self.clock.now();
        if let Err(error) = server.begin_restore() {
            let _ = restore.fail(error.to_string(), now);
            let _ = self.restores.update(&restore).await;
            return Err(error);
        }
        restore.start(now)?;
        self.restores.update(&restore).await?;
        self.servers.update(server).await?;
        let job = Job::Restore {
            server_id: server.id(),
            backup_id: restore.backup_id().map(|id| id.as_uuid()),
            archive: restore.archive().unwrap_or_default().to_owned(),
        };
        if let Err(error) = self.jobs.enqueue(job).await {
            let reason = error.to_string();
            let _ = server.fail_restore(reason.clone());
            let _ = self.servers.update(server).await;
            let _ = restore.fail(reason, now);
            let _ = self.restores.update(&restore).await;
            return Err(error);
        }
        Ok(())
    }
}
