//! `SsoService`: provider configuration and sign-in (OIDC, social, and
//! organization discovery), identity linking, signed session handoff,
//! and passkeys. Every protocol edge sits behind a port, so the service
//! is tested over fakes; the production adapters are openidconnect,
//! oauth2, and webauthn-rs.

use std::str::FromStr;
use std::sync::Arc;

use domain_extensions::ExtensionPointRegistry;
use domain_organizations::OrganizationRepository;
use domain_sso::{
    EmailChangeRecord, EmailChangeRepository, IdentityProvider, IdentityProviderRepository,
    LinkedIdentity, LinkedIdentityRepository, PasskeyCredential, PasskeyRepository, ProviderKind,
};
use domain_users::{Email, PasswordHash, User, UserRepository, Username};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{IdentityProviderId, OrganizationId, PasskeyId, UserId};
use uuid::Uuid;

use crate::handoff::{HANDOFF_TTL_SECONDS, HandoffSigner};
use crate::ports::{
    ChallengeStore, OAuthClient, OidcClient, SessionIssuer, VerifiedAssertion, WebauthnEngine,
};

/// The password-hash placeholder for accounts created by external
/// sign-in. It is not a usable password (the hasher cannot verify any
/// input against it), and unlink/removal checks treat it as "no password
/// fallback".
pub const SSO_NO_PASSWORD_HASH: &str = "!external-only";

/// The ports the SSO service needs.
pub struct SsoPorts {
    /// Account storage.
    pub users: Arc<dyn UserRepository>,
    /// Organization storage, for SSO discovery.
    pub organizations: Arc<dyn OrganizationRepository>,
    /// Provider configuration storage.
    pub providers: Arc<dyn IdentityProviderRepository>,
    /// Linked identity storage.
    pub identities: Arc<dyn LinkedIdentityRepository>,
    /// Passkey storage.
    pub passkeys: Arc<dyn PasskeyRepository>,
    /// Email-change activity storage.
    pub email_changes: Arc<dyn EmailChangeRepository>,
    /// Generic OIDC protocol client.
    pub oidc: Arc<dyn OidcClient>,
    /// Social OAuth protocol client.
    pub oauth: Arc<dyn OAuthClient>,
    /// Session issuance for handoff redemption and console reuse.
    pub sessions: Arc<dyn SessionIssuer>,
    /// Handoff token signer.
    pub handoff: Arc<dyn HandoffSigner>,
    /// The clock.
    pub clock: Arc<dyn Clock>,
    /// The WebAuthn engine.
    pub web: Arc<dyn WebauthnEngine>,
    /// WebAuthn ceremony state storage.
    pub challenges: Arc<dyn ChallengeStore>,
}

/// What an administrator supplies to save a provider configuration.
#[derive(Debug, Clone)]
pub struct ProviderInput {
    /// The configuration to update, when saving over an existing one.
    pub id: Option<IdentityProviderId>,
    /// The protocol this provider speaks.
    pub kind: ProviderKind,
    /// The stable slug callers address it by.
    pub provider_id: String,
    /// The issuer URL (OIDC kinds).
    pub issuer: Option<String>,
    /// The client id.
    pub client_id: String,
    /// The client secret.
    pub client_secret: String,
    /// The scopes to request.
    pub scopes: Vec<String>,
    /// The redirect URI registered with the provider.
    pub callback_url: String,
    /// Whether to turn it on (validated before this is honored).
    pub enabled: bool,
    /// The organization scope, when this provider belongs to one.
    pub organization_id: Option<OrganizationId>,
}

/// Where email-first discovery sends a sign-in attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SsoRedirect {
    /// The provider configuration to start sign-in with.
    pub provider_id: IdentityProviderId,
    /// The organization whose SSO applies.
    pub organization_id: OrganizationId,
    /// The authorize URL to redirect the browser to.
    pub authorize_url: String,
}

/// The result of starting a passkey ceremony.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasskeyChallenge {
    /// The opaque id the browser presents when finishing.
    pub challenge_id: String,
    /// The ceremony challenge JSON for the browser.
    pub challenge_json: String,
}

/// External sign-in, passkeys, linking, discovery, and handoff.
pub struct SsoService {
    ports: SsoPorts,
    extension_points: Option<Arc<ExtensionPointRegistry>>,
}

impl SsoService {
    /// Build the service over its ports.
    #[must_use]
    pub fn new(ports: SsoPorts) -> Self {
        Self {
            ports,
            extension_points: None,
        }
    }

    /// Include OAuth providers registered by enabled extensions in the
    /// provider catalog.
    #[must_use]
    pub fn with_extension_points(mut self, registry: Arc<ExtensionPointRegistry>) -> Self {
        self.extension_points = Some(registry);
        self
    }

    /// OAuth providers contributed by enabled extensions.
    #[must_use]
    pub fn oauth_providers(&self) -> Vec<domain_extensions::OAuthProviderDefinition> {
        self.extension_points
            .as_ref()
            .map_or_else(Vec::new, |registry| registry.oauth_providers())
    }

    // -- Provider configuration -------------------------------------------

    /// Create or update a provider configuration. Enabling validates the
    /// required fields for the kind.
    ///
    /// # Errors
    ///
    /// Returns `DomainError::Validation` when enabling an incomplete
    /// provider or when a URL is malformed.
    pub async fn save_provider(
        &self,
        input: ProviderInput,
    ) -> Result<IdentityProvider, DomainError> {
        let id = input.id.unwrap_or_default();
        let provider = IdentityProvider::new(
            id,
            input.kind,
            input.provider_id,
            input.issuer,
            input.client_id,
            input.client_secret,
            input.scopes,
            input.callback_url,
            input.enabled,
            input.organization_id,
        )?;
        if input.id.is_some() {
            self.ports.providers.update(&provider).await?;
        } else {
            self.ports.providers.create(&provider).await?;
        }
        Ok(provider)
    }

    /// Find one provider configuration.
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    pub async fn get_provider(
        &self,
        id: IdentityProviderId,
    ) -> Result<Option<IdentityProvider>, DomainError> {
        self.ports.providers.find_by_id(id).await
    }

    /// Every provider configuration.
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    pub async fn list_providers(&self) -> Result<Vec<IdentityProvider>, DomainError> {
        self.ports.providers.list().await
    }

    /// Enabled providers offered on the sign-in view: installation-wide
    /// ones only; organization SSO is reached through discovery instead.
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    pub async fn list_sign_in_providers(&self) -> Result<Vec<IdentityProvider>, DomainError> {
        let enabled = self.ports.providers.list_enabled().await?;
        Ok(enabled
            .into_iter()
            .filter(|provider| provider.organization_id().is_none())
            .collect())
    }

    /// Turn a provider on or off.
    ///
    /// # Errors
    ///
    /// Returns `DomainError::Validation` when enabling an incomplete
    /// provider and `DomainError::NotFound` for an unknown id.
    pub async fn set_provider_enabled(
        &self,
        id: IdentityProviderId,
        enabled: bool,
    ) -> Result<IdentityProvider, DomainError> {
        let mut provider = self
            .ports
            .providers
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("identity provider"))?;
        if enabled {
            provider.enable()?;
        } else {
            provider.disable();
        }
        self.ports.providers.update(&provider).await?;
        Ok(provider)
    }

    /// Remove a provider configuration.
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    pub async fn delete_provider(&self, id: IdentityProviderId) -> Result<(), DomainError> {
        self.ports.providers.delete(id).await
    }

    // -- External sign-in ---------------------------------------------------

    /// Start an OIDC sign-in for an enabled provider.
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    pub async fn oidc_authorize_url(
        &self,
        provider_id: IdentityProviderId,
        state: &str,
    ) -> Result<String, DomainError> {
        let provider = self.enabled_provider(provider_id).await?;
        self.ports.oidc.authorize_url(&provider, state).await
    }

    /// Complete an OIDC sign-in: verify the assertion through the client,
    /// then resolve (or create and link) the account.
    ///
    /// # Errors
    ///
    /// Returns `DomainError::Forbidden` when the client refuses the
    /// assertion (invalid signature or expired token).
    pub async fn sign_in_with_oidc(
        &self,
        provider_id: IdentityProviderId,
        code: &str,
    ) -> Result<User, DomainError> {
        let provider = self.enabled_provider(provider_id).await?;
        let assertion = self.ports.oidc.exchange_code(&provider, code).await?;
        self.resolve_assertion(&provider, assertion).await
    }

    /// Start a social OAuth sign-in for an enabled provider.
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    pub async fn social_authorize_url(
        &self,
        provider_id: IdentityProviderId,
        state: &str,
    ) -> Result<String, DomainError> {
        let provider = self.enabled_provider(provider_id).await?;
        self.ports.oauth.authorize_url(&provider, state).await
    }

    /// Complete a social sign-in through the OAuth client port.
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    pub async fn sign_in_with_social(
        &self,
        provider_id: IdentityProviderId,
        code: &str,
    ) -> Result<User, DomainError> {
        let provider = self.enabled_provider(provider_id).await?;
        let assertion = self.ports.oauth.exchange_code(&provider, code).await?;
        self.resolve_assertion(&provider, assertion).await
    }

    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    async fn enabled_provider(
        &self,
        id: IdentityProviderId,
    ) -> Result<IdentityProvider, DomainError> {
        let provider = self
            .ports
            .providers
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("identity provider"))?;
        if !provider.enabled() {
            return Err(DomainError::validation("provider", "disabled"));
        }
        Ok(provider)
    }

    /// Resolve a verified assertion to an account: by linked subject,
    /// then by email (linking on the way), then by creating the account.
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    async fn resolve_assertion(
        &self,
        provider: &IdentityProvider,
        assertion: VerifiedAssertion,
    ) -> Result<User, DomainError> {
        if let Some(link) = self
            .ports
            .identities
            .find_by_subject(&assertion.subject)
            .await?
        {
            return self.load_user(link.user_id()).await;
        }

        let email = assertion.email.as_deref().ok_or(DomainError::Forbidden)?;
        let parsed: Email = email.parse()?;

        if let Some(existing) = self.ports.users.find_by_email(&parsed).await? {
            let link = LinkedIdentity::new(
                existing.id(),
                provider.provider_id().to_owned(),
                assertion.subject.clone(),
                assertion.email.clone(),
            )?;
            match self.ports.identities.create(&link).await {
                Ok(()) => {}
                Err(DomainError::Conflict(_)) => {
                    let linked = self
                        .ports
                        .identities
                        .find_by_subject(&assertion.subject)
                        .await?
                        .ok_or(DomainError::Forbidden)?;
                    return self.load_user(linked.user_id()).await;
                }
                Err(error) => return Err(error),
            }
            return Ok(existing);
        }

        let hash = PasswordHash::from_encoded(SSO_NO_PASSWORD_HASH)?;
        let mut user = User::new(UserId::new(), parsed.clone(), hash, false);
        if let Ok(username) = derive_username(&parsed) {
            // Best effort: a colliding derived username must not block
            // sign-in; the email stays the login identifier.
            let _ = user.set_username(username);
        }
        user.set_external_identity(Some(assertion.subject.clone()), true);
        self.ports.users.create(&user).await?;
        let link = LinkedIdentity::new(
            user.id(),
            provider.provider_id().to_owned(),
            assertion.subject.clone(),
            assertion.email.clone(),
        )?;
        self.ports.identities.create(&link).await?;
        Ok(user)
    }

    // -- Identity linking ---------------------------------------------------

    /// Link a verified external identity to a signed-in account.
    ///
    /// # Errors
    ///
    /// Returns `DomainError::Conflict` when the identity already belongs to
    /// another account.
    pub async fn link_identity(
        &self,
        user_id: UserId,
        provider_id: &str,
        assertion: VerifiedAssertion,
    ) -> Result<LinkedIdentity, DomainError> {
        self.load_user(user_id).await?;
        if let Some(existing) = self
            .ports
            .identities
            .find_by_subject(&assertion.subject)
            .await?
        {
            if existing.user_id() == user_id {
                return Ok(existing);
            }
            return Err(DomainError::conflict("identity already linked"));
        }
        let link = LinkedIdentity::new(
            user_id,
            provider_id.to_owned(),
            assertion.subject,
            assertion.email,
        )?;
        self.ports.identities.create(&link).await?;
        Ok(link)
    }

    /// Every identity linked to a user.
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    pub async fn list_linked_identities(
        &self,
        user_id: UserId,
    ) -> Result<Vec<LinkedIdentity>, DomainError> {
        self.ports.identities.list_for_user(user_id).await
    }

    /// Unlink an identity, deriving the password fallback from the stored
    /// account (see `password_fallback`).
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    pub async fn unlink_identity(&self, user_id: UserId, subject: &str) -> Result<(), DomainError> {
        let user = self.load_user(user_id).await?;
        self.unlink_identity_with_password_flag(user_id, subject, password_fallback(&user))
            .await
    }

    /// Unlink an identity with an explicit password-fallback flag.
    ///
    /// Callers that know the account has a usable password (for example
    /// the HTTP layer, which can check externally-managed state itself)
    /// pass it here; unlinking the only login method without one is
    /// refused.
    ///
    /// # Errors
    ///
    /// Returns `DomainError::Conflict` when this is the only login method
    /// and there is no password fallback.
    pub async fn unlink_identity_with_password_flag(
        &self,
        user_id: UserId,
        subject: &str,
        has_password: bool,
    ) -> Result<(), DomainError> {
        let link = self
            .ports
            .identities
            .find_by_subject(subject)
            .await?
            .ok_or_else(|| DomainError::not_found("linked identity"))?;
        if link.user_id() != user_id {
            return Err(DomainError::Forbidden);
        }
        if !has_password {
            let links = self.ports.identities.list_for_user(user_id).await?;
            let passkeys = self.ports.passkeys.list_for_user(user_id).await?;
            if links.len() == 1 && passkeys.is_empty() {
                return Err(DomainError::conflict("cannot unlink the only login method"));
            }
        }
        self.ports.identities.delete_by_subject(subject).await?;
        Ok(())
    }

    // -- Organization SSO discovery ------------------------------------------

    /// Email-first discovery: when the account for an email belongs to an
    /// organization with an enabled SSO provider, return its redirect;
    /// otherwise None, and the caller shows password and other methods.
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    pub async fn discover(&self, email: &str) -> Result<Option<SsoRedirect>, DomainError> {
        let parsed: Email = email.parse()?;
        let Some(user) = self.ports.users.find_by_email(&parsed).await? else {
            return Ok(None);
        };
        let memberships = self
            .ports
            .organizations
            .memberships_of_user(user.id())
            .await?;
        for membership in memberships {
            let organization_id = membership.organization_id();
            let Some(provider) = self
                .ports
                .providers
                .find_enabled_for_organization(organization_id)
                .await?
            else {
                continue;
            };
            let authorize_url = self.ports.oidc.authorize_url(&provider, "").await?;
            return Ok(Some(SsoRedirect {
                provider_id: provider.id(),
                organization_id,
                authorize_url,
            }));
        }
        Ok(None)
    }

    // -- Signed session handoff ----------------------------------------------

    /// Issue a signed, expiring handoff token for a user.
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    pub async fn issue_handoff(&self, user_id: UserId) -> Result<String, DomainError> {
        self.load_user(user_id).await?;
        self.ports.handoff.issue(user_id, HANDOFF_TTL_SECONDS)
    }

    /// Redeem a handoff token: verify it, load the user, and issue a
    /// session. Returns (user, session token).
    ///
    /// # Errors
    ///
    /// Returns `DomainError::Forbidden` for a forged or expired token.
    pub async fn redeem_handoff(&self, token: &str) -> Result<(User, String), DomainError> {
        let user_id = self.ports.handoff.verify(token)?;
        let user = self.load_user(user_id).await?;
        let session = self.ports.sessions.issue_session(user_id).await?;
        Ok((user, session))
    }

    /// Open a server console for an already-authenticated panel user.
    /// An authenticated panel session is enough: no second login happens
    /// here, this only issues the console session through the same port
    /// handoff redemption uses.
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    pub async fn open_console_session(&self, user_id: UserId) -> Result<String, DomainError> {
        self.load_user(user_id).await?;
        self.ports.sessions.issue_session(user_id).await
    }

    // -- Passkeys -------------------------------------------------------------

    /// Start passkey registration for a signed-in user.
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    pub async fn start_passkey_registration(
        &self,
        user_id: UserId,
        name: &str,
    ) -> Result<PasskeyChallenge, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        let user = self.load_user(user_id).await?;
        let existing = self.ports.passkeys.list_for_user(user_id).await?;
        let existing_jsons: Vec<String> = existing
            .iter()
            .map(|passkey| passkey.credential().to_owned())
            .collect();
        let user_name = match user.username() {
            Some(username) => username.as_str().to_owned(),
            None => user.email().as_str().to_owned(),
        };
        let (challenge_json, state_json) =
            self.ports
                .web
                .start_registration(user_id, &user_name, &user_name, &existing_jsons)?;
        let challenge_id = Uuid::now_v7().to_string();
        self.ports
            .challenges
            .put(
                &format!("passkey-register:{challenge_id}"),
                &format!("{user_id}\n{state_json}"),
            )
            .await?;
        Ok(PasskeyChallenge {
            challenge_id,
            challenge_json,
        })
    }

    /// Finish passkey registration and store the credential.
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    pub async fn finish_passkey_registration(
        &self,
        user_id: UserId,
        challenge_id: &str,
        response_json: &str,
        name: &str,
    ) -> Result<PasskeyCredential, DomainError> {
        let state = self
            .take_challenge("passkey-register", challenge_id, user_id)
            .await?;
        let credential = self.ports.web.finish_registration(&state, response_json)?;
        let passkey = PasskeyCredential::new(
            PasskeyId::new(),
            user_id,
            name,
            credential,
            self.ports.clock.now(),
        )?;
        self.ports.passkeys.create(&passkey).await?;
        Ok(passkey)
    }

    /// Start passkey sign-in for a username or email identifier.
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    pub async fn start_passkey_sign_in(
        &self,
        identifier: &str,
    ) -> Result<PasskeyChallenge, DomainError> {
        let user = self.find_by_identifier(identifier).await?;
        let stored = self.ports.passkeys.list_for_user(user.id()).await?;
        if stored.is_empty() {
            return Err(DomainError::not_found("passkey"));
        }
        let credential_jsons: Vec<String> = stored
            .iter()
            .map(|passkey| passkey.credential().to_owned())
            .collect();
        let (challenge_json, state_json) =
            self.ports.web.start_authentication(&credential_jsons)?;
        let challenge_id = Uuid::now_v7().to_string();
        self.ports
            .challenges
            .put(
                &format!("passkey-signin:{challenge_id}"),
                &format!("{}\n{state_json}", user.id()),
            )
            .await?;
        Ok(PasskeyChallenge {
            challenge_id,
            challenge_json,
        })
    }

    /// Finish passkey sign-in, persist the moved credential counter, and
    /// return the authenticated user.
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    pub async fn finish_passkey_sign_in(
        &self,
        challenge_id: &str,
        response_json: &str,
    ) -> Result<User, DomainError> {
        let stored_state = self
            .ports
            .challenges
            .take(&format!("passkey-signin:{challenge_id}"))
            .await?
            .ok_or(DomainError::Forbidden)?;
        let (user_text, state) = stored_state
            .split_once('\n')
            .ok_or(DomainError::Forbidden)?;
        let user_id = UserId::from_str(user_text).map_err(|_| DomainError::Forbidden)?;
        let user = self.load_user(user_id).await?;
        let stored = self.ports.passkeys.list_for_user(user_id).await?;
        let credential_jsons: Vec<String> = stored
            .iter()
            .map(|passkey| passkey.credential().to_owned())
            .collect();
        let finished =
            self.ports
                .web
                .finish_authentication(state, response_json, &credential_jsons)?;
        if finished.updated_credential != finished.matched_credential
            && let Some(mut record) = stored
                .iter()
                .find(|passkey| passkey.credential() == finished.matched_credential)
                .cloned()
        {
            record
                .set_credential(finished.updated_credential.clone())
                .map_err(|_| DomainError::Forbidden)?;
            self.ports.passkeys.update(&record).await?;
        }
        Ok(user)
    }

    /// Every passkey of a user.
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    pub async fn list_passkeys(
        &self,
        user_id: UserId,
    ) -> Result<Vec<PasskeyCredential>, DomainError> {
        self.ports.passkeys.list_for_user(user_id).await
    }

    /// Remove a passkey, deriving the password fallback from the account.
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    pub async fn remove_passkey(
        &self,
        user_id: UserId,
        passkey_id: PasskeyId,
    ) -> Result<(), DomainError> {
        let user = self.load_user(user_id).await?;
        self.remove_passkey_with_password_flag(user_id, passkey_id, password_fallback(&user))
            .await
    }

    /// Remove a passkey with an explicit password-fallback flag.
    ///
    /// # Errors
    ///
    /// Returns `DomainError::Conflict` when this passkey is the only login
    /// method and there is no password fallback.
    pub async fn remove_passkey_with_password_flag(
        &self,
        user_id: UserId,
        passkey_id: PasskeyId,
        has_password: bool,
    ) -> Result<(), DomainError> {
        let record = self
            .ports
            .passkeys
            .find_by_id(passkey_id)
            .await?
            .ok_or_else(|| DomainError::not_found("passkey"))?;
        if record.user_id() != user_id {
            return Err(DomainError::Forbidden);
        }
        if !has_password {
            let mine = self.ports.passkeys.list_for_user(user_id).await?;
            let links = self.ports.identities.list_for_user(user_id).await?;
            if mine.len() == 1 && links.is_empty() {
                return Err(DomainError::conflict("cannot remove the last login method"));
            }
        }
        self.ports.passkeys.delete(record.id()).await?;
        Ok(())
    }

    // -- Email-change records (throttling feed) -------------------------------

    /// Record an email change for the throttling window.
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    pub async fn record_email_change(
        &self,
        user_id: UserId,
        old_email: &str,
        new_email: &str,
    ) -> Result<EmailChangeRecord, DomainError> {
        let record = EmailChangeRecord::new(
            Uuid::now_v7(),
            user_id,
            old_email,
            new_email,
            self.ports.clock.now(),
        );
        self.ports.email_changes.record(&record).await?;
        Ok(record)
    }

    // -- Internals --------------------------------------------------------------

    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    async fn load_user(&self, user_id: UserId) -> Result<User, DomainError> {
        self.ports
            .users
            .find_by_id(user_id)
            .await?
            .ok_or_else(|| DomainError::not_found("user"))
    }

    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    async fn find_by_identifier(&self, identifier: &str) -> Result<User, DomainError> {
        let by_email = match Email::from_str(identifier) {
            Ok(email) => self.ports.users.find_by_email(&email).await?,
            Err(_) => None,
        };
        if let Some(user) = by_email {
            return Ok(user);
        }
        let by_username = match Username::from_str(identifier) {
            Ok(username) => self.ports.users.find_by_username(&username).await?,
            Err(_) => None,
        };
        if let Some(user) = by_username {
            return Ok(user);
        }
        Err(DomainError::not_found("user"))
    }

    async fn take_challenge(
        &self,
        kind: &str,
        challenge_id: &str,
        expected_user: UserId,
    ) -> Result<String, DomainError> {
        let stored = self
            .ports
            .challenges
            .take(&format!("{kind}:{challenge_id}"))
            .await?
            .ok_or(DomainError::Forbidden)?;
        let (user_text, state) = stored.split_once('\n').ok_or(DomainError::Forbidden)?;
        let owner = UserId::from_str(user_text).map_err(|_| DomainError::Forbidden)?;
        if owner != expected_user {
            return Err(DomainError::Forbidden);
        }
        Ok(state.to_owned())
    }
}

/// Whether an account has a usable password fallback: a real stored hash
/// (not the external-only placeholder SSO-created accounts carry).
#[must_use]
pub fn password_fallback(user: &User) -> bool {
    user.password_hash().as_str() != SSO_NO_PASSWORD_HASH
}

/// Derive a username from an email local part, when it sanitizes to a
/// valid one.
///
/// # Errors
///
/// Propagates the underlying port or validation error.
fn derive_username(email: &Email) -> Result<Username, DomainError> {
    let local = email.as_str().split('@').next().unwrap_or_default();
    let cleaned: String = local
        .chars()
        .map(|c| c.to_ascii_lowercase())
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '_' || *c == '-')
        .collect();
    let trimmed = cleaned.trim_matches(['_', '-']);
    trimmed.parse()
}
