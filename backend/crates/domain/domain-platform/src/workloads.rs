//! `VirtAI` assistant configuration and per-user bring-your-own-key overrides.

use leaf_kernel::error::DomainError;
use leaf_kernel::id::UserId;
use serde::{Deserialize, Serialize};

/// Administrator-level `VirtAI` configuration.
///
/// The API key is stored encrypted and never returned by reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VirtAiSettings {
    enabled: bool,
    provider: String,
    api_key_ciphertext: Option<String>,
    model: String,
    endpoint: Option<String>,
    bot_name: String,
    allow_byok: bool,
}

impl VirtAiSettings {
    /// Build a configuration.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when enabled without a provider.
    pub fn new(
        enabled: bool,
        provider: String,
        model: String,
        endpoint: Option<String>,
        bot_name: String,
    ) -> Result<Self, DomainError> {
        if enabled && provider.trim().is_empty() {
            return Err(DomainError::validation(
                "provider",
                "VirtAI requires a provider when enabled",
            ));
        }

        Ok(Self {
            enabled,
            provider,
            api_key_ciphertext: None,
            model,
            endpoint,
            bot_name,
            allow_byok: false,
        })
    }

    /// Whether `VirtAI` is enabled.
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// The configured AI provider.
    #[must_use]
    pub fn provider(&self) -> &str {
        &self.provider
    }

    /// The encrypted API key, for the adapter that decrypts it.
    #[must_use]
    pub fn api_key_ciphertext(&self) -> Option<&str> {
        self.api_key_ciphertext.as_deref()
    }

    /// Whether an API key is stored, without exposing it.
    #[must_use]
    pub fn has_api_key(&self) -> bool {
        self.api_key_ciphertext.is_some()
    }

    /// The configured model.
    #[must_use]
    pub fn model(&self) -> &str {
        &self.model
    }

    /// The custom endpoint URL, when set.
    #[must_use]
    pub fn endpoint(&self) -> Option<&str> {
        self.endpoint.as_deref()
    }

    /// The assistant's display name.
    #[must_use]
    pub fn bot_name(&self) -> &str {
        &self.bot_name
    }

    /// Whether end users may bring their own key.
    #[must_use]
    pub fn allows_byok(&self) -> bool {
        self.allow_byok
    }

    /// Store the encrypted API key.
    pub fn set_api_key(&mut self, ciphertext: Option<String>) {
        self.api_key_ciphertext = ciphertext;
    }

    /// Enable or disable bring-your-own-key for end users.
    pub fn set_allow_byok(&mut self, allow: bool) {
        self.allow_byok = allow;
    }

    /// Replace the enabled flag.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Replace the provider, model, endpoint, and display name.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when enabled without a provider.
    pub fn configure(
        &mut self,
        enabled: bool,
        provider: String,
        model: String,
        endpoint: Option<String>,
        bot_name: String,
    ) -> Result<(), DomainError> {
        if enabled && provider.trim().is_empty() {
            return Err(DomainError::validation(
                "provider",
                "VirtAI requires a provider when enabled",
            ));
        }
        self.enabled = enabled;
        self.provider = provider;
        self.model = model;
        self.endpoint = endpoint;
        self.bot_name = bot_name;
        Ok(())
    }
}

/// A user's own `VirtAI` provider override.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VirtAiOverride {
    user_id: UserId,
    provider: String,
    api_key_ciphertext: Option<String>,
    model: String,
    endpoint: Option<String>,
}

impl VirtAiOverride {
    /// Build an override.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the provider is blank.
    pub fn new(
        user_id: UserId,
        provider: String,
        model: String,
        endpoint: Option<String>,
    ) -> Result<Self, DomainError> {
        if provider.trim().is_empty() {
            return Err(DomainError::validation("provider", "blank"));
        }
        Ok(Self {
            user_id,
            provider,
            api_key_ciphertext: None,
            model,
            endpoint,
        })
    }

    /// The owner of the override.
    #[must_use]
    pub fn user_id(&self) -> UserId {
        self.user_id
    }

    /// The provider.
    #[must_use]
    pub fn provider(&self) -> &str {
        &self.provider
    }

    /// The encrypted API key.
    #[must_use]
    pub fn api_key_ciphertext(&self) -> Option<&str> {
        self.api_key_ciphertext.as_deref()
    }

    /// Whether an API key is stored.
    #[must_use]
    pub fn has_api_key(&self) -> bool {
        self.api_key_ciphertext.is_some()
    }

    /// The model.
    #[must_use]
    pub fn model(&self) -> &str {
        &self.model
    }

    /// The custom endpoint.
    #[must_use]
    pub fn endpoint(&self) -> Option<&str> {
        self.endpoint.as_deref()
    }

    /// Store the encrypted API key.
    pub fn set_api_key(&mut self, ciphertext: Option<String>) {
        self.api_key_ciphertext = ciphertext;
    }
}

/// The provider configuration an assistant request actually uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectiveVirtAi {
    /// The provider name.
    pub provider: String,
    /// The encrypted API key, when one is configured.
    pub api_key_ciphertext: Option<String>,
    /// The model name.
    pub model: String,
    /// The custom endpoint, when set.
    pub endpoint: Option<String>,
}

impl VirtAiSettings {
    /// Resolve the configuration for one user, honouring an override when BYOK
    /// is allowed.
    #[must_use]
    pub fn effective_for(
        &self,
        override_settings: Option<&VirtAiOverride>,
    ) -> Option<EffectiveVirtAi> {
        if self.allow_byok
            && let Some(own) = override_settings
        {
            return Some(EffectiveVirtAi {
                provider: own.provider.clone(),
                api_key_ciphertext: own.api_key_ciphertext.clone(),
                model: own.model.clone(),
                endpoint: own.endpoint.clone(),
            });
        }
        if !self.enabled {
            return None;
        }
        Some(EffectiveVirtAi {
            provider: self.provider.clone(),
            api_key_ciphertext: self.api_key_ciphertext.clone(),
            model: self.model.clone(),
            endpoint: self.endpoint.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enabling_without_a_provider_is_rejected() {
        let error = VirtAiSettings::new(
            true,
            "  ".to_owned(),
            "gpt".to_owned(),
            None,
            "Bot".to_owned(),
        )
        .expect_err("a provider is required");
        assert!(matches!(error, DomainError::Validation { .. }), "{error}");
    }

    #[test]
    fn disabled_settings_may_have_no_provider() {
        let settings =
            VirtAiSettings::new(false, String::new(), String::new(), None, String::new())
                .expect("disabled settings are valid");
        assert!(!settings.is_enabled());
    }

    #[test]
    fn user_override_applies_only_when_byok_is_allowed() {
        let mut admin = VirtAiSettings::new(
            true,
            "openai".to_owned(),
            "gpt".to_owned(),
            None,
            "Leaf".to_owned(),
        )
        .expect("valid");
        admin.set_api_key(Some("admin-key".to_owned()));
        let own = VirtAiOverride::new(
            UserId::new(),
            "anthropic".to_owned(),
            "claude".to_owned(),
            None,
        )
        .expect("valid");

        let inherited = admin.effective_for(Some(&own)).expect("enabled");
        assert_eq!(inherited.provider, "openai");
        assert_eq!(inherited.api_key_ciphertext.as_deref(), Some("admin-key"));

        admin.set_allow_byok(true);
        let chosen = admin.effective_for(Some(&own)).expect("enabled");
        assert_eq!(chosen.provider, "anthropic");
        assert_eq!(chosen.model, "claude");
    }
}
