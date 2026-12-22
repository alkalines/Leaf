//! `FirewallService`: firewall plans, applying plans to servers, server-level
//! rules, bulk application, and node firewall status.

use std::sync::Arc;

use domain_firewall::{
    BulkApplyOutcome, BulkApplyReport, FirewallPlan, FirewallPlanId, FirewallPlanRepository,
    FirewallRule, NodeFirewall, NodeFirewallKind, PlanScope, PortRange, RuleAction, ServerFirewall,
    ServerFirewallRepository,
};
use domain_nodes::gateway::{FirewallRuleSpec, FirewallTargetSpec, NodeGatewayParity};
pub use domain_nodes::{DynamicPortMapping, InstanceFirewallState, PublicPort};
use domain_nodes::{NodeGateway, NodeRepository};
use domain_servers::{Server, ServerAddressAllocator, ServerRepository, ServerStatus};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};

/// What a caller supplies to create a firewall plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewFirewallPlan {
    /// The plan name, unique per owner.
    pub name: String,
    /// Whether the plan is an administrator or end-user plan.
    pub scope: PlanScope,
    /// The owner of an end-user plan.
    pub owner: Option<UserId>,
    /// The ordered rules.
    pub rules: Vec<FirewallRule>,
}

/// Firewall plan, application, and node firewall use cases.
pub struct FirewallService {
    plans: Arc<dyn FirewallPlanRepository>,
    firewalls: Arc<dyn ServerFirewallRepository>,
    servers: Arc<dyn ServerRepository>,
    nodes: Arc<dyn NodeRepository>,
    gateway: Arc<dyn NodeGateway>,
    addresses: Option<Arc<dyn ServerAddressAllocator>>,
}

/// A server's firewall record together with the state its node reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerFirewallState {
    /// The panel's stored firewall record, including its last refusal.
    pub firewall: ServerFirewall,
    /// The instance's firewall state as the node last reported it.
    pub reported: Option<InstanceFirewallState>,
}

impl FirewallService {
    /// Build the service over its ports.
    #[must_use]
    pub fn new(
        plans: Arc<dyn FirewallPlanRepository>,
        firewalls: Arc<dyn ServerFirewallRepository>,
        servers: Arc<dyn ServerRepository>,
        nodes: Arc<dyn NodeRepository>,
        gateway: Arc<dyn NodeGateway>,
    ) -> Self {
        Self {
            plans,
            firewalls,
            servers,
            nodes,
            gateway,
            addresses: None,
        }
    }

    /// Use `addresses` to resolve each server's public address for the node
    /// firewall.
    #[must_use]
    pub fn with_addresses(mut self, addresses: Arc<dyn ServerAddressAllocator>) -> Self {
        self.addresses = Some(addresses);
        self
    }

    /// Create a firewall plan, refusing a duplicate name per owner and a plan
    /// without rules.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] for a duplicate name and
    /// [`DomainError::Validation`] for a blank name or empty rule list.
    pub async fn create_plan(&self, new: NewFirewallPlan) -> Result<FirewallPlan, DomainError> {
        if new.rules.is_empty() {
            return Err(DomainError::validation(
                "rules",
                "a plan needs at least one rule",
            ));
        }
        let mut plan = FirewallPlan::new(FirewallPlanId::new(), new.name, new.scope, new.owner)?;
        for existing in self.plans.list().await? {
            if existing.owner() == plan.owner() && existing.name().eq_ignore_ascii_case(plan.name())
            {
                return Err(DomainError::conflict("a plan with this name exists"));
            }
        }
        plan.set_rules(new.rules);
        self.plans.create(&plan).await?;
        Ok(plan)
    }

    /// Every firewall plan.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_plans(&self) -> Result<Vec<FirewallPlan>, DomainError> {
        self.plans.list().await
    }

    /// Replace a plan's rules, refusing an empty rule list.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown plan and
    /// [`DomainError::Validation`] for an empty rule list.
    pub async fn set_rules(
        &self,
        id: FirewallPlanId,
        rules: Vec<FirewallRule>,
    ) -> Result<FirewallPlan, DomainError> {
        if rules.is_empty() {
            return Err(DomainError::validation(
                "rules",
                "a plan needs at least one rule",
            ));
        }
        let mut plan = self
            .plans
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("firewall plan"))?;
        plan.set_rules(rules);
        self.plans.update(&plan).await?;
        Ok(plan)
    }

    /// Delete a plan not assigned to any server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown plan and
    /// [`DomainError::Conflict`] when a server has it applied.
    pub async fn delete_plan(&self, id: FirewallPlanId) -> Result<(), DomainError> {
        let plan = self
            .plans
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("firewall plan"))?;
        let mut in_use = false;
        for server in self.servers.list().await? {
            if let Some(firewall) = self.firewalls.find_server_firewall(server.id()).await?
                && firewall.plan_id() == Some(id)
            {
                in_use = true;
            }
        }
        plan.ensure_deletable(in_use)?;
        self.plans.delete(id).await
    }

    /// Apply a plan to a server, pushing its rules to the node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown plan or server,
    /// [`DomainError::Forbidden`] when a user applies an administrator plan or
    /// a plan owned by another user, and propagates the node's failure.
    pub async fn apply_plan(
        &self,
        plan_id: FirewallPlanId,
        server_id: ServerId,
        actor: UserId,
        actor_is_admin: bool,
    ) -> Result<ServerFirewall, DomainError> {
        let plan = self
            .plans
            .find_by_id(plan_id)
            .await?
            .ok_or_else(|| DomainError::not_found("firewall plan"))?;
        let server = self
            .servers
            .find_by_id(server_id)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        let mut firewall = self
            .firewalls
            .find_server_firewall(server_id)
            .await?
            .unwrap_or_else(|| ServerFirewall::new(server_id, server.node_id()));
        let previous = firewall.clone();
        firewall.apply_plan(&plan, actor, actor_is_admin)?;
        if let Err(error) = self.push(&server, &firewall).await {
            let mut stored = previous;
            stored.record_refusal(error.to_string());
            self.firewalls.save_server_firewall(&stored).await?;
            return Err(error);
        }
        firewall.clear_refusal();
        self.firewalls.save_server_firewall(&firewall).await?;
        Ok(firewall)
    }

    /// Remove the applied plan and clear the node's rules.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server and propagates
    /// the node's failure.
    pub async fn remove_from_server(&self, server_id: ServerId) -> Result<(), DomainError> {
        let server = self
            .servers
            .find_by_id(server_id)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        let mut firewall = self
            .firewalls
            .find_server_firewall(server_id)
            .await?
            .unwrap_or_else(|| ServerFirewall::new(server_id, server.node_id()));
        let previous = firewall.clone();
        firewall.clear();
        if let Some(provider_id) = server.provider_id() {
            let gateway = Arc::clone(&self.gateway);
            let parity: &dyn NodeGatewayParity = gateway.as_ref();
            if let Err(error) = parity.remove_firewall(server.node_id(), provider_id).await {
                let mut stored = previous;
                stored.record_refusal(error.to_string());
                self.firewalls.save_server_firewall(&stored).await?;
                return Err(error);
            }
        }
        self.firewalls.save_server_firewall(&firewall).await?;
        Ok(())
    }

    /// The server's firewall state.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server.
    pub async fn server_firewall(
        &self,
        server_id: ServerId,
    ) -> Result<ServerFirewall, DomainError> {
        let server = self
            .servers
            .find_by_id(server_id)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        Ok(self
            .firewalls
            .find_server_firewall(server_id)
            .await?
            .unwrap_or_else(|| ServerFirewall::new(server_id, server.node_id())))
    }

    /// The server's firewall record and the firewall state its node reports.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server.
    pub async fn server_firewall_state(
        &self,
        server_id: ServerId,
    ) -> Result<ServerFirewallState, DomainError> {
        let server = self
            .servers
            .find_by_id(server_id)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        let firewall = self
            .firewalls
            .find_server_firewall(server_id)
            .await?
            .unwrap_or_else(|| ServerFirewall::new(server_id, server.node_id()));
        let reported = match (
            server.provider_id(),
            self.nodes.find_by_id(server.node_id()).await?,
        ) {
            (Some(provider_id), Some(node)) => node
                .firewall()
                .instances
                .iter()
                .find(|instance| instance.provider_id == provider_id)
                .cloned(),
            _ => None,
        };
        Ok(ServerFirewallState { firewall, reported })
    }

    /// Replace a server's rules directly, as an administrator.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server and propagates
    /// the node's failure.
    pub async fn set_server_rules(
        &self,
        server_id: ServerId,
        rules: Vec<FirewallRule>,
    ) -> Result<ServerFirewall, DomainError> {
        let server = self
            .servers
            .find_by_id(server_id)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        let mut firewall = self
            .firewalls
            .find_server_firewall(server_id)
            .await?
            .unwrap_or_else(|| ServerFirewall::new(server_id, server.node_id()));
        let previous = firewall.clone();
        firewall.set_rules(rules);
        if let Err(error) = self.push(&server, &firewall).await {
            let mut stored = previous;
            stored.record_refusal(error.to_string());
            self.firewalls.save_server_firewall(&stored).await?;
            return Err(error);
        }
        firewall.clear_refusal();
        self.firewalls.save_server_firewall(&firewall).await?;
        Ok(firewall)
    }

    /// Re-apply a server's stored firewall rules after its allocations change.
    ///
    /// A server with no stored firewall record is left untouched: nothing is
    /// pushed until a plan or rule set is applied.
    ///
    /// # Errors
    ///
    /// Propagates the node's refusal and storage failures.
    pub async fn reapply(&self, server_id: ServerId) -> Result<(), DomainError> {
        let Some(server) = self.servers.find_by_id(server_id).await? else {
            return Ok(());
        };
        let Some(firewall) = self.firewalls.find_server_firewall(server_id).await? else {
            return Ok(());
        };
        if server.provider_id().is_none() {
            return Ok(());
        }
        if let Err(error) = self.push(&server, &firewall).await {
            let mut stored = firewall;
            stored.record_refusal(error.to_string());
            self.firewalls.save_server_firewall(&stored).await?;
            return Err(error);
        }
        Ok(())
    }

    /// Apply a plan to several servers, recording each outcome.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown plan.
    pub async fn bulk_apply(
        &self,
        plan_id: FirewallPlanId,
        servers: &[ServerId],
        actor: UserId,
        actor_is_admin: bool,
    ) -> Result<BulkApplyReport, DomainError> {
        let mut report = BulkApplyReport::default();
        for server_id in servers {
            match self
                .apply_plan(plan_id, *server_id, actor, actor_is_admin)
                .await
            {
                Ok(_) => report.record(BulkApplyOutcome::Applied(*server_id)),
                Err(error) => report.record(BulkApplyOutcome::Failed {
                    server_id: *server_id,
                    reason: error.to_string(),
                }),
            }
        }
        Ok(report)
    }

    /// The node's firewall state, reporting unsupported nodes as
    /// [`NodeFirewallKind::Unsupported`].
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn node_firewall(&self, node: NodeId) -> Result<NodeFirewall, DomainError> {
        Ok(self
            .firewalls
            .find_node_firewall(node)
            .await?
            .unwrap_or_else(|| NodeFirewall::new(node, NodeFirewallKind::Unsupported, false)))
    }

    /// Enable or disable the node firewall.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the node has no firewall.
    pub async fn set_node_enabled(
        &self,
        node: NodeId,
        enabled: bool,
    ) -> Result<NodeFirewall, DomainError> {
        let mut firewall = self.node_firewall(node).await?;
        firewall.set_enabled(enabled)?;
        self.firewalls.save_node_firewall(&firewall).await?;
        Ok(firewall)
    }

    /// Push the firewall rules to the node firewall.
    async fn push(&self, server: &Server, firewall: &ServerFirewall) -> Result<(), DomainError> {
        let Some(provider_id) = server.provider_id() else {
            return Ok(());
        };
        let specs: Vec<FirewallRuleSpec> = firewall.rules().iter().map(rule_spec).collect();
        let (public_ip, public_ipv6, public_ipv6_prefix) = self.public_addresses(server).await;
        let public_ports = self.public_ports(server).await?;
        let target = FirewallTargetSpec {
            kind: server.kind().as_str().to_owned(),
            public_ip,
            public_ipv6,
            public_ipv6_prefix,
            public_ports,
        };
        let gateway = Arc::clone(&self.gateway);
        let parity: &dyn NodeGatewayParity = gateway.as_ref();
        parity
            .apply_firewall(server.node_id(), provider_id, &target, &specs)
            .await
    }

    async fn public_addresses(
        &self,
        server: &Server,
    ) -> (Option<String>, Option<String>, Option<String>) {
        let Some(addresses) = self.addresses.as_ref() else {
            return (None, None, None);
        };
        let Ok(addresses) = addresses.list(server.id()).await else {
            return (None, None, None);
        };
        let public_ip = addresses
            .iter()
            .find(|address| address.primary && !address.ipv6)
            .or_else(|| addresses.iter().find(|address| !address.ipv6))
            .map(|address| address.address.clone());
        let public_ipv6 = addresses
            .iter()
            .find(|address| address.ipv6 && !address.router)
            .map(|address| address.address.clone());
        let public_ipv6_prefix = addresses
            .iter()
            .find(|address| address.ipv6 && address.router)
            .map(|address| address.address.clone());
        (public_ip, public_ipv6, public_ipv6_prefix)
    }

    async fn public_ports(
        &self,
        server: &Server,
    ) -> Result<Vec<domain_nodes::PublicPort>, DomainError> {
        let mut ports: Vec<domain_nodes::PublicPort> = self
            .servers
            .list_allocations(server.node_id())
            .await?
            .into_iter()
            .filter(|allocation| allocation.server_id() == Some(server.id()))
            .map(|allocation| domain_nodes::PublicPort {
                protocol: "tcp".to_owned(),
                port: allocation.port(),
            })
            .collect();
        ports.sort_by_key(|port| (port.protocol.clone(), port.port));
        ports.dedup();
        Ok(ports)
    }
}

/// Convert a domain rule into the provider's wire form.
fn rule_spec(rule: &FirewallRule) -> FirewallRuleSpec {
    let ports = match rule.ports() {
        PortRange::Any => String::new(),
        PortRange::Single(port) => port.to_string(),
        PortRange::Range { from, to } => format!("{from}:{to}"),
    };
    FirewallRuleSpec {
        action: match rule.action() {
            RuleAction::Allow => "allow".to_owned(),
            RuleAction::Deny => "deny".to_owned(),
        },
        protocol: rule.protocol().as_str().to_owned(),
        source: rule.source().to_owned(),
        destination: rule.destination().to_owned(),
        ports,
    }
}

/// Whether a server can receive firewall changes in its current state.
#[must_use]
pub fn server_accepts_firewall(status: ServerStatus) -> bool {
    !matches!(status, ServerStatus::Deleting | ServerStatus::Provisioning)
}
