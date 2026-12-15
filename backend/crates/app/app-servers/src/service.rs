//! `ServerService`: who may act on a server, and creating one.

use std::sync::Arc;

use domain_nodes::{NodeGateway, NodeRepository, NodeStatus};
use domain_servers::job::{Job, JobQueue};
use domain_servers::{
    PowerAction, PowerActionRecord, Server, ServerKind, ServerRepository, ServerSpec, ServerStatus,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};

/// The identity acting on a server.
///
/// The HTTP layer derives it from the verified session; nothing in this service
/// trusts a client-supplied owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Actor {
    /// The authenticated user.
    pub user_id: UserId,
    /// Whether that user administers the installation.
    pub is_admin: bool,
}

impl Actor {
    /// Whether the actor may act on a server owned by `owner`.
    #[must_use]
    pub fn may_act_on(&self, owner: UserId) -> bool {
        self.is_admin || self.user_id == owner
    }
}

/// What a user supplies to create a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewServer {
    /// The node to place it on.
    pub node_id: NodeId,
    /// The operator-facing name.
    pub name: String,
    /// VM, container or game server.
    pub kind: ServerKind,
    /// Cores, memory, disk and image.
    pub spec: ServerSpec,
}

/// Server use cases: reading, creating, powering, deleting.
pub struct ServerService {
    servers: Arc<dyn ServerRepository>,
    nodes: Arc<dyn NodeRepository>,
    jobs: Arc<dyn JobQueue>,
    gateway: Arc<dyn NodeGateway>,
}

impl ServerService {
    /// Build the service over its ports.
    #[must_use]
    pub fn new(
        servers: Arc<dyn ServerRepository>,
        nodes: Arc<dyn NodeRepository>,
        jobs: Arc<dyn JobQueue>,
        gateway: Arc<dyn NodeGateway>,
    ) -> Self {
        Self {
            servers,
            nodes,
            jobs,
            gateway,
        }
    }

    /// The server repository behind this service.
    #[must_use]
    pub fn servers(&self) -> &dyn ServerRepository {
        self.servers.as_ref()
    }

    /// The gateway this service hands to the worker's handlers.
    ///
    /// The composition root builds both services over one gateway, so the panel
    /// and the worker reach a node through the same pool.
    #[must_use]
    pub fn gateway(&self) -> Arc<dyn NodeGateway> {
        Arc::clone(&self.gateway)
    }

    /// Read a server the actor may see.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for a missing server *and* for one the
    /// actor may not see, so a stranger cannot learn it exists.
    pub async fn get(&self, actor: Actor, id: ServerId) -> Result<Server, DomainError> {
        let server = self
            .servers
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;

        if !actor.may_act_on(server.owner_id()) {
            return Err(DomainError::not_found("server"));
        }

        Ok(server)
    }

    /// The servers the actor may see: their own, or every server for an
    /// administrator.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list(&self, actor: Actor) -> Result<Vec<Server>, DomainError> {
        if actor.is_admin {
            self.servers.list().await
        } else {
            self.servers.list_by_owner(actor.user_id).await
        }
    }

    /// Create a server on a live node and enqueue its provisioning.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node,
    /// [`DomainError::Conflict`] when the node is not online, and
    /// [`DomainError::Validation`] for a name or spec the domain rejects.
    pub async fn create(&self, actor: Actor, new: NewServer) -> Result<Server, DomainError> {
        let node = self
            .nodes
            .find_by_id(new.node_id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;

        if node.status() != NodeStatus::Online {
            return Err(DomainError::conflict(format!(
                "the node is {}",
                node.status()
            )));
        }

        let server = Server::new(
            ServerId::new(),
            actor.user_id,
            new.node_id,
            new.name,
            new.kind,
            new.spec,
        )?;

        self.servers.create(&server).await?;
        self.jobs
            .enqueue(Job::Provision {
                server: server.clone(),
            })
            .await?;

        Ok(server)
    }

    /// Request a power action, recording it and enqueueing the work.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for a server the actor may not see and
    /// [`DomainError::Conflict`] when the server is not running (for stop and
    /// restart) or not stopped (for start).
    pub async fn power(
        &self,
        actor: Actor,
        id: ServerId,
        action: PowerAction,
    ) -> Result<PowerActionRecord, DomainError> {
        let server = self.get(actor, id).await?;

        // The state machine decides, not this service: asking the domain keeps
        // the rule in one place, and the record is only written once it agrees.
        let mut probe = server.clone();
        match action {
            PowerAction::Start => probe.mark_running()?,
            PowerAction::Stop | PowerAction::Kill => probe.mark_stopped()?,
            PowerAction::Restart => {
                probe.mark_stopped()?;
                probe.mark_running()?;
            }
        }

        let record = PowerActionRecord::requested(id, actor.user_id, action);
        self.servers.record_power_action(&record).await?;
        self.jobs
            .enqueue(Job::Power {
                server_id: id,
                action,
            })
            .await?;

        Ok(record)
    }

    /// Request deletion, which marks the server and enqueues the work.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for a server the actor may not see and
    /// [`DomainError::Conflict`] when it is already being deleted.
    pub async fn delete(&self, actor: Actor, id: ServerId) -> Result<(), DomainError> {
        let mut server = self.get(actor, id).await?;

        server.mark_deleting()?;
        self.servers.update(&server).await?;
        self.jobs.enqueue(Job::Delete { server_id: id }).await
    }

    /// The power-action history of a server the actor may see.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for a server the actor may not see.
    pub async fn power_history(
        &self,
        actor: Actor,
        id: ServerId,
    ) -> Result<Vec<PowerActionRecord>, DomainError> {
        self.get(actor, id).await?;

        self.servers.list_power_actions(id).await
    }

    /// Whether a server is still being worked on, which the HTTP layer uses to
    /// answer with a state the user can watch.
    #[must_use]
    pub fn is_settling(status: ServerStatus) -> bool {
        matches!(status, ServerStatus::Provisioning | ServerStatus::Deleting)
    }
}
