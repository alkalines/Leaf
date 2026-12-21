//! What kind of instance a provider can host.
//!
//! Kept separate from the panel's `ServerKind`: the agent only knows what its
//! providers serve, and it must not depend on panel crates.

use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// The instance kinds an agent can host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstanceKind {
    /// An Incus virtual machine.
    Vm,
    /// An Incus container.
    Container,
    /// A game server hosted by Wings.
    Game,
}

impl InstanceKind {
    /// Every kind, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 3] {
        [Self::Vm, Self::Container, Self::Game]
    }

    /// The name the protocol and the logs use.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Vm => "vm",
            Self::Container => "container",
            Self::Game => "game",
        }
    }
}

impl fmt::Display for InstanceKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for InstanceKind {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "vm" => Ok(Self::Vm),
            "container" => Ok(Self::Container),
            "game" => Ok(Self::Game),
            other => Err(DomainError::validation(
                "kind",
                format!("unknown instance kind `{other}`"),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_round_trips_through_its_name() {
        for kind in InstanceKind::all() {
            assert_eq!(
                InstanceKind::from_str(kind.as_str()).expect("a known kind"),
                kind
            );
        }
    }

    #[test]
    fn an_unknown_kind_names_itself_in_the_error() {
        let error = InstanceKind::from_str("database").expect_err("not an instance kind");

        assert!(error.to_string().contains("database"), "{error}");
    }
}
