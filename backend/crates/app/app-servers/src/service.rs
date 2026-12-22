//! `ServerService`: who may act on a server, and creating one.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use domain_access::{ServerAccess, ServerPermission};
use domain_audit::{
    AuditContext, AuditDraft, AuditEvent, AuditOutcome, AuditSink, AuditSubject, FieldChange,
};
use domain_backups::{
    BackupId, BackupRepository, RestoreId, RestoreRecord, RestoreRepository, RestoreStatus,
};
use domain_nodes::{NodeGateway, NodeRepository, NodeStatus};
use domain_platform::{EmailTemplateKind, TemplateMailer};
use domain_servers::job::{Job, JobQueue};
use domain_servers::{
    PowerAction, PowerActionRecord, Server, ServerAddressAllocator, ServerConfiguration,
    ServerKind, ServerOwner, ServerRepository, ServerSpec, ServerStatus,
};
use leaf_kernel::clock::{Clock, SystemClock};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ApiKeyId, NodeId, OrganizationId, ServerId, UserId};
use serde_json::json;

/// How long a daemon-reported container status stays authoritative, in seconds.
pub const REPORTED_STATUS_FRESHNESS_SECS: i64 = 30;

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
    /// The resolved server access when the request targets one server.
    pub server_access: Option<ServerAccess>,
    /// The API key the request came through, when any.
    pub access_token: Option<ApiKeyId>,
    /// The audit context for actions this actor performs.
    pub audit: AuditContext,
}

impl Actor {
    /// Attach the resolved access for the server this request targets, so
    /// service checks accept a subuser holding the required permission.
    #[must_use]
    pub fn with_server_access(mut self, access: ServerAccess) -> Self {
        self.server_access = Some(access);
        self
    }

    /// Whether the actor may act on a server owned by `owner`.
    #[must_use]
    pub fn may_act_on(&self, owner: ServerOwner) -> bool {
        self.is_admin
            || match owner {
                ServerOwner::User(id) => self.user_id == id,
                ServerOwner::Organization(id) => self.is_organization_member(id),
            }
    }

    /// Require a server permission when an access grant is attached.
    ///
    /// Background callers build the actor without a grant and keep their
    /// existing ownership checks.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the attached access lacks the
    /// permission.
    pub fn require_server_permission(
        &self,
        permission: ServerPermission,
    ) -> Result<(), DomainError> {
        match &self.server_access {
            Some(access) => access.require(permission),
            None => Ok(()),
        }
    }

    /// Require full ownership or administration when an access grant is
    /// attached.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the attached access is not the
    /// owner's or an administrator's.
    pub fn require_full_access(&self) -> Result<(), DomainError> {
        match &self.server_access {
            Some(access) if !access.holds_all_permissions() => Err(DomainError::Forbidden),
            _ => Ok(()),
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
    /// The free allocation to bind, when chosen.
    pub allocation_id: Option<leaf_kernel::id::AllocationId>,
    /// The operator-facing name.
    pub name: String,
    /// VM, container or game server.
    pub kind: ServerKind,
    /// Cores, memory, disk and image.
    pub spec: ServerSpec,
    /// The guest hostname, when set at creation.
    pub hostname: Option<String>,
    /// The organization that owns the server, when not the caller.
    pub organization_id: Option<OrganizationId>,
    /// The OS template the server is created from, when any.
    pub template_id: Option<uuid::Uuid>,
    /// The ISO the server is created from, when any.
    pub iso_id: Option<uuid::Uuid>,
    /// The plan the server is placed on, when any.
    pub plan_id: Option<uuid::Uuid>,
    /// The OS reinstall limit taken from the plan; zero means unlimited.
    pub reinstall_limit: u32,
    /// The monthly bandwidth allowance from the plan, in gigabytes; zero
    /// means unmetered.
    pub bandwidth_gb: u64,
    /// Whether the server also requests an IPv6 address.
    pub ipv6: bool,
    /// Resource limits applied to the instance.
    pub resource_limits: domain_servers::ResourceLimits,
    /// The egg the server uses, when it is a game server.
    pub egg_id: Option<leaf_kernel::id::EggId>,
    /// The selected startup command, when any.
    pub startup: Option<String>,
    /// Initial values of the egg's variables.
    pub egg_variables: std::collections::BTreeMap<String, String>,
    /// Feature quotas the server carries.
    pub feature_limits: domain_servers::FeatureLimits,
    /// The Incus pool an administrator chose for the root disk, when any.
    pub pool: Option<String>,
    /// The storage location an administrator chose for game data, when any.
    pub location: Option<String>,
}

/// What an administrator supplies to create a server from an exported
/// configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewServerFromConfiguration {
    /// The node to place the new server on.
    pub node_id: NodeId,
    /// A name overriding the configuration's own name, when given.
    pub name: Option<String>,
    /// The exported configuration document.
    pub configuration: ServerConfiguration,
}

/// What an administrator supplies to create a server from a backup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewServerFromBackup {
    /// The node to place the new server on.
    pub node_id: NodeId,
    /// A name overriding the backup configuration's name, when given.
    pub name: Option<String>,
    /// The successful backup to restore into the new server.
    pub backup_id: BackupId,
}

/// The owner a created server gets: the caller's organization when named and
/// manageable, otherwise the caller.
fn owner_for_creation(
    actor: &Actor,
    organization: Option<OrganizationId>,
) -> Result<ServerOwner, DomainError> {
    match organization {
        Some(organization) => {
            if !actor.may_manage_organization(organization) {
                return Err(DomainError::Forbidden);
            }
            Ok(ServerOwner::Organization(organization))
        }
        None => Ok(ServerOwner::User(actor.user_id)),
    }
}

/// Server use cases: reading, creating, powering, deleting.
pub struct ServerService {
    pub(crate) servers: Arc<dyn ServerRepository>,
    pub(crate) nodes: Arc<dyn NodeRepository>,
    pub(crate) jobs: Arc<dyn JobQueue>,
    pub(crate) backups: Arc<dyn BackupRepository>,
    pub(crate) restores: Arc<dyn RestoreRepository>,
    pub(crate) gateway: Arc<dyn NodeGateway>,
    pub(crate) console_sessions: Arc<dyn domain_servers::ConsoleSessionRepository>,
    pub(crate) cipher: Arc<dyn leaf_kernel::cipher::SecretCipher>,
    pub(crate) addresses: Arc<dyn ServerAddressAllocator>,
    pub(crate) plans: Arc<dyn domain_platform::VpsPlanRepository>,
    pub(crate) volumes: Arc<dyn domain_storage::VolumeRepository>,
    pub(crate) vpcs: Arc<dyn domain_networking::VpcRepository>,
    pub(crate) passthrough: Arc<dyn domain_platform::PassthroughDeviceRepository>,
    pub(crate) audit: Arc<dyn AuditSink>,
    pub(crate) tasks: Arc<dyn domain_operations::TaskRepository>,
    pub(crate) databases: Arc<app_databases::DatabaseService>,
    pub(crate) clock: Arc<dyn Clock>,
    template_mailer: Option<Arc<dyn TemplateMailer>>,
    /// The latest container status a node reported, with its arrival instant.
    reported: std::sync::Mutex<BTreeMap<ServerId, (ServerStatus, jiff::Timestamp)>>,
    /// One admission gate per destination node, so capacity checks and the
    /// reservation write serialize against overlapping migrations.
    migration_gates:
        std::sync::Mutex<std::collections::BTreeMap<NodeId, Arc<tokio::sync::Mutex<()>>>>,
    /// Recent console output per server, replayed when a console connects.
    pub(crate) scrollback: std::sync::Mutex<crate::scrollback::ConsoleScrollback>,
}

impl ServerService {
    /// Build the service over its ports.
    #[expect(
        clippy::too_many_arguments,
        reason = "the server service composes its repositories, queue, gateway, and cipher in one place"
    )]
    #[must_use]
    pub fn new(
        servers: Arc<dyn ServerRepository>,
        nodes: Arc<dyn NodeRepository>,
        jobs: Arc<dyn JobQueue>,
        gateway: Arc<dyn NodeGateway>,
        console_sessions: Arc<dyn domain_servers::ConsoleSessionRepository>,
        cipher: Arc<dyn leaf_kernel::cipher::SecretCipher>,
        addresses: Arc<dyn ServerAddressAllocator>,
        plans: Arc<dyn domain_platform::VpsPlanRepository>,
        volumes: Arc<dyn domain_storage::VolumeRepository>,
        vpcs: Arc<dyn domain_networking::VpcRepository>,
        passthrough: Arc<dyn domain_platform::PassthroughDeviceRepository>,
        audit: Arc<dyn AuditSink>,
        backups: Arc<dyn BackupRepository>,
        restores: Arc<dyn RestoreRepository>,
        databases: Arc<app_databases::DatabaseService>,
        tasks: Arc<dyn domain_operations::TaskRepository>,
    ) -> Self {
        Self {
            servers,
            nodes,
            jobs,
            backups,
            restores,
            gateway,
            console_sessions,
            cipher,
            addresses,
            plans,
            volumes,
            vpcs,
            passthrough,
            tasks,
            databases,
            audit,
            clock: Arc::new(SystemClock),
            template_mailer: None,
            reported: std::sync::Mutex::default(),
            migration_gates: std::sync::Mutex::default(),
            scrollback: std::sync::Mutex::default(),
        }
    }

    /// Read time from `clock` instead of the system clock.
    #[must_use]
    pub fn with_clock(mut self, clock: Arc<dyn Clock>) -> Self {
        self.clock = clock;
        self
    }

    /// Attach the mailer that renders and sends server lifecycle messages.
    #[must_use]
    pub fn with_template_mailer(mut self, mailer: Arc<dyn TemplateMailer>) -> Self {
        self.template_mailer = Some(mailer);
        self
    }

    async fn primary_ip(&self, server: &Server) -> String {
        match self.servers.list_allocations(server.node_id()).await {
            Ok(allocations) => allocations
                .into_iter()
                .filter(|allocation| allocation.server_id() == Some(server.id()))
                .min_by_key(|allocation| (u8::from(!allocation.is_primary()), allocation.port()))
                .map_or_else(String::new, |allocation| allocation.ip().to_string()),
            Err(error) => {
                tracing::warn!(
                    server = %server.id(),
                    error = %error,
                    "could not read the server allocation for a template email"
                );
                String::new()
            }
        }
    }

    pub(crate) async fn send_server_template(&self, server: &Server, kind: EmailTemplateKind) {
        let Some(mailer) = &self.template_mailer else {
            return;
        };
        let ServerOwner::User(owner) = server.owner() else {
            return;
        };
        let mut variables = BTreeMap::new();
        variables.insert(
            "hostname".to_owned(),
            server
                .hostname()
                .unwrap_or_else(|| server.name())
                .to_owned(),
        );
        variables.insert("name".to_owned(), server.name().to_owned());
        variables.insert("ip".to_owned(), self.primary_ip(server).await);
        mailer.send_template(owner, kind, variables).await;
    }

    /// The admission gate for one destination node. Idle entries (map-only,
    /// left behind by an early return) are pruned on each acquisition.
    pub(crate) fn migration_gate(&self, node: NodeId) -> Arc<tokio::sync::Mutex<()>> {
        let mut gates = self
            .migration_gates
            .lock()
            .expect("no task panics while holding it");
        gates.retain(|_, gate| Arc::strong_count(gate) > 1);
        gates.entry(node).or_default().clone()
    }

    /// Record one activity event for a server action.
    pub(crate) async fn record_activity(
        &self,
        actor: &Actor,
        event: AuditEvent,
        server: ServerId,
        properties: serde_json::Value,
    ) -> Result<(), DomainError> {
        let draft = actor
            .audit
            .activity(event, self.clock.now())
            .with_server(server)
            .with_subject(AuditSubject::server(server, None))
            .with_properties(properties);
        self.audit.append_activity(&draft).await.map(|_| ())
    }

    /// Queue a task for a server operation.
    pub(crate) async fn queue_task(
        &self,
        task_type: domain_operations::TaskType,
        subject: domain_operations::TaskSubject,
        actor: Option<UserId>,
    ) -> Result<(), DomainError> {
        crate::tasks::queue(
            self.tasks.as_ref(),
            self.clock.as_ref(),
            task_type,
            subject,
            actor,
        )
        .await
        .map(|_| ())
    }

    /// Start the active task for a server operation, creating it when absent.
    pub(crate) async fn start_task(
        &self,
        task_type: domain_operations::TaskType,
        subject: domain_operations::TaskSubject,
        actor: Option<UserId>,
    ) -> Result<(), DomainError> {
        crate::tasks::start(
            self.tasks.as_ref(),
            self.clock.as_ref(),
            task_type,
            subject,
            actor,
        )
        .await
        .map(|_| ())
    }

    /// Record progress on the active task for a server operation.
    pub(crate) async fn report_task(
        &self,
        task_type: domain_operations::TaskType,
        subject: domain_operations::TaskSubject,
        percent: u8,
    ) -> Result<(), DomainError> {
        crate::tasks::report_progress(
            self.tasks.as_ref(),
            self.clock.as_ref(),
            task_type,
            subject,
            percent,
        )
        .await
    }

    /// Close the active task for a server operation with its outcome.
    pub(crate) async fn finish_task(
        &self,
        task_type: domain_operations::TaskType,
        subject: domain_operations::TaskSubject,
        outcome: Result<serde_json::Value, String>,
    ) -> Result<(), DomainError> {
        crate::tasks::finish(
            self.tasks.as_ref(),
            self.clock.as_ref(),
            task_type,
            subject,
            outcome,
        )
        .await
    }

    /// Queue provisioning for a stored server and record its task.
    async fn enqueue_provision(&self, server: &Server, actor: &Actor) -> Result<(), DomainError> {
        let subject = domain_operations::TaskSubject::Server(server.id());
        self.queue_task(
            domain_operations::TaskType::Provision,
            subject,
            Some(actor.user_id),
        )
        .await?;
        if let Err(error) = self
            .jobs
            .enqueue(Job::Provision {
                server: server.clone(),
            })
            .await
        {
            let _ = self
                .finish_task(
                    domain_operations::TaskType::Provision,
                    subject,
                    Err(error.to_string()),
                )
                .await;
            return Err(error);
        }
        Ok(())
    }

    /// Rename a server, recording the old and new names.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server,
    /// [`DomainError::Forbidden`] without the rename permission, and
    /// [`DomainError::Validation`] for a blank name.
    pub async fn rename(
        &self,
        actor: Actor,
        id: ServerId,
        name: String,
    ) -> Result<Server, DomainError> {
        let mut server = self.get(actor.clone(), id).await?;
        actor.require_server_permission(domain_access::ServerPermission::SettingsRename)?;
        self.ensure_operable(&server).await?;
        let old = server.name().to_owned();
        server.rename(name)?;
        self.servers.update(&server).await?;
        self.record_activity(
            &actor,
            AuditEvent::ServerRename,
            id,
            serde_json::json!({ "old": old, "new": server.name() }),
        )
        .await?;
        Ok(server)
    }
    /// The server repository behind this service.
    #[must_use]
    pub fn servers(&self) -> &dyn ServerRepository {
        self.servers.as_ref()
    }

    /// The server repository behind this service, as a shared handle.
    #[must_use]
    pub fn servers_arc(&self) -> Arc<dyn ServerRepository> {
        Arc::clone(&self.servers)
    }

    /// The gateway this service hands to the worker's handlers.
    ///
    /// The composition root builds both services over one gateway, so the panel
    /// and the worker reach a node through the same pool.
    #[must_use]
    pub fn gateway(&self) -> Arc<dyn NodeGateway> {
        Arc::clone(&self.gateway)
    }

    /// The node repository behind this service.
    #[must_use]
    pub fn nodes_ref(&self) -> &dyn NodeRepository {
        self.nodes.as_ref()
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

        let may_see = match &actor.server_access {
            Some(access) => access.is_visible(),
            None => actor.may_act_on(server.owner()),
        };
        if !may_see || !actor.may_access_node(server.node_id()) {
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
    /// [`DomainError::Conflict`] when the node is not online, lacks capacity,
    /// or has no free allocation, and [`DomainError::Validation`] for a name
    /// or spec the domain rejects.
    #[expect(
        clippy::too_many_lines,
        reason = "server creation validates placement and capacity, persists the server and allocation, and records activity"
    )]
    pub async fn create(&self, actor: Actor, new: NewServer) -> Result<Server, DomainError> {
        let owner = owner_for_creation(&actor, new.organization_id)?;
        let node = self
            .nodes
            .find_by_id(new.node_id)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;
        let placement = self.servers.lock_placement(node.id()).await?;
        if !actor.may_access_node(node.id()) {
            return Err(DomainError::not_found("node"));
        }

        if node.status() != NodeStatus::Online {
            return Err(DomainError::conflict(format!(
                "node {} is {}",
                node.name(),
                node.status()
            )));
        }
        let allocated = self.servers.list_by_node(node.id()).await?;
        let allocated_cpu: u32 = allocated.iter().map(|s| s.spec().cores()).sum();
        let allocated_memory: u64 = allocated.iter().map(|s| s.spec().memory_mb()).sum();
        let allocated_disk: u64 = allocated.iter().map(|s| s.spec().disk_gb()).sum();
        let shortages = node.capacity_shortages(
            new.spec.cores(),
            new.spec.memory_mb(),
            new.spec.disk_gb(),
            allocated_cpu,
            allocated_memory,
            allocated_disk,
        );
        if !shortages.is_empty() {
            let details = shortages
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            return Err(DomainError::conflict(format!(
                "node {} cannot fit the server: {details}",
                node.name()
            )));
        }
        let allocation = match new.allocation_id {
            Some(id) => {
                let allocation = self
                    .servers
                    .find_allocation(id)
                    .await?
                    .filter(|allocation| allocation.node_id() == node.id())
                    .ok_or_else(|| DomainError::not_found("allocation"))?;
                if !allocation.is_free() {
                    return Err(DomainError::conflict("the allocation is already bound"));
                }
                allocation
            }
            None => self
                .servers
                .list_allocations(node.id())
                .await?
                .into_iter()
                .filter(domain_servers::Allocation::is_free)
                .min_by_key(domain_servers::Allocation::port)
                .ok_or_else(|| {
                    DomainError::conflict(format!(
                        "no free port allocation is available on node {}",
                        node.name()
                    ))
                })?,
        };

        let chosen_placement = Self::choose_placement(
            &node,
            new.kind,
            &new.spec,
            new.pool.as_deref(),
            new.location.as_deref(),
            actor.is_admin,
        )?;
        let mut server = Server::new(
            ServerId::new(),
            owner,
            new.node_id,
            new.name,
            new.kind,
            new.spec,
        )?;
        server.set_placement(chosen_placement);
        if let Some(hostname) = new.hostname {
            server.set_hostname(hostname)?;
        }
        server.set_template_id(new.template_id);
        server.set_iso_id(new.iso_id);
        server.set_plan_id(new.plan_id);
        server.set_reinstall_limit(new.reinstall_limit);
        if new.bandwidth_gb > 0 {
            server
                .set_bandwidth_limit(domain_servers::BandwidthLimitGb::from_gb(new.bandwidth_gb)?);
        }
        server.set_resource_limits(new.resource_limits);
        server.set_egg_id(new.egg_id);
        server.set_startup(new.startup);
        server.set_egg_variables(new.egg_variables);
        server.set_feature_limits(new.feature_limits);

        self.addresses
            .allocate(new.node_id, server.id(), actor.user_id, new.ipv6)
            .await?;
        if let Err(error) = self.servers.create(&server).await {
            let _ = self.addresses.release(server.id(), actor.user_id).await;
            return Err(error);
        }
        if let Err(error) = self
            .servers
            .bind_allocation(allocation.id(), server.id())
            .await
        {
            let _ = self.servers.delete(server.id()).await;
            let _ = self.addresses.release(server.id(), actor.user_id).await;
            return Err(error);
        }
        self.enqueue_provision(&server, &actor).await?;
        let context = actor.audit.clone();
        let draft = server_audit_draft(
            &context,
            AuditEvent::ServerCreated,
            now(),
            &server,
            AuditOutcome::Success,
        )
        .with_properties(json!({
            "name": server.name(),
            "kind": server.kind().as_str(),
            "node_id": server.node_id().to_string(),
            "spec": {
                "cores": server.spec().cores(),
                "memory_mb": server.spec().memory_mb(),
                "disk_gb": server.spec().disk_gb(),
                "image": server.spec().image(),
            },
            "template_id": server.template_id(),
            "iso_id": server.iso_id(),
            "plan_id": server.plan_id(),
            "reinstall_limit": server.reinstall_limit(),
            "bandwidth_gb": server.bandwidth_limit().as_gb(),
        }));
        self.audit.append(&draft).await?;

        placement.release().await?;
        self.send_server_template(&server, EmailTemplateKind::ServerCreated)
            .await;
        Ok(server)
    }

    /// Create a server from an exported configuration document.
    ///
    /// The new server matches the configuration's kind, resources, startup,
    /// egg, variables, and feature quotas, and starts provisioning.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for a non-administrator and
    /// propagates the validation, capacity, and node errors of [`Self::create`].
    pub async fn create_from_configuration(
        &self,
        actor: Actor,
        new: NewServerFromConfiguration,
    ) -> Result<Server, DomainError> {
        if !actor.is_admin {
            return Err(DomainError::Forbidden);
        }
        let configuration = new.configuration;
        let name = new.name.unwrap_or_else(|| configuration.name().to_owned());
        let request = NewServer {
            node_id: new.node_id,
            allocation_id: None,
            name,
            kind: configuration.kind(),
            spec: configuration.spec().clone(),
            hostname: None,
            organization_id: None,
            template_id: None,
            iso_id: None,
            plan_id: None,
            reinstall_limit: 0,
            bandwidth_gb: 0,
            ipv6: false,
            resource_limits: domain_servers::ResourceLimits::default(),
            egg_id: configuration.egg_id(),
            startup: configuration.startup().map(ToOwned::to_owned),
            egg_variables: configuration.egg_variables().clone(),
            feature_limits: configuration.feature_limits(),
            pool: None,
            location: None,
        };
        self.create(actor, request).await
    }

    /// Choose the server's placement from the node's reported storage.
    ///
    /// An administrator's explicit choice wins after validating it exists for
    /// the server's purpose. Otherwise the panel picks the location with the
    /// most free space that fits the disk, skipping full ones. A node with no
    /// reported location for the purpose records no placement.
    fn choose_placement(
        node: &domain_nodes::Node,
        kind: ServerKind,
        spec: &ServerSpec,
        chosen_pool: Option<&str>,
        chosen_location: Option<&str>,
        is_admin: bool,
    ) -> Result<domain_servers::ServerPlacement, DomainError> {
        let purpose = if kind == ServerKind::Game {
            domain_nodes::StorageLocationPurpose::GameData
        } else {
            domain_nodes::StorageLocationPurpose::InstanceDisks
        };
        let explicit = if kind == ServerKind::Game {
            chosen_location
        } else {
            chosen_pool
        };
        if explicit.is_some() && !is_admin {
            return Err(DomainError::Forbidden);
        }
        let field = if kind == ServerKind::Game {
            "location"
        } else {
            "pool"
        };
        let chosen = if let Some(name) = explicit {
            let exists = node
                .storage_locations()
                .iter()
                .any(|location| location.name == name && location.purpose == purpose)
                || node
                    .location_inventory()
                    .iter()
                    .any(|location| location.name == name && location.purpose == purpose);
            if !exists {
                return Err(DomainError::validation(
                    field,
                    "not a storage location on the node for this server",
                ));
            }
            Some(name.to_owned())
        } else {
            let required = spec.disk_gb().saturating_mul(1_073_741_824);
            let candidates: Vec<&domain_nodes::LocationSnapshot> = node
                .location_inventory()
                .iter()
                .filter(|location| location.purpose == purpose)
                .collect();
            if candidates.is_empty() {
                None
            } else {
                let best = candidates
                    .into_iter()
                    .filter(|location| location.free_bytes.is_some_and(|free| free >= required))
                    .max_by_key(|location| location.free_bytes);
                match best {
                    Some(location) => Some(location.name.clone()),
                    None => {
                        return Err(DomainError::conflict(
                            "no storage location has enough free space",
                        ));
                    }
                }
            }
        };
        if kind == ServerKind::Game {
            domain_servers::ServerPlacement::new(None, chosen)
        } else {
            domain_servers::ServerPlacement::new(chosen, None)
        }
    }

    /// Create a server from a successful backup and queue its restore for after
    /// the install completes.
    ///
    /// The backup must include the server configuration document. The new
    /// server is created from that document and a pending restore record is
    /// stored; the worker starts the restore once provisioning succeeds.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for a non-administrator,
    /// [`DomainError::NotFound`] for an unknown backup, and
    /// [`DomainError::Conflict`] when the backup did not succeed or carries no
    /// configuration.
    pub async fn create_from_backup(
        &self,
        actor: Actor,
        new: NewServerFromBackup,
    ) -> Result<Server, DomainError> {
        if !actor.is_admin {
            return Err(DomainError::Forbidden);
        }
        let backup = self
            .backups
            .find_by_id(new.backup_id)
            .await?
            .ok_or_else(|| DomainError::not_found("backup"))?;
        if !backup.is_successful() {
            return Err(DomainError::conflict(
                "only a successful backup can be restored",
            ));
        }
        let document = backup.configuration().ok_or_else(|| {
            DomainError::conflict("the backup does not include the server configuration")
        })?;
        let configuration = ServerConfiguration::parse(document)?;
        let server = self
            .create_from_configuration(
                actor,
                NewServerFromConfiguration {
                    node_id: new.node_id,
                    name: new.name,
                    configuration,
                },
            )
            .await?;
        let mut restore = RestoreRecord::pending(
            RestoreId::new(),
            server.id(),
            Some(backup.id()),
            backup.host_id(),
            backup.archive_path().map(ToOwned::to_owned),
            true,
            jiff::Timestamp::now(),
        );
        restore.set_destination_id(backup.destination_id());
        self.restores.create(&restore).await?;
        Ok(server)
    }

    /// Enqueue recovery of interrupted work after a node reports a restart.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown node and propagates
    /// queue failures.
    pub async fn report_node_reset(&self, node: NodeId) -> Result<(), DomainError> {
        self.nodes
            .find_by_id(node)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;
        self.jobs.enqueue(Job::NodeReset { node_id: node }).await
    }

    /// Pick the first viable node for a resource request.
    ///
    /// A node without a free allocation is skipped, because creation cannot
    /// bind a port on it.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] naming whether no node has capacity or
    /// no viable node has a free allocation.
    pub async fn select_node(
        &self,
        cpu_cores: u32,
        memory_mb: u64,
        disk_gb: u64,
    ) -> Result<NodeId, DomainError> {
        let nodes = self.nodes.list().await?;
        let mut had_capacity = false;
        for node in nodes {
            if node.status() != NodeStatus::Online || !node.is_public() {
                continue;
            }
            let allocated = self.servers.list_by_node(node.id()).await?;
            let allocated_cpu: u32 = allocated.iter().map(|s| s.spec().cores()).sum();
            let allocated_memory: u64 = allocated.iter().map(|s| s.spec().memory_mb()).sum();
            let allocated_disk: u64 = allocated.iter().map(|s| s.spec().disk_gb()).sum();
            if !node.viable_for(
                cpu_cores,
                memory_mb,
                disk_gb,
                allocated_cpu,
                allocated_memory,
                allocated_disk,
            ) {
                continue;
            }
            had_capacity = true;
            let has_free = self
                .servers
                .list_allocations(node.id())
                .await?
                .iter()
                .any(domain_servers::Allocation::is_free);
            if has_free {
                return Ok(node.id());
            }
        }
        if had_capacity {
            Err(DomainError::conflict(
                "no free allocation is available on any viable node",
            ))
        } else {
            Err(DomainError::conflict("no node has capacity for the server"))
        }
    }

    /// Refuse an operation while the server is in a conflict state or its
    /// node is in maintenance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] for a conflict state or a maintenance
    /// node and propagates node lookup failures.
    pub async fn ensure_operable(&self, server: &Server) -> Result<(), DomainError> {
        if server.is_conflict() {
            return Err(DomainError::conflict("the server is in a conflict state"));
        }
        let node = self.nodes.find_by_id(server.node_id()).await?;
        if node.is_some_and(|node| node.status() == NodeStatus::Maintenance) {
            return Err(DomainError::conflict("the server's node is in maintenance"));
        }
        Ok(())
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
        let required = match action {
            PowerAction::Start => ServerPermission::ControlStart,
            PowerAction::Stop | PowerAction::Kill => ServerPermission::ControlStop,
            PowerAction::Restart => ServerPermission::ControlRestart,
        };
        actor.require_server_permission(required)?;
        self.ensure_operable(&server).await?;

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
        let context = actor.audit.clone();
        let draft = server_audit_draft(
            &context,
            AuditEvent::ServerPowerRequested,
            now(),
            &server,
            AuditOutcome::Success,
        )
        .with_properties(json!({ "action": action.as_str() }));
        self.audit.append(&draft).await?;

        Ok(record)
    }

    /// Request deletion, which marks the server and enqueues the work.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for a server the actor may not see and
    /// [`DomainError::Conflict`] when it is already being deleted.
    pub async fn delete(&self, actor: Actor, id: ServerId) -> Result<(), DomainError> {
        let mut server = self.get(actor.clone(), id).await?;
        let context = actor.audit.clone();
        actor.require_full_access()?;
        let at = now();
        let previous = server.status();

        server.mark_deleting()?;
        if !server.notes().trim().is_empty() {
            let notes = server_audit_draft(
                &context,
                AuditEvent::ServerNotesArchived,
                at,
                &server,
                AuditOutcome::Success,
            )
            .with_properties(json!({ "notes": server.notes() }));
            self.audit.append(&notes).await?;
        }
        self.servers.update(&server).await?;
        self.addresses.release(id, actor.user_id).await?;
        // A deleted server no longer holds volumes or VPC addresses.
        for mut volume in self.volumes.list_by_server(id).await? {
            if volume.is_attached() {
                volume.detach(false, false)?;
                self.volumes.update(&volume).await?;
            }
        }
        for mut vpc in self.vpcs.list().await? {
            if vpc.detach_server(id) {
                self.vpcs.update(&vpc).await?;
            }
        }
        self.jobs.enqueue(Job::Delete { server_id: id }).await?;
        let requested = server_audit_draft(
            &context,
            AuditEvent::ServerDeletionRequested,
            at,
            &server,
            AuditOutcome::Success,
        );
        self.audit.append(&requested).await?;
        let status = status_change_draft(&context, at, &server, previous, "delete_requested");
        self.audit.append(&status).await?;
        Ok(())
    }

    /// Force-delete a server even when its node is unreachable.
    ///
    /// Returns the removed record and the node error, when one occurred.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server and
    /// [`DomainError::Forbidden`] without full access.
    pub async fn force_delete(
        &self,
        actor: Actor,
        id: ServerId,
    ) -> Result<(Server, Option<String>), DomainError> {
        let server = self.get(actor.clone(), id).await?;
        actor.require_full_access()?;
        let mut node_error = None;
        if let (Some(provider_id), node_id) =
            (server.provider_id().map(str::to_owned), server.node_id())
            && let Err(error) = self
                .gateway
                .delete_instance(node_id, &provider_id, server.kind().as_str())
                .await
        {
            node_error = Some(error.to_string());
        }
        self.addresses.release(id, actor.user_id).await?;
        for mut volume in self.volumes.list_by_server(id).await? {
            if volume.is_attached() {
                volume.detach(false, false)?;
                self.volumes.update(&volume).await?;
            }
        }
        for mut vpc in self.vpcs.list().await? {
            if vpc.detach_server(id) {
                self.vpcs.update(&vpc).await?;
            }
        }
        self.databases.delete_for_server(id).await?;
        self.servers.delete(id).await?;
        self.record_activity(
            &actor,
            AuditEvent::ServerDelete,
            id,
            serde_json::json!({ "force": true, "node_error": node_error }),
        )
        .await?;
        Ok((server, node_error))
    }

    /// The addresses a server holds, which the caller may see.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for a server the actor may not see.
    pub async fn addresses(
        &self,
        actor: Actor,
        id: ServerId,
    ) -> Result<Vec<domain_servers::ServerAddress>, DomainError> {
        self.get(actor.clone(), id).await?;
        actor.require_server_permission(ServerPermission::AllocationRead)?;
        self.addresses.list(id).await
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
        actor.require_full_access()?;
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
        let previous_owner = server.owner();
        let context = actor.audit.clone();
        server.transfer_owner(new_owner);
        self.servers.update(&server).await?;
        let mut changes = Vec::new();
        if let Some(change) = FieldChange::diff(
            "owner",
            Some(json!({ "type": previous_owner.kind(), "id": previous_owner.id_text() })),
            Some(json!({
                "type": server.owner().kind(),
                "id": server.owner().id_text(),
            })),
        ) {
            changes.push(change);
        }
        if !changes.is_empty() {
            let draft = server_audit_draft(
                &context,
                AuditEvent::ServerUpdated,
                now(),
                &server,
                AuditOutcome::Success,
            )
            .with_changes(changes);
            self.audit.append(&draft).await?;
        }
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

    /// Check that the server's plan grants a feature; servers without a plan
    /// are unrestricted.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the plan does not grant it.
    pub(crate) async fn plan_feature(
        &self,
        server: &Server,
        feature: fn(&domain_platform::PlanFeatures) -> bool,
    ) -> Result<(), DomainError> {
        let Some(plan_id) = server.plan_id() else {
            return Ok(());
        };
        let Some(plan) = self
            .plans
            .find_by_id(domain_platform::VpsPlanId::from_uuid(plan_id))
            .await?
        else {
            return Ok(());
        };
        if feature(&plan.features()) {
            Ok(())
        } else {
            Err(DomainError::Forbidden)
        }
    }

    /// The status the panel reports for a server: a fresh daemon report wins
    /// over the stored state and a stale one is discarded.
    #[must_use]
    pub fn effective_status(&self, server: &Server) -> ServerStatus {
        let now = self.clock.now();
        let reported = self
            .reported
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((status, at)) = reported.get(&server.id())
            && *at + jiff::SignedDuration::from_secs(REPORTED_STATUS_FRESHNESS_SECS) >= now
        {
            return *status;
        }
        server.status()
    }

    /// Record a container status a node reported for one of its servers.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server.
    pub async fn remote_report_status(
        &self,
        id: ServerId,
        status: ServerStatus,
    ) -> Result<(), DomainError> {
        if self.servers.find_by_id(id).await?.is_none() {
            return Err(DomainError::not_found("server"));
        }
        let now = self.clock.now();
        self.reported
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(id, (status, now));
        Ok(())
    }

    /// Apply a node's install or reinstall completion report.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server and propagates
    /// storage and queue failures.
    pub async fn remote_report_install(
        &self,
        id: ServerId,
        successful: bool,
        reinstall: bool,
    ) -> Result<Server, DomainError> {
        let mut server = self
            .servers
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        let now = self.clock.now();
        if successful {
            if server.status() == ServerStatus::Installing
                && let Err(error) = server.finish_install()
            {
                return Err(error);
            }
            server.set_installed(true, now);
            self.servers.update(&server).await?;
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
        } else {
            if server.status() == ServerStatus::Installing {
                let _ = server.fail_install_marked(reinstall, "the node reported a failed install");
                self.servers.update(&server).await?;
            }
            let draft = AuditContext::system("node", None)
                .activity(AuditEvent::ServerInstallFail, now)
                .with_server(id)
                .with_subject(AuditSubject::server(id, Some(server.name().to_owned())))
                .with_properties(serde_json::json!({ "reinstall": reinstall }));
            self.audit.append_activity(&draft).await?;
        }
        Ok(server)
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
    pub async fn remote_reset_node(&self, node: NodeId) -> Result<(), DomainError> {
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

    /// Record a node's archive report.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server.
    pub async fn remote_report_archive(
        &self,
        id: ServerId,
        successful: bool,
    ) -> Result<(), DomainError> {
        if self.servers.find_by_id(id).await?.is_none() {
            return Err(DomainError::not_found("server"));
        }
        let draft = AuditContext::system("node", None)
            .activity(AuditEvent::ServerArchive, self.clock.now())
            .with_server(id)
            .with_properties(serde_json::json!({ "successful": successful }));
        self.audit.append_activity(&draft).await.map(|_| ())
    }
}

/// The current wall-clock instant for a panel-initiated audit entry.
fn now() -> jiff::Timestamp {
    jiff::Timestamp::now()
}

/// Build a server-scoped audit draft carrying its owner, node, and subjects.
pub(crate) fn server_audit_draft(
    context: &AuditContext,
    event: AuditEvent,
    at: jiff::Timestamp,
    server: &Server,
    outcome: AuditOutcome,
) -> AuditDraft {
    let mut draft = context
        .draft(event, at)
        .with_outcome(outcome)
        .with_server(server.id())
        .with_node(server.node_id())
        .with_subject(AuditSubject::server(
            server.id(),
            Some(server.name().to_owned()),
        ))
        .with_subject(AuditSubject::node(server.node_id(), None));
    if let ServerOwner::Organization(organization) = server.owner() {
        draft = draft
            .with_organization(organization)
            .with_subject(AuditSubject::organization(organization, None));
    }
    draft
}

/// Build a status-transition entry from the server's previous status to its
/// current one.
pub(crate) fn status_change_draft(
    context: &AuditContext,
    at: jiff::Timestamp,
    server: &Server,
    previous: ServerStatus,
    cause: &str,
) -> AuditDraft {
    let status = server.status();
    let mut changes = Vec::new();
    if let Some(change) = FieldChange::diff(
        "status",
        Some(json!(previous.as_str())),
        Some(json!(status.as_str())),
    ) {
        changes.push(change);
    }
    server_audit_draft(
        context,
        AuditEvent::ServerStatusChanged,
        at,
        server,
        AuditOutcome::Success,
    )
    .with_changes(changes)
    .with_properties(json!({
        "previous_status": previous.as_str(),
        "status": status.as_str(),
        "cause": cause,
    }))
}
