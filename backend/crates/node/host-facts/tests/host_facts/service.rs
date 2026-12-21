//! Service behavior: validated facts, failure reporting, and requirements.

use std::sync::Arc;

use host_facts::{
    Access, HostFacts, HostFactsError, HostFactsService, IpcTransport, Listener, LoadAverage,
    NetworkMode, REQUIREMENTS, User,
};

use crate::common::{FakeSource, sample_facts};

#[tokio::test]
async fn facts_are_validated_and_addresses_are_normalized() {
    let source = Arc::new(FakeSource::healthy(sample_facts()));
    let service = HostFactsService::new(source.clone());

    let facts = service.facts().await.expect("facts are available");

    assert!((facts.cpu_percent() - 12.5).abs() < f32::EPSILON);
    assert_eq!(facts.memory_total_mb(), 8192);
    assert_eq!(facts.memory_used_mb(), 2048);
    assert_eq!(facts.addresses(), ["127.0.0.1", "2001:db8::1"]);
    assert_eq!(facts.kernel(), "6.12.1");
    assert_eq!(facts.arch(), "x86_64");
    assert_eq!(source.calls(), 1);
}

#[test]
fn invalid_facts_are_refused_by_the_constructor() {
    let load = LoadAverage::new(0.5, 0.25, 0.1).expect("valid load average");

    let error = HostFacts::new(120.0, load, 4096, 1024, vec![], "6.12", "x86_64")
        .expect_err("cpu above 100 is refused");
    assert!(matches!(
        error,
        HostFactsError::Validation { field, .. } if field == "cpu_percent"
    ));

    let error = HostFacts::new(10.0, load, 1024, 2048, vec![], "6.12", "x86_64")
        .expect_err("used memory above total is refused");
    assert!(matches!(
        error,
        HostFactsError::Validation { field, .. } if field == "memory_used_mb"
    ));

    let error = HostFacts::new(
        10.0,
        load,
        4096,
        1024,
        vec!["not-an-address".to_owned()],
        "6.12",
        "x86_64",
    )
    .expect_err("a malformed address is refused");
    assert!(matches!(
        error,
        HostFactsError::Validation { field, .. } if field == "addresses"
    ));

    let error = HostFacts::new(10.0, load, 4096, 1024, vec![], "  ", "x86_64")
        .expect_err("a blank kernel is refused");
    assert!(matches!(
        error,
        HostFactsError::Validation { field, .. } if field == "kernel"
    ));
}

#[tokio::test]
async fn source_failure_reports_unavailable_with_the_reason() {
    let source = Arc::new(FakeSource::failing("sysinfo refresh failed"));
    let service = HostFactsService::new(source);

    let error = service.facts().await.expect_err("source failure surfaces");
    assert_eq!(
        error,
        HostFactsError::Unavailable {
            reason: "sysinfo refresh failed".to_owned(),
        }
    );
}

#[test]
fn requirements_are_read_only_host_namespace_ipc_only_with_no_capabilities() {
    assert_eq!(REQUIREMENTS.user, User::ReadOnly);
    assert_eq!(REQUIREMENTS.access, Access::SelectedHostFacts);
    assert_eq!(REQUIREMENTS.network, NetworkMode::HostNamespace);
    assert_eq!(REQUIREMENTS.ipc, IpcTransport::UnixSocketOnly);
    assert_eq!(REQUIREMENTS.listener, Listener::None);
    assert_eq!(REQUIREMENTS.capabilities, []);

    let service = HostFactsService::new(Arc::new(FakeSource::failing("unused")));
    assert_eq!(service.capabilities(), REQUIREMENTS);
}
