//! Mounts: shared volumes attached to eggs, nodes, and servers.

pub mod mount;
pub mod ports;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use mount::{
    AppliedMount, CONTAINER_HOME, Mount, MountId, MountTarget, RESERVED_PATHS,
    validate_source_path, validate_target_path,
};
pub use ports::MountRepository;
