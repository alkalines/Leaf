//! In-memory doubles for the firewall repository ports, behind the `fakes` feature.

use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId};

use crate::plan::{FirewallPlan, FirewallPlanId, NodeFirewall, ServerFirewall};
use crate::ports::{FirewallPlanRepository, ServerFirewallRepository};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A [`FirewallPlanRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryFirewallPlanRepository {
    plans: Mutex<Vec<FirewallPlan>>,
}

#[async_trait]
impl FirewallPlanRepository for InMemoryFirewallPlanRepository {
    async fn create(&self, plan: &FirewallPlan) -> Result<(), DomainError> {
        let mut plans = lock(&self.plans);
        if plans.iter().any(|stored| stored.id() == plan.id()) {
            return Err(DomainError::conflict("firewall plan already exists"));
        }
        plans.push(plan.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: FirewallPlanId) -> Result<Option<FirewallPlan>, DomainError> {
        Ok(lock(&self.plans)
            .iter()
            .find(|plan| plan.id() == id)
            .cloned())
    }

    async fn update(&self, plan: &FirewallPlan) -> Result<(), DomainError> {
        let mut plans = lock(&self.plans);
        let stored = plans
            .iter_mut()
            .find(|stored| stored.id() == plan.id())
            .ok_or_else(|| DomainError::not_found("firewall plan"))?;
        *stored = plan.clone();
        Ok(())
    }

    async fn delete(&self, id: FirewallPlanId) -> Result<(), DomainError> {
        lock(&self.plans).retain(|plan| plan.id() != id);
        Ok(())
    }

    async fn list(&self) -> Result<Vec<FirewallPlan>, DomainError> {
        Ok(lock(&self.plans).clone())
    }
}

/// A [`ServerFirewallRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryServerFirewallRepository {
    servers: Mutex<Vec<ServerFirewall>>,
    nodes: Mutex<Vec<NodeFirewall>>,
}

#[async_trait]
impl ServerFirewallRepository for InMemoryServerFirewallRepository {
    async fn save_server_firewall(&self, firewall: &ServerFirewall) -> Result<(), DomainError> {
        let mut servers = lock(&self.servers);
        servers.retain(|stored| stored.server_id() != firewall.server_id());
        servers.push(firewall.clone());
        Ok(())
    }

    async fn find_server_firewall(
        &self,
        server_id: ServerId,
    ) -> Result<Option<ServerFirewall>, DomainError> {
        Ok(lock(&self.servers)
            .iter()
            .find(|firewall| firewall.server_id() == server_id)
            .cloned())
    }

    async fn save_node_firewall(&self, firewall: &NodeFirewall) -> Result<(), DomainError> {
        let mut nodes = lock(&self.nodes);
        nodes.retain(|stored| stored.node_id() != firewall.node_id());
        nodes.push(firewall.clone());
        Ok(())
    }

    async fn find_node_firewall(
        &self,
        node_id: NodeId,
    ) -> Result<Option<NodeFirewall>, DomainError> {
        Ok(lock(&self.nodes)
            .iter()
            .find(|firewall| firewall.node_id() == node_id)
            .cloned())
    }
}
