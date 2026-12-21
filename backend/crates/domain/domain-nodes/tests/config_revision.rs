//! Desired node configuration documents, digests, and revision apply states.

use domain_nodes::config_revision::{
    ConfigFieldError, ConfigFieldErrorKind, DataRoot, DataRootPurpose, DesiredConfigDraft,
    DesiredNodeConfig, FeaturesConfig, FirewallConfig, FirewallToggles, NetworkSpec,
    NodeConfigRevision, PoolSpec, RevisionApplyStatus, UpnpConfig,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;

fn at(instant: &str) -> jiff::Timestamp {
    instant.parse().expect("a valid instant")
}

fn root(name: &str, path: &str) -> DataRoot {
    DataRoot::new(name, path, vec![DataRootPurpose::Volumes], None).expect("a valid root")
}

fn firewall() -> FirewallConfig {
    FirewallConfig::new("eth0", true, FirewallToggles::new(true, true)).expect("a valid firewall")
}

fn features() -> FeaturesConfig {
    FeaturesConfig::new(UpnpConfig::new(false, 60).expect("valid upnp settings"))
}

fn draft() -> DesiredConfigDraft {
    DesiredConfigDraft::new(
        vec![
            root("volumes", "/srv/volumes"),
            DataRoot::new(
                "backups",
                "/srv/backups",
                vec![DataRootPurpose::Backups, DataRootPurpose::Archives],
                Some(1024),
            )
            .expect("a valid root"),
        ],
        vec![PoolSpec::new("default", "volumes", "dir").expect("a valid pool")],
        vec![
            NetworkSpec::new(
                "private",
                "10.10.0.0/24".parse().expect("a CIDR"),
                Some("10.10.0.1".parse().expect("an address")),
            )
            .expect("a valid network"),
        ],
        firewall(),
        features(),
    )
    .expect("a valid draft")
}

#[test]
fn document_digest_is_stable_and_covers_every_desired_field() {
    let first = draft().document(1);
    let second = draft().document(1);

    assert_eq!(first.digest(), second.digest());
    assert_eq!(first.digest().len(), 64);
    assert!(
        first
            .digest()
            .chars()
            .all(|character| character.is_ascii_hexdigit())
    );
    assert_eq_document(&first, &second);

    let next_revision = draft().document(2);
    assert_ne!(first.digest(), next_revision.digest());

    let other_root = DesiredConfigDraft::new(
        vec![root("volumes", "/srv/other")],
        Vec::new(),
        Vec::new(),
        firewall(),
        features(),
    )
    .expect("a valid draft")
    .document(1);
    assert_ne!(first.digest(), other_root.digest());

    let other_upnp = DesiredConfigDraft::new(
        draft().data_roots().to_vec(),
        draft().pools().to_vec(),
        draft().networks().to_vec(),
        firewall(),
        FeaturesConfig::new(UpnpConfig::new(true, 120).expect("valid upnp settings")),
    )
    .expect("a valid draft")
    .document(1);
    assert_ne!(first.digest(), other_upnp.digest());
}

fn assert_eq_document(first: &DesiredNodeConfig, second: &DesiredNodeConfig) {
    assert_eq!(first.revision(), second.revision());
    assert_eq!(first.digest(), second.digest());
    assert_eq!(first.data_roots(), second.data_roots());
    assert_eq!(first.pools(), second.pools());
    assert_eq!(first.networks(), second.networks());
    assert_eq!(first.firewall(), second.firewall());
    assert_eq!(first.features(), second.features());
}

#[test]
fn document_round_trips_through_json_with_the_same_digest() {
    let document = draft().document(3);

    let json = serde_json::to_value(&document).expect("serializes");
    let restored: DesiredNodeConfig = serde_json::from_value(json).expect("deserializes");

    assert_eq!(restored, document);
    assert_eq!(restored.digest(), document.digest());
}

#[test]
fn document_rejects_invalid_fields_with_structured_errors() {
    let duplicate_roots = DesiredConfigDraft::new(
        vec![root("volumes", "/srv/a"), root("volumes", "/srv/b")],
        Vec::new(),
        Vec::new(),
        firewall(),
        features(),
    )
    .expect_err("duplicate root names are rejected");
    assert_field_error(
        &duplicate_roots,
        "data_roots[1].name",
        ConfigFieldErrorKind::Invalid,
    );

    let unknown_root = DesiredConfigDraft::new(
        vec![root("volumes", "/srv/a")],
        vec![PoolSpec::new("default", "missing", "dir").expect("a valid pool")],
        Vec::new(),
        firewall(),
        features(),
    )
    .expect_err("a pool must reference a data root");
    assert_field_error(
        &unknown_root,
        "pools[0].data_root",
        ConfigFieldErrorKind::Invalid,
    );

    let overlapping = DesiredConfigDraft::new(
        vec![root("volumes", "/srv/a")],
        Vec::new(),
        vec![
            NetworkSpec::new("a", "10.0.0.0/16".parse().expect("a CIDR"), None).expect("valid"),
            NetworkSpec::new("b", "10.0.1.0/24".parse().expect("a CIDR"), None).expect("valid"),
        ],
        firewall(),
        features(),
    )
    .expect_err("overlapping subnets are rejected");
    assert_field_error(
        &overlapping,
        "networks[1].cidr",
        ConfigFieldErrorKind::Invalid,
    );

    let bad_gateway = NetworkSpec::new(
        "private",
        "10.0.0.0/24".parse().expect("a CIDR"),
        Some("192.168.1.1".parse().expect("an address")),
    )
    .expect_err("the gateway must lie inside the subnet");
    assert_field_error(&bad_gateway, "gateway", ConfigFieldErrorKind::Invalid);

    let blank_uplink = FirewallConfig::new("", true, FirewallToggles::new(false, false))
        .expect_err("a blank uplink is rejected");
    assert_field_error(&blank_uplink, "uplink", ConfigFieldErrorKind::Invalid);

    let bad_upnp = UpnpConfig::new(true, 0).expect_err("enabled UPnP needs a positive TTL");
    assert_field_error(&bad_upnp, "max_ttl_seconds", ConfigFieldErrorKind::Invalid);
}

fn assert_field_error(errors: &[ConfigFieldError], field: &str, kind: ConfigFieldErrorKind) {
    assert!(
        errors
            .iter()
            .any(|error| error.field() == field && error.kind() == kind),
        "expected {field} with {kind:?}, got {errors:?}"
    );
}

#[test]
fn pending_revision_records_the_document_digest() {
    let node_id = NodeId::new();
    let document = draft().document(1);
    let created_at = at("2026-12-21T10:00:00Z");

    let revision = NodeConfigRevision::pending(node_id, document.clone(), created_at);

    assert_eq!(revision.node_id(), node_id);
    assert_eq!(revision.revision(), 1);
    assert_eq!(revision.digest(), document.digest());
    assert_eq!(revision.document(), &document);
    assert_eq!(revision.applied_revision(), None);
    assert_eq!(revision.status(), &RevisionApplyStatus::Pending);
    assert_eq!(revision.last_error(), None);
    assert_eq!(revision.created_at(), created_at);
    assert_eq!(revision.updated_at(), created_at);
}

#[test]
fn revision_records_applied_degraded_restart_required_and_failed_outcomes() {
    let node_id = NodeId::new();
    let created_at = at("2026-12-21T10:00:00Z");
    let updated_at = at("2026-12-21T10:05:00Z");
    let document = draft().document(1);

    let mut applied = NodeConfigRevision::pending(node_id, document.clone(), created_at);
    applied
        .record_apply_status(RevisionApplyStatus::Applied, Some(1), None, updated_at)
        .expect("pending moves to applied");
    assert_eq!(applied.status(), &RevisionApplyStatus::Applied);
    assert_eq!(applied.applied_revision(), Some(1));
    assert_eq!(applied.last_error(), None);
    assert_eq!(applied.updated_at(), updated_at);
    assert_eq!(applied.created_at(), created_at);

    let mut degraded = NodeConfigRevision::pending(node_id, document.clone(), created_at);
    let reason = "rollback failed on network".to_owned();
    degraded
        .record_apply_status(
            RevisionApplyStatus::Degraded {
                reason: reason.clone(),
            },
            Some(1),
            Some(reason.clone()),
            updated_at,
        )
        .expect("pending moves to degraded");
    assert_eq!(
        degraded.status(),
        &RevisionApplyStatus::Degraded {
            reason: reason.clone()
        }
    );
    assert_eq!(degraded.last_error(), Some(reason.as_str()));

    let mut restart = NodeConfigRevision::pending(node_id, document.clone(), created_at);
    let reason = "pools[0].driver requires a restart".to_owned();
    restart
        .record_apply_status(
            RevisionApplyStatus::RestartRequired {
                reason: reason.clone(),
            },
            Some(1),
            Some(reason.clone()),
            updated_at,
        )
        .expect("pending moves to restart required");
    assert_eq!(
        restart.status(),
        &RevisionApplyStatus::RestartRequired {
            reason: reason.clone()
        }
    );

    let mut failed = NodeConfigRevision::pending(node_id, document, created_at);
    let reason = "stale revision 1 rejected; node is at revision 5".to_owned();
    failed
        .record_apply_status(
            RevisionApplyStatus::Failed {
                reason: reason.clone(),
            },
            Some(5),
            Some(reason.clone()),
            updated_at,
        )
        .expect("pending moves to failed");
    assert_eq!(failed.applied_revision(), Some(5));
    assert_eq!(failed.last_error(), Some(reason.as_str()));
}

#[test]
fn terminal_revision_status_cannot_change_again() {
    let mut revision = NodeConfigRevision::pending(
        NodeId::new(),
        draft().document(1),
        at("2026-12-21T10:00:00Z"),
    );
    revision
        .record_apply_status(
            RevisionApplyStatus::Applied,
            Some(1),
            None,
            at("2026-12-21T10:01:00Z"),
        )
        .expect("pending moves to applied");

    let error = revision
        .record_apply_status(
            RevisionApplyStatus::Failed {
                reason: "late failure".to_owned(),
            },
            Some(1),
            Some("late failure".to_owned()),
            at("2026-12-21T10:02:00Z"),
        )
        .expect_err("an applied revision is final");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

#[test]
fn revision_status_invariants_are_enforced() {
    let node_id = NodeId::new();
    let created_at = at("2026-12-21T10:00:00Z");
    let updated_at = at("2026-12-21T10:01:00Z");

    let mut pending_with_applied =
        NodeConfigRevision::pending(node_id, draft().document(1), created_at);
    let error = pending_with_applied
        .record_apply_status(RevisionApplyStatus::Pending, Some(1), None, updated_at)
        .expect_err("pending cannot name an applied revision");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");

    let mut wrong_applied = NodeConfigRevision::pending(node_id, draft().document(1), created_at);
    let error = wrong_applied
        .record_apply_status(RevisionApplyStatus::Applied, Some(2), None, updated_at)
        .expect_err("applied must name the revision itself");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");

    let mut applied_with_error =
        NodeConfigRevision::pending(node_id, draft().document(1), created_at);
    let error = applied_with_error
        .record_apply_status(
            RevisionApplyStatus::Applied,
            Some(1),
            Some("unexpected error".to_owned()),
            updated_at,
        )
        .expect_err("applied carries no error");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");

    let mut missing_reason = NodeConfigRevision::pending(node_id, draft().document(1), created_at);
    let error = missing_reason
        .record_apply_status(
            RevisionApplyStatus::Degraded {
                reason: "degraded".to_owned(),
            },
            None,
            None,
            updated_at,
        )
        .expect_err("degraded carries its reason");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");

    let mut mismatched_reason =
        NodeConfigRevision::pending(node_id, draft().document(1), created_at);
    let error = mismatched_reason
        .record_apply_status(
            RevisionApplyStatus::RestartRequired {
                reason: "first reason".to_owned(),
            },
            None,
            Some("another reason".to_owned()),
            updated_at,
        )
        .expect_err("status reason matches last_error");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}
