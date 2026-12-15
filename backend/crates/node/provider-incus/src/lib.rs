//! `IncusProvider`: `InstanceProvider` adapter over the Incus unix socket.
//!
//! The Incus API client only builds on unix hosts; on other platforms this crate
//! compiles to an empty library and the mock provider is used instead.
