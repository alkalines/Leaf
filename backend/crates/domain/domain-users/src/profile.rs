//! Profile preferences: display name, language, timezone and customization.

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// The appearance mode a user or an installation prefers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AppearanceMode {
    /// Follow the operating system.
    System,
    /// Always the light palette.
    Light,
    /// Always the dark palette.
    Dark,
}

/// Where a user's avatar comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AvatarProvider {
    /// Initials derived from the display name or email.
    Initials,
    /// Gravatar, keyed by the email address.
    Gravatar,
    /// Images the user uploads.
    Uploads,
}

/// A user's profile preferences.
///
/// Every field is optional: an account starts with no preference and the panel
/// falls back to its defaults. The timezone is validated against the IANA
/// database through `jiff`, so an unknown zone is rejected at construction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfilePreferences {
    display_name: Option<String>,
    language: Option<String>,
    timezone: Option<String>,
    appearance: Option<AppearanceMode>,
    avatar: Option<String>,
    customization: Option<serde_json::Value>,
}

impl ProfilePreferences {
    /// Validate and build a set of preferences.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unknown timezone, a
    /// malformed language tag, a blank display name, or an appearance mode
    /// outside the set.
    pub fn new(
        display_name: Option<String>,
        language: Option<String>,
        timezone: Option<String>,
        appearance: Option<AppearanceMode>,
    ) -> Result<Self, DomainError> {
        Self::with_extras(display_name, language, timezone, appearance, None, None)
    }

    /// Validate and build a set of preferences including the avatar and
    /// display customization values.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank avatar reference, a
    /// customization value that is not a JSON object, or any error from
    /// [`ProfilePreferences::new`].
    pub fn with_extras(
        display_name: Option<String>,
        language: Option<String>,
        timezone: Option<String>,
        appearance: Option<AppearanceMode>,
        avatar: Option<String>,
        customization: Option<serde_json::Value>,
    ) -> Result<Self, DomainError> {
        if let Some(name) = display_name.as_deref()
            && name.trim().is_empty()
        {
            return Err(DomainError::validation("display_name", "blank"));
        }

        if let Some(language) = language.as_deref()
            && !valid_language_tag(language)
        {
            return Err(DomainError::validation("language", "unknown"));
        }

        if let Some(zone) = timezone.as_deref() {
            jiff::tz::TimeZone::get(zone)
                .map_err(|_| DomainError::validation("timezone", "unknown timezone"))?;
        }

        if let Some(image) = avatar.as_deref()
            && image.trim().is_empty()
        {
            return Err(DomainError::validation("avatar", "blank"));
        }

        if let Some(value) = customization.as_ref()
            && !value.is_object()
        {
            return Err(DomainError::validation(
                "customization",
                "expected a JSON object",
            ));
        }

        Ok(Self {
            display_name,
            language,
            timezone,
            appearance,
            avatar,
            customization,
        })
    }

    /// The display name, when one is set.
    #[must_use]
    pub fn display_name(&self) -> Option<&str> {
        self.display_name.as_deref()
    }

    /// The preferred language tag, when one is set.
    #[must_use]
    pub fn language(&self) -> Option<&str> {
        self.language.as_deref()
    }

    /// The IANA timezone name, when one is set.
    #[must_use]
    pub fn timezone(&self) -> Option<&str> {
        self.timezone.as_deref()
    }

    /// The preferred appearance mode, when one is set.
    #[must_use]
    pub fn appearance(&self) -> Option<AppearanceMode> {
        self.appearance
    }

    /// The avatar reference, when one is set.
    #[must_use]
    pub fn avatar(&self) -> Option<&str> {
        self.avatar.as_deref()
    }

    /// The display customization values, when set.
    #[must_use]
    pub fn customization(&self) -> Option<&serde_json::Value> {
        self.customization.as_ref()
    }
}

/// Whether a language tag matches the allowed BCP 47 subset: a two- or
/// three-letter language, an optional Titlecase script, and an optional
/// uppercase region or three-digit area code.
fn valid_language_tag(tag: &str) -> bool {
    let mut parts = tag.split('-');
    let Some(language) = parts.next() else {
        return false;
    };
    if !(2..=3).contains(&language.len()) || !language.bytes().all(|byte| byte.is_ascii_lowercase())
    {
        return false;
    }

    let mut script_seen = false;
    let mut region_seen = false;
    for part in parts {
        let bytes = part.as_bytes();
        let is_script = !script_seen
            && !region_seen
            && bytes.len() == 4
            && bytes[0].is_ascii_uppercase()
            && bytes[1..].iter().all(u8::is_ascii_lowercase);
        if is_script {
            script_seen = true;
            continue;
        }

        let is_region = !region_seen
            && ((bytes.len() == 2 && bytes.iter().all(u8::is_ascii_uppercase))
                || (bytes.len() == 3 && bytes.iter().all(u8::is_ascii_digit)));
        if is_region {
            region_seen = true;
            continue;
        }

        return false;
    }

    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_valid_timezone_is_accepted() {
        assert!(
            ProfilePreferences::new(None, None, Some("America/Sao_Paulo".to_owned()), None).is_ok()
        );
    }

    #[test]
    fn an_unknown_timezone_is_rejected() {
        let error = ProfilePreferences::new(None, None, Some("Mars/Olympus".to_owned()), None)
            .expect_err("not an IANA zone");

        assert!(matches!(error, DomainError::Validation { .. }), "{error}");
    }

    #[test]
    fn a_blank_display_name_is_rejected() {
        assert!(ProfilePreferences::new(Some(" ".to_owned()), None, None, None).is_err());
    }

    #[test]
    fn an_avatar_reference_and_customization_object_are_stored() {
        let preferences = ProfilePreferences::with_extras(
            None,
            None,
            None,
            None,
            Some("data:image/png;base64,aGVsbG8=".to_owned()),
            Some(serde_json::json!({"density": "compact"})),
        )
        .expect("valid preferences");

        assert_eq!(preferences.avatar(), Some("data:image/png;base64,aGVsbG8="));
        assert_eq!(
            preferences.customization(),
            Some(&serde_json::json!({"density": "compact"}))
        );
    }

    #[test]
    fn a_blank_avatar_and_a_non_object_customization_are_rejected() {
        assert!(
            ProfilePreferences::with_extras(None, None, None, None, Some(" ".to_owned()), None)
                .is_err()
        );
        assert!(
            ProfilePreferences::with_extras(
                None,
                None,
                None,
                None,
                None,
                Some(serde_json::json!("compact"))
            )
            .is_err()
        );
    }

    #[test]
    fn a_valid_language_tag_is_accepted() {
        for tag in ["en-US", "pt-BR", "es-419", "zh-Hant-TW", "fil"] {
            assert!(
                ProfilePreferences::new(None, Some(tag.to_owned()), None, None).is_ok(),
                "{tag} should be accepted"
            );
        }
    }

    #[test]
    fn a_malformed_language_tag_is_rejected() {
        for tag in ["portuguese", "pt_BR", "pt-br", "en-US-extra", "pt-BR-x"] {
            let error = ProfilePreferences::new(None, Some(tag.to_owned()), None, None)
                .expect_err("not a language tag");
            assert!(
                matches!(error, DomainError::Validation { .. }),
                "{tag}: {error}"
            );
        }
    }
}
