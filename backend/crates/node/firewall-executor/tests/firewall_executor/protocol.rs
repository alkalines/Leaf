//! The executor's wire protocol is typed desired state, never raw nft scripts.

use crate::common::rule;

use agent_core::kind::InstanceKind;
use firewall_executor::{
    DesiredInstance, ExecutorRequest, FindInstanceRequest, FirewallDesiredState, InstanceTargetSpec,
};
use std::net::Ipv4Addr;

#[test]
fn unknown_script_field_on_apply_desired_fails_deserialization() {
    let json = r#"{"op":"apply_desired","uplink":"eth0","instances":[],"script":"flush ruleset"}"#;
    let error = serde_json::from_str::<ExecutorRequest>(json).expect_err("raw script rejected");
    let message = error.to_string();
    assert!(message.contains("script"), "{message}");
    assert!(message.contains("unknown field"), "{message}");
}

#[test]
fn unknown_script_field_inside_a_rule_fails_deserialization() {
    let json = r#"{
        "op":"apply_desired",
        "uplink":"eth0",
        "instances":[{
            "target":{"provider_id":"vm-1","kind":"vm","public_ip":"203.0.113.10"},
            "rules":[{
                "action":"allow","protocol":"tcp","source":"0.0.0.0/0",
                "destination":"0.0.0.0/0","ports":"22","script":"flush ruleset"
            }]
        }]
    }"#;
    let error = serde_json::from_str::<ExecutorRequest>(json).expect_err("raw script rejected");
    let message = error.to_string();
    assert!(message.contains("script"), "{message}");
}

#[test]
fn unknown_field_on_a_desired_instance_fails_deserialization() {
    let json = r#"{
        "op":"apply_desired",
        "uplink":"eth0",
        "instances":[{
            "target":{"provider_id":"vm-1","kind":"vm","public_ip":"203.0.113.10"},
            "nft":"flush ruleset"
        }]
    }"#;
    let error = serde_json::from_str::<ExecutorRequest>(json).expect_err("unknown field rejected");
    let message = error.to_string();
    assert!(message.contains("nft"), "{message}");
}

#[test]
fn a_typed_desired_state_round_trips_through_json() {
    let request = ExecutorRequest::ApplyDesired(FirewallDesiredState {
        uplink: "eth0".to_owned(),
        instances: vec![DesiredInstance {
            target: InstanceTargetSpec {
                provider_id: "vm-1".to_owned(),
                kind: InstanceKind::Vm,
                public_ip: Some(Ipv4Addr::new(203, 0, 113, 10)),
                public_ipv6: None,
                public_ipv6_prefix: None,
            },
            bypass: false,
            rules: vec![rule("allow", "tcp", "3389")],
            mappings: Vec::new(),
        }],
    });
    let encoded = serde_json::to_string(&request).expect("encodes");
    let decoded: ExecutorRequest = serde_json::from_str(&encoded).expect("decodes");
    assert_eq!(decoded, request);
}

#[test]
fn an_explicit_raw_script_request_deserializes_for_the_executor_to_refuse() {
    let json = r#"{"op":"raw_script","script":"flush ruleset"}"#;
    let request: ExecutorRequest = serde_json::from_str(json).expect("typed envelope");
    assert!(matches!(request, ExecutorRequest::RawScript(_)));
}

#[test]
fn a_find_instance_request_round_trips_through_json() {
    let request = ExecutorRequest::FindInstance(FindInstanceRequest {
        private_ip: Ipv4Addr::new(10, 100, 7, 2),
    });
    let encoded = serde_json::to_string(&request).expect("encodes");
    let decoded: ExecutorRequest = serde_json::from_str(&encoded).expect("decodes");
    assert_eq!(decoded, request);
}
