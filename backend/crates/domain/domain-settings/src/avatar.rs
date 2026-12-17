//! The installation-wide avatar provider setting.

use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// Which avatar source the installation uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AvatarProviderSetting {
    /// Initials derived from the user's name.
    Initials,
    /// Gravatar, keyed by the email address.
    Gravatar,
    /// User-uploaded images.
    Uploads,
}

impl AvatarProviderSetting {
    /// The wire form.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Initials => "initials",
            Self::Gravatar => "gravatar",
            Self::Uploads => "uploads",
        }
    }

    /// Whether uploads are enabled.
    #[must_use]
    pub const fn allows_uploads(self) -> bool {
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
            other => Err(DomainError::validation(
                "avatar_provider",
                format!("unknown provider `{other}`"),
            )),
        }
    }
}
