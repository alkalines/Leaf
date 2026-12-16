//! Organizations: the ownership boundary for servers and volumes.

pub mod organization;
pub mod repository;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use organization::{Invitation, MemberRole, Membership, Organization};
pub use repository::OrganizationRepository;
