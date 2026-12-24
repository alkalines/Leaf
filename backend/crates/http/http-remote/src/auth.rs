//! Node E2EE authentication for the daemon-facing routes.

use http_core::e2ee::E2eeNode;
use leaf_kernel::id::NodeId;

/// Resolve the calling node from the authenticated E2EE session.
pub(crate) fn authenticate(caller: &E2eeNode) -> NodeId {
    caller.node_id
}
