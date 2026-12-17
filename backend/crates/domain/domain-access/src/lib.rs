//! Access control: administrative permissions and roles, subuser server
//! permissions, and the server access helper.

pub mod access;
pub mod hooks;
pub mod permission;
pub mod repository;
pub mod role;
pub mod server_permission;
pub mod set;
pub mod subuser;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use access::ServerAccess;
pub use hooks::{AccessEvent, AccessEvents, SftpRevoker};
pub use permission::Permission;
pub use repository::{RoleRepository, SubuserRepository};
pub use role::{ROOT_ADMIN_ROLE_NAME, Role};
pub use server_permission::{ServerPermission, ServerPermissionArea, ServerPermissionSet};
pub use set::PermissionSet;
pub use subuser::{Subuser, SubuserId};
