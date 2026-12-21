//! The pool retries a lost call with the same operation context and mints a
//! fresh id for the next logical call. It also sends the instance kind and
//! provider id on every instance operation and maps the capability snapshot.

use std::sync::Arc;
use std::time::Duration;

use agent_client::{AgentPool, NodeAddress, PkiMaterial};
use domain_nodes::gateway::{
    CapabilityOperation, CapabilityScope, CapabilityState, InstanceKind, InstanceRef,
    NodeInstanceGateway, NodeSystemGateway, PowerAction,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use leaf_proto::agent::v1;
use leaf_proto::agent::v1::node_agent_server::{NodeAgent, NodeAgentServer};
use pki::CertificateAuthority;
use tempfile::TempDir;
use tokio::sync::Mutex;
use tonic::service::Routes;

macro_rules! fake_agent_impl {
    (
        unary: { $($unary:ident($request:ty) => $response:ty),* $(,)? },
        stream: { $($stream:ident($stream_request:ty) => $stream_response:ty, $stream_type:ident),* $(,)? },
        extra: { $($extra:tt)* },
    ) => {
        #[async_trait::async_trait]
        impl NodeAgent for FakeAgent {
            async fn power_instance(
                &self,
                request: tonic::Request<v1::PowerInstanceRequest>,
            ) -> Result<tonic::Response<v1::PowerInstanceResponse>, tonic::Status> {
                let request = request.into_inner();
                self.record_instance("power", request.instance).await;
                let operation = request
                    .operation
                    .expect("the client sends an operation context");
                let mut attempts = self.attempts.lock().await;
                attempts.push(operation);
                if attempts.len() == 1 {
                    return Err(tonic::Status::unavailable("the response was lost"));
                }
                Ok(tonic::Response::new(v1::PowerInstanceResponse {}))
            }

            $($extra)*

            type ConsoleStream = tokio_stream::Empty<Result<v1::ConsoleOutput, tonic::Status>>;

            async fn console(
                &self,
                request: tonic::Request<tonic::Streaming<v1::ConsoleInput>>,
            ) -> Result<tonic::Response<Self::ConsoleStream>, tonic::Status> {
                let mut stream = request.into_inner();
                if let Some(v1::ConsoleInput {
                    payload: Some(v1::console_input::Payload::Open(open)),
                }) = stream.message().await?
                {
                    self.record_instance("console", open.instance).await;
                }
                Ok(tonic::Response::new(tokio_stream::empty()))
            }

            $(
                async fn $unary(
                    &self,
                    _request: tonic::Request<$request>,
                ) -> Result<tonic::Response<$response>, tonic::Status> {
                    Err(tonic::Status::unimplemented("not used by the retry test"))
                }
            )*

            $(
                type $stream_type = tokio_stream::Empty<Result<$stream_response, tonic::Status>>;

                async fn $stream(
                    &self,
                    _request: tonic::Request<$stream_request>,
                ) -> Result<tonic::Response<Self::$stream_type>, tonic::Status> {
                    Err(tonic::Status::unimplemented("not used by the retry test"))
                }
            )*
        }
    };
}

/// One recorded instance operation and the reference it carried.
type InstanceCall = (String, Option<v1::InstanceRef>);

/// Every instance operation the fake agent recorded.
type RecordedInstances = Arc<Mutex<Vec<InstanceCall>>>;

/// A node agent that fails the first power call and records every operation
/// context and instance reference it receives.
#[derive(Clone)]
struct FakeAgent {
    attempts: Arc<Mutex<Vec<v1::OperationContext>>>,
    instances: RecordedInstances,
    capabilities: Arc<Mutex<v1::CapabilitySnapshot>>,
}

impl FakeAgent {
    async fn record_instance(&self, method: &str, instance: Option<v1::InstanceRef>) {
        self.instances
            .lock()
            .await
            .push((method.to_owned(), instance));
    }
}

fake_agent_impl!(
    unary: {
        get_node_info(v1::NodeInfoRequest) => v1::NodeInfo,
        update_node_config(v1::UpdateNodeConfigRequest) => v1::UpdateNodeConfigResponse,
        get_node_system_info(v1::NodeSystemInfoRequest) => v1::NodeSystemInfo,
        list_addresses(v1::ListAddressesRequest) => v1::ListAddressesResponse,
        collect_diagnostics(v1::CollectDiagnosticsRequest) => v1::CollectDiagnosticsResponse,
        get_instance_state(v1::GetInstanceStateRequest) => v1::InstanceStateResponse,
        list_media(v1::ListMediaRequest) => v1::ListMediaResponse,
        list_os_images(v1::ListOsImagesRequest) => v1::ListOsImagesResponse,
        delete_media(v1::DeleteMediaRequest) => v1::DeleteMediaResponse,
        attach_iso(v1::AttachIsoRequest) => v1::AttachIsoResponse,
        detach_iso(v1::DetachIsoRequest) => v1::DetachIsoResponse,
        list_pools(v1::ListPoolsRequest) => v1::ListPoolsResponse,
        create_volume(v1::CreateVolumeRequest) => v1::VolumeResponse,
        delete_volume(v1::DeleteVolumeRequest) => v1::DeleteVolumeResponse,
        resize_volume(v1::ResizeVolumeRequest) => v1::VolumeResponse,
        resize_disk(v1::ResizeDiskRequest) => v1::ResizeDiskResponse,
        list_orphaned_disks(v1::ListOrphanedDisksRequest) => v1::ListOrphanedDisksResponse,
        remove_orphaned_disk(v1::RemoveOrphanedDiskRequest) => v1::RemoveOrphanedDiskResponse,
        list_smart(v1::ListSmartRequest) => v1::ListSmartResponse,
        list_raid(v1::ListRaidRequest) => v1::ListRaidResponse,
        rescue(v1::RescueRequest) => v1::RescueResponse,
        disable_rescue(v1::DisableRescueRequest) => v1::DisableRescueResponse,
        migrate_disk(v1::MigrateDiskRequest) => v1::MigrateDiskResponse,
        cancel_transfer(v1::CancelTransferRequest) => v1::CancelTransferResponse,
        set_hostname(v1::SetHostnameRequest) => v1::SetHostnameResponse,
        set_root_password(v1::SetRootPasswordRequest) => v1::SetRootPasswordResponse,
        restore_backup(v1::RestoreBackupRequest) => v1::RestoreBackupResponse,
        update_instance_config(v1::UpdateInstanceConfigRequest) => v1::UpdateInstanceConfigResponse,
        set_instance_suspended(v1::SetInstanceSuspendedRequest) => v1::SetInstanceSuspendedResponse,
        get_install_logs(v1::GetInstallLogsRequest) => v1::GetInstallLogsResponse,
        apply_firewall(v1::ApplyFirewallRequest) => v1::ApplyFirewallResponse,
        remove_firewall(v1::RemoveFirewallRequest) => v1::RemoveFirewallResponse,
        get_instance_firewall(v1::GetInstanceFirewallRequest) => v1::InstanceFirewallState,
        add_dynamic_mapping(v1::AddDynamicMappingRequest) => v1::AddDynamicMappingResponse,
        remove_dynamic_mapping(v1::RemoveDynamicMappingRequest) => v1::RemoveDynamicMappingResponse,
        configure_vpc_subnet(v1::ConfigureVpcSubnetRequest) => v1::ConfigureVpcSubnetResponse,
        configure_vpc_tunnel(v1::ConfigureVpcTunnelRequest) => v1::ConfigureVpcTunnelResponse,
        rebuild_dhcp(v1::RebuildDhcpRequest) => v1::RebuildDhcpResponse,
        get_bandwidth_usage(v1::GetBandwidthUsageRequest) => v1::GetBandwidthUsageResponse,
        apply_speed_caps(v1::ApplySpeedCapsRequest) => v1::ApplySpeedCapsResponse,
        open_vnc(v1::OpenVncRequest) => v1::VncSessionResponse,
        set_vnc_password(v1::SetVncPasswordRequest) => v1::SetVncPasswordResponse,
        list_vnc_keymaps(v1::ListVncKeymapsRequest) => v1::ListVncKeymapsResponse,
        list_passthrough_devices(v1::ListPassthroughDevicesRequest) => v1::ListPassthroughDevicesResponse,
        attach_passthrough_device(v1::AttachPassthroughDeviceRequest) => v1::AttachPassthroughDeviceResponse,
        detach_passthrough_device(v1::DetachPassthroughDeviceRequest) => v1::DetachPassthroughDeviceResponse,
        list_files(v1::ListFilesRequest) => v1::ListFilesResponse,
        search_files(v1::SearchFilesRequest) => v1::SearchFilesResponse,
        read_file(v1::ReadFileRequest) => v1::ReadFileResponse,
        write_file(v1::WriteFileRequest) => v1::WriteFileResponse,
        create_directory(v1::CreateDirectoryRequest) => v1::CreateDirectoryResponse,
        rename_file(v1::RenameFileRequest) => v1::RenameFileResponse,
        copy_file(v1::CopyFileRequest) => v1::CopyFileResponse,
        delete_files(v1::DeleteFilesRequest) => v1::DeleteFilesResponse,
        chmod_file(v1::ChmodFileRequest) => v1::ChmodFileResponse,
        compress_files(v1::CompressFilesRequest) => v1::CompressFilesResponse,
        decompress_file(v1::DecompressFileRequest) => v1::DecompressFileResponse,
        pull_file(v1::PullFileRequest) => v1::PullFileResponse,
        download_file(v1::DownloadFileRequest) => v1::DownloadFileResponse,
        upload_file(v1::UploadFileRequest) => v1::UploadFileResponse,
        delete_backup(v1::DeleteBackupRequest) => v1::DeleteBackupResponse,
        download_backup(v1::DownloadBackupRequest) => v1::DownloadBackupResponse,
        exec_instance(v1::ExecInstanceRequest) => v1::ExecInstanceResponse,
        drain_activity(v1::DrainActivityRequest) => v1::DrainActivityResponse,
    },
    stream: {
        stream_node_stats(v1::NodeStatsRequest) => v1::NodeStats, StreamNodeStatsStream,
        create_instance(v1::CreateInstanceRequest) => v1::ProvisionProgress, CreateInstanceStream,
        download_media(v1::DownloadMediaRequest) => v1::ProvisionProgress, DownloadMediaStream,
        create_template(v1::CreateTemplateRequest) => v1::ProvisionProgress, CreateTemplateStream,
        rebuild(v1::RebuildRequest) => v1::ProvisionProgress, RebuildStream,
        clone(v1::CloneRequest) => v1::ProvisionProgress, CloneStream,
        resize(v1::ResizeRequest) => v1::ProvisionProgress, ResizeStream,
        migrate(v1::MigrateRequest) => v1::ProvisionProgress, MigrateStream,
        export_instance(v1::ExportInstanceRequest) => v1::TransferProgress, ExportInstanceStream,
        import_instance(v1::ImportInstanceRequest) => v1::TransferProgress, ImportInstanceStream,
        run_install_script(v1::RunInstallScriptRequest) => v1::ProvisionProgress, RunInstallScriptStream,
        create_backup(v1::CreateBackupRequest) => v1::BackupProgress, CreateBackupStream,
    },
    extra: {
        type StreamInstanceStatsStream =
            tokio_stream::Iter<std::vec::IntoIter<Result<v1::InstanceStats, tonic::Status>>>;

        async fn stream_instance_stats(
            &self,
            request: tonic::Request<v1::InstanceStatsRequest>,
        ) -> Result<tonic::Response<Self::StreamInstanceStatsStream>, tonic::Status> {
            let request = request.into_inner();
            self.record_instance("stats", request.instance).await;
            Ok(tonic::Response::new(tokio_stream::iter(vec![Ok(
                v1::InstanceStats {
                    provider_id: request.provider_id,
                    cpu_percent: 1.0,
                    memory_used_mb: 64,
                    memory_limit_mb: 128,
                    disk_used_bytes: 1024,
                    observed_at_unix_ms: 0,
                    rx_bytes: 0,
                    tx_bytes: 0,
                    guest_ip: String::new(),
                },
            )])))
        }

        async fn get_capabilities(
            &self,
            _request: tonic::Request<v1::GetCapabilitiesRequest>,
        ) -> Result<tonic::Response<v1::CapabilitySnapshot>, tonic::Status> {
            Ok(tonic::Response::new(
                self.capabilities.lock().await.clone(),
            ))
        }

        async fn delete_instance(
            &self,
            request: tonic::Request<v1::DeleteInstanceRequest>,
        ) -> Result<tonic::Response<v1::DeleteInstanceResponse>, tonic::Status> {
            let request = request.into_inner();
            self.record_instance("delete", request.instance.clone())
                .await;
            match request.instance {
                Some(instance)
                    if instance.kind == v1::InstanceKind::Vm as i32
                        && instance.provider_id == "vm-1" =>
                {
                    Ok(tonic::Response::new(v1::DeleteInstanceResponse {}))
                }
                _ => Err(tonic::Status::not_found("instance not found")),
            }
        }

        type EnvelopeStream = tokio_stream::Empty<Result<v1::EnvelopeFrame, tonic::Status>>;

        async fn envelope(
            &self,
            _request: tonic::Request<tonic::Streaming<v1::EnvelopeFrame>>,
        ) -> Result<tonic::Response<Self::EnvelopeStream>, tonic::Status> {
            Err(tonic::Status::unimplemented("not used by the retry test"))
        }
    },
);

struct Recorded {
    attempts: Arc<Mutex<Vec<v1::OperationContext>>>,
    instances: RecordedInstances,
}

async fn start_agent() -> (TempDir, u16, Recorded) {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let pki = TempDir::new().expect("a temporary PKI directory");
    let ca = CertificateAuthority::init(pki.path()).expect("a new CA");
    ca.issue_node_cert("node-1").expect("a node certificate");
    ca.issue_panel_client_cert("panel")
        .expect("a client certificate");

    let material =
        node_transport::TlsMaterial::load(pki.path(), "node-1").expect("the node material");
    let server_config = node_transport::server_config(&material).expect("a server config");

    let attempts = Arc::new(Mutex::new(Vec::new()));
    let instances = Arc::new(Mutex::new(Vec::new()));
    let capabilities = Arc::new(Mutex::new(v1::CapabilitySnapshot {
        entries: vec![
            v1::CapabilityEntry {
                scope: "node".to_owned(),
                operation: "system_info".to_owned(),
                state: v1::CapabilityState::Ready as i32,
                reason: String::new(),
            },
            v1::CapabilityEntry {
                scope: "vm".to_owned(),
                operation: "instance_create".to_owned(),
                state: v1::CapabilityState::Unavailable as i32,
                reason: "KVM is absent".to_owned(),
            },
            v1::CapabilityEntry {
                scope: "container".to_owned(),
                operation: "instance_create".to_owned(),
                state: v1::CapabilityState::Unsupported as i32,
                reason: String::new(),
            },
        ],
    }));
    let agent = FakeAgent {
        attempts: attempts.clone(),
        instances: instances.clone(),
        capabilities,
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a loopback listener");
    let port = listener.local_addr().expect("an address").port();
    let routes = Routes::new(NodeAgentServer::new(agent));

    tokio::spawn(async move {
        let _ = node_transport::serve_routes(listener, server_config, routes).await;
    });

    for _ in 0..100 {
        if tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .is_ok()
        {
            return (
                pki,
                port,
                Recorded {
                    attempts,
                    instances,
                },
            );
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the agent never listened on {port}");
}

fn pool(pki: &TempDir, port: u16, node: NodeId) -> AgentPool {
    let address = NodeAddress {
        host: "127.0.0.1".to_owned(),
        port,
        server_name: "node-1".to_owned(),
    };
    AgentPool::new(
        PkiMaterial::load(pki.path()).expect("the panel material"),
        Arc::new(move |id| {
            let address = address.clone();
            Box::pin(async move { Ok((id == node).then_some(address)) })
        }),
    )
}

#[tokio::test]
async fn a_retry_reuses_the_operation_context_and_a_new_call_gets_a_fresh_id() {
    let (pki, port, recorded) = start_agent().await;
    let node = NodeId::new();
    let gateway = pool(&pki, port, node);
    let instance = InstanceRef::new(InstanceKind::Vm, "vm-1").expect("a valid reference");

    gateway
        .power_instance(node, &instance, PowerAction::Start)
        .await
        .expect("the retry succeeds");

    let first = recorded.attempts.lock().await.clone();
    assert_eq!(
        first.len(),
        2,
        "the first attempt failed and the pool retried"
    );
    assert_eq!(first[0].operation_id, first[1].operation_id);
    assert_eq!(first[0].deadline_unix_ms, first[1].deadline_unix_ms);
    assert_ne!(first[0].operation_id, "");

    gateway
        .power_instance(node, &instance, PowerAction::Start)
        .await
        .expect("a fresh call succeeds");

    let all = recorded.attempts.lock().await.clone();
    assert_eq!(all.len(), 3);
    assert_ne!(all[2].operation_id, first[0].operation_id);

    let instances = recorded.instances.lock().await.clone();
    assert_ne!(instances.len(), 0);
    assert!(
        instances.iter().all(|(method, reference)| {
            method == "power"
                && reference.as_ref().is_some_and(|reference| {
                    reference.kind == v1::InstanceKind::Vm as i32 && reference.provider_id == "vm-1"
                })
        }),
        "{instances:?}"
    );
}

#[tokio::test]
async fn instance_operations_send_kind_and_id_and_a_wrong_kind_is_not_found() {
    let (pki, port, recorded) = start_agent().await;
    let node = NodeId::new();
    let gateway = pool(&pki, port, node);
    let vm = InstanceRef::new(InstanceKind::Vm, "vm-1").expect("a valid reference");

    gateway
        .delete_instance(node, &vm)
        .await
        .expect("the node owns the vm");
    let stats = gateway
        .instance_stats(node, &vm)
        .await
        .expect("the node reports stats");
    assert_eq!(stats.memory_limit_mb, 128);

    let (_input_tx, input_rx) = tokio::sync::mpsc::unbounded_channel();
    let (output_tx, _output_rx) = tokio::sync::mpsc::unbounded_channel();
    gateway
        .open_console(node, &vm, input_rx, output_tx)
        .await
        .expect("the console opens");

    let wrong = InstanceRef::new(InstanceKind::Container, "vm-1").expect("a valid reference");
    let error = gateway
        .delete_instance(node, &wrong)
        .await
        .expect_err("the container provider does not own the vm");
    assert!(matches!(error, DomainError::NotFound { .. }), "{error}");

    let recorded_instances = recorded.instances.lock().await.clone();
    for method in ["delete", "stats", "console"] {
        assert!(
            recorded_instances.iter().any(|(name, reference)| {
                name == method
                    && reference.as_ref().is_some_and(|reference| {
                        reference.kind == v1::InstanceKind::Vm as i32
                            && reference.provider_id == "vm-1"
                    })
            }),
            "{method} did not carry the vm kind and id: {recorded_instances:?}"
        );
    }
    assert!(
        recorded_instances.iter().any(|(name, reference)| {
            name == "delete"
                && reference.as_ref().is_some_and(|reference| {
                    reference.kind == v1::InstanceKind::Container as i32
                        && reference.provider_id == "vm-1"
                })
        }),
        "{recorded_instances:?}"
    );

    let capabilities = gateway
        .capabilities(node)
        .await
        .expect("the capability snapshot maps");
    assert!(capabilities.is_ready(CapabilityScope::Node, CapabilityOperation::SystemInfo));
    assert_eq!(
        capabilities
            .get(
                CapabilityScope::Instance(InstanceKind::Vm),
                CapabilityOperation::InstanceCreate
            )
            .and_then(CapabilityState::reason),
        Some("KVM is absent")
    );
    assert!(
        capabilities
            .get(
                CapabilityScope::Instance(InstanceKind::Container),
                CapabilityOperation::InstanceCreate
            )
            .is_some_and(CapabilityState::is_unsupported)
    );
}
