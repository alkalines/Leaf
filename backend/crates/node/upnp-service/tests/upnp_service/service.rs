//! Service behavior: listener status, mapping delegation, requirements, and
//! the absence of direct nft access.

use std::net::Ipv4Addr;
use std::sync::Arc;

use leaf_kernel::error::DomainError;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use upnp_service::{
    Access, DaemonAccess, NetworkBinding, REQUIREMENTS, ServiceStatus, UpnpService, User,
};

use crate::common::{
    BackendCall, FakeBackend, config_with, instance_state, loopback_config, mapping_request,
};

#[tokio::test]
async fn start_reports_running_bound_addresses_and_stop_clears_them() {
    let backend = Arc::new(FakeBackend::new());
    let service = UpnpService::new(loopback_config(), backend);
    assert_eq!(service.status(), ServiceStatus::Stopped);

    let status = service.start().await;
    let ServiceStatus::Running {
        ssdp_addr,
        http_addr,
    } = status
    else {
        panic!("expected a running service, got {status:?}");
    };
    assert!(ssdp_addr.ip().is_loopback(), "{ssdp_addr}");
    assert!(http_addr.ip().is_loopback(), "{http_addr}");
    assert_ne!(ssdp_addr.port(), 0);
    assert_ne!(http_addr.port(), 0);
    assert_eq!(service.status(), status);

    service.stop().await;
    assert_eq!(service.status(), ServiceStatus::Stopped);
    assert!(tokio::net::TcpListener::bind(http_addr).await.is_ok());
}

#[tokio::test]
async fn occupied_http_port_reports_failed_with_address_and_reason() {
    let occupied = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let address = occupied.local_addr().expect("address");
    let config = config_with(
        "127.0.0.1:0".parse().expect("ssdp address"),
        address,
        std::path::PathBuf::from("/run/leaf/firewall.sock"),
        Vec::new(),
    );
    let service = UpnpService::new(config, Arc::new(FakeBackend::new()));

    let status = service.start().await;
    let ServiceStatus::Failed { reason } = status.clone() else {
        panic!("expected a failed service, got {status:?}");
    };
    assert!(reason.contains(&address.to_string()), "{reason}");
    assert!(reason.contains("UPnP HTTP"), "{reason}");
    assert!(reason.contains("in use"), "{reason}");
    assert_eq!(service.status(), status);
}

#[tokio::test]
async fn occupied_ssdp_port_reports_failed_with_address_and_reason() {
    let occupied = std::net::UdpSocket::bind("127.0.0.1:0").expect("bind");
    let address = occupied.local_addr().expect("address");
    let config = config_with(
        address,
        "127.0.0.1:0".parse().expect("http address"),
        std::path::PathBuf::from("/run/leaf/firewall.sock"),
        Vec::new(),
    );
    let service = UpnpService::new(config, Arc::new(FakeBackend::new()));

    let status = service.start().await;
    let ServiceStatus::Failed { reason } = status.clone() else {
        panic!("expected a failed service, got {status:?}");
    };
    assert!(reason.contains(&address.to_string()), "{reason}");
    assert!(reason.contains("UPnP SSDP"), "{reason}");
    assert_eq!(service.status(), status);
}

#[tokio::test]
async fn mapping_add_and_remove_are_delegated_to_the_backend() {
    let backend = Arc::new(FakeBackend::new());
    let service = UpnpService::new(loopback_config(), backend.clone());

    let mapping = service
        .add_mapping("vm-1", &mapping_request())
        .await
        .expect("mapping added");
    assert_eq!(mapping.public_port, 25565);
    service
        .remove_mapping("vm-1", "tcp", 25565)
        .await
        .expect("mapping removed");

    assert_eq!(
        backend.calls(),
        [
            BackendCall::AddMapping {
                provider_id: "vm-1".to_owned(),
                request: mapping_request(),
            },
            BackendCall::RemoveMapping {
                provider_id: "vm-1".to_owned(),
                protocol: "tcp".to_owned(),
                public_port: 25565,
            },
        ]
    );
}

#[tokio::test]
async fn backend_failure_is_reported_by_the_service() {
    let backend = Arc::new(FakeBackend::failing("firewall executor unavailable"));
    let service = UpnpService::new(loopback_config(), backend);

    let error = service
        .add_mapping("vm-1", &mapping_request())
        .await
        .expect_err("backend failure surfaces");
    assert_eq!(
        error,
        DomainError::Unavailable("firewall executor unavailable".to_owned())
    );
}

#[tokio::test]
async fn the_executor_backend_wired_from_config_reports_an_unreachable_executor() {
    let dir = tempfile::tempdir().expect("tempdir");
    let socket_path = dir.path().join("missing.sock");
    let config = config_with(
        "127.0.0.1:0".parse().expect("ssdp address"),
        "127.0.0.1:0".parse().expect("http address"),
        socket_path.clone(),
        Vec::new(),
    );
    let service = UpnpService::with_firewall_executor(config);

    let error = service
        .add_mapping("vm-1", &mapping_request())
        .await
        .expect_err("unreachable executor surfaces");
    match error {
        DomainError::Unavailable(reason) => {
            assert!(reason.contains("firewall executor"), "{reason}");
            assert!(
                reason.contains(&socket_path.display().to_string()),
                "{reason}"
            );
        }
        other => panic!("expected an unavailable error, got {other:?}"),
    }
}

#[tokio::test]
async fn soap_add_port_mapping_reaches_the_backend_through_the_gateway() {
    let state = instance_state();
    let backend = Arc::new(FakeBackend::with_instance(state.clone()));
    let service = UpnpService::new(loopback_config(), backend.clone());
    let ServiceStatus::Running { http_addr, .. } = service.start().await else {
        panic!("service did not start");
    };

    let body = format!(
        "<?xml version=\"1.0\"?>\
         <s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\">\
         <s:Body><u:AddPortMapping xmlns:u=\"urn:schemas-upnp-org:service:WANIPConnection:1\">\
         <NewRemoteHost></NewRemoteHost>\
         <NewExternalPort>25565</NewExternalPort>\
         <NewProtocol>TCP</NewProtocol>\
         <NewInternalPort>25565</NewInternalPort>\
         <NewInternalClient>{}</NewInternalClient>\
         <NewEnabled>1</NewEnabled>\
         <NewPortMappingDescription>minecraft</NewPortMappingDescription>\
         <NewLeaseDuration>60</NewLeaseDuration>\
         </u:AddPortMapping></s:Body></s:Envelope>",
        state.network.address()
    );
    let request = format!(
        "POST /ctl/IPConn HTTP/1.1\r\n\
         Host: 127.0.0.1\r\n\
         SOAPAction: \"urn:schemas-upnp-org:service:WANIPConnection:1#AddPortMapping\"\r\n\
         Content-Type: text/xml; charset=utf-8\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\r\n{}",
        body.len(),
        body
    );

    let mut stream = tokio::net::TcpStream::connect(http_addr)
        .await
        .expect("connect");
    stream
        .write_all(request.as_bytes())
        .await
        .expect("write request");
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .await
        .expect("read response");
    assert!(response.contains("200 OK"), "{response}");

    let calls = backend.calls();
    assert!(
        calls.contains(&BackendCall::FindInstance(Ipv4Addr::LOCALHOST)),
        "{calls:?}"
    );
    assert!(
        calls.iter().any(|call| matches!(
            call,
            BackendCall::AddMapping { provider_id, request }
                if provider_id == "vm-1" && request.public_port == 25565
        )),
        "{calls:?}"
    );

    service.stop().await;
}

#[test]
fn requirements_declare_a_separate_unprivileged_mapping_only_service() {
    assert_eq!(REQUIREMENTS.user, User::SeparateUnprivileged);
    assert_eq!(REQUIREMENTS.access, Access::MappingOnlyIpc);
    assert_eq!(
        REQUIREMENTS.network,
        NetworkBinding::HostInstanceInterfacesOnly
    );
    assert_eq!(REQUIREMENTS.daemon_access, DaemonAccess::None);
    assert_eq!(REQUIREMENTS.capabilities, []);

    let service = UpnpService::new(loopback_config(), Arc::new(FakeBackend::new()));
    assert_eq!(service.capabilities(), REQUIREMENTS);
}

#[test]
fn the_service_has_no_direct_nft_firewall_dependency() {
    let manifest = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"))
        .expect("read Cargo.toml");
    assert!(
        !manifest.contains("nft-firewall") && !manifest.contains("nft_firewall"),
        "{manifest}"
    );
}
