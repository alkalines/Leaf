//! The production `WebauthnEngine` over `webauthn-rs`. Ceremony state and
//! credentials cross the port as JSON strings; this adapter is the only
//! place that knows their shape.

use leaf_kernel::error::DomainError;
use leaf_kernel::id::UserId;
use webauthn_rs::prelude::{
    Passkey, PasskeyAuthentication, PasskeyRegistration, PublicKeyCredential,
    RegisterPublicKeyCredential, Url, Webauthn, WebauthnBuilder,
};

use crate::ports::{FinishedAuthentication, WebauthnEngine};

/// Real WebAuthn engine bound to one relying party.
pub struct WebauthnRsEngine {
    inner: Webauthn,
}

impl WebauthnRsEngine {
    /// Build an engine for a relying party id and origin.
    ///
    /// # Errors
    ///
    /// Returns `DomainError::Validation` when the origin is malformed or the
    /// relying party id is not an effective domain of the origin.
    pub fn new(rp_id: &str, rp_origin: &str) -> Result<Self, DomainError> {
        let origin = Url::parse(rp_origin)
            .map_err(|_| DomainError::validation("rp_origin", "not a valid URL"))?;
        let inner = WebauthnBuilder::new(rp_id, &origin)
            .and_then(WebauthnBuilder::build)
            .map_err(|_| DomainError::validation("rp_id", "not valid for the origin"))?;
        Ok(Self { inner })
    }

    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    fn to_json<T: serde::Serialize>(value: &T) -> Result<String, DomainError> {
        serde_json::to_string(value).map_err(|_| DomainError::unavailable("webauthn state"))
    }

    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    fn from_json<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, DomainError> {
        serde_json::from_str(text).map_err(|_| DomainError::Forbidden)
    }
}

impl WebauthnEngine for WebauthnRsEngine {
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
    ) -> Result<(String, String), DomainError> {
        let mut exclude = Vec::new();
        for json in existing_credential_jsons {
            let passkey: Passkey = Self::from_json(json)?;
            exclude.push(passkey.cred_id().clone());
        }
        let (challenge, state) = self
            .inner
            .start_passkey_registration(
                user_id.as_uuid(),
                user_name,
                display_name,
                if exclude.is_empty() {
                    None
                } else {
                    Some(exclude)
                },
            )
            .map_err(|_| DomainError::unavailable("webauthn registration"))?;
        Ok((Self::to_json(&challenge)?, Self::to_json(&state)?))
    }

    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    fn finish_registration(
        &self,
        state_json: &str,
        response_json: &str,
    ) -> Result<String, DomainError> {
        let response: RegisterPublicKeyCredential = Self::from_json(response_json)?;
        let state: PasskeyRegistration = Self::from_json(state_json)?;
        let passkey = self
            .inner
            .finish_passkey_registration(&response, &state)
            .map_err(|_| DomainError::Forbidden)?;
        Self::to_json(&passkey)
    }

    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    fn start_authentication(
        &self,
        credential_jsons: &[String],
    ) -> Result<(String, String), DomainError> {
        let mut passkeys = Vec::new();
        for json in credential_jsons {
            passkeys.push(Self::from_json::<Passkey>(json)?);
        }
        let (challenge, state) = self
            .inner
            .start_passkey_authentication(&passkeys)
            .map_err(|_| DomainError::unavailable("webauthn authentication"))?;
        Ok((Self::to_json(&challenge)?, Self::to_json(&state)?))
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
        let response: PublicKeyCredential = Self::from_json(response_json)?;
        let state: PasskeyAuthentication = Self::from_json(state_json)?;
        let result = self
            .inner
            .finish_passkey_authentication(&response, &state)
            .map_err(|_| DomainError::Forbidden)?;
        let mut stored = Vec::new();
        for json in credential_jsons {
            stored.push(Self::from_json::<Passkey>(json)?);
        }
        let matched = stored
            .iter()
            .find(|passkey| passkey.cred_id() == result.cred_id())
            .ok_or(DomainError::Forbidden)?;
        let matched_json = Self::to_json(matched)?;
        let mut updated = matched.clone();
        updated.update_credential(&result);
        let updated_json = Self::to_json(&updated)?;
        Ok(FinishedAuthentication {
            updated_credential: updated_json,
            matched_credential: matched_json,
        })
    }
}
