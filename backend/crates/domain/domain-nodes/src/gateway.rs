//! The node gateway port: the panel's view of the agent on a node.
//!
//! The panel never speaks gRPC itself; `agent-client` implements this port over
//! a tonic client, and tests implement it with a fake.

use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use serde::{Deserialize, Serialize};

/// What the agent reports about itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeInfo {
    /// Agent version, as the node builds it.
    pub version: String,
    /// Instance kinds the node can host (`container`, `vm`, `game`).
    pub supported_kinds: Vec<String>,
}

/// Resource usage the agent reports for its node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeStats {
    /// Load average over the last minute, in hundredths.
    pub load_centi: u32,
    /// Memory in use, in megabytes.
    pub memory_used_mb: u64,
    /// Total memory, in megabytes.
    pub memory_total_mb: u64,
}

/// What a node needs to know to create an instance.
///
/// The port takes plain values rather than the server record: `domain-nodes` and
/// `domain-servers` are siblings, and neither may depend on the other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceRequest {
    /// The instance kind (`vm`, `container`, `game`).
    pub kind: String,
    /// Virtual CPU cores.
    pub cores: u32,
    /// Memory, in megabytes.
    pub memory_mb: u64,
    /// Disk, in gigabytes.
    pub disk_gb: u64,
    /// The image to create it from.
    pub image: String,
}

/// A power operation a caller may request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerAction {
    /// Power on.
    Start,
    /// Power off, waiting for a clean shutdown.
    Stop,
    /// Reboot.
    Restart,
    /// Power off immediately.
    Kill,
}

/// Resource usage the agent reports for one instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceStats {
    /// CPU in use, as hundredths of one core.
    pub cpu_centi: u32,
    /// Memory in use, in megabytes.
    pub memory_used_mb: u64,
    /// Memory the instance may use, in megabytes.
    pub memory_limit_mb: u64,
    /// Disk in use, in gigabytes.
    pub disk_used_gb: u64,
}

/// One console frame travelling in either direction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsoleFrame {
    /// Bytes the instance printed.
    Output(Vec<u8>),
    /// Bytes the user typed.
    Input(Vec<u8>),
    /// The terminal was resized.
    Resize {
        /// Columns.
        columns: u32,
        /// Rows.
        rows: u32,
    },
}

/// Calls the panel makes to a node's agent.
#[async_trait]
pub trait NodeGateway: Send + Sync {
    /// Ask the agent who it is, which doubles as a reachability check.
    async fn info(&self, node: NodeId) -> Result<NodeInfo, DomainError>;

    /// Read the node's resource usage.
    async fn stats(&self, node: NodeId) -> Result<NodeStats, DomainError>;

    /// Create the instance a server describes, returning the provider's id.
    async fn create_instance(
        &self,
        node: NodeId,
        request: &InstanceRequest,
    ) -> Result<String, DomainError>;

    /// Remove an instance from the node.
    async fn delete_instance(&self, node: NodeId, provider_id: &str) -> Result<(), DomainError>;

    /// Apply a power action to an instance.
    async fn power_instance(
        &self,
        node: NodeId,
        provider_id: &str,
        action: PowerAction,
    ) -> Result<(), DomainError>;

    /// Read one instance's resource usage.
    async fn instance_stats(
        &self,
        node: NodeId,
        provider_id: &str,
    ) -> Result<InstanceStats, DomainError>;

    /// Attach to an instance's console, driving it until either side closes.
    ///
    /// The port takes channels rather than returning a stream, so the
    /// implementation owns the transport task and the caller only moves frames.
    async fn open_console(
        &self,
        node: NodeId,
        provider_id: &str,
        input: tokio::sync::mpsc::UnboundedReceiver<ConsoleFrame>,
        output: tokio::sync::mpsc::UnboundedSender<ConsoleFrame>,
    ) -> Result<(), DomainError>;
}

/// Run the [`NodeGateway`] contract against one implementation.
///
/// `build` receives the node the implementation should answer for; the same id
/// is then asked for. Any other id must be reported as absent.
pub async fn run_contract(build: impl Fn(NodeId) -> Arc<dyn NodeGateway>) {
    let known = NodeId::new();
    let gateway = build(known);

    reports_info_for_the_known_node(gateway.as_ref(), known).await;
    reports_stats_for_the_known_node(gateway.as_ref(), known).await;
    fails_for_an_unknown_node(gateway.as_ref(), NodeId::new()).await;
}

async fn reports_info_for_the_known_node(gateway: &dyn NodeGateway, node: NodeId) {
    let info = gateway.info(node).await.expect("the fake knows the node");

    assert_ne!(info.version, "");
    assert!(info.supported_kinds.contains(&"container".to_owned()));
}

async fn reports_stats_for_the_known_node(gateway: &dyn NodeGateway, node: NodeId) {
    let stats = gateway.stats(node).await.expect("the fake knows the node");

    assert!(stats.memory_total_mb >= stats.memory_used_mb);
}

async fn fails_for_an_unknown_node(gateway: &dyn NodeGateway, unknown: NodeId) {
    let error = gateway
        .info(unknown)
        .await
        .expect_err("the fake only knows the node it was built for");

    assert!(matches!(error, DomainError::NotFound { .. }), "{error}");
}

#[cfg(feature = "fakes")]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::FakeNodeGateway;

    #[tokio::test]
    async fn fake_gateway_honours_the_contract() {
        run_contract(|id| Arc::new(FakeNodeGateway::answering_for(id))).await;
    }
}
