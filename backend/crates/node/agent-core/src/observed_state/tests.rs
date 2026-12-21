use std::collections::BTreeMap;
use std::str::FromStr;
use std::time::Duration;

use jiff::Timestamp;
use tokio::sync::broadcast::error::RecvError;

use super::*;
use crate::capabilities::{CapabilityOperation, CapabilityScope, CapabilityState};
use crate::kind::InstanceKind;

const BOOT_A: &str = "00000000-0000-4000-8000-000000000001";
const BOOT_B: &str = "00000000-0000-4000-8000-000000000002";

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(second).expect("a valid timestamp")
}

fn boot(text: &str) -> BootId {
    BootId::parse(text).expect("a valid boot id")
}

fn capabilities() -> CapabilitySnapshot {
    CapabilitySnapshot::from_entries(BTreeMap::from([
        (
            (CapabilityScope::Node, CapabilityOperation::SystemInfo),
            CapabilityState::Ready,
        ),
        (
            (CapabilityScope::Node, CapabilityOperation::Firewall),
            CapabilityState::Unavailable {
                reason: "no nft".to_owned(),
            },
        ),
    ]))
}

fn instance(id: &str, lifecycle: ObservedLifecycle, now: Timestamp) -> ObservedInstance {
    ObservedInstance::new(id, InstanceKind::Vm, lifecycle, now).expect("a valid instance")
}

fn data_root(name: &str) -> ObservedDataRoot {
    ObservedDataRoot::new(name, true, true, 1_000, 400, None).expect("a valid data root")
}

fn applied_config() -> AppliedConfigState {
    AppliedConfigState::new(3, "digest-3", AppliedConfigStatus::Applied).expect("valid config")
}

fn initial_state(boot_id: BootId) -> ObservedState {
    ObservedState::new(
        boot_id,
        NodeHealth::Healthy,
        BTreeMap::from([("agent".to_owned(), "0.1.0".to_owned())]),
        capabilities(),
        vec![data_root("volumes")],
        FirewallEnforcement::Enforced,
        Some(applied_config()),
        vec![instance("leaf-a", ObservedLifecycle::Running, at(1))],
    )
    .expect("a valid observed state")
}

fn tracker() -> ObservedStateTracker {
    ObservedStateTracker::new(boot(BOOT_A), initial_state(boot(BOOT_A)))
}

fn state_with(
    health: NodeHealth,
    software_versions: BTreeMap<String, String>,
    capabilities: CapabilitySnapshot,
    firewall: FirewallEnforcement,
) -> Result<ObservedState, DomainError> {
    ObservedState::new(
        boot(BOOT_A),
        health,
        software_versions,
        capabilities,
        Vec::new(),
        firewall,
        None,
        Vec::new(),
    )
}

#[test]
fn boot_ids_validate_uuids_and_generate_distinct_values() {
    assert!(BootId::parse("not-a-uuid").is_err());
    assert!(BootId::parse("").is_err());
    assert_eq!(boot(BOOT_A).as_str(), BOOT_A);

    let first = BootId::generate();
    let second = BootId::generate();
    assert_ne!(first, second);
    assert_eq!(BootId::parse(first.as_str()).expect("generated"), first);
}

#[test]
fn observed_lifecycle_names_match_the_protocol() {
    let expected = [
        (ObservedLifecycle::Creating, "creating"),
        (ObservedLifecycle::Installing, "installing"),
        (ObservedLifecycle::Starting, "starting"),
        (ObservedLifecycle::Running, "running"),
        (ObservedLifecycle::Stopping, "stopping"),
        (ObservedLifecycle::Stopped, "stopped"),
        (ObservedLifecycle::Failed, "failed"),
        (ObservedLifecycle::Restoring, "restoring"),
        (ObservedLifecycle::Deleting, "deleting"),
        (ObservedLifecycle::Unknown, "unknown"),
    ];
    assert_eq!(ObservedLifecycle::all().len(), expected.len());
    for (lifecycle, name) in expected {
        assert_eq!(lifecycle.as_str(), name);
        assert_eq!(
            ObservedLifecycle::from_str(name).expect("a known lifecycle"),
            lifecycle
        );
    }
    assert!(ObservedLifecycle::from_str("paused").is_err());
}

#[test]
fn observed_instance_validates_its_fields_and_transitions_through_methods() {
    assert!(
        ObservedInstance::new(" ", InstanceKind::Vm, ObservedLifecycle::Running, at(1)).is_err()
    );

    let creating = instance("leaf-a", ObservedLifecycle::Creating, at(1));
    assert_eq!(creating.provider_id(), "leaf-a");
    assert_eq!(creating.kind(), InstanceKind::Vm);
    assert_eq!(creating.lifecycle(), ObservedLifecycle::Creating);
    assert_eq!(creating.updated_at(), at(1));
    assert!(creating.operation_id().is_none());

    let installing = creating
        .clone()
        .with_operation("op-1", Some(50), Some("copying image"))
        .expect("valid progress");
    assert_eq!(installing.operation_id(), Some("op-1"));
    assert_eq!(installing.progress(), Some(50));
    assert_eq!(installing.step(), Some("copying image"));

    assert!(creating.clone().with_operation(" ", None, None).is_err());
    assert!(
        creating
            .clone()
            .with_operation("op-1", Some(101), None)
            .is_err()
    );
    assert!(
        creating
            .clone()
            .with_operation("op-1", None, Some(" "))
            .is_err()
    );

    let running = installing.with_lifecycle(ObservedLifecycle::Running, at(2));
    assert_eq!(running.lifecycle(), ObservedLifecycle::Running);
    assert_eq!(running.updated_at(), at(2));
}

#[test]
fn data_roots_and_applied_config_validate_their_invariants() {
    assert!(ObservedDataRoot::new(" ", true, true, 10, 5, None).is_err());
    assert!(ObservedDataRoot::new("volumes", true, true, 10, 11, None).is_err());
    assert!(ObservedDataRoot::new("volumes", true, false, 10, 5, None).is_err());
    assert!(ObservedDataRoot::new("volumes", false, true, 10, 5, None).is_err());
    let unavailable = ObservedDataRoot::new(
        "volumes",
        false,
        false,
        10,
        5,
        Some("path is missing".to_owned()),
    )
    .expect("an unavailable root with a reason");
    assert!(!unavailable.available());
    assert_eq!(unavailable.reason(), Some("path is missing"));

    assert!(AppliedConfigState::new(1, " ", AppliedConfigStatus::Applied).is_err());
    assert!(
        AppliedConfigState::new(
            1,
            "digest",
            AppliedConfigStatus::Degraded {
                reason: " ".to_owned()
            }
        )
        .is_err()
    );
    let degraded = AppliedConfigState::new(
        2,
        "digest-2",
        AppliedConfigStatus::Degraded {
            reason: "pools failed".to_owned(),
        },
    )
    .expect("a degraded config");
    assert_eq!(degraded.revision(), 2);
    assert_eq!(degraded.digest(), "digest-2");
}

#[test]
fn observed_state_starts_at_revision_zero_and_rejects_duplicate_records() {
    let state = initial_state(boot(BOOT_A));
    assert_eq!(state.revision(), 0);
    assert_eq!(state.boot_id(), &boot(BOOT_A));
    assert_eq!(state.health(), &NodeHealth::Healthy);
    assert_eq!(
        state.software_versions().get("agent"),
        Some(&"0.1.0".to_owned())
    );
    assert_eq!(state.capabilities(), &capabilities());
    assert_eq!(state.data_roots(), &[data_root("volumes")]);
    assert_eq!(state.firewall(), &FirewallEnforcement::Enforced);
    assert_eq!(state.applied_config(), Some(&applied_config()));
    assert_eq!(state.instances().len(), 1);

    let duplicate_instances = ObservedState::new(
        boot(BOOT_A),
        NodeHealth::Healthy,
        BTreeMap::new(),
        capabilities(),
        Vec::new(),
        FirewallEnforcement::Enforced,
        None,
        vec![
            instance("leaf-a", ObservedLifecycle::Running, at(1)),
            instance("leaf-a", ObservedLifecycle::Stopped, at(2)),
        ],
    );
    assert!(duplicate_instances.is_err());

    let duplicate_roots = ObservedState::new(
        boot(BOOT_A),
        NodeHealth::Healthy,
        BTreeMap::new(),
        capabilities(),
        vec![data_root("volumes"), data_root("volumes")],
        FirewallEnforcement::Enforced,
        None,
        Vec::new(),
    );
    assert!(duplicate_roots.is_err());
}

#[test]
fn tracker_assigns_strictly_increasing_revisions_and_applies_each_change() {
    let tracker = tracker();

    let first = tracker.record(
        ObservedChange::health_changed(NodeHealth::Degraded {
            reason: "disk pressure".to_owned(),
        }),
        at(10),
    );
    assert_eq!(first.revision(), 1);

    let second = tracker.record(
        ObservedChange::instance_upserted(instance("leaf-b", ObservedLifecycle::Starting, at(11))),
        at(11),
    );
    assert_eq!(second.revision(), 2);

    let third = tracker.record(ObservedChange::applied_config_changed(None), at(12));
    assert_eq!(third.revision(), 3);

    let snapshot = tracker.snapshot();
    assert_eq!(snapshot.revision(), 3);
    assert_eq!(
        snapshot.health(),
        &NodeHealth::Degraded {
            reason: "disk pressure".to_owned()
        }
    );
    assert_eq!(snapshot.instances().len(), 2);
    assert_eq!(snapshot.applied_config(), None);
    assert_eq!(tracker.current_revision(), 3);
}

#[test]
fn operation_progress_updates_the_matching_instance_record() {
    let tracker = tracker();
    tracker.record(
        ObservedChange::instance_upserted(instance("leaf-c", ObservedLifecycle::Creating, at(1))),
        at(1),
    );

    let delta = tracker.record(
        ObservedChange::operation_progress(
            InstanceKind::Vm,
            "leaf-c",
            "op-9",
            Some(75),
            Some("installing"),
        )
        .expect("valid progress"),
        at(5),
    );
    assert_eq!(delta.revision(), 2);

    let snapshot = tracker.snapshot();
    let updated = snapshot
        .instances()
        .iter()
        .find(|record| record.provider_id() == "leaf-c")
        .expect("the instance record");
    assert_eq!(updated.operation_id(), Some("op-9"));
    assert_eq!(updated.progress(), Some(75));
    assert_eq!(updated.step(), Some("installing"));
    assert_eq!(updated.updated_at(), at(5));

    assert!(ObservedChange::operation_progress(InstanceKind::Vm, " ", "op-9", None, None).is_err());
    assert!(
        ObservedChange::operation_progress(InstanceKind::Vm, "leaf-c", " ", None, None).is_err()
    );
    assert!(
        ObservedChange::operation_progress(InstanceKind::Vm, "leaf-c", "op-9", Some(101), None)
            .is_err()
    );
}

#[test]
fn journal_bounds_replay_and_report_resync_rules() {
    let tracker = tracker().with_journal_capacity(3);
    for index in 0..5 {
        tracker.record(
            ObservedChange::health_changed(NodeHealth::Degraded {
                reason: format!("degraded {index}"),
            }),
            at(10 + index),
        );
    }
    assert_eq!(tracker.current_revision(), 5);

    let replayed: Vec<u64> = tracker
        .deltas_since(&boot(BOOT_A), 2)
        .expect("revisions 3..=5 are in the journal")
        .iter()
        .map(ObservedDelta::revision)
        .collect();
    assert_eq!(replayed, vec![3, 4, 5]);

    let tail: Vec<u64> = tracker
        .deltas_since(&boot(BOOT_A), 4)
        .expect("revision 5 is in the journal")
        .iter()
        .map(ObservedDelta::revision)
        .collect();
    assert_eq!(tail, vec![5]);

    assert_eq!(
        tracker
            .deltas_since(&boot(BOOT_A), 5)
            .expect("nothing to replay"),
        Vec::new()
    );
    assert_eq!(
        tracker.deltas_since(&boot(BOOT_A), 1).expect_err("gap"),
        ResyncRequired::JournalGap
    );
    assert_eq!(
        tracker.deltas_since(&boot(BOOT_A), 0).expect_err("gap"),
        ResyncRequired::JournalGap
    );
    assert_eq!(
        tracker.deltas_since(&boot(BOOT_A), 6).expect_err("future"),
        ResyncRequired::FutureRevision
    );
    assert_eq!(
        tracker
            .deltas_since(&boot(BOOT_B), 5)
            .expect_err("foreign boot id"),
        ResyncRequired::BootIdMismatch
    );
}

#[test]
fn boot_id_mismatch_requires_a_fresh_snapshot() {
    let tracker = tracker();
    tracker.record(ObservedChange::health_changed(NodeHealth::Healthy), at(1));

    assert_eq!(
        tracker
            .deltas_since(&boot(BOOT_B), 0)
            .expect_err("foreign boot"),
        ResyncRequired::BootIdMismatch
    );
}

#[test]
fn periodic_resync_is_due_after_the_configured_interval() {
    let tracker = tracker().with_resync_interval(Duration::from_secs(300));

    assert!(!tracker.resync_due(at(0)), "no resync has been sent yet");
    tracker.resync_sent(at(0));
    assert!(!tracker.resync_due(at(299)));
    assert!(tracker.resync_due(at(300)));
    tracker.resync_sent(at(300));
    assert!(!tracker.resync_due(at(599)));
    assert!(tracker.resync_due(at(600)));
}

#[test]
fn acknowledgements_track_only_the_current_boot_and_past_revisions() {
    let tracker = tracker();
    tracker.record(ObservedChange::health_changed(NodeHealth::Healthy), at(1));
    tracker.record(ObservedChange::health_changed(NodeHealth::Healthy), at(2));
    assert_eq!(tracker.acked_revision(), None);

    assert!(tracker.acknowledge(&boot(BOOT_A), 2));
    assert_eq!(tracker.acked_revision(), Some(2));

    assert!(
        !tracker.acknowledge(&boot(BOOT_A), 1),
        "an older ack is ignored"
    );
    assert_eq!(tracker.acked_revision(), Some(2));
    assert!(
        !tracker.acknowledge(&boot(BOOT_A), 3),
        "a future ack is ignored"
    );
    assert_eq!(tracker.acked_revision(), Some(2));
    assert!(
        !tracker.acknowledge(&boot(BOOT_B), 2),
        "a foreign boot id is ignored"
    );
    assert_eq!(tracker.acked_revision(), Some(2));
}

#[tokio::test]
async fn subscribers_receive_each_recorded_delta() {
    let tracker = tracker();
    let mut receiver = tracker.subscribe();

    let delta = tracker.record(
        ObservedChange::health_changed(NodeHealth::Degraded {
            reason: "disk".to_owned(),
        }),
        at(5),
    );

    assert_eq!(receiver.recv().await.expect("a delta"), delta);
}

#[tokio::test]
async fn a_lagging_subscriber_reports_lag_and_resynchronizes_from_the_snapshot() {
    let tracker = tracker().with_journal_capacity(2);
    let mut receiver = tracker.subscribe();
    for index in 0..3 {
        tracker.record(
            ObservedChange::health_changed(NodeHealth::Degraded {
                reason: format!("degraded {index}"),
            }),
            at(1 + index),
        );
    }

    let outcome = receiver.recv().await;
    assert!(
        matches!(outcome, Err(RecvError::Lagged(_))),
        "a slow subscriber must observe the lag: {outcome:?}"
    );
    assert_eq!(tracker.snapshot().revision(), 3);

    let mut fresh = tracker.subscribe();
    tracker.record(ObservedChange::health_changed(NodeHealth::Healthy), at(10));
    let delta = fresh.recv().await.expect("a delta after the resync");
    assert_eq!(delta.revision(), 4);
}

const SECRET_VALUES: &[&str] = &[
    "-----BEGIN PRIVATE KEY-----",
    "-----BEGIN RSA PRIVATE KEY-----",
    "-----BEGIN OPENSSH PRIVATE KEY-----",
    "AKIAIOSFODNN7EXAMPLE",
    "https://user:pass@host",
    "user:pass@host",
    "Bearer abcdef0123456789",
    "password=hunter2",
    "secret=shhh",
    "token=abc123",
];

fn secret_capabilities(secret: &str) -> CapabilitySnapshot {
    CapabilitySnapshot::from_entries(BTreeMap::from([(
        (CapabilityScope::Node, CapabilityOperation::Firewall),
        CapabilityState::Unavailable {
            reason: secret.to_owned(),
        },
    )]))
}

#[test]
fn secret_like_instance_fields_are_refused() {
    for secret in SECRET_VALUES {
        let error =
            ObservedInstance::new(*secret, InstanceKind::Vm, ObservedLifecycle::Running, at(1))
                .expect_err("a secret provider id must be refused");
        assert!(
            matches!(
                error,
                DomainError::Validation {
                    field: "provider_id",
                    ..
                }
            ),
            "{secret}: {error:?}"
        );

        let error = instance("leaf-a", ObservedLifecycle::Creating, at(1))
            .with_operation(*secret, None, None)
            .expect_err("a secret operation id must be refused");
        assert!(
            matches!(
                error,
                DomainError::Validation {
                    field: "operation_id",
                    ..
                }
            ),
            "{secret}: {error:?}"
        );

        let error = instance("leaf-a", ObservedLifecycle::Creating, at(1))
            .with_operation("op-1", None, Some(secret))
            .expect_err("a secret step must be refused");
        assert!(
            matches!(error, DomainError::Validation { field: "step", .. }),
            "{secret}: {error:?}"
        );
    }
}

#[test]
fn secret_like_data_root_and_applied_config_values_are_refused() {
    for secret in SECRET_VALUES {
        let error = ObservedDataRoot::new(*secret, true, true, 10, 5, None)
            .expect_err("a secret root name must be refused");
        assert!(
            matches!(error, DomainError::Validation { field: "name", .. }),
            "{secret}: {error:?}"
        );

        let error =
            ObservedDataRoot::new("volumes", false, false, 10, 5, Some((*secret).to_owned()))
                .expect_err("a secret root reason must be refused");
        assert!(
            matches!(
                error,
                DomainError::Validation {
                    field: "reason",
                    ..
                }
            ),
            "{secret}: {error:?}"
        );

        let error = AppliedConfigState::new(1, *secret, AppliedConfigStatus::Applied)
            .expect_err("a secret digest must be refused");
        assert!(
            matches!(
                error,
                DomainError::Validation {
                    field: "digest",
                    ..
                }
            ),
            "{secret}: {error:?}"
        );

        for status in [
            AppliedConfigStatus::Degraded {
                reason: (*secret).to_owned(),
            },
            AppliedConfigStatus::Failed {
                reason: (*secret).to_owned(),
            },
            AppliedConfigStatus::RestartRequired {
                reason: (*secret).to_owned(),
            },
        ] {
            let error = AppliedConfigState::new(1, "digest", status)
                .expect_err("a secret status reason must be refused");
            assert!(
                matches!(
                    error,
                    DomainError::Validation {
                        field: "reason",
                        ..
                    }
                ),
                "{secret}: {error:?}"
            );
        }
    }
}

#[test]
fn secret_like_software_versions_are_refused() {
    for secret in SECRET_VALUES {
        let key_secret = BTreeMap::from([((*secret).to_owned(), "1.0.0".to_owned())]);
        let error = state_with(
            NodeHealth::Healthy,
            key_secret,
            capabilities(),
            FirewallEnforcement::Enforced,
        )
        .expect_err("a secret software-version key must be refused");
        assert!(
            matches!(
                error,
                DomainError::Validation {
                    field: "software_versions",
                    ..
                }
            ),
            "{secret}: {error:?}"
        );

        let value_secret = BTreeMap::from([("agent".to_owned(), (*secret).to_owned())]);
        let error = state_with(
            NodeHealth::Healthy,
            value_secret,
            capabilities(),
            FirewallEnforcement::Enforced,
        )
        .expect_err("a secret software-version value must be refused");
        assert!(
            matches!(
                error,
                DomainError::Validation {
                    field: "software_versions",
                    ..
                }
            ),
            "{secret}: {error:?}"
        );
    }
}

#[test]
fn secret_like_state_reasons_are_refused() {
    for secret in SECRET_VALUES {
        let error = state_with(
            NodeHealth::Degraded {
                reason: (*secret).to_owned(),
            },
            BTreeMap::new(),
            capabilities(),
            FirewallEnforcement::Enforced,
        )
        .expect_err("a secret health reason must be refused");
        assert!(
            matches!(
                error,
                DomainError::Validation {
                    field: "health",
                    ..
                }
            ),
            "{secret}: {error:?}"
        );

        let error = state_with(
            NodeHealth::Healthy,
            BTreeMap::new(),
            capabilities(),
            FirewallEnforcement::Unavailable {
                reason: (*secret).to_owned(),
            },
        )
        .expect_err("a secret firewall reason must be refused");
        assert!(
            matches!(
                error,
                DomainError::Validation {
                    field: "firewall",
                    ..
                }
            ),
            "{secret}: {error:?}"
        );

        let error = FirewallEnforcement::unavailable(*secret)
            .expect_err("a secret firewall reason must be refused");
        assert!(
            matches!(
                error,
                DomainError::Validation {
                    field: "reason",
                    ..
                }
            ),
            "{secret}: {error:?}"
        );

        let error = state_with(
            NodeHealth::Healthy,
            BTreeMap::new(),
            secret_capabilities(secret),
            FirewallEnforcement::Enforced,
        )
        .expect_err("a secret capability reason must be refused");
        assert!(
            matches!(
                error,
                DomainError::Validation {
                    field: "capabilities",
                    ..
                }
            ),
            "{secret}: {error:?}"
        );
    }
}

#[test]
fn delta_constructors_refuse_secret_like_values() {
    for secret in SECRET_VALUES {
        let error = ObservedChange::instance_removed(*secret, InstanceKind::Vm)
            .expect_err("a secret provider id must be refused");
        assert!(
            matches!(
                error,
                DomainError::Validation {
                    field: "provider_id",
                    ..
                }
            ),
            "{secret}: {error:?}"
        );

        let error =
            ObservedChange::operation_progress(InstanceKind::Vm, "leaf-a", *secret, None, None)
                .expect_err("a secret operation id must be refused");
        assert!(
            matches!(
                error,
                DomainError::Validation {
                    field: "operation_id",
                    ..
                }
            ),
            "{secret}: {error:?}"
        );

        let error = ObservedChange::operation_progress(
            InstanceKind::Vm,
            "leaf-a",
            "op-1",
            Some(10),
            Some(secret),
        )
        .expect_err("a secret step must be refused");
        assert!(
            matches!(error, DomainError::Validation { field: "step", .. }),
            "{secret}: {error:?}"
        );

        let versions = BTreeMap::from([("agent".to_owned(), (*secret).to_owned())]);
        let error = ObservedChange::software_versions_changed(versions)
            .expect_err("a secret software version must be refused");
        assert!(
            matches!(
                error,
                DomainError::Validation {
                    field: "software_versions",
                    ..
                }
            ),
            "{secret}: {error:?}"
        );

        let error = ObservedChange::firewall_changed(FirewallEnforcement::Unavailable {
            reason: (*secret).to_owned(),
        })
        .expect_err("a secret firewall reason must be refused");
        assert!(
            matches!(
                error,
                DomainError::Validation {
                    field: "reason",
                    ..
                }
            ),
            "{secret}: {error:?}"
        );

        let error = ObservedChange::capabilities_changed(secret_capabilities(secret))
            .expect_err("a secret capability reason must be refused");
        assert!(
            matches!(
                error,
                DomainError::Validation {
                    field: "capabilities",
                    ..
                }
            ),
            "{secret}: {error:?}"
        );
    }

    let error =
        ObservedChange::data_roots_changed(vec![data_root("volumes"), data_root("volumes")])
            .expect_err("duplicate data roots must be refused");
    assert!(
        matches!(
            error,
            DomainError::Validation {
                field: "data_roots",
                ..
            }
        ),
        "{error:?}"
    );
}

#[test]
fn tracker_sanitizes_secret_health_reasons_and_debug_output_is_secret_free() {
    let tracker = tracker();
    let secret = "password=hunter2";
    let delta = tracker.record(
        ObservedChange::health_changed(NodeHealth::Degraded {
            reason: secret.to_owned(),
        }),
        at(10),
    );
    let snapshot = tracker.snapshot();
    let health_reason = snapshot.health().reason().expect("a degraded reason");
    assert!(!health_reason.contains("hunter2"), "{health_reason}");
    let delta_debug = format!("{delta:?}");
    let snapshot_debug = format!("{snapshot:?}");
    assert!(!delta_debug.contains("hunter2"), "{delta_debug}");
    assert!(!snapshot_debug.contains("hunter2"), "{snapshot_debug}");
    match &delta {
        ObservedDelta::HealthChanged { health, .. } => {
            assert!(
                !health
                    .reason()
                    .expect("a degraded reason")
                    .contains("hunter2")
            );
        }
        other => panic!("unexpected delta {other:?}"),
    }
}

#[test]
fn healthy_state_sanitizes_secret_software_versions() {
    let state = ObservedState::healthy(
        boot(BOOT_A),
        BTreeMap::from([
            ("agent".to_owned(), "token=abc123".to_owned()),
            ("kernel".to_owned(), "6.12.0".to_owned()),
        ]),
        capabilities(),
        FirewallEnforcement::Enforced,
    );
    assert_eq!(state.software_versions().len(), 1);
    assert_eq!(
        state.software_versions().get("kernel"),
        Some(&"6.12.0".to_owned())
    );
    let debug = format!("{state:?}");
    assert!(!debug.contains("abc123"), "{debug}");
}
