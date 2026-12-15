//! `NodeService`: node administration and liveness.

pub mod service;

pub use service::{LIVENESS_WINDOW_SECONDS, NewNode, NodeChanges, NodeService};
