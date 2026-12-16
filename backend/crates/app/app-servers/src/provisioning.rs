//! `ProvisioningService`: the handlers the worker runs.
//!
//! Every handler is state-driven and idempotent: it reads the server, decides
//! from the record what still has to happen, and writes the outcome. A job that
//! arrives twice finds the work done and does nothing, which is what makes a
//! retried job safe.

use std::sync::Arc;

use domain_nodes::NodeGateway;
use domain_nodes::gateway::{InstanceRequest, PowerAction as NodePowerAction};
use domain_servers::job::Job;
use domain_servers::{PowerAction, Server, ServerRepository, ServerStatus};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::ServerId;

/// The instance a node is asked to create, from the panel's own record.
fn instance_request(server: &Server) -> InstanceRequest {
    InstanceRequest {
        kind: server.kind().as_str().to_owned(),
        cores: server.spec().cores(),
        memory_mb: server.spec().memory_mb(),
        disk_gb: server.spec().disk_gb(),
        image: server.spec().image().to_owned(),
    }
}

/// The node-side action for a panel action.
///
/// `Kill` and `Stop` both stop the instance; the panel keeps them apart in its
/// history, the node does not need to.
fn node_action(action: PowerAction) -> NodePowerAction {
    match action {
        PowerAction::Start => NodePowerAction::Start,
        PowerAction::Stop | PowerAction::Kill => NodePowerAction::Stop,
        PowerAction::Restart => NodePowerAction::Restart,
    }
}

/// Runs the work a job describes against the node that hosts the server.
pub struct ProvisioningService {
    servers: Arc<dyn ServerRepository>,
    gateway: Arc<dyn NodeGateway>,
}

impl ProvisioningService {
    /// Build the service over its ports.
    #[must_use]
    pub fn new(servers: Arc<dyn ServerRepository>, gateway: Arc<dyn NodeGateway>) -> Self {
        Self { servers, gateway }
    }

    /// Execute one job.
    ///
    /// # Errors
    ///
    /// Propagates storage failures. A node failure is recorded on the server and
    /// reported as `Ok`, because the job did what it could: the server now says
    /// what went wrong.
    pub async fn run(&self, job: Job) -> Result<(), DomainError> {
        match job {
            Job::Provision { server } => self.provision(server).await,
            Job::Delete { server_id } => self.delete(server_id).await,
            Job::Power { server_id, action } => self.power(server_id, action).await,
        }
    }

    /// Drive a server to `running`, or to `error` with the reason.
    async fn provision(&self, server: Server) -> Result<(), DomainError> {
        let Some(mut stored) = self.servers.find_by_id(server.id()).await? else {
            // The record was removed while the job was queued; nothing to do.
            return Ok(());
        };

        // Idempotence: a retried job finds the work done.
        if stored.status() != ServerStatus::Provisioning {
            return Ok(());
        }

        let external = match self
            .gateway
            .create_instance(stored.node_id(), &instance_request(&stored))
            .await
        {
            Ok(external) => external,
            Err(error) => {
                stored.mark_failed(error.to_string());
                self.servers.update(&stored).await?;
                return Ok(());
            }
        };

        stored.set_provider_id(Some(external.clone()));
        if let Err(error) = stored.mark_running() {
            stored.mark_failed(error.to_string());
        }
        self.servers.update(&stored).await
    }

    /// Remove a server from its node and then from the panel.
    async fn delete(&self, id: ServerId) -> Result<(), DomainError> {
        let Some(mut stored) = self.servers.find_by_id(id).await? else {
            return Ok(());
        };

        if stored.status() != ServerStatus::Deleting {
            return Ok(());
        }

        if let Some(provider_id) = stored.provider_id()
            && let Err(error) = self
                .gateway
                .delete_instance(stored.node_id(), provider_id)
                .await
        {
            stored.mark_failed(error.to_string());
            self.servers.update(&stored).await?;
            return Ok(());
        }

        self.servers.delete(id).await
    }

    /// Apply a power action and leave the server in the state it produced.
    async fn power(&self, id: ServerId, action: PowerAction) -> Result<(), DomainError> {
        let Some(mut stored) = self.servers.find_by_id(id).await? else {
            return Ok(());
        };

        let Some(provider_id) = stored.provider_id().map(ToOwned::to_owned) else {
            stored.mark_failed("the server has no instance on its node");
            self.servers.update(&stored).await?;
            return Ok(());
        };

        let outcome = self
            .gateway
            .power_instance(stored.node_id(), &provider_id, node_action(action))
            .await;

        match outcome {
            Ok(()) => {
                let transition = match action {
                    PowerAction::Start | PowerAction::Restart => stored.mark_running(),
                    PowerAction::Stop | PowerAction::Kill => stored.mark_stopped(),
                };

                if let Err(error) = transition {
                    stored.mark_failed(error.to_string());
                }
            }
            Err(error) => stored.mark_failed(error.to_string()),
        }

        self.servers.update(&stored).await?;
        self.close_power_record(id, action).await
    }

    /// Close the pending power record with the outcome the node produced.
    async fn close_power_record(
        &self,
        id: ServerId,
        action: PowerAction,
    ) -> Result<(), DomainError> {
        let server = self.servers.find_by_id(id).await?;
        let Some(server) = server else {
            return Ok(());
        };

        let pending = self
            .servers
            .list_power_actions(id)
            .await?
            .into_iter()
            .rev()
            .find(|record| {
                record.action() == action
                    && record.status() == domain_servers::PowerActionStatus::Requested
            });
        let Some(mut outcome) = pending else {
            return Ok(());
        };
        match server.status() {
            ServerStatus::Error => outcome.fail(
                server
                    .error_reason()
                    .unwrap_or("the node refused the action")
                    .to_owned(),
            ),
            _ => outcome.complete(),
        }

        self.servers
            .complete_power_action(id, action, &outcome)
            .await?;

        Ok(())
    }
}
