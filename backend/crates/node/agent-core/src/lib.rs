//! `InstanceProvider` port, `ProviderRegistry` and `MockProvider` (`mock` feature).
//!
//! Transport-free on purpose: everything here is unit-tested without gRPC, and
//! `agent-grpc` is the only crate that turns these calls into the protocol.

pub mod kind;
pub mod provider;
pub mod registry;
pub mod spec;
pub mod state;
pub mod stats;

#[cfg(any(test, feature = "test-support"))]
pub mod testing;

#[cfg(any(test, feature = "mock"))]
pub mod mock;

pub use kind::InstanceKind;

#[cfg(any(test, feature = "mock"))]
pub use mock::MockProvider;
pub use provider::{
    ConsoleInput, ConsoleSession, ExternalId, InstanceProvider, PowerAction, ProgressSink,
};
pub use registry::ProviderRegistry;
pub use spec::InstanceSpec;
pub use state::InstanceState;
pub use stats::{InstanceStats, NodeStats};

#[cfg(test)]
mod contract_tests;
