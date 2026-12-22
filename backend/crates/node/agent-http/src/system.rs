//! Node identity and host fact sources the action server reports.

use std::collections::BTreeMap;

use agent_core::{NodeDiagnostics, NodeStats, NodeSystemInfo};

/// The node identity the agent answers with.
#[derive(Debug, Clone)]
pub struct NodeIdentity {
    /// The node this agent runs on.
    pub node_id: String,
    /// Software the node runs, keyed by name.
    pub software_versions: BTreeMap<String, String>,
}

/// A source of node-level readings, so the server stays testable.
pub trait NodeStatsSource: Send + Sync {
    /// Read the node once.
    fn read(&self) -> NodeStats;
}

impl<F> NodeStatsSource for F
where
    F: Fn() -> NodeStats + Send + Sync,
{
    fn read(&self) -> NodeStats {
        self()
    }
}

/// A source of host system facts, IP addresses, and diagnostics.
pub trait NodeSystemSource: Send + Sync {
    /// System information about the host.
    fn system_info(&self) -> NodeSystemInfo;
    /// IP addresses assigned to the host.
    fn addresses(&self) -> Vec<String>;
    /// Recent log lines and endpoint information.
    fn diagnostics(&self) -> NodeDiagnostics;
}
