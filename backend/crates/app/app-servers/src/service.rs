//! `ServerService`: who may act on a server, and creating one.

use std::collections::BTreeSet;
use std::sync::Arc;

use domain_nodes::{NodeGateway, NodeRepository, NodeStatus};
use domain_servers::job::{Job, JobQueue};
use domain_servers::{
    PowerAction, PowerActionRecord, Server, ServerKind, ServerOwner, ServerRepository, ServerSpec,
    ServerStatus,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, OrganizationId, ServerId, UserId};

/// The identity acting on a server.
///
/// The HTTP layer derives it from the verified session; nothing in this service
/// trusts a client-supplied owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actor {
    /// The authenticated user.
    pub user_id: UserId,
    /// Whether that user administers the installation.
    pub is_admin: bool,
    /// Organizations the user belongs to, with their role.
    pub organizations: Vec<(OrganizationId, domain_organizations::MemberRole)>,
    /// Nodes the user's node-restricted roles allow, or `None` when
    /// unrestricted.
    pub allowed_nodes: Option<BTreeSet<NodeId>>,
}

impl Actor {
    /// Whether the actor may act on a server owned by `owner`.
    #[must_use]
    pub fn may_act_on(&self, owner: ServerOwner) -> bool {
        self.is_admin
            || match owner {
                ServerOwner::User(id) => self.user_id == id,
                ServerOwner::Organization(id) => self.is_organization_member(id),
            }
    }

    /// Whether the actor may manage an organization's resources: a member for
    /// access, an owner or admin for transfers.
    #[must_use]
    pub fn may_manage_organization(&self, organization: OrganizationId) -> bool {
        self.is_admin
            || self.organizations.iter().any(|(id, role)| {
                *id == organization
                    && matches!(
                        role,
                        domain_organizations::MemberRole::Owner
                            | domain_organizations::MemberRole::Admin
                    )
            })
    }

    /// Whether the actor belongs to `organization`, in any role.
    #[must_use]
    pub fn is_organization_member(&self, organization: OrganizationId) -> bool {
        self.organizations.iter().any(|(id, _)| *id == organization)
    }

    /// The organizations the actor belongs to, for listing their servers.
    #[must_use]
    pub fn organization_ids(&self) -> Vec<OrganizationId> {
        self.organizations.iter().map(|(id, _)| *id).collect()
    }

    /// Whether the actor's node-restricted roles allow acting on `node`.
    #[must_use]
    pub fn may_access_node(&self, node: NodeId) -> bool {
        self.allowed_nodes
            .as_ref()
            .is_none_or(|allowed| allowed.contains(&node))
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

        if !actor.may_act_on(server.owner()) || !actor.may_access_node(server.node_id()) {
            return Err(DomainError::not_found("server"));
        }

        Ok(server)
    }

    /// The servers the actor may see: their own, the servers of organizations
    /// they belong to, or every server for an administrator.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list(&self, actor: Actor) -> Result<Vec<Server>, DomainError> {
        let servers = if actor.is_admin {
            self.servers.list().await?
        } else {
            let mut servers = self.servers.list_by_owner(actor.user_id).await?;
            for organization in actor.organization_ids() {
                servers.extend(self.servers.list_by_organization(organization).await?);
            }
            servers
        };
        Ok(servers
            .into_iter()
            .filter(|server| actor.may_access_node(server.node_id()))
            .collect())
    }

    /// Every server, for an administrator's filtered listing.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for a non-administrator and
    /// propagates storage failures.
    pub async fn list_admin(
        &self,
        actor: Actor,
        owner: Option<UserId>,
        organization: Option<OrganizationId>,
    ) -> Result<Vec<Server>, DomainError> {
        if !actor.is_admin {
            return Err(DomainError::Forbidden);
        }
        let servers = self.servers.list().await?;
        Ok(servers
            .into_iter()
            .filter(|server| actor.may_access_node(server.node_id()))
            .filter(|server| match (owner, organization) {
                (Some(owner), _) => server.owner() == ServerOwner::User(owner),
                (None, Some(org)) => server.owner() == ServerOwner::Organization(org),
                (None, None) => true,
            })
            .collect())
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
        if !actor.may_access_node(node.id()) {
            return Err(DomainError::not_found("node"));
        }

        if node.status() != NodeStatus::Online {
            return Err(DomainError::conflict(format!(
                "the node is {}",
                node.status()
            )));
        }

        let server = Server::new(
            ServerId::new(),
            ServerOwner::User(actor.user_id),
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
        let server = self.get(actor.clone(), id).await?;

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

    /// Hand a server to a new owner.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for a server the actor may not see,
    /// [`DomainError::Forbidden`] when the actor may not transfer it or may
    /// not hand it to the target, and [`DomainError::Conflict`] when the
    /// server is being deleted.
    pub async fn transfer(
        &self,
        actor: Actor,
        id: ServerId,
        new_owner: ServerOwner,
    ) -> Result<Server, DomainError> {
        let mut server = self.get(actor.clone(), id).await?;
        let allowed_target = match new_owner {
            ServerOwner::User(target) => actor.is_admin || target == actor.user_id,
            ServerOwner::Organization(organization) => actor.may_manage_organization(organization),
        };
        if !allowed_target {
            return Err(DomainError::Forbidden);
        }
        if server.status() == ServerStatus::Deleting {
            return Err(DomainError::conflict(
                "a deleting server cannot be transferred",
            ));
        }
        if server.owner() == new_owner {
            return Ok(server);
        }

        server.transfer_owner(new_owner);
        self.servers.update(&server).await?;
        Ok(server)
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
