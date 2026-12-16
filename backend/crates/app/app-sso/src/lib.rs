//! SSO service: provider configuration, external sign-in, identity
//! linking, organization discovery, signed handoff, and passkeys.

pub mod fakes;
pub mod handoff;
pub mod key;
pub mod oidc_client;
pub mod ports;
pub mod service;
pub mod social_client;
pub mod webauthn_engine;

pub use handoff::{HANDOFF_TTL_SECONDS, HandoffSigner, HmacHandoffSigner};
pub use key::StaticSecretKey;
pub use oidc_client::OpenidConnectClient;
pub use ports::{
    ChallengeStore, OAuthClient, OidcClient, SecretKey, SessionIssuer, VerifiedAssertion,
    WebauthnEngine,
};
pub use service::{
    PasskeyChallenge, ProviderInput, SSO_NO_PASSWORD_HASH, SsoPorts, SsoRedirect, SsoService,
    password_fallback,
};
pub use social_client::Oauth2SocialClient;
pub use webauthn_engine::WebauthnRsEngine;
