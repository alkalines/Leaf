//! `IncusProvider`: `InstanceProvider` adapter over the Incus unix socket.
//!
//! The Incus API client only builds on unix hosts; on other platforms the
//! transport is absent and the mock provider is used instead. Everything above
//! this crate sees only [`IncusApi`], so swapping the client is a local change.

mod api;
mod catalog;
mod files;
mod vnc;

pub use vnc::{VncPorts, fresh_password, ports as vnc_ports, raw_qemu};

pub use api::{
    IncusApi, IncusConsole, IncusCreate, IncusCreateRequest, IncusError, IncusFileKind,
    IncusFileMeta, IncusFileResponse, IncusInstance, IncusInstanceState, IncusKind, IncusOperation,
    IncusStatus, IncusTransport, IncusWebSocket,
};
pub use files::UrlFetcher;

#[cfg(unix)]
mod socket;

#[cfg(unix)]
pub use socket::{ConfigSocketTransport, UnixSocketTransport};

mod capabilities;
mod provider;

pub use provider::{IncusProvider, IncusSettings};
