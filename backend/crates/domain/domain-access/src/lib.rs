//! Access control: the permission vocabulary and roles that grant them.

pub mod permission;
pub mod repository;
pub mod role;
pub mod set;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use permission::Permission;
pub use repository::RoleRepository;
pub use role::{ROOT_ADMIN_ROLE_NAME, Role};
pub use set::PermissionSet;
