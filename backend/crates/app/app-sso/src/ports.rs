//! Ports the SSO service depends on: the external protocol clients, the
//! WebAuthn engine, session issuance, the handoff secret, and the
//! challenge store. Production adapters live beside this module
//! (openidconnect, oauth2, webauthn-rs); tests use the fakes.

use async_trait::async_trait;
use domain_sso::IdentityProvider;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::UserId;

/// An identity assertion a provider made about a user, after the client
/// verified it. The service trusts this only because the client checked
/// the signature and expiry before returning it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedAssertion {
    /// The subject identifier at the provider.
    pub subject: String,
    /// The email the provider reported, when it reported one.
    pub email: Option<String>,
}

/// The generic OIDC client port.
#[async_trait]
pub trait OidcClient: Send + Sync {
    /// Build the authorization URL for one sign-in attempt.
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    async fn authorize_url(
        &self,
        provider: &IdentityProvider,
        state: &str,
    ) -> Result<String, DomainError>;

    /// Exchange an authorization code and verify the returned ID token.
    ///
    /// # Errors
    ///
    /// Returns `DomainError::Forbidden` for an invalid or expired assertion
    /// and `DomainError::Unavailable` when the provider cannot be reached.
    async fn exchange_code(
        &self,
        provider: &IdentityProvider,
        code: &str,
    ) -> Result<VerifiedAssertion, DomainError>;
}

/// The social OAuth client port.
#[async_trait]
pub trait OAuthClient: Send + Sync {
    /// Build the authorization URL for one sign-in attempt.
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    async fn authorize_url(
        &self,
        provider: &IdentityProvider,
        state: &str,
    ) -> Result<String, DomainError>;

    /// Exchange an authorization code and fetch the verified profile.
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    async fn exchange_code(
        &self,
        provider: &IdentityProvider,
        code: &str,
    ) -> Result<VerifiedAssertion, DomainError>;
}

/// Issues authenticated panel sessions for a user. The HTTP layer maps the
/// returned opaque token to the session cookie; the fake records instead.
#[async_trait]
pub trait SessionIssuer: Send + Sync {
    /// Issue a session for a user and return its opaque token.
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    async fn issue_session(&self, user_id: UserId) -> Result<String, DomainError>;
}

/// The signing key for handoff tokens, supplied by configuration.
pub trait SecretKey: Send + Sync {
    /// The raw signing key bytes.
    fn key(&self) -> Vec<u8>;
}

/// Short-lived storage for WebAuthn ceremony state, keyed by an opaque
/// challenge id the service hands to the browser.
#[async_trait]
pub trait ChallengeStore: Send + Sync {
    /// Store ceremony state under a key.
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    async fn put(&self, key: &str, value: &str) -> Result<(), DomainError>;

    /// Consume and return the state under a key (single use).
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    async fn take(&self, key: &str) -> Result<Option<String>, DomainError>;
}

/// The outcome of a finished WebAuthn authentication: the credential the
/// authenticator matched (its stored form) and its updated stored form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinishedAuthentication {
    /// The stored credential to persist now (its counter moved).
    pub updated_credential: String,
    /// The stored credential exactly as it was before this sign-in.
    pub matched_credential: String,
}

/// The WebAuthn engine port. Ceremony state and credentials travel as
/// opaque JSON strings so the service never learns the engine format;
/// the production adapter is webauthn-rs.
pub trait WebauthnEngine: Send + Sync {
    /// Start a registration ceremony. Returns (challenge JSON, state JSON).
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    fn start_registration(
        &self,
        user_id: UserId,
        user_name: &str,
        display_name: &str,
        existing_credential_jsons: &[String],
    ) -> Result<(String, String), DomainError>;

    /// Finish a registration ceremony. Returns the credential JSON to store.
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    fn finish_registration(
        &self,
        state_json: &str,
        response_json: &str,
    ) -> Result<String, DomainError>;

    /// Start an authentication ceremony over stored credentials.
    /// Returns (challenge JSON, state JSON).
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    fn start_authentication(
        &self,
        credential_jsons: &[String],
    ) -> Result<(String, String), DomainError>;

    /// Finish an authentication ceremony.
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    fn finish_authentication(
        &self,
        state_json: &str,
        response_json: &str,
        credential_jsons: &[String],
    ) -> Result<FinishedAuthentication, DomainError>;
}
