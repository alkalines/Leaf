//! Firewall executor behavior: typed apply, rollback, fail-closed, serialization.

use std::net::Ipv4Addr;
use std::sync::Arc;

use crate::common::{FakeNft, clock, desired, instance, mapping, rule, target};
use agent_core::firewall::{DynamicMappingRequest, InstanceFirewallTarget, PrivateNetwork};
use agent_core::kind::InstanceKind;
use firewall_executor::{
    Capability, DesiredInstance, EnforcementStatus, ExecutorError, ExecutorRequest,
    ExecutorResponse, FirewallExecutor, NetworkMode, REQUIREMENTS, RawScriptRequest,
};
use nft_firewall::NftFirewallManager;

fn executor_with(fake: Arc<FakeNft>, state_path: &std::path::Path) -> FirewallExecutor {
    let manager = NftFirewallManager::new(fake, clock())
        .with_uplink("eth0")
        .with_state_path(state_path);
    FirewallExecutor::new(Arc::new(manager), clock())
}

fn valid_desired() -> firewall_executor::FirewallDesiredState {
    desired(
        "eth0",
        vec![instance(
            target("vm-1", InstanceKind::Vm, Ipv4Addr::new(203, 0, 113, 10)),
            vec![rule("allow", "tcp", "3389")],
        )],
    )
}

#[tokio::test]
async fn valid_desired_state_applies_atomically_and_reports_enforced() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state_path = dir.path().join("firewall-state.json");
    let fake = Arc::new(FakeNft::default());
    let executor = executor_with(fake.clone(), &state_path);

    let status = executor
        .apply_desired(valid_desired())
        .await
        .expect("desired state applies");

    assert_eq!(status.enforcement, EnforcementStatus::Enforced);
    assert_eq!(status.uplink, "eth0");
    assert_eq!(status.instances, 1);
    assert_eq!(executor.enforcement_status(), EnforcementStatus::Enforced);

    let calls = fake.calls();
    assert_eq!(calls.len(), 3, "snapshot, apply, verify: {calls:?}");
    assert_eq!(calls[0].0, ["list", "table", "inet", "leaf"]);
    assert_eq!(calls[1].0, ["-f", "-"]);
    assert_eq!(calls[2].0, ["list", "table", "inet", "leaf"]);

    let script = calls[1].1.clone().expect("nft script on stdin");
    assert!(script.contains("ip daddr 203.0.113.10"), "{script}");
    assert!(
        script.contains("meta l4proto tcp th dport 3389 accept"),
        "{script}"
    );
    assert!(script.contains("snat ip to 203.0.113.10"), "{script}");

    let persisted = NftFirewallManager::load_state(&state_path).expect("persisted state");
    assert!(persisted.instances.contains_key("vm-1"));
}

#[tokio::test]
async fn raw_script_requests_are_refused_without_touching_the_runner() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state_path = dir.path().join("firewall-state.json");
    let fake = Arc::new(FakeNft::default());
    let executor = executor_with(fake.clone(), &state_path);

    let response = executor
        .execute(ExecutorRequest::RawScript(RawScriptRequest {
            script: "flush ruleset".to_owned(),
        }))
        .await;

    match response {
        ExecutorResponse::Error {
            error: ExecutorError::Validation { field, .. },
        } => assert_eq!(field, "script"),
        other => panic!("expected a validation error, got {other:?}"),
    }
    assert_eq!(fake.calls(), Vec::new());
}

#[tokio::test]
async fn invalid_desired_state_names_the_field_and_applies_nothing() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state_path = dir.path().join("firewall-state.json");
    let fake = Arc::new(FakeNft::default());
    let executor = executor_with(fake.clone(), &state_path);

    let bad_uplink = desired(
        "eth0; flush ruleset",
        vec![instance(
            target("vm-1", InstanceKind::Vm, Ipv4Addr::new(203, 0, 113, 10)),
            vec![rule("allow", "tcp", "3389")],
        )],
    );
    let error = executor
        .apply_desired(bad_uplink)
        .await
        .expect_err("rejected");
    assert!(
        matches!(error, ExecutorError::Validation { ref field, .. } if field == "uplink"),
        "{error:?}"
    );

    let bad_port = desired(
        "eth0",
        vec![instance(
            target("vm-1", InstanceKind::Vm, Ipv4Addr::new(203, 0, 113, 10)),
            vec![rule("allow", "tcp", "70000")],
        )],
    );
    let error = executor
        .apply_desired(bad_port)
        .await
        .expect_err("rejected");
    assert!(
        matches!(error, ExecutorError::Validation { ref field, .. } if field == "ports"),
        "{error:?}"
    );

    let blank_id = desired(
        "eth0",
        vec![instance(
            target("   ", InstanceKind::Vm, Ipv4Addr::new(203, 0, 113, 10)),
            Vec::new(),
        )],
    );
    let error = executor
        .apply_desired(blank_id)
        .await
        .expect_err("rejected");
    assert!(
        matches!(error, ExecutorError::Validation { ref field, .. } if field == "provider_id"),
        "{error:?}"
    );

    let duplicate = desired(
        "eth0",
        vec![
            instance(
                target("vm-1", InstanceKind::Vm, Ipv4Addr::new(203, 0, 113, 10)),
                Vec::new(),
            ),
            instance(
                target("vm-1", InstanceKind::Vm, Ipv4Addr::new(203, 0, 113, 10)),
                Vec::new(),
            ),
        ],
    );
    let error = executor
        .apply_desired(duplicate)
        .await
        .expect_err("rejected");
    assert!(
        matches!(error, ExecutorError::Validation { ref field, .. } if field == "provider_id"),
        "{error:?}"
    );

    let bad_mapping = desired(
        "eth0",
        vec![DesiredInstance {
            target: target("vm-1", InstanceKind::Vm, Ipv4Addr::new(203, 0, 113, 10)),
            bypass: false,
            rules: Vec::new(),
            mappings: vec![mapping("tcp", 0, 25565, 60)],
        }],
    );
    let error = executor
        .apply_desired(bad_mapping)
        .await
        .expect_err("rejected");
    assert!(
        matches!(error, ExecutorError::Validation { ref field, .. } if field == "port"),
        "{error:?}"
    );

    assert_eq!(
        fake.calls(),
        Vec::new(),
        "invalid desired state must not touch nft"
    );
    assert_eq!(executor.enforcement_status(), EnforcementStatus::Enforced);
}

#[tokio::test]
async fn failed_apply_restores_the_previous_table_and_keeps_the_previous_state() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state_path = dir.path().join("firewall-state.json");
    let fake = Arc::new(FakeNft::default().with_snapshot("table inet leaf { /* old */ }\n"));
    let executor = executor_with(fake.clone(), &state_path);

    executor
        .apply_desired(valid_desired())
        .await
        .expect("first apply succeeds");

    fake.set_failing_apply(Some("syntax error"));
    let changed = desired(
        "eth0",
        vec![instance(
            target("vm-1", InstanceKind::Vm, Ipv4Addr::new(203, 0, 113, 10)),
            vec![rule("allow", "tcp", "22")],
        )],
    );
    let error = executor
        .apply_desired(changed)
        .await
        .expect_err("second apply fails");

    match error {
        ExecutorError::EnforcementUnavailable { reason } => {
            assert!(reason.contains("syntax error"), "{reason}");
        }
        other => panic!("expected enforcement unavailable, got {other:?}"),
    }

    let restore_attempts = fake
        .apply_scripts()
        .into_iter()
        .filter(|script| script.contains("/* old */"))
        .count();
    assert_eq!(restore_attempts, 1, "previous table restored once");

    let state = executor
        .get_state("vm-1")
        .await
        .expect("previous state kept");
    assert_eq!(state.rules.len(), 1);
    assert_eq!(state.rules[0].ports, "3389");

    match executor.enforcement_status() {
        EnforcementStatus::Unavailable { reason } => {
            assert!(reason.contains("syntax error"), "{reason}");
        }
        EnforcementStatus::Enforced => panic!("expected unavailable, got Enforced"),
    }
}

#[tokio::test]
async fn unavailable_runner_preserves_last_known_good_and_refuses_new_exposure() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state_path = dir.path().join("firewall-state.json");
    let fake = Arc::new(FakeNft::default());
    let executor = executor_with(fake.clone(), &state_path);

    executor
        .apply_desired(valid_desired())
        .await
        .expect("first apply succeeds");

    fake.set_unavailable(true);
    let new_exposure = desired(
        "eth0",
        vec![instance(
            target("vm-2", InstanceKind::Vm, Ipv4Addr::new(203, 0, 113, 11)),
            vec![rule("allow", "tcp", "25565")],
        )],
    );
    let error = executor
        .apply_desired(new_exposure.clone())
        .await
        .expect_err("new exposure refused");
    assert!(matches!(
        error,
        ExecutorError::EnforcementUnavailable { .. }
    ));

    let calls_after_failure = fake.calls().len();
    let apply_scripts_after_failure = fake.apply_scripts().len();

    match executor.enforcement_status() {
        EnforcementStatus::Unavailable { reason } => {
            assert!(reason.contains("nft binary is missing"), "{reason}");
        }
        EnforcementStatus::Enforced => panic!("expected unavailable, got Enforced"),
    }

    // The last-known-good filtering stays readable.
    let state = executor
        .get_state("vm-1")
        .await
        .expect("last-known-good state");
    assert_eq!(state.rules.len(), 1);
    assert_eq!(state.rules[0].ports, "3389");

    // New exposure and every other mutation are refused without running nft.
    let refused = executor
        .apply_desired(new_exposure)
        .await
        .expect_err("refused");
    assert!(matches!(
        refused,
        ExecutorError::EnforcementUnavailable { .. }
    ));

    let target = InstanceFirewallTarget {
        provider_id: "vm-2".to_owned(),
        kind: InstanceKind::Vm,
        public_ip: Some(Ipv4Addr::new(203, 0, 113, 11)),
        public_ipv6: None,
        public_ipv6_prefix: None,
    };
    let refused = executor
        .apply_instance(&target, &[])
        .await
        .expect_err("refused");
    assert!(matches!(
        refused,
        ExecutorError::EnforcementUnavailable { .. }
    ));

    let refused = executor.remove_instance("vm-1").await.expect_err("refused");
    assert!(matches!(
        refused,
        ExecutorError::EnforcementUnavailable { .. }
    ));

    let refused = executor
        .add_mapping(
            "vm-1",
            &DynamicMappingRequest {
                protocol: "tcp".to_owned(),
                public_port: 25565,
                private_port: 25565,
                ttl_seconds: 60,
                description: "refused".to_owned(),
            },
        )
        .await
        .expect_err("refused");
    assert!(matches!(
        refused,
        ExecutorError::EnforcementUnavailable { .. }
    ));

    let refused = executor
        .remove_mapping("vm-1", "tcp", 25565)
        .await
        .expect_err("refused");
    assert!(matches!(
        refused,
        ExecutorError::EnforcementUnavailable { .. }
    ));

    assert_eq!(fake.calls().len(), calls_after_failure);
    assert_eq!(fake.apply_scripts().len(), apply_scripts_after_failure);

    let status = executor.status().await;
    assert!(matches!(
        status.enforcement,
        EnforcementStatus::Unavailable { .. }
    ));
    assert_eq!(status.instances, 1);
}

#[tokio::test]
async fn reapply_restores_enforcement_after_the_runner_recovers() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state_path = dir.path().join("firewall-state.json");
    let fake = Arc::new(FakeNft::default());
    let executor = executor_with(fake.clone(), &state_path);

    executor
        .apply_desired(valid_desired())
        .await
        .expect("first apply succeeds");

    fake.set_unavailable(true);
    let error = executor.reapply().await.expect_err("still unavailable");
    assert!(matches!(
        error,
        ExecutorError::EnforcementUnavailable { .. }
    ));
    assert!(matches!(
        executor.enforcement_status(),
        EnforcementStatus::Unavailable { .. }
    ));

    fake.set_unavailable(false);
    let status = executor.reapply().await.expect("enforcement restored");
    assert_eq!(status.enforcement, EnforcementStatus::Enforced);
    assert_eq!(status.instances, 1);

    let new_exposure = desired(
        "eth0",
        vec![instance(
            target("vm-2", InstanceKind::Vm, Ipv4Addr::new(203, 0, 113, 11)),
            vec![rule("allow", "tcp", "25565")],
        )],
    );
    let status = executor
        .apply_desired(new_exposure)
        .await
        .expect("new exposure allowed after recovery");
    assert_eq!(status.enforcement, EnforcementStatus::Enforced);
    assert_eq!(status.instances, 1);
}

#[tokio::test]
async fn concurrent_applies_are_serialized() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state_path = dir.path().join("firewall-state.json");
    let fake = Arc::new(FakeNft::default().with_yield_on_apply());
    let executor = Arc::new(executor_with(fake.clone(), &state_path));

    let first = desired(
        "eth0",
        vec![instance(
            target("vm-1", InstanceKind::Vm, Ipv4Addr::new(203, 0, 113, 10)),
            vec![rule("allow", "tcp", "3389")],
        )],
    );
    let second = desired(
        "eth0",
        vec![instance(
            target("vm-2", InstanceKind::Vm, Ipv4Addr::new(203, 0, 113, 11)),
            vec![rule("allow", "tcp", "22")],
        )],
    );

    let (left, right) = tokio::join!(
        executor.apply_desired(first),
        executor.apply_desired(second)
    );
    left.expect("first apply");
    right.expect("second apply");

    assert_eq!(fake.max_active_applies(), 1, "applies must not interleave");
    let scripts = fake.apply_scripts();
    assert_eq!(scripts.len(), 2);
    assert!(scripts.iter().any(|script| script.contains("203.0.113.10")));
    assert!(scripts.iter().any(|script| script.contains("203.0.113.11")));
}

#[tokio::test]
async fn typed_instance_operations_round_trip() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state_path = dir.path().join("firewall-state.json");
    let fake = Arc::new(FakeNft::default());
    let executor = executor_with(fake, &state_path);

    let vm = InstanceFirewallTarget {
        provider_id: "vm-1".to_owned(),
        kind: InstanceKind::Vm,
        public_ip: Some(Ipv4Addr::new(203, 0, 113, 10)),
        public_ipv6: None,
        public_ipv6_prefix: None,
    };
    let rules = [agent_core::network::FirewallRuleSpec {
        action: "allow".to_owned(),
        protocol: "tcp".to_owned(),
        source: "0.0.0.0/0".to_owned(),
        destination: "0.0.0.0/0".to_owned(),
        ports: "3389".to_owned(),
    }];
    executor
        .apply_instance(&vm, &rules)
        .await
        .expect("instance applied");

    let state = executor.get_state("vm-1").await.expect("state");
    assert_eq!(state.rules.len(), 1);

    let added = executor
        .add_mapping(
            "vm-1",
            &DynamicMappingRequest {
                protocol: "tcp".to_owned(),
                public_port: 25565,
                private_port: 25565,
                ttl_seconds: 60,
                description: "test".to_owned(),
            },
        )
        .await
        .expect("mapping added");
    assert_eq!(added.public_port, 25565);

    executor
        .remove_mapping("vm-1", "tcp", 25565)
        .await
        .expect("mapping removed");
    executor.remove_instance("vm-1").await.expect("removed");

    let error = executor.get_state("vm-1").await.expect_err("gone");
    assert!(matches!(error, ExecutorError::NotFound { .. }));
}

#[tokio::test]
async fn find_instance_resolves_a_private_address_to_its_instance() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state_path = dir.path().join("firewall-state.json");
    let fake = Arc::new(FakeNft::default());
    let executor = executor_with(fake, &state_path);
    executor
        .apply_desired(valid_desired())
        .await
        .expect("desired state applies");

    let vm = PrivateNetwork::for_instance(InstanceKind::Vm, "vm-1").expect("vm network");
    let found = executor
        .find_instance(vm.address())
        .await
        .expect("lookup succeeds")
        .expect("instance found");
    assert_eq!(found.provider_id, "vm-1");
    assert_eq!(found.network, vm);

    let other = PrivateNetwork::for_instance(InstanceKind::Game, "game-1").expect("game network");
    let missing = executor
        .find_instance(other.address())
        .await
        .expect("lookup succeeds");
    assert!(missing.is_none());
}

#[test]
fn requirements_declare_host_network_and_net_admin_only() {
    assert_eq!(REQUIREMENTS.network, NetworkMode::Host);
    assert_eq!(REQUIREMENTS.capabilities, &[Capability::NetAdmin]);
    assert_eq!(REQUIREMENTS.capabilities.len(), 1);
}
