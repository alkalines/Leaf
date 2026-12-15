//! What kind of instance a server is.

use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// The instance kinds the panel offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerKind {
    /// An Incus container.
    Container,
    /// An Incus virtual machine.
    Vm,
    /// A game server hosted by Wings.
    Game,
}

impl ServerKind {
    /// Every kind, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 3] {
        [Self::Container, Self::Vm, Self::Game]
    }

    /// The wire form of the kind.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Container => "container",
            Self::Vm => "vm",
            Self::Game => "game",
        }
    }
}

impl fmt::Display for ServerKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for ServerKind {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "container" => Ok(Self::Container),
            "vm" => Ok(Self::Vm),
            "game" => Ok(Self::Game),
            other => Err(DomainError::validation(
                "kind",
                format!("unknown server kind `{other}`"),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_round_trips_through_its_wire_form() {
        for kind in ServerKind::all() {
            assert_eq!(
                ServerKind::from_str(kind.as_str()).expect("a known kind"),
                kind
            );
        }
    }

    #[test]
    fn unknown_kind_is_rejected() {
        let error = ServerKind::from_str("database").expect_err("not a server kind");

        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "kind"),
            "unexpected error: {error}"
        );
    }
}
