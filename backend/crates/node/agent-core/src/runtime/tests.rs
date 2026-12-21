use std::sync::Arc;

use leaf_kernel::error::DomainError;

use crate::capabilities::{CapabilityOperation, CapabilityScope};
use crate::firewall::{DynamicMappingRequest, InstanceFirewallTarget, MockInstanceFirewall};
use crate::kind::InstanceKind;
use crate::lifecycle::RebuildRequest;
use crate::media::MediaKind;
use crate::mock::MockProvider;
use crate::network::FirewallRuleSpec;
use crate::provider::{
    ExternalId, InstanceProvider, PowerAction, ProgressSink, RecordingSink, spec,
};
use crate::registry::ProviderRegistry;
use crate::runtime::{InstanceRef, NodeRuntime};
use crate::state::InstanceState;
use crate::testing::FakeProvider;
use crate::transfer::{ExportRequest, ImportRequest};

fn two_kind_runtime() -> (NodeRuntime, Arc<FakeProvider>, Arc<FakeProvider>) {
    let vm = Arc::new(FakeProvider::serving(&[InstanceKind::Vm]));
    let container = Arc::new(FakeProvider::serving(&[InstanceKind::Container]));
    let mut registry = ProviderRegistry::new();
    registry.register(Arc::clone(&vm)).expect("free kind");
    registry
        .register(Arc::clone(&container))
        .expect("free kind");
    (NodeRuntime::new(Arc::new(registry)), vm, container)
}

fn mock_runtime(kinds: &[InstanceKind]) -> NodeRuntime {
    let mut registry = ProviderRegistry::new();
    registry
        .register_with_capabilities(Arc::new(MockProvider::serving(kinds)))
        .expect("free kinds");
    NodeRuntime::new(Arc::new(registry))
}

fn sink() -> Box<dyn ProgressSink> {
    Box::new(RecordingSink::default())
}

#[test]
fn an_instance_ref_rejects_a_blank_id() {
    for blank in ["", "   ", "\t"] {
        let error = InstanceRef::new(InstanceKind::Vm, ExternalId::new(blank))
            .expect_err("a blank id is invalid");
        assert!(
            matches!(error, DomainError::Validation { field: "id", .. }),
            "{error}"
        );
    }
}

#[test]
fn an_instance_ref_exposes_its_kind_and_id() {
    let reference =
        InstanceRef::new(InstanceKind::Container, ExternalId::new("ct-1")).expect("valid ref");

    assert_eq!(reference.kind(), InstanceKind::Container);
    assert_eq!(reference.id(), &ExternalId::new("ct-1"));
    assert_eq!(reference.clone(), reference);
    assert_eq!(reference.into_id(), ExternalId::new("ct-1"));
}

#[tokio::test]
async fn a_foreign_kind_id_is_not_found_and_never_reaches_the_other_provider() {
    let (runtime, vm, container) = two_kind_runtime();
    let container_id = container
        .create(spec(InstanceKind::Container), sink())
        .await
        .expect("created");
    let foreign = InstanceRef::new(InstanceKind::Vm, container_id).expect("valid ref");

    assert!(matches!(
        runtime.instances().delete(foreign.clone()).await,
        Err(DomainError::NotFound {
            resource: "instance"
        })
    ));
    assert!(matches!(
        runtime
            .instances()
            .power(foreign.clone(), PowerAction::Stop)
            .await,
        Err(DomainError::NotFound {
            resource: "instance"
        })
    ));
    assert!(matches!(
        runtime.instances().status(foreign.clone()).await,
        Err(DomainError::NotFound {
            resource: "instance"
        })
    ));
    assert!(matches!(
        runtime.instances().stats(foreign.clone()).await,
        Err(DomainError::NotFound {
            resource: "instance"
        })
    ));
    assert!(matches!(
        runtime.instances().console(foreign.clone()).await,
        Err(DomainError::NotFound {
            resource: "instance"
        })
    ));
    assert!(matches!(
        runtime
            .resources()
            .resize_disk(foreign, "root", 10, false)
            .await,
        Err(DomainError::NotFound {
            resource: "instance"
        })
    ));

    assert_eq!(container.status_calls(), 0);
    assert!(vm.status_calls() >= 1);
}

#[tokio::test]
async fn a_real_id_under_the_wrong_kind_is_not_found() {
    let (runtime, vm, _container) = two_kind_runtime();
    let vm_id = vm
        .create(spec(InstanceKind::Vm), sink())
        .await
        .expect("created");
    let wrong = InstanceRef::new(InstanceKind::Container, vm_id).expect("valid ref");

    assert!(matches!(
        runtime.instances().status(wrong).await,
        Err(DomainError::NotFound {
            resource: "instance"
        })
    ));
}

#[tokio::test]
async fn an_unknown_kind_is_refused_by_name() {
    let mut registry = ProviderRegistry::new();
    registry
        .register(Arc::new(FakeProvider::serving(&[InstanceKind::Vm])))
        .expect("free kind");
    let runtime = NodeRuntime::new(Arc::new(registry));
    let reference =
        InstanceRef::new(InstanceKind::Container, ExternalId::new("ct-1")).expect("valid ref");

    let error = runtime
        .instances()
        .status(reference)
        .await
        .expect_err("no container provider");
    assert!(matches!(error, DomainError::Unsupported(_)), "{error}");
    assert!(error.to_string().contains("container"), "{error}");

    let error = runtime
        .instances()
        .create(spec(InstanceKind::Container), sink())
        .await
        .expect_err("no container provider");
    assert!(matches!(error, DomainError::Unsupported(_)), "{error}");
    assert!(error.to_string().contains("container"), "{error}");
}

#[tokio::test]
async fn the_correct_reference_reaches_the_provider_that_serves_its_kind() {
    let (runtime, vm, container) = two_kind_runtime();

    let vm_id = runtime
        .instances()
        .create(spec(InstanceKind::Vm), sink())
        .await
        .expect("created");
    let container_id = runtime
        .instances()
        .create(spec(InstanceKind::Container), sink())
        .await
        .expect("created");
    assert!(vm.status(&vm_id).await.is_ok());
    assert!(container.status(&container_id).await.is_ok());
    assert!(vm.status(&container_id).await.is_err());
    assert!(container.status(&vm_id).await.is_err());

    let reference = InstanceRef::new(InstanceKind::Vm, vm_id.clone()).expect("valid ref");
    assert_eq!(
        runtime
            .instances()
            .status(reference.clone())
            .await
            .expect("status"),
        InstanceState::Running
    );
    runtime
        .instances()
        .power(reference.clone(), PowerAction::Stop)
        .await
        .expect("powered off");
    assert_eq!(
        runtime
            .instances()
            .status(reference.clone())
            .await
            .expect("status"),
        InstanceState::Stopped
    );
    let stats = runtime
        .instances()
        .stats(reference.clone())
        .await
        .expect("stats");
    assert_eq!(stats.provider_id, vm_id.as_str());
    let session = runtime
        .instances()
        .console(reference.clone())
        .await
        .expect("console");
    drop(session);
    runtime
        .instances()
        .delete(reference.clone())
        .await
        .expect("deleted");
    assert!(matches!(
        runtime.instances().status(reference).await,
        Err(DomainError::NotFound {
            resource: "instance"
        })
    ));
}

#[tokio::test]
async fn resource_operations_report_unsupported_when_the_provider_lacks_the_capability() {
    let fake = Arc::new(FakeProvider::serving(&[InstanceKind::Vm]));
    let mut registry = ProviderRegistry::new();
    registry
        .register_with_capabilities(Arc::clone(&fake))
        .expect("free kind");
    let runtime = NodeRuntime::new(Arc::new(registry));
    let id = fake
        .create(spec(InstanceKind::Vm), sink())
        .await
        .expect("created");
    let reference = InstanceRef::new(InstanceKind::Vm, id).expect("valid ref");

    assert!(matches!(
        runtime
            .resources()
            .resize_disk(reference.clone(), "root", 10, false)
            .await,
        Err(DomainError::Unsupported(_))
    ));
    assert!(matches!(
        runtime
            .resources()
            .rebuild(
                reference.clone(),
                RebuildRequest {
                    template: "debian".to_owned(),
                    root_password: "secret".to_owned(),
                    hostname: None,
                },
                sink(),
            )
            .await,
        Err(DomainError::Unsupported(_))
    ));
    assert!(matches!(
        runtime
            .resources()
            .create_template(reference, "golden", "golden image", sink())
            .await,
        Err(DomainError::Unsupported(_))
    ));
    assert!(matches!(
        runtime.resources().list_os_images().await,
        Err(DomainError::Unsupported(_))
    ));
    assert!(matches!(
        runtime.resources().create_volume("pool", "vol", 1).await,
        Err(DomainError::Unsupported(_))
    ));
    assert_eq!(
        runtime
            .resources()
            .list_media(MediaKind::Template)
            .await
            .expect("no media providers"),
        Vec::new()
    );
}

#[tokio::test]
async fn a_plain_provider_without_capability_traits_reports_unsupported() {
    let fake = Arc::new(FakeProvider::serving(&[InstanceKind::Vm]));
    let mut registry = ProviderRegistry::new();
    registry.register(Arc::clone(&fake)).expect("free kind");
    let runtime = NodeRuntime::new(Arc::new(registry));
    let id = fake
        .create(spec(InstanceKind::Vm), sink())
        .await
        .expect("created");
    let reference = InstanceRef::new(InstanceKind::Vm, id).expect("valid ref");

    assert!(matches!(
        runtime
            .resources()
            .resize_disk(reference.clone(), "root", 10, false)
            .await,
        Err(DomainError::Unsupported(_))
    ));
    assert!(matches!(
        runtime
            .resources()
            .rebuild(
                reference,
                RebuildRequest {
                    template: "debian".to_owned(),
                    root_password: "secret".to_owned(),
                    hostname: None,
                },
                sink(),
            )
            .await,
        Err(DomainError::Unsupported(_))
    ));
}

#[tokio::test]
async fn resource_operations_route_to_the_provider_that_serves_the_kind() {
    let runtime = mock_runtime(&[InstanceKind::Vm]);
    let id = runtime
        .instances()
        .create(spec(InstanceKind::Vm), sink())
        .await
        .expect("created");
    let reference = InstanceRef::new(InstanceKind::Vm, id).expect("valid ref");

    let resized = runtime
        .resources()
        .resize_disk(reference.clone(), "root", 30, true)
        .await
        .expect("resized");
    assert_eq!(resized.volume_size_gb, 30);

    let template = runtime
        .resources()
        .create_template(reference.clone(), "golden", "golden image", sink())
        .await
        .expect("template");
    assert_eq!(template.as_str(), "template-golden");

    runtime
        .resources()
        .rebuild(
            reference,
            RebuildRequest {
                template: "debian".to_owned(),
                root_password: "secret".to_owned(),
                hostname: None,
            },
            sink(),
        )
        .await
        .expect("rebuilt");
    assert_ne!(
        runtime.resources().list_os_images().await.expect("images"),
        Vec::new()
    );
    assert_ne!(
        runtime.resources().list_pools().await.expect("pools"),
        Vec::new()
    );
}

#[tokio::test]
async fn the_firewall_group_reports_unsupported_without_an_attached_firewall() {
    let runtime = NodeRuntime::new(Arc::new(ProviderRegistry::new()));
    let target = firewall_target();
    let request = mapping_request();

    assert!(matches!(
        runtime.firewall().apply(&target, &[]).await,
        Err(DomainError::Unsupported(_))
    ));
    assert!(matches!(
        runtime.firewall().remove("vm-1").await,
        Err(DomainError::Unsupported(_))
    ));
    assert!(matches!(
        runtime.firewall().state("vm-1").await,
        Err(DomainError::Unsupported(_))
    ));
    assert!(matches!(
        runtime
            .firewall()
            .add_dynamic_mapping("vm-1", &request)
            .await,
        Err(DomainError::Unsupported(_))
    ));
    assert!(matches!(
        runtime
            .firewall()
            .remove_dynamic_mapping("vm-1", "tcp", 25565)
            .await,
        Err(DomainError::Unsupported(_))
    ));
}

#[tokio::test]
async fn the_firewall_group_forwards_to_the_attached_firewall() {
    let runtime = NodeRuntime::new(Arc::new(ProviderRegistry::new()))
        .with_firewall(Arc::new(MockInstanceFirewall::default()));
    let target = firewall_target();
    let rules = vec![FirewallRuleSpec {
        action: "allow".to_owned(),
        protocol: "tcp".to_owned(),
        source: "any".to_owned(),
        destination: "any".to_owned(),
        ports: "22".to_owned(),
    }];

    runtime
        .firewall()
        .apply(&target, &rules)
        .await
        .expect("applied");
    let state = runtime.firewall().state("vm-1").await.expect("state");
    assert!(state.enabled);
    assert_eq!(state.rules.len(), 1);

    let mapping = runtime
        .firewall()
        .add_dynamic_mapping("vm-1", &mapping_request())
        .await
        .expect("mapping");
    assert_eq!(mapping.public_port, 25565);
    runtime
        .firewall()
        .remove_dynamic_mapping("vm-1", "tcp", 25565)
        .await
        .expect("removed mapping");
    runtime
        .firewall()
        .remove("vm-1")
        .await
        .expect("removed instance");
    assert!(matches!(
        runtime.firewall().state("vm-1").await,
        Err(DomainError::NotFound { .. })
    ));
}

fn firewall_target() -> InstanceFirewallTarget {
    InstanceFirewallTarget {
        provider_id: "vm-1".to_owned(),
        kind: InstanceKind::Vm,
        public_ip: None,
        public_ipv6: None,
        public_ipv6_prefix: None,
    }
}

fn mapping_request() -> DynamicMappingRequest {
    DynamicMappingRequest {
        protocol: "tcp".to_owned(),
        public_port: 25565,
        private_port: 25565,
        ttl_seconds: 60,
        description: "game".to_owned(),
    }
}

#[tokio::test]
async fn export_checks_local_ownership_before_reaching_the_transfer_provider() {
    let (runtime, _vm, container) = two_kind_runtime();
    let container_id = container
        .create(spec(InstanceKind::Container), sink())
        .await
        .expect("created");
    let foreign = InstanceRef::new(InstanceKind::Vm, container_id).expect("valid ref");

    let error = runtime
        .transfers()
        .export(
            foreign,
            ExportRequest {
                target_node: "node-2".to_owned(),
                allocations: Vec::new(),
            },
            sink(),
        )
        .await
        .expect_err("foreign id");

    assert!(
        matches!(
            error,
            DomainError::NotFound {
                resource: "instance"
            }
        ),
        "{error}"
    );
    assert_eq!(container.status_calls(), 0);
}

#[tokio::test]
async fn export_reports_unsupported_when_the_provider_does_not_serve_transfers() {
    let fake = Arc::new(FakeProvider::serving(&[InstanceKind::Vm]));
    let mut registry = ProviderRegistry::new();
    registry
        .register_with_capabilities(Arc::clone(&fake))
        .expect("free kind");
    let runtime = NodeRuntime::new(Arc::new(registry));
    let id = fake
        .create(spec(InstanceKind::Vm), sink())
        .await
        .expect("created");
    let reference = InstanceRef::new(InstanceKind::Vm, id).expect("valid ref");

    let error = runtime
        .transfers()
        .export(
            reference,
            ExportRequest {
                target_node: "node-2".to_owned(),
                allocations: Vec::new(),
            },
            sink(),
        )
        .await
        .expect_err("no transfers");

    assert!(matches!(error, DomainError::Unsupported(_)), "{error}");
}

#[tokio::test]
async fn export_and_import_route_through_the_provider_that_serves_the_kind() {
    let source = mock_runtime(&[InstanceKind::Vm]);
    let id = source
        .instances()
        .create(spec(InstanceKind::Vm), sink())
        .await
        .expect("created");
    let reference = InstanceRef::new(InstanceKind::Vm, id).expect("valid ref");
    let archive = source
        .transfers()
        .export(
            reference,
            ExportRequest {
                target_node: "node-2".to_owned(),
                allocations: Vec::new(),
            },
            sink(),
        )
        .await
        .expect("exported");
    assert!(archive.starts_with(b"leaf-mock-transfer-v1"));

    let target = mock_runtime(&[InstanceKind::Vm]);
    let import_ref =
        InstanceRef::new(InstanceKind::Vm, ExternalId::new("imported-1")).expect("valid ref");
    target
        .transfers()
        .import(
            import_ref.clone(),
            ImportRequest {
                source_node: "node-1".to_owned(),
                target_node: "node-2".to_owned(),
                allocations: Vec::new(),
            },
            &archive,
            sink(),
        )
        .await
        .expect("imported");
    assert_eq!(
        target.instances().status(import_ref).await.expect("status"),
        InstanceState::Running
    );
}

#[tokio::test]
async fn import_refuses_a_kind_no_provider_serves() {
    let runtime = NodeRuntime::new(Arc::new(ProviderRegistry::new()));
    let reference =
        InstanceRef::new(InstanceKind::Game, ExternalId::new("game-1")).expect("valid ref");

    let error = runtime
        .transfers()
        .import(
            reference,
            ImportRequest {
                source_node: "node-1".to_owned(),
                target_node: "node-2".to_owned(),
                allocations: Vec::new(),
            },
            b"archive",
            sink(),
        )
        .await
        .expect_err("no game provider");

    assert!(matches!(error, DomainError::Unsupported(_)), "{error}");
    assert!(error.to_string().contains("game"), "{error}");
}

#[tokio::test]
async fn import_reports_unsupported_when_the_provider_does_not_serve_transfers() {
    let mut registry = ProviderRegistry::new();
    registry
        .register_with_capabilities(Arc::new(FakeProvider::serving(&[InstanceKind::Vm])))
        .expect("free kind");
    let runtime = NodeRuntime::new(Arc::new(registry));
    let reference = InstanceRef::new(InstanceKind::Vm, ExternalId::new("vm-1")).expect("valid ref");

    let error = runtime
        .transfers()
        .import(
            reference,
            ImportRequest {
                source_node: "node-1".to_owned(),
                target_node: "node-2".to_owned(),
                allocations: Vec::new(),
            },
            b"archive",
            sink(),
        )
        .await
        .expect_err("no transfers");

    assert!(matches!(error, DomainError::Unsupported(_)), "{error}");
}

#[test]
fn the_system_group_exposes_the_registered_kinds_and_capabilities() {
    let runtime = mock_runtime(&[InstanceKind::Vm]);

    assert_eq!(runtime.system().kinds(), vec![InstanceKind::Vm]);
    let snapshot = runtime.system().capabilities();
    assert!(snapshot.is_ready(CapabilityScope::Node, CapabilityOperation::SystemInfo));
    assert_eq!(runtime.capabilities(), snapshot);
}

#[tokio::test]
async fn a_base_operation_left_out_of_the_declaration_is_refused() {
    use crate::capabilities::ProviderDeclaration;

    let provider = Arc::new(MockProvider::serving(&[InstanceKind::Vm]));
    let id = provider
        .create(spec(InstanceKind::Vm), sink())
        .await
        .expect("created");
    let operations: Vec<CapabilityOperation> = CapabilityOperation::base_operations()
        .into_iter()
        .filter(|operation| *operation != CapabilityOperation::InstanceDelete)
        .collect();
    let mut registry = ProviderRegistry::new();
    registry
        .register_declared(
            Arc::clone(&provider),
            ProviderDeclaration::new(&[InstanceKind::Vm], &operations),
        )
        .expect("free kind");
    let runtime = NodeRuntime::new(Arc::new(registry));
    let reference = InstanceRef::new(InstanceKind::Vm, id).expect("valid ref");

    let error = runtime
        .instances()
        .delete(reference)
        .await
        .expect_err("delete is not declared");

    assert!(matches!(error, DomainError::Unsupported(_)), "{error}");
}
