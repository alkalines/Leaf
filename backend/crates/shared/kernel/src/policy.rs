//! Installation-wide policy values shared by the auth, session, and HTTP layers.

use serde::{Deserialize, Serialize};

/// How long sessions live, in seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionPolicy {
    /// How long an idle non-remember-me session stays valid.
    pub inactivity_seconds: i64,
    /// The absolute lifetime of a remember-me session.
    pub remember_me_seconds: i64,
}

impl Default for SessionPolicy {
    fn default() -> Self {
        Self {
            inactivity_seconds: 60 * 60 * 12,
            remember_me_seconds: 60 * 60 * 24 * 30,
        }
    }
}

/// Who must have two-factor authentication active.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TwoFactorRequirement {
    /// Optional for everybody.
    #[default]
    None,
    /// Required for administrators.
    Admins,
    /// Required for every account.
    All,
}

impl std::str::FromStr for TwoFactorRequirement {
    type Err = crate::error::DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text.trim() {
            "none" => Ok(Self::None),
            "admins" => Ok(Self::Admins),
            "all" => Ok(Self::All),
            other => Err(crate::error::DomainError::validation(
                "two_factor_requirement",
                format!("unknown requirement `{other}`"),
            )),
        }
    }
}

impl TwoFactorRequirement {
    /// Whether `is_admin` accounts are covered.
    #[must_use]
    pub fn covers(self, is_admin: bool) -> bool {
        match self {
            Self::None => false,
            Self::Admins => is_admin,
            Self::All => true,
        }
    }
}
