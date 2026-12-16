//! Access control: administrative role permissions, the resolved actor, the
//! server access helper, and subuser server permissions.

pub mod access;
pub mod actor;
pub mod hooks;
pub mod permission;
pub mod repository;
pub mod role;
pub mod subuser;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use access::ServerAccess;
pub use actor::Actor;
pub use hooks::{AccessEvent, AccessEvents, SftpRevoker};
pub use permission::{
    AdminPermission, ServerPermission, ServerPermissionArea, ServerPermissionSet,
};
pub use repository::{RoleRepository, SubuserRepository};
pub use role::{ROOT_ADMIN_NAME, Role, RoleId};
pub use subuser::{Subuser, SubuserId};
