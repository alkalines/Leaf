//! SSO: identity provider configurations, linked identities, passkeys,
//! and email-change activity records.

pub mod email_change;
pub mod identity;
pub mod passkey;
pub mod provider;
pub mod repository;

#[cfg(feature = "fakes")]
pub mod fakes;
#[cfg(feature = "fakes")]
pub use fakes::{
    InMemoryEmailChangeRepository, InMemoryIdentityProviderRepository,
    InMemoryLinkedIdentityRepository, InMemoryPasskeyRepository,
};

pub use email_change::EmailChangeRecord;
pub use identity::LinkedIdentity;
pub use passkey::PasskeyCredential;
pub use provider::{IdentityProvider, ProviderKind};
pub use repository::{
    EmailChangeRepository, IdentityProviderRepository, LinkedIdentityRepository, PasskeyRepository,
    SsoSeed,
};
