//! API keys: scoped bearer credentials for users and organizations.

pub mod key;
pub mod repository;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use key::{ApiKey, KeyOwner};
pub use repository::ApiKeyRepository;
