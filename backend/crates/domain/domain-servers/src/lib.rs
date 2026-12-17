//! Servers: instances (VMs, containers, game servers) users create and control.

pub mod allocation;
pub mod job;
pub mod kind;
pub mod owner;
pub mod power;
pub mod repository;
pub mod server;
pub mod spec;
pub mod status;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use allocation::Allocation;
pub use job::JobQueue;
pub use kind::ServerKind;
pub use owner::ServerOwner;
pub use power::{PowerAction, PowerActionRecord, PowerActionStatus};
pub use repository::ServerRepository;
pub use server::Server;
pub use spec::ServerSpec;
pub use status::ServerStatus;
