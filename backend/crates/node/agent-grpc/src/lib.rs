//! `tonic` `NodeAgent` service implementation backed by the `ProviderRegistry`.

mod config;
mod envelope;
pub mod mapping;
mod observed;
mod operations;
pub mod parity;
pub mod service;

#[cfg(test)]
mod service_tests;

pub use config::NodeConfigApply;
pub use service::{
    NodeAgentService, NodeIdentity, NodeStatsSource, NodeSystemSource, StreamTiming,
};
