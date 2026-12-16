//! Test doubles for the SSO ports: protocol clients, the WebAuthn engine,
//! session issuance, the signing key, and the challenge store.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use domain_sso::IdentityProvider;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::UserId;

use crate::ports::{
    ChallengeStore, FinishedAuthentication, OAuthClient, OidcClient, SecretKey, SessionIssuer,
    VerifiedAssertion, WebauthnEngine,
};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An `OidcClient` that returns one canned assertion (or one canned error).
#[derive(Debug)]
pub struct FakeOidcClient {
    assertion: Mutex<Result<VerifiedAssertion, DomainError>>,
}

impl FakeOidcClient {
    /// A client whose exchange succeeds with the given assertion.
    #[must_use]
    pub fn new(assertion: VerifiedAssertion) -> Self {
        Self {
            assertion: Mutex::new(Ok(assertion)),
        }
    }

    /// A client whose exchange always fails with the given error.
    #[must_use]
    pub fn failing(error: DomainError) -> Self {
        Self {
            assertion: Mutex::new(Err(error)),
        }
    }

    /// Replace the canned exchange result.
    pub fn set_assertion(&self, assertion: Result<VerifiedAssertion, DomainError>) {
        *lock(&self.assertion) = assertion;
    }
}

impl Default for FakeOidcClient {
    fn default() -> Self {
        Self::new(VerifiedAssertion {
            subject: "oidc-subject-1".to_owned(),
            email: Some("oidc-user@example.com".to_owned()),
        })
    }
}

#[async_trait]
impl OidcClient for FakeOidcClient {
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    async fn authorize_url(
        &self,
        provider: &IdentityProvider,
        state: &str,
    ) -> Result<String, DomainError> {
        Ok(format!(
            "{}/authorize?state={state}&client_id={}",
            provider.issuer().unwrap_or_default(),
            provider.client_id()
        ))
    }

    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    async fn exchange_code(
        &self,
        _provider: &IdentityProvider,
        _code: &str,
    ) -> Result<VerifiedAssertion, DomainError> {
        lock(&self.assertion).clone()
    }
}

/// An `OAuthClient` that returns one canned assertion (or one canned error).
#[derive(Debug)]
pub struct FakeOAuthClient {
    assertion: Mutex<Result<VerifiedAssertion, DomainError>>,
}

impl FakeOAuthClient {
    /// A client whose exchange succeeds with the given assertion.
    #[must_use]
    pub fn new(assertion: VerifiedAssertion) -> Self {
        Self {
            assertion: Mutex::new(Ok(assertion)),
        }
    }

    /// A client whose exchange always fails with the given error.
    #[must_use]
    pub fn failing(error: DomainError) -> Self {
        Self {
            assertion: Mutex::new(Err(error)),
        }
    }
}

impl Default for FakeOAuthClient {
    fn default() -> Self {
        Self::new(VerifiedAssertion {
            subject: "social-subject-1".to_owned(),
            email: Some("social-user@example.com".to_owned()),
        })
    }
}

#[async_trait]
impl OAuthClient for FakeOAuthClient {
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    async fn authorize_url(
        &self,
        provider: &IdentityProvider,
        state: &str,
    ) -> Result<String, DomainError> {
        Ok(format!(
            "https://social.example.com/{}/authorize?state={state}",
            provider.provider_id()
        ))
    }

    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    async fn exchange_code(
        &self,
        _provider: &IdentityProvider,
        _code: &str,
    ) -> Result<VerifiedAssertion, DomainError> {
        lock(&self.assertion).clone()
    }
}

/// A `SessionIssuer` that records who it issued for.
#[derive(Debug, Default)]
pub struct FakeSessionIssuer {
    issued: Mutex<Vec<UserId>>,
}

impl FakeSessionIssuer {
    /// The users sessions were issued for, in order.
    #[must_use]
    pub fn issued_for(&self) -> Vec<UserId> {
        lock(&self.issued).clone()
    }
}

#[async_trait]
impl SessionIssuer for FakeSessionIssuer {
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    async fn issue_session(&self, user_id: UserId) -> Result<String, DomainError> {
        lock(&self.issued).push(user_id);
        Ok(format!("session-{user_id}"))
    }
}

/// A `SecretKey` with a fixed value.
#[derive(Debug, Clone)]
pub struct FixedSecretKey {
    key: Vec<u8>,
}

impl FixedSecretKey {
    /// Build from a string secret.
    #[must_use]
    pub fn new(secret: impl Into<String>) -> Self {
        Self {
            key: secret.into().into_bytes(),
        }
    }
}

impl SecretKey for FixedSecretKey {
    fn key(&self) -> Vec<u8> {
        self.key.clone()
    }
}

/// An in-memory `ChallengeStore`.
#[derive(Debug, Default)]
pub struct InMemoryChallengeStore {
    entries: Mutex<HashMap<String, String>>,
}

#[async_trait]
impl ChallengeStore for InMemoryChallengeStore {
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    async fn put(&self, key: &str, value: &str) -> Result<(), DomainError> {
        lock(&self.entries).insert(key.to_owned(), value.to_owned());
        Ok(())
    }

    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    async fn take(&self, key: &str) -> Result<Option<String>, DomainError> {
        Ok(lock(&self.entries).remove(key))
    }
}

/// A `WebauthnEngine` fake with a transparent credential format: a stored
/// credential is any non-empty string, registration echoes the response
/// back as the credential (prefixed unless already a credential), and
/// authentication succeeds when the response names a stored credential.
/// A response containing "bad" always fails, like a forged assertion.
#[derive(Debug, Default)]
pub struct FakeWebauthnEngine;

impl WebauthnEngine for FakeWebauthnEngine {
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    fn start_registration(
        &self,
        user_id: UserId,
        user_name: &str,
        _display_name: &str,
        _existing_credential_jsons: &[String],
    ) -> Result<(String, String), DomainError> {
        let challenge = format!("fake-registration-challenge-{user_id}");
        let state = format!("reg:{user_id}:{user_name}");
        Ok((challenge, state))
    }

    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    fn finish_registration(
        &self,
        _state_json: &str,
        response_json: &str,
    ) -> Result<String, DomainError> {
        if response_json.contains("bad") || response_json.trim().is_empty() {
            return Err(DomainError::Forbidden);
        }
        if let Some(credential) = response_json.strip_prefix("cred:") {
            Ok(format!("cred:{credential}"))
        } else {
            Ok(format!("cred:{response_json}"))
        }
    }

    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    fn start_authentication(
        &self,
        credential_jsons: &[String],
    ) -> Result<(String, String), DomainError> {
        let state = serde_json::to_string(credential_jsons)
            .map_err(|_| DomainError::unavailable("webauthn state"))?;
        Ok(("fake-authentication-challenge".to_owned(), state))
    }

    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    fn finish_authentication(
        &self,
        state_json: &str,
        response_json: &str,
        credential_jsons: &[String],
    ) -> Result<FinishedAuthentication, DomainError> {
        if response_json.contains("bad") {
            return Err(DomainError::Forbidden);
        }
        let allowed: Vec<String> =
            serde_json::from_str(state_json).unwrap_or_else(|_| credential_jsons.to_vec());
        if !allowed.iter().any(|stored| stored == response_json) {
            return Err(DomainError::Forbidden);
        }
        Ok(FinishedAuthentication {
            updated_credential: response_json.to_owned(),
            matched_credential: response_json.to_owned(),
        })
    }
}
