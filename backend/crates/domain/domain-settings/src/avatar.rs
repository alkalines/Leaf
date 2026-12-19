//! The installation-wide avatar provider setting.

use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Which avatar source the installation uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AvatarProviderSetting {
    /// Initials derived from the user's name.
    Initials,
    /// Gravatar, keyed by the email address.
    Gravatar,
    /// User-uploaded images.
    Uploads,
    /// A provider registered by an enabled extension.
    Extension(String),
}

impl AvatarProviderSetting {
    /// The wire form.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Initials => "initials",
            Self::Gravatar => "gravatar",
            Self::Uploads => "uploads",
            Self::Extension(name) => name,
        }
    }

    /// Whether uploads are enabled.
    #[must_use]
    pub fn allows_uploads(&self) -> bool {
        matches!(self, Self::Uploads)
    }
}

impl fmt::Display for AvatarProviderSetting {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for AvatarProviderSetting {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text.trim() {
            "initials" => Ok(Self::Initials),
            "gravatar" => Ok(Self::Gravatar),
            "uploads" => Ok(Self::Uploads),
            other if is_extension_provider(other) => Ok(Self::Extension(other.to_owned())),
            other => Err(DomainError::validation(
                "avatar_provider",
                format!("unknown provider `{other}`"),
            )),
        }
    }
}

impl Serialize for AvatarProviderSetting {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for AvatarProviderSetting {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::from_str(&text).map_err(serde::de::Error::custom)
    }
}

fn is_extension_provider(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
        && name.chars().any(|ch| ch.is_ascii_alphabetic())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_and_extension_providers_parse() {
        assert_eq!(
            "initials"
                .parse::<AvatarProviderSetting>()
                .expect("built-in"),
            AvatarProviderSetting::Initials
        );
        let extension = "boring-avatars"
            .parse::<AvatarProviderSetting>()
            .expect("extension provider");
        assert_eq!(
            extension,
            AvatarProviderSetting::Extension("boring-avatars".into())
        );
        assert_eq!(extension.as_str(), "boring-avatars");
        assert!(!extension.allows_uploads());
    }

    #[test]
    fn malformed_provider_names_are_rejected() {
        assert!("Upper Case".parse::<AvatarProviderSetting>().is_err());
        assert!("".parse::<AvatarProviderSetting>().is_err());
        assert!("bad_provider".parse::<AvatarProviderSetting>().is_err());
    }
}
