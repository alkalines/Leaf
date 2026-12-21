//! Config validation: loopback-only tests, reserved ports, and interface
//! allowlisting.

use std::net::Ipv4Addr;
use std::path::PathBuf;

use firewall_executor::ExecutorToken;
use upnp_service::{MAX_TTL_SECONDS, UpnpServiceConfig, UpnpServiceError};

fn build(
    ssdp_bind: &str,
    http_bind: &str,
    location_host: &str,
    max_ttl_seconds: u32,
    executor_socket: &str,
    allowed_interfaces: Vec<Ipv4Addr>,
) -> Result<UpnpServiceConfig, UpnpServiceError> {
    UpnpServiceConfig::new(
        ssdp_bind.parse().expect("ssdp address"),
        http_bind.parse().expect("http address"),
        location_host,
        max_ttl_seconds,
        PathBuf::from(executor_socket),
        ExecutorToken::new("node-local-secret"),
        allowed_interfaces,
    )
}

fn assert_validation(result: Result<UpnpServiceConfig, UpnpServiceError>, field: &str) -> String {
    match result {
        Err(UpnpServiceError::Validation {
            field: actual,
            reason,
        }) => {
            assert_eq!(actual, field);
            reason
        }
        Ok(_) => panic!("expected a validation error"),
    }
}

#[test]
fn loopback_ephemeral_binds_are_accepted() {
    let config = build(
        "127.0.0.1:0",
        "127.0.0.1:0",
        "127.0.0.1",
        120,
        "/run/leaf/firewall.sock",
        Vec::new(),
    )
    .expect("loopback config is valid");

    assert_eq!(config.ssdp_bind().to_string(), "127.0.0.1:0");
    assert_eq!(config.http_bind().to_string(), "127.0.0.1:0");
    assert_eq!(config.location_host(), "127.0.0.1");
    assert_eq!(config.max_ttl_seconds(), 120);
    assert_eq!(
        config.executor_socket(),
        PathBuf::from("/run/leaf/firewall.sock").as_path()
    );
    assert_eq!(config.allowed_interfaces(), &[] as &[Ipv4Addr]);
}

#[test]
fn public_wildcard_binds_are_refused() {
    let reason = assert_validation(
        build(
            "0.0.0.0:1900",
            "127.0.0.1:0",
            "127.0.0.1",
            120,
            "/run/leaf/firewall.sock",
            Vec::new(),
        ),
        "ssdp_bind",
    );
    assert!(reason.contains("0.0.0.0:1900"), "{reason}");
    assert!(reason.contains("wildcard"), "{reason}");

    let reason = assert_validation(
        build(
            "127.0.0.1:0",
            "0.0.0.0:8089",
            "127.0.0.1",
            120,
            "/run/leaf/firewall.sock",
            vec![Ipv4Addr::new(203, 0, 113, 10)],
        ),
        "http_bind",
    );
    assert!(reason.contains("0.0.0.0:8089"), "{reason}");
}

#[test]
fn reserved_node_and_panel_ports_are_refused() {
    for port in [7171, 8080, 8443] {
        let http = format!("127.0.0.1:{port}");
        let reason = assert_validation(
            build(
                "127.0.0.1:0",
                &http,
                "127.0.0.1",
                120,
                "/run/leaf/firewall.sock",
                Vec::new(),
            ),
            "http_bind",
        );
        assert!(reason.contains(&port.to_string()), "{reason}");
        assert!(reason.contains(&http), "{reason}");
    }

    let reason = assert_validation(
        build(
            "127.0.0.1:7171",
            "127.0.0.1:0",
            "127.0.0.1",
            120,
            "/run/leaf/firewall.sock",
            Vec::new(),
        ),
        "ssdp_bind",
    );
    assert!(reason.contains("7171"), "{reason}");
}

#[test]
fn non_loopback_binds_require_the_allowed_interface_list() {
    let reason = assert_validation(
        build(
            "127.0.0.1:0",
            "203.0.113.10:8089",
            "127.0.0.1",
            120,
            "/run/leaf/firewall.sock",
            Vec::new(),
        ),
        "http_bind",
    );
    assert!(reason.contains("203.0.113.10:8089"), "{reason}");
    assert!(reason.contains("allowed"), "{reason}");

    let config = build(
        "203.0.113.10:1900",
        "203.0.113.10:8089",
        "203.0.113.10",
        120,
        "/run/leaf/firewall.sock",
        vec![Ipv4Addr::new(203, 0, 113, 10)],
    )
    .expect("an allowed host-side instance interface is accepted");
    assert_eq!(
        config.allowed_interfaces(),
        [Ipv4Addr::new(203, 0, 113, 10)]
    );

    let reason = assert_validation(
        build(
            "127.0.0.1:0",
            "127.0.0.1:0",
            "127.0.0.1",
            120,
            "/run/leaf/firewall.sock",
            vec![Ipv4Addr::UNSPECIFIED],
        ),
        "allowed_interfaces",
    );
    assert!(reason.contains("0.0.0.0"), "{reason}");
}

#[test]
fn ephemeral_ports_are_only_allowed_on_loopback() {
    let reason = assert_validation(
        build(
            "127.0.0.1:0",
            "203.0.113.10:0",
            "127.0.0.1",
            120,
            "/run/leaf/firewall.sock",
            vec![Ipv4Addr::new(203, 0, 113, 10)],
        ),
        "http_bind",
    );
    assert!(reason.contains("203.0.113.10:0"), "{reason}");
}

#[test]
fn invalid_location_ttl_and_socket_are_refused() {
    let reason = assert_validation(
        build(
            "127.0.0.1:0",
            "127.0.0.1:0",
            "  ",
            120,
            "/run/leaf/firewall.sock",
            Vec::new(),
        ),
        "location_host",
    );
    assert!(reason.contains("blank"), "{reason}");

    let reason = assert_validation(
        build(
            "127.0.0.1:0",
            "127.0.0.1:0",
            "127.0.0.1",
            0,
            "/run/leaf/firewall.sock",
            Vec::new(),
        ),
        "max_ttl_seconds",
    );
    assert!(reason.contains("positive"), "{reason}");

    let reason = assert_validation(
        build(
            "127.0.0.1:0",
            "127.0.0.1:0",
            "127.0.0.1",
            MAX_TTL_SECONDS + 1,
            "/run/leaf/firewall.sock",
            Vec::new(),
        ),
        "max_ttl_seconds",
    );
    assert!(reason.contains(&MAX_TTL_SECONDS.to_string()), "{reason}");

    let reason = assert_validation(
        build(
            "127.0.0.1:0",
            "127.0.0.1:0",
            "127.0.0.1",
            120,
            "firewall.sock",
            Vec::new(),
        ),
        "executor_socket",
    );
    assert!(reason.contains("absolute"), "{reason}");

    let reason = assert_validation(
        build(
            "127.0.0.1:0",
            "127.0.0.1:0",
            "127.0.0.1",
            120,
            "/run/leaf/../firewall.sock",
            Vec::new(),
        ),
        "executor_socket",
    );
    assert!(reason.contains(".."), "{reason}");
}
