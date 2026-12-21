//! Observed instance state and reconciliation records on a server.

use std::str::FromStr;

use domain_servers::{
    DesiredPower, DriftRecord, ObservedInstanceState, ObservedLifecycle, Server, ServerKind,
    ServerOwner, ServerSpec,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};

fn at(text: &str) -> jiff::Timestamp {
    text.parse().expect("a valid instant")
}

fn spec() -> ServerSpec {
    ServerSpec::builder()
        .cores(2)
        .memory_mb(1024)
        .disk_gb(10)
        .image("images:alpine/3.22")
        .build()
        .expect("a valid spec")
}

fn server() -> Server {
    Server::new(
        ServerId::new(),
        ServerOwner::User(UserId::new()),
        NodeId::new(),
        "observed".to_owned(),
        ServerKind::Container,
        spec(),
    )
    .expect("a valid server")
}

#[test]
fn observed_lifecycle_round_trips_and_reports_in_flight_states() {
    for lifecycle in ObservedLifecycle::all() {
        assert_eq!(
            ObservedLifecycle::from_str(lifecycle.as_str()).expect("a known lifecycle"),
            lifecycle
        );
    }
    assert!(ObservedLifecycle::Creating.is_in_flight());
    assert!(ObservedLifecycle::Installing.is_in_flight());
    assert!(ObservedLifecycle::Starting.is_in_flight());
    assert!(ObservedLifecycle::Stopping.is_in_flight());
    assert!(ObservedLifecycle::Restoring.is_in_flight());
    assert!(ObservedLifecycle::Deleting.is_in_flight());
    assert!(!ObservedLifecycle::Running.is_in_flight());
    assert!(!ObservedLifecycle::Stopped.is_in_flight());
    assert!(!ObservedLifecycle::Failed.is_in_flight());
    assert!(!ObservedLifecycle::Unknown.is_in_flight());
    assert!(ObservedLifecycle::from_str("exploding").is_err());
}

#[test]
fn observed_instance_state_validates_operation_fields() {
    let updated = at("2026-12-15T10:00:00Z");
    let observed = at("2026-12-15T10:00:05Z");
    let state = ObservedInstanceState::new(ObservedLifecycle::Installing, updated, observed)
        .expect("a valid observation")
        .with_operation("op-1", Some(40), Some("extracting"))
        .expect("valid operation fields");

    assert_eq!(state.lifecycle(), ObservedLifecycle::Installing);
    assert_eq!(state.operation_id(), Some("op-1"));
    assert_eq!(state.progress(), Some(40));
    assert_eq!(state.step(), Some("extracting"));
    assert_eq!(state.updated_at(), updated);
    assert_eq!(state.observed_at(), observed);
    assert!(!state.is_missing());

    let over = ObservedInstanceState::new(ObservedLifecycle::Installing, updated, observed)
        .expect("a valid observation")
        .with_operation("op-1", Some(101), None)
        .expect_err("progress is capped at 100");
    assert!(
        matches!(over, DomainError::Validation { field, .. } if field == "progress"),
        "{over}"
    );

    let blank_operation =
        ObservedInstanceState::new(ObservedLifecycle::Installing, updated, observed)
            .expect("a valid observation")
            .with_operation("  ", None, None)
            .expect_err("an operation id is required");
    assert!(
        matches!(blank_operation, DomainError::Validation { field, .. } if field == "operation_id"),
        "{blank_operation}"
    );

    let blank_step = ObservedInstanceState::new(ObservedLifecycle::Installing, updated, observed)
        .expect("a valid observation")
        .with_operation("op-1", None, Some(" "))
        .expect_err("a step must not be blank");
    assert!(
        matches!(blank_step, DomainError::Validation { field, .. } if field == "step"),
        "{blank_step}"
    );
}

#[test]
fn observed_state_round_trips_through_json() {
    let state = ObservedInstanceState::new(
        ObservedLifecycle::Restoring,
        at("2026-12-15T10:00:00Z"),
        at("2026-12-15T10:00:05Z"),
    )
    .expect("a valid observation")
    .with_operation("op-2", Some(75), Some("copying blocks"))
    .expect("valid operation fields");
    let json = serde_json::to_string(&state).expect("serializes");

    assert_eq!(
        serde_json::from_str::<ObservedInstanceState>(&json).expect("deserializes"),
        state
    );
}

#[test]
fn server_stores_observation_and_missing_flag_without_changing_status() {
    let mut server = server();
    server.mark_running().expect("provisioning servers run");
    let observed = ObservedInstanceState::new(
        ObservedLifecycle::Stopped,
        at("2026-12-15T10:00:00Z"),
        at("2026-12-15T10:00:05Z"),
    )
    .expect("a valid observation");

    server.record_observed_instance(observed.clone());
    assert_eq!(server.status(), domain_servers::ServerStatus::Running);
    assert_eq!(server.observed_instance(), Some(&observed));

    server.mark_missing(at("2026-12-15T10:00:06Z"));
    assert!(server.is_missing());
    assert_eq!(server.status(), domain_servers::ServerStatus::Running);

    server.record_observed_instance(observed.clone());
    assert!(!server.is_missing());
    assert_eq!(server.observed_instance(), Some(&observed));
}

#[test]
fn drift_record_tracks_attempts_backoff_and_persistence() {
    let detected = at("2026-12-15T10:00:00Z");
    let mut drift = DriftRecord::new(DesiredPower::Running, ObservedLifecycle::Stopped, detected);
    assert_eq!(drift.desired(), DesiredPower::Running);
    assert_eq!(drift.observed(), ObservedLifecycle::Stopped);
    assert_eq!(drift.detected_at(), detected);
    assert_eq!(drift.attempts(), 0);
    assert_eq!(drift.last_attempt_at(), None);
    assert_eq!(drift.next_attempt_at(), detected);
    assert!(drift.is_due(detected));
    assert!(!drift.is_persistent());

    drift.record_attempt(
        detected,
        at("2026-12-15T10:00:30Z"),
        3,
        Some("node unreachable".to_owned()),
    );
    assert_eq!(drift.attempts(), 1);
    assert_eq!(drift.last_attempt_at(), Some(detected));
    assert_eq!(drift.next_attempt_at(), at("2026-12-15T10:00:30Z"));
    assert_eq!(drift.last_error(), Some("node unreachable"));
    assert!(!drift.is_due(at("2026-12-15T10:00:29Z")));
    assert!(drift.is_due(at("2026-12-15T10:00:30Z")));
    assert!(!drift.is_persistent());

    drift.record_attempt(
        at("2026-12-15T10:00:30Z"),
        at("2026-12-15T10:01:30Z"),
        3,
        None,
    );
    assert_eq!(drift.attempts(), 2);
    assert!(!drift.is_persistent());

    drift.record_attempt(
        at("2026-12-15T10:01:30Z"),
        at("2026-12-15T10:03:30Z"),
        3,
        None,
    );
    assert_eq!(drift.attempts(), 3);
    assert!(drift.is_persistent());
    assert_eq!(drift.last_error(), None);
}
