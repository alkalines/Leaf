//! Minimal `UPnP` IGD responder for per-instance dynamic port mappings.

pub mod gateway;
pub mod protocol;
pub mod server;

pub use gateway::{SoapReply, UpnpGateway};
pub use server::{BindFailure, BoundAddresses, RunningServer, serve, start};
