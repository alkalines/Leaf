//! The production `OAuthClient` over the `oauth2` crate for social providers.
//! Endpoint convention: the configured issuer is the provider base URL and
//! the endpoints are {issuer}/authorize, {issuer}/token, {issuer}/userinfo.

use async_trait::async_trait;
use domain_sso::IdentityProvider;
use leaf_kernel::error::DomainError;
use oauth2::basic::BasicClient;
use oauth2::reqwest;
use oauth2::{
    AuthUrl, AuthorizationCode, ClientId, ClientSecret, CsrfToken, EndpointNotSet, EndpointSet,
    RedirectUrl, Scope, TokenResponse, TokenUrl,
};

use crate::ports::{OAuthClient, VerifiedAssertion};

type ReadyClient =
    BasicClient<EndpointSet, EndpointNotSet, EndpointNotSet, EndpointNotSet, EndpointSet>;

/// Real social OAuth client.
pub struct Oauth2SocialClient {
    http_client: reqwest::Client,
}

impl Oauth2SocialClient {
    /// Build a client.
    ///
    /// # Errors
    ///
    /// Returns `DomainError::Unavailable` when the HTTP client cannot be built.
    pub fn new() -> Result<Self, DomainError> {
        let http_client = reqwest::ClientBuilder::new()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| DomainError::unavailable("http client"))?;
        Ok(Self { http_client })
    }

    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    fn endpoints(provider: &IdentityProvider) -> Result<(String, String, String), DomainError> {
        let base = provider
            .issuer()
            .ok_or_else(|| DomainError::validation("issuer", "required for social provider"))?
            .trim_end_matches('/');
        Ok((
            format!("{base}/authorize"),
            format!("{base}/token"),
            format!("{base}/userinfo"),
        ))
    }

    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    fn client_for(
        provider: &IdentityProvider,
        authorize: String,
        token: String,
    ) -> Result<ReadyClient, DomainError> {
        let auth_url = AuthUrl::new(authorize)
            .map_err(|_| DomainError::validation("issuer", "not a valid URL"))?;
        let token_url = TokenUrl::new(token)
            .map_err(|_| DomainError::validation("issuer", "not a valid URL"))?;
        let redirect = RedirectUrl::new(provider.callback_url().to_owned())
            .map_err(|_| DomainError::validation("callback_url", "not a valid URL"))?;
        Ok(
            BasicClient::new(ClientId::new(provider.client_id().to_owned()))
                .set_auth_uri(auth_url)
                .set_token_uri(token_url)
                .set_client_secret(ClientSecret::new(provider.client_secret().to_owned()))
                .set_redirect_uri(redirect),
        )
    }
}

#[async_trait]
impl OAuthClient for Oauth2SocialClient {
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    async fn authorize_url(
        &self,
        provider: &IdentityProvider,
        state: &str,
    ) -> Result<String, DomainError> {
        let (authorize, token, _userinfo) = Self::endpoints(provider)?;
        let client = Self::client_for(provider, authorize, token)?;
        let state_text = state.to_owned();
        let request = client.authorize_url(|| CsrfToken::new(state_text.clone()));
        let request = provider.scopes().iter().fold(request, |request, scope| {
            request.add_scope(Scope::new(scope.clone()))
        });
        let (url, _csrf) = request.url();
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
        let (authorize, token, userinfo) = Self::endpoints(provider)?;
        let client = Self::client_for(provider, authorize, token)?;
        let token_response = client
            .exchange_code(AuthorizationCode::new(code.to_owned()))
            .request_async(&self.http_client)
            .await
            .map_err(|_| DomainError::Forbidden)?;
        let access = token_response.access_token().secret().to_owned();
        let body = self
            .http_client
            .get(&userinfo)
            .bearer_auth(access)
            .send()
            .await
            .map_err(|_| DomainError::unavailable("social userinfo"))?
            .error_for_status()
            .map_err(|_| DomainError::Forbidden)?
            .text()
            .await
            .map_err(|_| DomainError::Forbidden)?;
        let profile: serde_json::Value =
            serde_json::from_str(&body).map_err(|_| DomainError::Forbidden)?;
        let subject = profile
            .get("sub")
            .or_else(|| profile.get("id"))
            .and_then(serde_json::Value::as_str)
            .ok_or(DomainError::Forbidden)?;
        let email = profile
            .get("email")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        Ok(VerifiedAssertion {
            subject: subject.to_owned(),
            email,
        })
    }
}
