//! The production `OidcClient` over the `openidconnect` crate: discovery from
//! the configured issuer, authorization-code exchange, and ID token
//! verification (signature and expiry) by the library verifier.

use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use domain_sso::IdentityProvider;
use leaf_kernel::error::DomainError;
use openidconnect::core::{CoreAuthenticationFlow, CoreClient, CoreProviderMetadata};
use openidconnect::reqwest;
use openidconnect::{
    AuthorizationCode, ClientId, ClientSecret, CsrfToken, EndpointMaybeSet, EndpointNotSet,
    EndpointSet, IssuerUrl, Nonce, PkceCodeChallenge, PkceCodeVerifier, RedirectUrl, Scope,
    TokenResponse,
};

use crate::ports::{OidcClient, VerifiedAssertion};

type ReadyClient = CoreClient<
    EndpointSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointMaybeSet,
    EndpointMaybeSet,
>;

/// Real OIDC client. Discovery runs per call (providers are admin
/// configured and calls are sign-in shaped, not hot), and the PKCE
/// verifier from `authorize_url` is kept for the matching exchange.
pub struct OpenidConnectClient {
    http_client: reqwest::Client,
    pkce_verifier: Mutex<Option<String>>,
}

impl OpenidConnectClient {
    /// Build a client with redirects disabled (SSRF hardening for
    /// discovery and token calls to admin-configured issuers).
    ///
    /// # Errors
    ///
    /// Returns `DomainError::Unavailable` when the HTTP client cannot be built.
    pub fn new() -> Result<Self, DomainError> {
        let http_client = reqwest::ClientBuilder::new()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| DomainError::unavailable("http client"))?;
        Ok(Self {
            http_client,
            pkce_verifier: Mutex::new(None),
        })
    }

    fn verifier(&self) -> MutexGuard<'_, Option<String>> {
        self.pkce_verifier
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    async fn client_for(&self, provider: &IdentityProvider) -> Result<ReadyClient, DomainError> {
        let issuer_text = provider
            .issuer()
            .ok_or_else(|| DomainError::validation("issuer", "required"))?;
        let issuer = IssuerUrl::new(issuer_text.to_owned())
            .map_err(|_| DomainError::validation("issuer", "not a valid URL"))?;
        let metadata = CoreProviderMetadata::discover_async(issuer, &self.http_client)
            .await
            .map_err(|_| DomainError::unavailable("oidc discovery"))?;
        let redirect = RedirectUrl::new(provider.callback_url().to_owned())
            .map_err(|_| DomainError::validation("callback_url", "not a valid URL"))?;
        Ok(CoreClient::from_provider_metadata(
            metadata,
            ClientId::new(provider.client_id().to_owned()),
            Some(ClientSecret::new(provider.client_secret().to_owned())),
        )
        .set_redirect_uri(redirect))
    }
}

#[async_trait]
impl OidcClient for OpenidConnectClient {
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    async fn authorize_url(
        &self,
        provider: &IdentityProvider,
        state: &str,
    ) -> Result<String, DomainError> {
        let client = self.client_for(provider).await?;
        let (pkce_challenge, pkce_verifier) = PkceCodeChallenge::new_random_sha256();
        *self.verifier() = Some(pkce_verifier.secret().to_owned());
        let state_owned = state.to_owned();
        let request = client
            .authorize_url(
                CoreAuthenticationFlow::AuthorizationCode,
                move || CsrfToken::new(state_owned.clone()),
                Nonce::new_random,
            )
            .set_pkce_challenge(pkce_challenge);
        let request = provider.scopes().iter().fold(request, |request, scope| {
            request.add_scope(Scope::new(scope.clone()))
        });
        let (url, _csrf, _nonce) = request.url();
        Ok(url.to_string())
    }

    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    async fn exchange_code(
        &self,
        provider: &IdentityProvider,
        code: &str,
    ) -> Result<VerifiedAssertion, DomainError> {
        let client = self.client_for(provider).await?;
        let request = client
            .exchange_code(AuthorizationCode::new(code.to_owned()))
            .map_err(|_| DomainError::Forbidden)?;
        let request = match self.verifier().take() {
            Some(secret) => request.set_pkce_verifier(PkceCodeVerifier::new(secret)),
            None => request,
        };
        let token_response = request
            .request_async(&self.http_client)
            .await
            .map_err(|_| DomainError::Forbidden)?;
        let id_token = token_response.id_token().ok_or(DomainError::Forbidden)?;
        let verifier = client.id_token_verifier();
        let claims = id_token
            .claims(&verifier, |_: Option<&Nonce>| Ok::<(), String>(()))
            .map_err(|_| DomainError::Forbidden)?;
        Ok(VerifiedAssertion {
            subject: claims.subject().as_str().to_owned(),
            email: claims.email().map(|email| email.as_str().to_owned()),
        })
    }
}
