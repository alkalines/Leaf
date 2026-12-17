//! `OrganizationService`: organizations, memberships, invitations, and the
//! active-organization preference.

pub mod fakes;
pub mod service;

pub use fakes::InMemoryActiveOrganizationStore;
pub use service::{ActiveOrganizationStore, OrganizationResources, OrganizationService};
