//! `tonic` `NodeAgent` service implementation backed by the `ProviderRegistry`.

pub mod mapping;
pub mod parity;
pub mod service;

#[cfg(test)]
mod service_tests;

pub use service::{
    NodeAgentService, NodeIdentity, NodeStatsSource, NodeSystemSource, StreamTiming,
};
