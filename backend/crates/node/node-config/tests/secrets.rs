//! Secrets are references only: configuration validation and debug output
//! refuse secret values and secret-like fields.

use std::fs;

use node_config::{
    BootstrapConfig, ConfigError, DataRoot, DataRootHealth, DataRootPurpose, DesiredConfig,
    FieldError, FirewallConfig, FirewallToggles, NetworkSpec, NodeConfig, NodeConfigStore,
    PoolSpec, ProviderEndpoints,
};

const DESIRED_YAML: &str = r"
revision: 1
data_roots:
  - name: volumes
    path: /srv/leaf/volumes
    purposes: [volumes]
pools:
  - name: default
    data_root: volumes
    driver: dir
networks:
  - name: instances
    cidr: 10.10.0.0/24
    gateway: 10.10.0.1
firewall:
  uplink: eth0
  enabled: true
  toggles:
    nat: true
    forwarding: true
features:
  upnp:
    enabled: true
    max_ttl_seconds: 3600
";

const BOOTSTRAP_YAML: &str = r"
node_id: node-1
listen: 0.0.0.0:7171
pki_dir: /etc/leaf/pki
state_dir: /var/lib/leaf
panel_url: https://panel.example.com
credential_ref: /etc/leaf/node-credential
providers:
  incus_socket: /var/run/incus.sock
  wings_url: http://127.0.0.1:8082
  shim_bind: 127.0.0.1:8081
  firewall_state_path: /var/lib/leaf/firewall-state.json
";

fn providers() -> ProviderEndpoints {
    ProviderEndpoints::new(
        "/var/run/incus.sock",
        "http://127.0.0.1:8082",
        "127.0.0.1:8081",
        "/var/lib/leaf/firewall-state.json",
    )
    .expect("valid provider endpoints")
}

fn bootstrap_with(
    panel_url: &str,
    credential_ref: &str,
) -> Result<BootstrapConfig, Vec<FieldError>> {
    BootstrapConfig::new(
        "node-1",
        "0.0.0.0:7171",
        "/etc/leaf/pki",
        "/var/lib/leaf",
        panel_url,
        credential_ref,
        providers(),
    )
}

fn bootstrap() -> BootstrapConfig {
    bootstrap_with("https://panel.example.com", "/etc/leaf/node-credential")
        .expect("valid bootstrap")
}

fn applied_yaml(reason: &str) -> String {
    format!(
        r"
schema_version: 1
bootstrap:
  node_id: node-1
  listen: 0.0.0.0:7171
  pki_dir: /etc/leaf/pki
  state_dir: /var/lib/leaf
  panel_url: https://panel.example.com
  credential_ref: /etc/leaf/node-credential
  providers:
    incus_socket: /var/run/incus.sock
    wings_url: http://127.0.0.1:8082
    shim_bind: 127.0.0.1:8081
    firewall_state_path: /var/lib/leaf/firewall-state.json
desired: null
applied:
  revision: 2
  digest: digest-2
  applied_at: null
  subsystems:
    data_roots:
      status: failed
      reason: {reason}
    pools:
      status: applied
    network:
      status: applied
    firewall:
      status: applied
    features:
      status: applied
"
    )
}

#[test]
fn embedded_credentials_in_urls_are_refused() {
    let errors = bootstrap_with(
        "https://admin:hunter2@panel.example.com",
        "/etc/leaf/node-credential",
    )
    .expect_err("a panel URL with embedded credentials must fail");
    assert!(
        errors
            .iter()
            .any(|error| error.field == "panel_url" && error.reason.contains("secret")),
        "{errors:?}"
    );

    let endpoints = ProviderEndpoints::new(
        "/var/run/incus.sock",
        "http://wings:secret@127.0.0.1:8082",
        "127.0.0.1:8081",
        "/var/lib/leaf/firewall-state.json",
    )
    .expect_err("a wings URL with embedded credentials must fail");
    assert!(
        endpoints
            .iter()
            .any(|error| error.field == "wings_url" && error.reason.contains("secret")),
        "{endpoints:?}"
    );

    let root = DataRoot::new(
        "volumes",
        "/srv/leaf/user:pass@host",
        vec![DataRootPurpose::Volumes],
        None,
    )
    .expect_err("a path with embedded credentials must fail");
    assert!(
        root.iter()
            .any(|error| error.field == "path" && error.reason.contains("secret")),
        "{root:?}"
    );

    bootstrap_with("https://panel.example.com", "env:AGENT_CREDENTIAL")
        .expect("a plain URL and a credential reference are accepted");
}

#[test]
fn private_key_blocks_are_refused_in_every_config_string_field() {
    for marker in [
        "-----BEGIN RSA PRIVATE KEY-----",
        "-----BEGIN OPENSSH PRIVATE KEY-----",
        "-----BEGIN EC PRIVATE KEY-----",
        "-----BEGIN ENCRYPTED PRIVATE KEY-----",
    ] {
        let errors = bootstrap_with("https://panel.example.com", marker)
            .expect_err("a private key reference must fail");
        assert!(
            errors.iter().any(|error| error.field == "credential_ref"),
            "{marker}: {errors:?}"
        );

        let root = DataRoot::new(
            "volumes",
            format!("/srv/leaf/{marker}"),
            vec![DataRootPurpose::Volumes],
            None,
        )
        .expect_err("a private key path must fail");
        assert!(
            root.iter().any(|error| error.field == "path"),
            "{marker}: {root:?}"
        );

        let pool = PoolSpec::new("default", "volumes", marker)
            .expect_err("a private key driver must fail");
        assert!(
            pool.iter().any(|error| error.field == "driver"),
            "{marker}: {pool:?}"
        );

        let network = NetworkSpec::new(marker, "10.10.0.0/24".parse().expect("cidr"), None)
            .expect_err("a private key network name must fail");
        assert!(
            network.iter().any(|error| error.field == "name"),
            "{marker}: {network:?}"
        );

        let firewall = FirewallConfig::new(marker, true, FirewallToggles::new(true, true))
            .expect_err("a private key uplink must fail");
        assert!(
            firewall
                .iter()
                .any(|error| error.field == "uplink" && error.reason.contains("secret")),
            "{marker}: {firewall:?}"
        );
    }
}

#[test]
fn tokens_secret_assignments_and_access_keys_are_refused() {
    for secret in [
        "Bearer eyJhbGciOiJIUzI1NiJ9.cGF5bG9hZA.c2lnbmF0dXJl",
        "password=hunter2",
        "token=abc123",
        "secret=shhh",
        "AKIAIOSFODNN7EXAMPLE",
        "ASIAIOSFODNN7EXAMPLE",
        "ghp_0123456789abcdefghij0123456789abcdef",
    ] {
        let errors = bootstrap_with("https://panel.example.com", secret)
            .expect_err("a secret value must be refused");
        assert!(
            errors
                .iter()
                .any(|error| error.field == "credential_ref" && error.reason.contains("secret")),
            "{secret}: {errors:?}"
        );
    }

    let errors = bootstrap_with(
        "https://panel.example.com/hook?token=abc123",
        "/etc/leaf/node-credential",
    )
    .expect_err("a token in a URL query must fail");
    assert!(
        errors.iter().any(|error| error.field == "panel_url"),
        "{errors:?}"
    );

    let yaml = DESIRED_YAML.replace("uplink: eth0", "uplink: token=abc123");
    let desired: DesiredConfig = serde_yaml::from_str(&yaml).expect("desired parses");
    let errors = desired
        .validate(None)
        .expect_err("a secret assignment in the uplink must fail");
    assert!(
        errors
            .iter()
            .any(|error| error.field == "firewall.uplink" && error.reason.contains("secret")),
        "{errors:?}"
    );
}

#[test]
fn secret_like_field_aliases_are_rejected() {
    for field in [
        "Password",
        "PASSWORD",
        "apiToken",
        "api_token",
        "accessKey",
        "secretKey",
        "privateKey",
        "client_secret",
        "credential_value",
        "s3_secret",
    ] {
        let yaml = format!("{DESIRED_YAML}{field}: hunter2\n");
        let error = serde_yaml::from_str::<DesiredConfig>(&yaml)
            .expect_err("a secret-like field must be rejected");
        let message = error.to_string();
        assert!(message.contains("unknown field"), "{field}: {message}");
    }

    let bootstrap_yaml = format!("{BOOTSTRAP_YAML}password: hunter2\n");
    assert!(serde_yaml::from_str::<BootstrapConfig>(&bootstrap_yaml).is_err());

    let nested = BOOTSTRAP_YAML.replace(
        "  shim_bind: 127.0.0.1:8081",
        "  shim_bind: 127.0.0.1:8081\n  AccessKey: hunter2",
    );
    let error = serde_yaml::from_str::<BootstrapConfig>(&nested)
        .expect_err("a nested secret alias must be rejected");
    assert!(error.to_string().contains("AccessKey"), "{error}");

    let root = DESIRED_YAML.replace("  - name: volumes", "  - name: volumes\n    Token: hunter2");
    let error = serde_yaml::from_str::<DesiredConfig>(&root)
        .expect_err("a nested data-root secret alias must be rejected");
    assert!(error.to_string().contains("Token"), "{error}");

    let applied = applied_yaml("disk missing").replace(
        "    pools:\n      status: applied",
        "    pools:\n      status: applied\n    password: hunter2",
    );
    assert!(serde_yaml::from_str::<NodeConfig>(&applied).is_err());

    let top_level = format!("{}{}", applied_yaml("disk missing"), "secret: hunter2\n");
    assert!(serde_yaml::from_str::<NodeConfig>(&top_level).is_err());
}

#[test]
fn stored_applied_status_with_a_secret_is_rejected_on_load() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("config.yml");
    fs::write(&path, applied_yaml("password=hunter2")).expect("write config");

    let error =
        NodeConfigStore::open_or_init(&path, bootstrap()).expect_err("secret reason must fail");
    assert!(
        matches!(
            error,
            ConfigError::InvalidApplied { ref errors }
                if errors.iter().any(|error| error.field.contains("reason"))
        ),
        "{error:?}"
    );

    let digest_secret =
        applied_yaml("disk missing").replace("digest: digest-2", "digest: AKIAIOSFODNN7EXAMPLE");
    fs::write(&path, digest_secret).expect("write config");
    let error =
        NodeConfigStore::open_or_init(&path, bootstrap()).expect_err("secret digest must fail");
    assert!(
        matches!(
            error,
            ConfigError::InvalidApplied { ref errors }
                if errors.iter().any(|error| error.field.contains("digest"))
        ),
        "{error:?}"
    );
}

#[test]
fn debug_output_redacts_secret_looking_values() {
    let bootstrap_yaml = BOOTSTRAP_YAML.replace(
        "credential_ref: /etc/leaf/node-credential",
        "credential_ref: AKIAIOSFODNN7EXAMPLE",
    );
    let parsed_bootstrap: BootstrapConfig = serde_yaml::from_str(&bootstrap_yaml).expect("parses");
    let bootstrap_debug = format!("{parsed_bootstrap:?}");
    assert!(
        !bootstrap_debug.contains("AKIAIOSFODNN7EXAMPLE"),
        "{bootstrap_debug}"
    );
    assert!(bootstrap_debug.contains("<redacted>"), "{bootstrap_debug}");

    let desired_yaml = DESIRED_YAML.replace(
        "/srv/leaf/volumes",
        "/srv/leaf/-----BEGIN OPENSSH PRIVATE KEY-----",
    );
    let parsed_desired: DesiredConfig = serde_yaml::from_str(&desired_yaml).expect("parses");
    let desired_debug = format!("{parsed_desired:?}");
    assert!(
        !desired_debug.contains("BEGIN OPENSSH PRIVATE KEY"),
        "{desired_debug}"
    );

    let node_yaml = applied_yaml("password=hunter2").replace(
        "credential_ref: /etc/leaf/node-credential",
        "credential_ref: https://admin:hunter2@panel.example.com",
    );
    let parsed_node: NodeConfig = serde_yaml::from_str(&node_yaml).expect("parses");
    let node_debug = format!("{parsed_node:?}");
    assert!(!node_debug.contains("hunter2"), "{node_debug}");

    let health_yaml = r"
name: volumes
path: /srv/leaf/volumes
purposes: [volumes]
available: false
writable: false
capacity_bytes: 10
free_bytes: 5
reason: token=abc123
";
    let health: DataRootHealth = serde_yaml::from_str(health_yaml).expect("parses");
    let health_debug = format!("{health:?}");
    assert!(!health_debug.contains("abc123"), "{health_debug}");
}
