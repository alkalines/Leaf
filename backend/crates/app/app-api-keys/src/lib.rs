//! `ApiKeyService`: scoped API-key creation, listing, revocation, and
//! bearer authentication bounded by the owner's current permissions.

pub mod error;
pub mod hasher;
pub mod service;

pub use error::AuthError;
pub use hasher::{SecretHasher, Sha256SecretHasher};
pub use service::{ApiKeyMetadata, ApiKeyService, AuthenticatedKey};
