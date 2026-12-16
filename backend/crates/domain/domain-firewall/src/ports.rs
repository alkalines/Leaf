//! Firewall repository ports and their contract suites.

use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId};

use crate::plan::{FirewallPlan, NodeFirewall, ServerFirewall};

/// Storage for [`FirewallPlan`] records.
#[async_trait]
pub trait FirewallPlanRepository: Send + Sync {
    /// Store a new plan.
    async fn create(&self, plan: &FirewallPlan) -> Result<(), DomainError>;

    /// Find a plan by identifier.
    async fn find_by_id(
        &self,
        id: crate::plan::FirewallPlanId,
    ) -> Result<Option<FirewallPlan>, DomainError>;

    /// Replace the stored record of an existing plan.
    async fn update(&self, plan: &FirewallPlan) -> Result<(), DomainError>;

    /// Remove a plan.
    async fn delete(&self, id: crate::plan::FirewallPlanId) -> Result<(), DomainError>;

    /// Every plan.
    async fn list(&self) -> Result<Vec<FirewallPlan>, DomainError>;
}

/// Storage for server and node firewalls.
#[async_trait]
pub trait ServerFirewallRepository: Send + Sync {
    /// Store or replace a server's firewall.
    async fn save_server_firewall(&self, firewall: &ServerFirewall) -> Result<(), DomainError>;

    /// Find a server's firewall.
    async fn find_server_firewall(
        &self,
        server_id: ServerId,
    ) -> Result<Option<ServerFirewall>, DomainError>;

    /// Store or replace a node's firewall.
    async fn save_node_firewall(&self, firewall: &NodeFirewall) -> Result<(), DomainError>;

    /// Find a node's firewall.
    async fn find_node_firewall(
        &self,
        node_id: NodeId,
    ) -> Result<Option<NodeFirewall>, DomainError>;
}

/// Run the [`FirewallPlanRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_plan_contract(build: impl Fn() -> Arc<dyn FirewallPlanRepository>) {
    let repository = build();
    let plan = FirewallPlan::new(
        crate::plan::FirewallPlanId::new(),
        "ssh".to_owned(),
        crate::plan::PlanScope::Admin,
        None,
    )
    .expect("valid plan");
    repository.create(&plan).await.expect("create succeeds");
    assert_eq!(
        repository.find_by_id(plan.id()).await.expect("lookup"),
        Some(plan.clone())
    );

    let mut updated = plan.clone();
    updated.rename("ssh-only".to_owned()).expect("valid rename");
    repository.update(&updated).await.expect("update succeeds");
    assert_eq!(repository.list().await.expect("list"), vec![updated]);

    repository.delete(plan.id()).await.expect("delete succeeds");
    assert_eq!(
        repository.find_by_id(plan.id()).await.expect("lookup"),
        None
    );
}

/// Run the [`ServerFirewallRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_server_firewall_contract(build: impl Fn() -> Arc<dyn ServerFirewallRepository>) {
    let repository = build();
    let server_id = ServerId::new();
    let node_id = NodeId::new();
    let mut firewall = ServerFirewall::new(server_id, node_id);
    firewall.set_rules(vec![
        crate::plan::FirewallRule::new(
            crate::plan::RuleAction::Allow,
            crate::plan::Protocol::Tcp,
            "0.0.0.0/0".to_owned(),
            "0.0.0.0/0".to_owned(),
            crate::plan::PortRange::single(22).expect("valid port"),
        )
        .expect("valid rule"),
    ]);

    repository
        .save_server_firewall(&firewall)
        .await
        .expect("save succeeds");
    assert_eq!(
        repository
            .find_server_firewall(server_id)
            .await
            .expect("lookup"),
        Some(firewall.clone())
    );

    firewall.clear();
    repository
        .save_server_firewall(&firewall)
        .await
        .expect("update succeeds");
    assert_eq!(
        repository
            .find_server_firewall(server_id)
            .await
            .expect("lookup"),
        Some(firewall)
    );

    let node_firewall = NodeFirewall::new(node_id, crate::plan::NodeFirewallKind::Csf, true);
    repository
        .save_node_firewall(&node_firewall)
        .await
        .expect("save succeeds");
    assert_eq!(
        repository
            .find_node_firewall(node_id)
            .await
            .expect("lookup"),
        Some(node_firewall)
    );
}
