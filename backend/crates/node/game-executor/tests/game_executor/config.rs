//! Game executor configuration validation tests.

use std::path::PathBuf;

use game_executor::{GameExecutorConfig, GameExecutorError, ShimEndpoint};

use crate::common::Layout;

fn error_field(error: GameExecutorError) -> String {
    match error {
        GameExecutorError::Validation { field, .. }
        | GameExecutorError::Forbidden { field, .. } => field,
        other => panic!("expected config error, got {other:?}"),
    }
}

#[test]
fn valid_config_canonicalizes_paths_and_parses_endpoints() {
    let layout = Layout::new();
    let config = layout.config();
    assert_eq!(config.data_root(), layout.data_root);
    assert_eq!(
        config.allowed_workload_roots(),
        std::slice::from_ref(&layout.roots)
    );
    assert_eq!(
        config.shim_endpoint(),
        &ShimEndpoint::Unix(PathBuf::from("/tmp/leaf-shim.sock"))
    );
    assert_eq!(config.game_network(), "leaf-game");
    assert_eq!(config.broker_socket(), layout.broker_socket);
    assert_eq!(config.credential_file(), layout.credential_file);
}

#[test]
fn data_root_must_sit_under_an_allowed_workload_root() {
    let layout = Layout::new();
    let mut settings = layout.settings();
    settings.data_root = layout.panel_data.join("server-1");
    let error = GameExecutorConfig::new(settings).expect_err("outside root");
    assert_eq!(error_field(error), "data_root");

    let mut settings = layout.settings();
    settings.data_root = PathBuf::from("relative/data");
    let error = GameExecutorConfig::new(settings).expect_err("relative root");
    assert_eq!(error_field(error), "data_root");

    let mut settings = layout.settings();
    settings.allowed_workload_roots = Vec::new();
    let error = GameExecutorConfig::new(settings).expect_err("no roots");
    assert_eq!(error_field(error), "allowed_workload_roots");
}

#[test]
fn public_shim_bind_addresses_are_refused() {
    let layout = Layout::new();
    for endpoint in [
        "0.0.0.0:8082",
        "[::]:8082",
        "192.0.2.10:8082",
        "shim.example.com:8082",
        "http://0.0.0.0:8082",
        "",
    ] {
        let mut settings = layout.settings();
        settings.shim_endpoint = endpoint.to_owned();
        let error = GameExecutorConfig::new(settings).expect_err("public shim");
        assert_eq!(error_field(error), "shim_endpoint", "endpoint {endpoint}");
    }
}

#[test]
fn loopback_and_unix_shim_endpoints_are_accepted() {
    let layout = Layout::new();
    let cases = [
        ("127.0.0.1:8082", "127.0.0.1:8082"),
        ("[::1]:8082", "[::1]:8082"),
        ("localhost:8082", "127.0.0.1:8082"),
        ("unix:///run/leaf/shim.sock", "unix:///run/leaf/shim.sock"),
        ("/run/leaf/shim.sock", "unix:///run/leaf/shim.sock"),
    ];
    for (input, expected) in cases {
        let mut settings = layout.settings();
        settings.shim_endpoint = input.to_owned();
        let config = GameExecutorConfig::new(settings).expect("local shim");
        assert_eq!(
            config.shim_endpoint().to_string(),
            expected,
            "input {input}"
        );
    }
}

#[test]
fn panel_credential_looking_node_local_credentials_are_refused() {
    let layout = Layout::new();
    let candidates = [
        "leafnode_read_abcdef0123456789abcdef",
        "leafenroll_abcdef0123456789abcdef",
        "panel-credential-0123456789abcdef",
        "short",
        "",
        "has whitespace in the credential value",
    ];
    for candidate in candidates {
        let mut settings = layout.settings();
        if candidate == "panel-credential-0123456789abcdef" {
            settings.panel_credentials = vec![candidate.to_owned()];
        }
        settings.node_local_credential = candidate.to_owned();
        let error = GameExecutorConfig::new(settings).expect_err("panel-like credential");
        assert_eq!(
            error_field(error),
            "node_local_credential",
            "value {candidate}"
        );
    }
}

#[test]
fn panel_data_and_deployment_ca_paths_are_refused() {
    let layout = Layout::new();

    let mut settings = layout.settings();
    settings.wings_config = layout.panel_data.join("wings.yml");
    let error = GameExecutorConfig::new(settings).expect_err("panel data config");
    assert_eq!(error_field(error), "wings_config");

    let mut settings = layout.settings();
    settings.wings_config = layout.state.join("pki/ca-key.pem");
    let error = GameExecutorConfig::new(settings).expect_err("CA key");
    assert_eq!(error_field(error), "wings_config");

    let mut settings = layout.settings();
    settings.credential_file = layout.panel_data.join("credential");
    let error = GameExecutorConfig::new(settings).expect_err("panel data credential");
    assert_eq!(error_field(error), "credential_file");

    let mut settings = layout.settings();
    settings.wings_config = layout.state.join("pki/config.yml");
    let error = GameExecutorConfig::new(settings).expect_err("pki directory");
    assert_eq!(error_field(error), "wings_config");

    let mut settings = layout.settings();
    settings.wings_binary = layout.panel_data.join("wings");
    let error = GameExecutorConfig::new(settings).expect_err("panel data binary");
    assert_eq!(error_field(error), "wings_binary");
}

#[test]
fn direct_docker_socket_paths_are_refused() {
    let layout = Layout::new();
    for socket in ["/var/run/docker.sock", "/run/docker.sock"] {
        let mut settings = layout.settings();
        settings.broker_socket = PathBuf::from(socket);
        let error = GameExecutorConfig::new(settings).expect_err("docker socket");
        assert_eq!(error_field(error), "broker_socket", "socket {socket}");
    }
}

#[test]
fn game_network_must_be_a_private_named_network() {
    let layout = Layout::new();
    for network in ["host", "bridge", "none", "default", "", "bad network"] {
        let mut settings = layout.settings();
        settings.game_network = network.to_owned();
        let error = GameExecutorConfig::new(settings).expect_err("network");
        assert_eq!(error_field(error), "game_network", "network {network}");
    }
}

#[test]
fn relative_wings_binary_is_refused() {
    let layout = Layout::new();
    let mut settings = layout.settings();
    settings.wings_binary = PathBuf::from("wings");
    let error = GameExecutorConfig::new(settings).expect_err("relative binary");
    assert_eq!(error_field(error), "wings_binary");
}
