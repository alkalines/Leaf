//! `ClusteringService`: node groups, server groups, high availability,
//! failover, and DHCP rebuild.

use std::sync::Arc;

use domain_nodes::NodeGateway;
use domain_nodes::gateway::NodeGatewayParity;
use domain_platform::{
    FailoverEvent, HighAvailability, HighAvailabilityRepository, NodeGroup, NodeGroupId,
    NodeGroupRepository, ServerGroup, ServerGroupId, ServerGroupRepository,
};
use domain_servers::ServerRepository;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId};

/// Clustering, grouping, and high-availability use cases.
pub struct ClusteringService {
    node_groups: Arc<dyn NodeGroupRepository>,
    server_groups: Arc<dyn ServerGroupRepository>,
    availability: Arc<dyn HighAvailabilityRepository>,
    servers: Arc<dyn ServerRepository>,
    gateway: Arc<dyn NodeGateway>,
}

impl ClusteringService {
    /// Build the service over its ports.
    #[must_use]
    pub fn new(
        node_groups: Arc<dyn NodeGroupRepository>,
        server_groups: Arc<dyn ServerGroupRepository>,
        availability: Arc<dyn HighAvailabilityRepository>,
        servers: Arc<dyn ServerRepository>,
        gateway: Arc<dyn NodeGateway>,
    ) -> Self {
        Self {
            node_groups,
            server_groups,
            availability,
            servers,
            gateway,
        }
    }

    /// Create a node group (hypervisor group or region).
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub async fn create_node_group(&self, name: String) -> Result<NodeGroup, DomainError> {
        let group = NodeGroup::new(NodeGroupId::new(), name)?;
        self.node_groups.create(&group).await?;
        Ok(group)
    }

    /// Every node group.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_node_groups(&self) -> Result<Vec<NodeGroup>, DomainError> {
        self.node_groups.list().await
    }

    /// Add a node to a node group.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown group.
    pub async fn add_node_to_group(
        &self,
        group: NodeGroupId,
        node: NodeId,
    ) -> Result<NodeGroup, DomainError> {
        let mut record = self
            .node_groups
            .find_by_id(group)
            .await?
            .ok_or_else(|| DomainError::not_found("node group"))?;
        record.add_node(node);
        self.node_groups.update(&record).await?;
        Ok(record)
    }

    /// Delete a node group.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown group.
    pub async fn delete_node_group(&self, id: NodeGroupId) -> Result<(), DomainError> {
        self.node_groups.delete(id).await
    }

    /// Create a server group.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub async fn create_server_group(&self, name: String) -> Result<ServerGroup, DomainError> {
        let group = ServerGroup::new(ServerGroupId::new(), name)?;
        self.server_groups.create(&group).await?;
        Ok(group)
    }

    /// Every server group.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_server_groups(&self) -> Result<Vec<ServerGroup>, DomainError> {
        self.server_groups.list().await
    }

    /// Add a server to a server group.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown group.
    pub async fn add_server_to_group(
        &self,
        group: ServerGroupId,
        server: ServerId,
    ) -> Result<ServerGroup, DomainError> {
        let mut record = self
            .server_groups
            .find_by_id(group)
            .await?
            .ok_or_else(|| DomainError::not_found("server group"))?;
        record.add_member(server);
        self.server_groups.update(&record).await?;
        Ok(record)
    }

    /// Delete a server group.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown group.
    pub async fn delete_server_group(&self, id: ServerGroupId) -> Result<(), DomainError> {
        self.server_groups.delete(id).await
    }

    /// Enable or disable high availability for a server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server,
    /// [`DomainError::Validation`] when the node lacks shared storage.
    pub async fn set_ha(
        &self,
        server: ServerId,
        enabled: bool,
        node_has_shared_storage: bool,
    ) -> Result<HighAvailability, DomainError> {
        let machine = self
            .servers
            .find_by_id(server)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        let mut record = self
            .availability
            .find_by_server(server)
            .await?
            .unwrap_or_else(|| HighAvailability::new(server, machine.node_id()));
        if enabled {
            record.enable(node_has_shared_storage)?;
        } else {
            record.disable();
        }
        self.availability.save(&record).await?;
        Ok(record)
    }

    /// The HA record for a server, when it has one.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn ha_for(&self, server: ServerId) -> Result<Option<HighAvailability>, DomainError> {
        self.availability.find_by_server(server).await
    }

    /// Fail a server over to another node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server,
    /// [`DomainError::Conflict`] when HA is disabled or the target is the
    /// current node.
    pub async fn failover(
        &self,
        server: ServerId,
        to: NodeId,
        at: jiff::Timestamp,
    ) -> Result<HighAvailability, DomainError> {
        let machine = self
            .servers
            .find_by_id(server)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        let mut record = self
            .availability
            .find_by_server(server)
            .await?
            .unwrap_or_else(|| HighAvailability::new(server, machine.node_id()));
        record.failover(to, at)?;
        self.availability.save(&record).await?;
        Ok(record)
    }

    /// Rebuild DHCP configuration on a node's network.
    ///
    /// # Errors
    ///
    /// Propagates the gateway's failure.
    pub async fn rebuild_dhcp(&self, node: NodeId, network: &str) -> Result<(), DomainError> {
        let gateway = Arc::clone(&self.gateway);
        let parity: &dyn NodeGatewayParity = gateway.as_ref();
        parity.rebuild_dhcp(node, network).await
    }
}

/// Convenience: build a failover event record.
#[must_use]
pub fn failover_event(from: NodeId, to: NodeId, at: jiff::Timestamp) -> FailoverEvent {
    FailoverEvent { from, to, at }
}
