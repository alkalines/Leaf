//! A configured external identity provider (generic OIDC, social OAuth, or
//! organization SSO).

use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use leaf_kernel::id::{IdentityProviderId, OrganizationId};
use serde::{Deserialize, Serialize};

/// Which sign-in protocol a provider speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProviderKind {
    /// Generic `OpenID Connect`.
    Oidc,
    /// A social OAuth provider (Google, GitHub, ...).
    Social,
    /// An OIDC provider scoped to one organization.
    Organization,
}

impl ProviderKind {
    /// The persisted form.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Oidc => "oidc",
            Self::Social => "social",
            Self::Organization => "organization",
        }
    }

    /// Whether this kind is configured by an issuer URL.
    #[must_use]
    pub const fn uses_issuer(self) -> bool {
        matches!(self, Self::Oidc | Self::Organization)
    }
}

impl FromStr for ProviderKind {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text.trim() {
            "oidc" => Ok(Self::Oidc),
            "social" => Ok(Self::Social),
            "organization" => Ok(Self::Organization),
            other => Err(DomainError::validation(
                "kind",
                format!("unknown provider kind {other}"),
            )),
        }
    }
}

impl fmt::Display for ProviderKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Whether text looks like an absolute http(s) URL with a host.
#[must_use]
pub fn is_valid_url(text: &str) -> bool {
    let Some(rest) = text
        .strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"))
    else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or_default();
    !host.is_empty() && !text.chars().any(char::is_whitespace)
}

/// A configured identity provider.
///
/// A disabled provider may be incomplete (the administrator is part-way
/// through filling it in); `enable` and `validate_for_enable` refuse to turn
/// an incomplete one on, which is the 422 the spec requires.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdentityProvider {
    id: IdentityProviderId,
    kind: ProviderKind,
    provider_id: String,
    issuer: Option<String>,
    client_id: String,
    client_secret: String,
    scopes: Vec<String>,
    callback_url: String,
    enabled: bool,
    organization_id: Option<OrganizationId>,
}

impl IdentityProvider {
    /// Build a provider from already-parsed values.
    ///
    /// # Errors
    ///
    /// Returns `DomainError::Validation` for a blank provider id or a
    /// malformed issuer or callback URL when one is present.
    #[expect(
        clippy::too_many_arguments,
        reason = "a provider configuration is ten fields by nature; a builder would hide the mapping"
    )]
    pub fn new(
        id: IdentityProviderId,
        kind: ProviderKind,
        provider_id: impl Into<String>,
        issuer: Option<String>,
        client_id: impl Into<String>,
        client_secret: impl Into<String>,
        scopes: Vec<String>,
        callback_url: impl Into<String>,
        enabled: bool,
        organization_id: Option<OrganizationId>,
    ) -> Result<Self, DomainError> {
        let provider_id = provider_id.into();
        if provider_id.trim().is_empty() {
            return Err(DomainError::validation("provider_id", "blank"));
        }
        let issuer = issuer.filter(|value| !value.trim().is_empty());
        if let Some(issuer) = &issuer
            && !is_valid_url(issuer)
        {
            return Err(DomainError::validation("issuer", "not a valid URL"));
        }
        let callback_url = callback_url.into();
        if !callback_url.trim().is_empty() && !is_valid_url(&callback_url) {
            return Err(DomainError::validation("callback_url", "not a valid URL"));
        }
        let provider = Self {
            id,
            kind,
            provider_id,
            issuer,
            client_id: client_id.into(),
            client_secret: client_secret.into(),
            scopes,
            callback_url,
            enabled: false,
            organization_id,
        };
        if enabled {
            provider.validate_for_enable()?;
            return Ok(Self {
                enabled: true,
                ..provider
            });
        }
        Ok(provider)
    }

    /// Check this provider is complete enough to sign users in with.
    ///
    /// # Errors
    ///
    /// Returns `DomainError::Validation` (which transport maps to 422)
    /// naming the first missing required field.
    pub fn validate_for_enable(&self) -> Result<(), DomainError> {
        if self.kind.uses_issuer()
            && self
                .issuer
                .as_deref()
                .is_none_or(|issuer| issuer.trim().is_empty())
        {
            return Err(DomainError::validation("issuer", "required to enable"));
        }
        if self.client_id.trim().is_empty() {
            return Err(DomainError::validation("client_id", "required to enable"));
        }
        if self.client_secret.trim().is_empty() {
            return Err(DomainError::validation(
                "client_secret",
                "required to enable",
            ));
        }
        if self.callback_url.trim().is_empty() {
            return Err(DomainError::validation(
                "callback_url",
                "required to enable",
            ));
        }
        Ok(())
    }

    /// Turn the provider on.
    ///
    /// # Errors
    ///
    /// Returns `DomainError::Validation` when a required field is missing.
    pub fn enable(&mut self) -> Result<(), DomainError> {
        self.validate_for_enable()?;
        self.enabled = true;
        Ok(())
    }

    /// Turn the provider off.
    pub fn disable(&mut self) {
        self.enabled = false;
    }

    /// The configuration identifier.
    #[must_use]
    pub fn id(&self) -> IdentityProviderId {
        self.id
    }

    /// The protocol this provider speaks.
    #[must_use]
    pub fn kind(&self) -> ProviderKind {
        self.kind
    }

    /// The stable slug callers use to address the provider.
    #[must_use]
    pub fn provider_id(&self) -> &str {
        &self.provider_id
    }

    /// The issuer URL, for OIDC kinds.
    #[must_use]
    pub fn issuer(&self) -> Option<&str> {
        self.issuer.as_deref()
    }

    /// The OAuth/OIDC client id.
    #[must_use]
    pub fn client_id(&self) -> &str {
        &self.client_id
    }

    /// The client secret. Callers must never log it or return it to a
    /// non-administrator.
    #[must_use]
    pub fn client_secret(&self) -> &str {
        &self.client_secret
    }

    /// The scopes requested at sign-in.
    #[must_use]
    pub fn scopes(&self) -> &[String] {
        &self.scopes
    }

    /// The redirect URI registered with the provider.
    #[must_use]
    pub fn callback_url(&self) -> &str {
        &self.callback_url
    }

    /// Whether sign-in through this provider is offered.
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// The organization this provider belongs to, when scoped to one.
    #[must_use]
    pub fn organization_id(&self) -> Option<OrganizationId> {
        self.organization_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn provider(enabled: bool) -> IdentityProvider {
        IdentityProvider::new(
            IdentityProviderId::new(),
            ProviderKind::Oidc,
            "oidc",
            Some("https://issuer.example.com".to_owned()),
            "client-id",
            "client-secret",
            vec!["openid".to_owned()],
            "https://panel.example.com/auth/oidc/callback",
            enabled,
            None,
        )
        .expect("complete provider")
    }

    #[test]
    fn enabling_without_issuer_is_rejected() {
        let mut incomplete = IdentityProvider::new(
            IdentityProviderId::new(),
            ProviderKind::Oidc,
            "oidc",
            None,
            "client-id",
            "client-secret",
            vec![],
            "https://panel.example.com/cb",
            false,
            None,
        )
        .expect("a disabled provider may be incomplete");

        let error = incomplete.enable().expect_err("issuer required");
        assert!(
            matches!(
                error,
                DomainError::Validation {
                    field: "issuer",
                    ..
                }
            ),
            "{error}"
        );
    }

    #[test]
    fn enabling_without_client_secret_is_rejected() {
        let mut incomplete = IdentityProvider::new(
            IdentityProviderId::new(),
            ProviderKind::Social,
            "google",
            None,
            "client-id",
            "",
            vec![],
            "https://panel.example.com/cb",
            false,
            None,
        )
        .expect("a disabled provider may be incomplete");

        let error = incomplete.enable().expect_err("secret required");
        assert!(
            matches!(
                error,
                DomainError::Validation {
                    field: "client_secret",
                    ..
                }
            ),
            "{error}"
        );
    }

    #[test]
    fn malformed_issuer_url_is_rejected_at_construction() {
        let error = IdentityProvider::new(
            IdentityProviderId::new(),
            ProviderKind::Oidc,
            "oidc",
            Some("not a url".to_owned()),
            "client-id",
            "client-secret",
            vec![],
            "https://panel.example.com/cb",
            false,
            None,
        )
        .expect_err("issuer must be a URL");

        assert!(
            matches!(
                error,
                DomainError::Validation {
                    field: "issuer",
                    ..
                }
            ),
            "{error}"
        );
    }

    #[test]
    fn a_complete_provider_enables() {
        let mut provider = provider(false);
        provider.enable().expect("complete");
        assert!(provider.enabled());
    }
}
