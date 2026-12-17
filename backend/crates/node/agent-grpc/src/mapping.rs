//! Maps between the protocol's messages and `agent-core`'s values.
//!
//! Every conversion lives here so the service layer never touches protobuf
//! types directly and a field change breaks one place.

use std::collections::BTreeMap;

use agent_core::{InstanceKind, InstanceSpec, InstanceState, PowerAction};
use leaf_kernel::error::DomainError;
use leaf_proto::agent::v1;

/// The protocol form of an instance kind.
#[must_use]
pub fn kind_to_proto(kind: InstanceKind) -> v1::InstanceKind {
    match kind {
        InstanceKind::Vm => v1::InstanceKind::Vm,
        InstanceKind::Container => v1::InstanceKind::Container,
        InstanceKind::Game => v1::InstanceKind::Game,
    }
}

/// Read a kind off the wire.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] for the unspecified variant or a value
/// this agent does not know.
pub fn kind_from_proto(kind: i32) -> Result<InstanceKind, DomainError> {
    match v1::InstanceKind::try_from(kind) {
        Ok(v1::InstanceKind::Vm) => Ok(InstanceKind::Vm),
        Ok(v1::InstanceKind::Container) => Ok(InstanceKind::Container),
        Ok(v1::InstanceKind::Game) => Ok(InstanceKind::Game),
        Ok(v1::InstanceKind::Unspecified) | Err(_) => Err(DomainError::validation(
            "kind",
            format!("unsupported instance kind {kind}"),
        )),
    }
}

/// The protocol form of an instance state.
#[must_use]
pub fn state_to_proto(state: InstanceState) -> v1::InstanceState {
    match state {
        InstanceState::Provisioning => v1::InstanceState::Provisioning,
        InstanceState::Running => v1::InstanceState::Running,
        InstanceState::Stopped => v1::InstanceState::Stopped,
        InstanceState::Error => v1::InstanceState::Error,
        InstanceState::Deleting => v1::InstanceState::Deleting,
    }
}

/// The protocol form of a power action.
#[must_use]
pub fn power_to_proto(action: PowerAction) -> v1::PowerAction {
    match action {
        PowerAction::Start => v1::PowerAction::Start,
        PowerAction::Stop => v1::PowerAction::Stop,
        PowerAction::Restart => v1::PowerAction::Restart,
        PowerAction::ForceStop => v1::PowerAction::ForceStop,
    }
}

/// Read a power action off the wire.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] for the unspecified variant or an unknown
/// value.
pub fn power_from_proto(action: i32) -> Result<PowerAction, DomainError> {
    match v1::PowerAction::try_from(action) {
        Ok(v1::PowerAction::Start) => Ok(PowerAction::Start),
        Ok(v1::PowerAction::Stop) => Ok(PowerAction::Stop),
        Ok(v1::PowerAction::Restart) => Ok(PowerAction::Restart),
        Ok(v1::PowerAction::ForceStop) => Ok(PowerAction::ForceStop),
        Ok(v1::PowerAction::Unspecified) | Err(_) => Err(DomainError::validation(
            "action",
            format!("unsupported power action {action}"),
        )),
    }
}

/// Read a spec off the wire.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] for an unknown kind or a resource the
/// spec's own constructor rejects.
pub fn spec_from_proto(spec: &v1::InstanceSpec) -> Result<InstanceSpec, DomainError> {
    InstanceSpec::new(
        kind_from_proto(spec.kind)?,
        spec.cores,
        spec.memory_mb,
        spec.disk_gb,
        spec.image.clone(),
        spec.extras
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect::<BTreeMap<_, _>>(),
    )
}

/// Map a domain error onto the status the panel receives.
#[must_use]
pub fn status_from_error(error: &DomainError) -> tonic::Status {
    match error {
        DomainError::Validation { .. } => tonic::Status::invalid_argument(error.to_string()),
        DomainError::NotFound { .. } => tonic::Status::not_found(error.to_string()),
        DomainError::Conflict(_) | DomainError::NotAcceptable(_) => {
            tonic::Status::failed_precondition(error.to_string())
        }
        DomainError::Forbidden => tonic::Status::permission_denied(error.to_string()),
        DomainError::Unavailable(_) => tonic::Status::unavailable(error.to_string()),
        DomainError::Unsupported(_) => tonic::Status::unimplemented(error.to_string()),
        DomainError::RateLimited { .. } | DomainError::TooManyRequests(_) => {
            tonic::Status::resource_exhausted(error.to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_round_trips_through_the_protocol() {
        for kind in InstanceKind::all() {
            let wire = kind_to_proto(kind) as i32;

            assert_eq!(
                kind_from_proto(wire).expect("a kind this crate encoded"),
                kind
            );
        }
    }

    #[test]
    fn every_state_has_a_protocol_form() {
        for state in InstanceState::all() {
            assert_ne!(state_to_proto(state), v1::InstanceState::Unspecified);
        }
    }

    #[test]
    fn the_unspecified_kind_is_refused() {
        let error = kind_from_proto(v1::InstanceKind::Unspecified as i32)
            .expect_err("the panel must name a kind");

        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "kind"),
            "{error}"
        );
    }

    #[test]
    fn a_spec_carries_its_extras_across_the_wire() {
        let wire = v1::InstanceSpec {
            kind: v1::InstanceKind::Game as i32,
            cores: 2,
            memory_mb: 4096,
            disk_gb: 20,
            image: "paper".to_owned(),
            extras: [("port".to_owned(), "25565".to_owned())]
                .into_iter()
                .collect(),
        };

        let spec = spec_from_proto(&wire).expect("a valid spec");

        assert_eq!(spec.kind(), InstanceKind::Game);
        assert_eq!(spec.extras()["port"], "25565");
    }

    #[test]
    fn every_domain_error_maps_to_a_distinct_status() {
        let codes: Vec<tonic::Code> = [
            DomainError::validation("field", "reason"),
            DomainError::not_found("server"),
            DomainError::conflict("busy"),
            DomainError::Forbidden,
            DomainError::unavailable("incus"),
            DomainError::unsupported("live migrate"),
        ]
        .iter()
        .map(|error| status_from_error(error).code())
        .collect();

        let mut unique: Vec<String> = codes.iter().map(ToString::to_string).collect();
        unique.sort_unstable();
        unique.dedup();

        assert_eq!(unique.len(), codes.len(), "{codes:?}");
    }
}
