//! The executor protocol is typed operations only, never a raw Incus proxy.

use incus_executor::{
    DeletePoolRequest, ExecutorRequest, InstanceCreateRequest, InstanceKind, InstanceNameRequest,
    PoolRequest,
};

#[test]
fn an_unknown_operation_is_rejected() {
    let json = r#"{"op":"request","method":"GET","path":"/instances"}"#;
    let error = serde_json::from_str::<ExecutorRequest>(json).expect_err("raw proxy rejected");
    let message = error.to_string();
    assert!(message.contains("unknown variant"), "{message}");
}

#[test]
fn unknown_fields_on_pool_requests_fail_deserialization() {
    let json = r#"{
        "op":"create_pool",
        "name":"leaf-data",
        "driver":"dir",
        "source":"/data/leaf-data",
        "method":"DELETE",
        "path":"/instances"
    }"#;
    let error = serde_json::from_str::<ExecutorRequest>(json).expect_err("raw proxy rejected");
    let message = error.to_string();
    assert!(message.contains("unknown field"), "{message}");
    assert!(message.contains("method"), "{message}");
}

#[test]
fn unknown_fields_on_instance_requests_fail_deserialization() {
    let json = r#"{
        "op":"create_instance",
        "name":"leaf-a",
        "kind":"container",
        "image":"images:alpine/3.22",
        "cores":1,
        "memory_mb":256,
        "disk_gb":2,
        "raw_config":{"security.privileged":"true"}
    }"#;
    let error = serde_json::from_str::<ExecutorRequest>(json).expect_err("raw config rejected");
    let message = error.to_string();
    assert!(message.contains("unknown field"), "{message}");
    assert!(message.contains("raw_config"), "{message}");
}

#[test]
fn an_unknown_instance_kind_fails_deserialization() {
    let json = r#"{
        "op":"create_instance",
        "name":"leaf-a",
        "kind":"game",
        "image":"images:alpine/3.22",
        "cores":1,
        "memory_mb":256,
        "disk_gb":2
    }"#;
    let error = serde_json::from_str::<ExecutorRequest>(json).expect_err("unknown kind rejected");
    assert!(error.to_string().contains("unknown variant"));
}

#[test]
fn typed_requests_round_trip_through_json() {
    let requests = [
        ExecutorRequest::CreatePool(PoolRequest {
            name: "leaf-data".to_owned(),
            driver: "dir".to_owned(),
            source: "/data/leaf-data".to_owned(),
        }),
        ExecutorRequest::DeletePool(DeletePoolRequest {
            name: "leaf-data".to_owned(),
        }),
        ExecutorRequest::ListPools,
        ExecutorRequest::ListInstances,
        ExecutorRequest::InstanceStatus(InstanceNameRequest {
            name: "leaf-a".to_owned(),
        }),
        ExecutorRequest::CreateInstance(InstanceCreateRequest {
            name: "leaf-a".to_owned(),
            kind: InstanceKind::Vm,
            image: "images:ubuntu/24.04".to_owned(),
            cores: 2,
            memory_mb: 1024,
            disk_gb: 10,
            network: Some("leaf-net".to_owned()),
            pool: Some("leaf".to_owned()),
        }),
        ExecutorRequest::StartInstance(InstanceNameRequest {
            name: "leaf-a".to_owned(),
        }),
        ExecutorRequest::StopInstance(InstanceNameRequest {
            name: "leaf-a".to_owned(),
        }),
        ExecutorRequest::ForceStopInstance(InstanceNameRequest {
            name: "leaf-a".to_owned(),
        }),
        ExecutorRequest::DeleteInstance(InstanceNameRequest {
            name: "leaf-a".to_owned(),
        }),
    ];

    for request in requests {
        let encoded = serde_json::to_string(&request).expect("encodes");
        let decoded: ExecutorRequest = serde_json::from_str(&encoded).expect("decodes");
        assert_eq!(decoded, request);
    }
}
