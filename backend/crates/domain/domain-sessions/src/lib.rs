//! Device sessions: tracked logins with device metadata and expiry.

pub mod repository;
pub mod session;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use repository::SessionRepository;
pub use session::DeviceSession;
