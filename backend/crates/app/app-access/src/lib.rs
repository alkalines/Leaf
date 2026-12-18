//! Access use cases: roles and permissions, subuser management, the server
//! permission catalog, and client feature flags.

pub mod actor;
pub mod features;
pub mod ratelimit;
pub mod service;
pub mod subuser;

pub use actor::Actor;
pub use features::ClientFeatures;
pub use ratelimit::{
    RateLimitAction, RateLimitPolicies, RateLimitPolicy, RateLimitRequest, RateLimitSubject,
    RateLimiter,
};
pub use service::{AccessService, NewRole, RoleChanges};
pub use subuser::{SftpLoginOutcome, SftpLoginRequest, SubuserEntry, SubuserService};
