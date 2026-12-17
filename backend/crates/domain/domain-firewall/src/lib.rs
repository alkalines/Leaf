//! Firewall: plans, rules, server and node firewalls.

pub mod plan;
pub mod ports;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use plan::{
    BulkApplyOutcome, BulkApplyReport, FirewallPlan, FirewallPlanId, FirewallRule, NodeFirewall,
    NodeFirewallKind, PlanScope, PortRange, Protocol, RuleAction, ServerFirewall,
};
pub use ports::{FirewallPlanRepository, ServerFirewallRepository};

#[cfg(feature = "fakes")]
#[cfg(test)]
mod contract_tests {
    use std::sync::Arc;

    use super::fakes::{InMemoryFirewallPlanRepository, InMemoryServerFirewallRepository};
    use super::ports::{
        FirewallPlanRepository, ServerFirewallRepository, run_plan_contract,
        run_server_firewall_contract,
    };

    #[tokio::test]
    async fn in_memory_firewall_plan_repository_honours_the_contract() {
        run_plan_contract(|| {
            Arc::new(InMemoryFirewallPlanRepository::default()) as Arc<dyn FirewallPlanRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_server_firewall_repository_honours_the_contract() {
        run_server_firewall_contract(|| {
            Arc::new(InMemoryServerFirewallRepository::default())
                as Arc<dyn ServerFirewallRepository>
        })
        .await;
    }
}
