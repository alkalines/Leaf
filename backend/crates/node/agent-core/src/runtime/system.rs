//! Provider inventory and capability snapshot.
//!
//! Host facts (system information, node stats, addresses, and diagnostics) are
//! supplied by the service layer's system and stats sources; this group stays
//! limited to what the runtime itself owns.

use crate::capabilities::CapabilitySnapshot;
use crate::kind::InstanceKind;
use crate::runtime::NodeRuntime;

/// Provider inventory and capability snapshot.
pub struct System {
    runtime: NodeRuntime,
}

impl System {
    pub(crate) fn new(runtime: NodeRuntime) -> Self {
        Self { runtime }
    }

    /// The kinds the registered providers serve.
    #[must_use]
    pub fn kinds(&self) -> Vec<InstanceKind> {
        self.runtime.registry().kinds()
    }

    /// The node's capability snapshot.
    #[must_use]
    pub fn capabilities(&self) -> CapabilitySnapshot {
        self.runtime.capabilities()
    }
}
