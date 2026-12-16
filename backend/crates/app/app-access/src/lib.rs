//! Access use cases: role management, subuser management, the server
//! permission catalog, and client feature flags.

pub mod features;
pub mod role;
pub mod subuser;

pub use features::ClientFeatures;
pub use role::{RoleChanges, RoleService};
pub use subuser::{SubuserEntry, SubuserService};
