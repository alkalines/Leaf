//! Deployment contract for the isolated node runtime.
//!
//! These tests read the checked-in compose file, node Dockerfile and node
//! entrypoint. They never talk to Docker or the host: they assert that the
//! deployment grants the network-facing agent no host authority, that host
//! authority lives only in narrow executors, and that the node mounts no panel
//! data or deployment CA.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde_yaml::Mapping;
use serde_yaml::Value;

/// Repository root, resolved from the e2e crate manifest.
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .expect("the repository root resolves")
}

fn read_repo(path: &str) -> String {
    let full = repo_root().join(path);
    fs::read_to_string(&full).unwrap_or_else(|error| panic!("reading {}: {error}", full.display()))
}

fn compose() -> Value {
    serde_yaml::from_str(&read_repo("docker-compose.yml"))
        .expect("docker-compose.yml is valid YAML")
}

fn mapping_get<'a>(map: &'a Mapping, key: &str) -> Option<&'a Value> {
    map.iter()
        .find(|(candidate, _)| candidate.as_str() == Some(key))
        .map(|(_, value)| value)
}

fn services(compose: &Value) -> &Mapping {
    compose
        .get("services")
        .and_then(Value::as_mapping)
        .expect("docker-compose.yml declares services")
}

fn service<'a>(compose: &'a Value, name: &str) -> &'a Mapping {
    mapping_get(services(compose), name)
        .and_then(Value::as_mapping)
        .unwrap_or_else(|| panic!("compose service `{name}` is declared"))
}

fn string_list(map: &Mapping, key: &str) -> Vec<String> {
    mapping_get(map, key)
        .and_then(Value::as_sequence)
        .map_or_default(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
}

fn value_as_string(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        _ => None,
    }
}

fn environment(map: &Mapping) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    match mapping_get(map, "environment") {
        Some(Value::Mapping(entries)) => {
            for (key, value) in entries {
                if let (Some(key), Some(value)) = (key.as_str(), value_as_string(value)) {
                    env.insert(key.to_owned(), value);
                }
            }
        }
        Some(Value::Sequence(entries)) => {
            for entry in entries.iter().filter_map(Value::as_str) {
                if let Some((key, value)) = entry.split_once('=') {
                    env.insert(key.to_owned(), value.to_owned());
                }
            }
        }
        _ => {}
    }
    env
}

fn profiles(map: &Mapping) -> Vec<String> {
    string_list(map, "profiles")
}

fn is_node_service(map: &Mapping) -> bool {
    profiles(map).iter().any(|profile| profile == "node")
}

fn node_services(compose: &Value) -> Vec<(String, &Mapping)> {
    services(compose)
        .iter()
        .filter_map(|(name, value)| {
            let name = name.as_str()?.to_owned();
            let map = value.as_mapping()?;
            is_node_service(map).then_some((name, map))
        })
        .collect()
}

fn network_mode(map: &Mapping) -> Option<String> {
    mapping_get(map, "network_mode")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn networks(map: &Mapping) -> Vec<String> {
    match mapping_get(map, "networks") {
        Some(Value::Sequence(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        Some(Value::Mapping(entries)) => entries
            .keys()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

fn is_privileged(map: &Mapping) -> bool {
    mapping_get(map, "privileged")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

fn cap_add(map: &Mapping) -> Vec<String> {
    string_list(map, "cap_add")
        .into_iter()
        .map(|cap| cap.to_ascii_uppercase())
        .collect()
}

fn cap_drop(map: &Mapping) -> Vec<String> {
    string_list(map, "cap_drop")
        .into_iter()
        .map(|cap| cap.to_ascii_uppercase())
        .collect()
}

fn ports(map: &Mapping) -> Vec<String> {
    string_list(map, "ports")
}

fn user(map: &Mapping) -> Option<String> {
    mapping_get(map, "user")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn command(map: &Mapping) -> Vec<String> {
    match mapping_get(map, "command") {
        Some(Value::Sequence(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        Some(Value::String(line)) => line.split_whitespace().map(str::to_owned).collect(),
        _ => Vec::new(),
    }
}

#[derive(Debug, Clone)]
struct Mount {
    source: String,
    target: String,
    read_only: bool,
}

fn parse_short_mount(raw: &str) -> Option<Mount> {
    let mut parts = raw.splitn(3, ':');
    let source = parts.next()?.to_owned();
    let target = parts.next()?.to_owned();
    let mode = parts.next().unwrap_or_default();
    Some(Mount {
        source,
        target,
        read_only: mode.split(',').any(|flag| flag == "ro"),
    })
}

fn parse_long_mount(map: &Mapping) -> Option<Mount> {
    let source = mapping_get(map, "source")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let target = mapping_get(map, "target")
        .and_then(Value::as_str)?
        .to_owned();
    let read_only = mapping_get(map, "read_only")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    Some(Mount {
        source,
        target,
        read_only,
    })
}

fn mounts(map: &Mapping) -> Vec<Mount> {
    let Some(Value::Sequence(items)) = mapping_get(map, "volumes") else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| match item {
            Value::String(raw) => parse_short_mount(raw),
            Value::Mapping(map) => parse_long_mount(map),
            _ => None,
        })
        .collect()
}

fn assert_unprivileged(map: &Mapping, name: &str) {
    assert!(
        !is_privileged(map),
        "service `{name}` must not run privileged"
    );
    assert!(
        cap_add(map).is_empty(),
        "service `{name}` must not add capabilities: {:?}",
        cap_add(map)
    );
    assert!(
        cap_drop(map).iter().any(|cap| cap == "ALL"),
        "service `{name}` must drop all capabilities"
    );
}

fn assert_no_host_network(map: &Mapping, name: &str) {
    assert_ne!(
        network_mode(map).as_deref(),
        Some("host"),
        "service `{name}` must not use host networking"
    );
}

fn assert_no_published_ports(map: &Mapping, name: &str) {
    assert!(
        ports(map).is_empty(),
        "service `{name}` must not publish ports: {:?}",
        ports(map)
    );
}

#[test]
fn the_agent_is_unprivileged_on_a_bridge_without_daemon_sockets() {
    let compose = compose();
    let agent = service(&compose, "node-agent");

    assert!(is_node_service(agent), "node-agent is in the node profile");
    assert_no_host_network(agent, "node-agent");
    assert_unprivileged(agent, "node-agent");
    assert!(
        networks(agent).iter().any(|network| network == "node-net"),
        "the agent is attached to the bridge network"
    );

    let agent_mounts = mounts(agent);
    for mount in &agent_mounts {
        let source = mount.source.to_ascii_lowercase();
        let target = mount.target.to_ascii_lowercase();
        assert!(
            !source.contains("docker.sock") && !target.contains("docker.sock"),
            "the agent must not mount the Docker socket: {mount:?}"
        );
        assert!(
            !source.contains("/var/lib/incus")
                && !target.contains("/var/lib/incus")
                && !source.contains("incus.socket")
                && !target.contains("incus.socket"),
            "the agent must not mount Incus material: {mount:?}"
        );
        assert!(
            !source.contains("ca-key") && !target.contains("ca-key"),
            "the agent must not mount the deployment CA key: {mount:?}"
        );
        assert!(
            source != "./data"
                && source != "./data/"
                && source != "/data"
                && target != "/data"
                && !source.contains("data/pki"),
            "the agent must not mount panel data: {mount:?}"
        );
    }

    assert!(
        agent_mounts
            .iter()
            .any(|mount| mount.source == "node-1-config" && mount.target == "/etc/leaf"),
        "the agent mounts its node configuration directory: {agent_mounts:?}"
    );
    assert!(
        agent_mounts
            .iter()
            .any(|mount| mount.source == "node-1-pki" && mount.target == "/etc/leaf/pki"),
        "the agent mounts only its own node PKI directory: {agent_mounts:?}"
    );
    assert!(
        agent_mounts
            .iter()
            .any(|mount| mount.target == "/var/lib/leaf"),
        "the agent mounts its state directory: {agent_mounts:?}"
    );
    assert!(
        agent_mounts
            .iter()
            .any(|mount| mount.target.starts_with("/run/leaf/")),
        "the agent reaches executors over private IPC volumes: {agent_mounts:?}"
    );

    let published = ports(agent);
    assert_eq!(
        published.len(),
        1,
        "the agent publishes only the node port: {published:?}"
    );
    assert!(
        published[0].ends_with(":7171") || published[0] == "7171",
        "the agent publishes port 7171: {published:?}"
    );

    let env = environment(agent);
    assert_eq!(
        env.get("LEAF_CONFIG").map(String::as_str),
        Some("/etc/leaf/config.yml"),
        "the agent reads its versioned node config"
    );
    assert_eq!(
        env.get("AGENT_PKI_DIR").map(String::as_str),
        Some("/etc/leaf/pki"),
        "the agent reads only its own PKI directory"
    );
    for (key, value) in &env {
        let lowered = format!("{key}={value}").to_ascii_lowercase();
        assert!(
            !lowered.contains("ca-key") && !lowered.contains("leaf-dev-token"),
            "the agent environment must not carry panel or CA secrets: {key}"
        );
    }
}

#[test]
fn no_node_service_mounts_panel_data_or_the_incus_directory() {
    let compose = compose();
    let node = node_services(&compose);
    assert!(!node.is_empty(), "the node profile declares services");

    for (name, map) in node {
        assert!(
            !is_privileged(map),
            "service `{name}` must not run privileged"
        );
        for mount in mounts(map) {
            let source = mount.source.trim_end_matches('/');
            let target = mount.target.trim_end_matches('/');
            assert!(
                source != "./data"
                    && source != "/data"
                    && source != "./data/pki"
                    && target != "/data",
                "service `{name}` mounts panel data: {mount:?}"
            );
            assert!(
                !source.contains("ca-key") && !target.contains("ca-key"),
                "service `{name}` mounts the deployment CA key: {mount:?}"
            );
            if source.contains("/var/lib/incus") || target.contains("/var/lib/incus") {
                assert!(
                    source.ends_with(".socket") && target.ends_with(".socket"),
                    "service `{name}` may mount only the Incus socket, not the state directory: {mount:?}"
                );
            }
        }
    }
}

#[test]
fn only_the_firewall_executor_has_host_network_and_net_admin() {
    let compose = compose();
    let node = node_services(&compose);

    let host_network: Vec<String> = node
        .iter()
        .filter(|(_, map)| network_mode(map).as_deref() == Some("host"))
        .map(|(name, _)| name.clone())
        .collect();
    assert_eq!(
        host_network,
        vec!["firewall-executor".to_owned()],
        "only the firewall executor uses host networking"
    );

    let net_admin: Vec<String> = node
        .iter()
        .filter(|(_, map)| cap_add(map).iter().any(|cap| cap == "NET_ADMIN"))
        .map(|(name, _)| name.clone())
        .collect();
    assert_eq!(
        net_admin,
        vec!["firewall-executor".to_owned()],
        "only the firewall executor holds CAP_NET_ADMIN"
    );

    let firewall = service(&compose, "firewall-executor");
    assert_eq!(network_mode(firewall).as_deref(), Some("host"));
    assert_eq!(
        cap_add(firewall),
        vec!["NET_ADMIN".to_owned()],
        "the firewall executor holds CAP_NET_ADMIN only"
    );
    assert!(
        cap_drop(firewall).iter().any(|cap| cap == "ALL"),
        "the firewall executor drops all other capabilities"
    );
    assert_no_published_ports(firewall, "firewall-executor");
    let firewall_mounts = mounts(firewall);
    assert!(
        firewall_mounts
            .iter()
            .any(|mount| mount.source == "firewall-ipc" && mount.target == "/run/leaf/firewall"),
        "the firewall executor exposes its private IPC volume: {firewall_mounts:?}"
    );
    assert!(
        firewall_mounts
            .iter()
            .all(|mount| !mount.source.contains("docker.sock") && !mount.source.contains("incus")),
        "the firewall executor has no daemon sockets: {firewall_mounts:?}"
    );
}

#[test]
fn the_incus_executor_holds_only_the_incus_socket() {
    let compose = compose();
    let incus = service(&compose, "incus-executor");

    assert_no_host_network(incus, "incus-executor");
    assert_unprivileged(incus, "incus-executor");
    assert_no_published_ports(incus, "incus-executor");
    let incus_mounts = mounts(incus);
    assert!(
        incus_mounts.iter().any(|mount| {
            mount.source == "/var/lib/incus/unix.socket"
                && mount.target == "/var/lib/incus/unix.socket"
        }),
        "the Incus executor mounts only the Incus unix socket: {incus_mounts:?}"
    );
    assert!(
        incus_mounts
            .iter()
            .all(|mount| mount.source != "/var/lib/incus" && mount.target != "/var/lib/incus"),
        "the Incus executor does not mount the Incus state directory: {incus_mounts:?}"
    );
    assert!(
        incus_mounts
            .iter()
            .any(|mount| mount.target == "/run/leaf/incus"),
        "the Incus executor exposes a private IPC volume: {incus_mounts:?}"
    );
}

#[test]
fn the_docker_policy_broker_is_the_only_docker_socket_holder() {
    let compose = compose();
    let broker = service(&compose, "docker-policy-broker");

    assert_no_host_network(broker, "docker-policy-broker");
    assert_unprivileged(broker, "docker-policy-broker");
    assert_no_published_ports(broker, "docker-policy-broker");
    assert!(
        user(broker).is_some_and(|user| !user.starts_with('0')),
        "the Docker policy broker runs as a dedicated non-root user"
    );
    let broker_mounts = mounts(broker);
    assert!(
        broker_mounts.iter().any(|mount| {
            mount.source == "/var/run/docker.sock" && mount.target == "/var/run/docker.sock"
        }),
        "the Docker policy broker mounts the Docker socket: {broker_mounts:?}"
    );
    assert!(
        broker_mounts
            .iter()
            .any(|mount| mount.source == "docker-broker-ipc" && mount.target == "/run/leaf/docker"),
        "the Docker policy broker exposes its private socket volume: {broker_mounts:?}"
    );
    assert!(
        broker_mounts.iter().all(|mount| {
            !mount.source.starts_with("/var/lib/pelican")
                && !mount.source.starts_with("/tmp/pelican")
                && !mount.source.contains("incus")
        }),
        "the Docker policy broker mounts only the Docker socket and its IPC volume: {broker_mounts:?}"
    );
}

#[test]
fn game_services_use_the_private_network_and_the_broker_socket() {
    let compose = compose();

    for name in ["game-executor", "wings"] {
        let map = service(&compose, name);
        assert_no_host_network(map, name);
        assert_unprivileged(map, name);
        assert_no_published_ports(map, name);
        assert!(
            networks(map).iter().any(|network| network == "game-net"),
            "service `{name}` runs on the private game network"
        );
        let service_mounts = mounts(map);
        assert!(
            service_mounts
                .iter()
                .all(|mount| !mount.source.contains("docker.sock")),
            "service `{name}` must not mount the host Docker socket: {service_mounts:?}"
        );
        assert!(
            service_mounts
                .iter()
                .any(|mount| mount.target == "/run/leaf/docker"),
            "service `{name}` reaches Docker through the policy broker socket: {service_mounts:?}"
        );
        assert!(
            service_mounts
                .iter()
                .all(|mount| !mount.source.contains("incus") && mount.target != "/var/lib/incus"),
            "service `{name}` must not mount Incus material: {service_mounts:?}"
        );
    }

    let wings = service(&compose, "wings");
    assert!(
        user(wings).is_some_and(|user| !user.starts_with('0')),
        "Wings runs as a dedicated non-root user"
    );
    let wings_mounts = mounts(wings);
    assert!(
        wings_mounts
            .iter()
            .any(|mount| mount.target == "/etc/pelican" && mount.read_only),
        "Wings reads its restricted config directory read-only: {wings_mounts:?}"
    );
    assert!(
        wings_mounts
            .iter()
            .any(|mount| mount.target == "/run/secrets" && mount.read_only),
        "Wings reads its node-local credential from a mounted secret file: {wings_mounts:?}"
    );
    assert!(
        wings_mounts
            .iter()
            .any(|mount| mount.target == "/var/lib/pelican"),
        "Wings keeps its required Pelican paths: {wings_mounts:?}"
    );
}

#[test]
fn upnp_and_host_facts_are_separate_unprivileged_services() {
    let compose = compose();

    let upnp = service(&compose, "upnp-service");
    assert_no_host_network(upnp, "upnp-service");
    assert_unprivileged(upnp, "upnp-service");
    assert_no_published_ports(upnp, "upnp-service");
    assert!(
        user(upnp).is_some_and(|user| !user.starts_with('0')),
        "the UPnP service runs as a separate non-root process"
    );

    let facts = service(&compose, "host-facts");
    assert_no_host_network(facts, "host-facts");
    assert_unprivileged(facts, "host-facts");
    assert_no_published_ports(facts, "host-facts");
    assert!(
        user(facts).is_some_and(|user| !user.starts_with('0')),
        "host facts runs as a separate non-root process"
    );
    assert!(
        mapping_get(facts, "read_only")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        "host facts runs with a read-only root filesystem"
    );
    assert!(
        mounts(facts)
            .iter()
            .any(|mount| mount.target == "/run/leaf/host-facts"),
        "host facts exposes only IPC"
    );
    assert!(
        mounts(facts)
            .iter()
            .all(|mount| !mount.source.contains("docker.sock") && !mount.source.contains("incus")),
        "host facts has no daemon sockets"
    );
}

#[test]
fn the_agent_mounts_every_executor_ipc_volume() {
    let compose = compose();
    let agent_targets: BTreeSet<String> = mounts(service(&compose, "node-agent"))
        .into_iter()
        .map(|mount| mount.target)
        .collect();

    let executor_services = [
        "firewall-executor",
        "incus-executor",
        "docker-policy-broker",
        "game-executor",
        "host-facts",
        "upnp-service",
    ];
    for name in executor_services {
        let targets: Vec<String> = mounts(service(&compose, name))
            .into_iter()
            .map(|mount| mount.target)
            .filter(|target| target.starts_with("/run/leaf/"))
            .collect();
        assert!(
            !targets.is_empty(),
            "executor `{name}` declares a private IPC mount"
        );
        for target in targets {
            assert!(
                agent_targets.contains(&target),
                "the agent mounts the IPC socket directory `{target}` for `{name}`"
            );
        }
    }
}

#[test]
fn wings_points_at_the_private_shim_and_uses_a_mounted_credential() {
    let compose = compose();
    let wings = service(&compose, "wings");
    let env = environment(wings);
    let remote = env
        .get("LEAF_WINGS_REMOTE")
        .or_else(|| env.get("WINGS_REMOTE"))
        .expect("Wings names the private shim endpoint");
    assert!(
        remote.contains("game-executor") || remote.contains("shim"),
        "Wings remote points at the private shim, not a panel or loopback endpoint: {remote}"
    );
    assert!(
        !remote.contains("127.0.0.1:8082"),
        "Wings does not dial a public loopback listener: {remote}"
    );
    assert_eq!(
        env.get("DOCKER_HOST").map(String::as_str),
        Some("unix:///run/leaf/docker/docker.sock"),
        "Wings reaches Docker through the policy broker socket"
    );
    assert_eq!(
        env.get("LEAF_WINGS_CREDENTIAL_FILE").map(String::as_str),
        Some("/run/secrets/wings-credential"),
        "Wings reads its credential from the mounted secret file"
    );
    assert_eq!(
        env.get("LEAF_WINGS_TOKEN_ID").map(String::as_str),
        Some("node-1"),
        "Wings sends the node id as the token id, not a credential value"
    );
    assert_eq!(
        env.get("LEAF_WINGS_TEMPLATE").map(String::as_str),
        Some("/etc/pelican/config.yml"),
        "Wings reads the mounted config template"
    );

    let agent = service(&compose, "node-agent");
    let agent_env = environment(agent);
    assert_eq!(
        agent_env
            .get("LEAF_WINGS_CREDENTIAL_FILE")
            .map(String::as_str),
        Some("/run/secrets/wings-credential"),
        "the agent owns the node-local credential file Wings reads"
    );
    assert!(
        mounts(agent).iter().any(|mount| {
            mount.source == "node-1-secrets" && mount.target == "/run/secrets" && !mount.read_only
        }),
        "the agent writes the node-local credential into the shared secret volume"
    );

    let compose_text = read_repo("docker-compose.yml");
    assert!(
        !compose_text.contains("leaf-dev-token"),
        "docker-compose.yml must not embed a development token"
    );
    let wings_template = read_repo("docker/wings-config.yml");
    for key in [
        "log_directory: /var/lib/pelican/logs",
        "directory: /var/lib/pelican/etc",
        "directory: /var/lib/pelican/etc/machine-id",
    ] {
        assert!(
            wings_template.contains(key),
            "wings writes only under the host-shared data root: {key}"
        );
    }
}

#[test]
fn the_agent_shares_the_credential_owner_with_wings() {
    let compose = compose();
    let agent = service(&compose, "node-agent");
    let wings = service(&compose, "wings");
    let wings_user = user(wings).expect("the wings service names its uid");
    assert_eq!(
        user(agent).as_deref(),
        Some(wings_user.as_str()),
        "the agent runs as the uid that owns the 0600 node-local credential file Wings reads"
    );
    assert_eq!(
        wings_user, "10005:10005",
        "the credential file owner is the Wings uid"
    );
    let justfile = read_repo("justfile");
    assert!(
        justfile.contains("chown -R 10005:10005 /etc/leaf /var/lib/leaf /run/secrets"),
        "node-up hands the agent's volumes to the credential owner"
    );
    assert!(
        justfile.contains("chown 10005:10005 \"$f\"; chmod 600 \"$f\""),
        "node-up creates the node-local credential owned by the credential owner"
    );
}

#[test]
fn the_toolchain_service_is_opt_in() {
    let compose = compose();
    let backend = service(&compose, "backend");
    let backend_profiles = profiles(backend);
    assert!(
        backend_profiles
            .iter()
            .any(|profile| profile == "toolchain"),
        "the backend toolchain container is opt-in: {backend_profiles:?}"
    );
    assert!(
        !is_node_service(backend) && !backend_profiles.iter().any(|profile| profile == "dev"),
        "neither the dev nor the node stack starts the backend toolchain container"
    );
    let justfile = read_repo("justfile");
    assert!(
        justfile.contains("compose --profile node up -d --wait {{node-services}}"),
        "node-up starts only the node services"
    );
}

#[test]
fn node_up_demands_wings_owned_data_roots() {
    let justfile = read_repo("justfile");
    assert!(
        justfile.contains(
            "/var/lib/pelican/volumes /var/lib/pelican/archives /var/lib/pelican/backups /tmp/pelican"
        ),
        "node-up checks every Wings data root before starting the node services"
    );
    assert!(
        justfile.contains("not owned by the Wings uid 10005; run: sudo bash scripts/setup-host.sh"),
        "node-up names the setup-host fix when a Wings data root has the wrong owner"
    );
    let setup = read_repo("scripts/setup-host.sh");
    assert!(
        setup.contains("chown -R \"${WINGS_UID}:${WINGS_UID}\" /var/lib/pelican /tmp/pelican"),
        "setup-host.sh converges the ownership of content an earlier root-run Wings wrote"
    );
}

#[test]
fn the_node_entrypoint_reads_the_mounted_config_and_refuses_weak_secrets() {
    let script = read_repo("docker/node-entrypoint.sh");
    assert!(
        !script.contains("leaf-dev-token"),
        "the node entrypoint must not hardcode a development token"
    );
    assert!(
        !script.contains("> /etc/pelican/config.yml")
            && !script.contains("> \"/etc/pelican/config.yml\""),
        "the node entrypoint must not overwrite the mounted Wings config"
    );
    assert!(
        script.contains("/etc/pelican/config.yml"),
        "the entrypoint reads the mounted Wings config template"
    );
    assert!(
        script.contains("wings-credential"),
        "the entrypoint reads the mounted Wings credential file"
    );
    assert!(
        script.contains("stat -c") && script.contains("600"),
        "the entrypoint refuses a credential file readable by other users"
    );
    assert!(
        script.contains("LEAF_WINGS_TOKEN_ID"),
        "the entrypoint takes the token id from the node identity"
    );
    assert!(
        !script.contains("sed -n '2p'"),
        "the credential file is one node-local secret, not a hardcoded token pair"
    );
    assert!(
        script.contains("LEAF_WINGS_REMOTE") && script.contains("game-executor"),
        "the entrypoint points Wings at the private shim endpoint"
    );
    assert!(
        script.contains("ca-key.pem") && script.contains("unexpected private key"),
        "the entrypoint refuses the deployment CA key and other nodes' keys"
    );
    assert!(
        script.contains("trap") && script.contains("TERM") && script.contains("INT"),
        "the entrypoint forwards TERM and INT"
    );
    assert!(
        script.contains("kill -TERM") || script.contains("kill -s TERM"),
        "the entrypoint stops its children with TERM"
    );
    assert!(
        script.contains("wait"),
        "the entrypoint waits for the foreground services"
    );
    assert!(
        script.contains("exec ") || script.contains("exec \""),
        "the entrypoint runs a single service in the foreground"
    );
    assert!(
        !script.contains("/usr/local/bin/wings &")
            && !script.contains("/usr/local/bin/leaf-agent &"),
        "the entrypoint no longer starts Wings and the agent together as root"
    );
}

#[test]
fn node_services_hold_no_long_lived_s3_credentials() {
    let compose = compose();
    let script = read_repo("docker/node-entrypoint.sh");
    for (name, service) in node_services(&compose) {
        let env = environment(service);
        for key in env.keys() {
            let upper = key.to_ascii_uppercase();
            let credential_like = upper.contains("S3_")
                || upper.contains("ACCESS_KEY")
                || upper.contains("SECRET_KEY")
                || upper.contains("SESSION_TOKEN")
                || upper.contains("AWS_ACCESS")
                || upper.contains("AWS_SECRET");
            assert!(
                !credential_like,
                "node service `{name}` carries long-lived storage credential `{key}`"
            );
        }
    }
    for marker in [
        "S3_ACCESS_KEY",
        "S3_SECRET_KEY",
        "S3_SESSION_TOKEN",
        "AWS_ACCESS_KEY_ID",
        "AWS_SECRET_ACCESS_KEY",
        "access_key",
        "secret_key",
    ] {
        assert!(
            !script.contains(marker),
            "the node entrypoint must not configure long-lived S3 credentials (`{marker}`)"
        );
    }
}

#[test]
fn the_node_image_carries_existing_service_binaries_without_broken_copies() {
    let dockerfile = read_repo("docker/images.Dockerfile");
    let compose = compose();

    assert!(
        dockerfile.contains("/out/bin/leaf-agent"),
        "the node image copies the agent binary"
    );
    assert!(
        dockerfile.contains("/usr/local/bin/wings"),
        "the node image carries the Wings binary"
    );
    assert!(
        dockerfile.contains("/usr/local/bin/node-entrypoint.sh"),
        "the node image carries the node entrypoint"
    );
    assert!(
        dockerfile.contains("ENTRYPOINT [\"/usr/local/bin/node-entrypoint.sh\"]"),
        "the node image enters through the node entrypoint"
    );

    let node_crates = repo_root().join("backend/crates/node");
    let mut pending = Vec::new();
    let mut existing = Vec::new();
    for entry in fs::read_dir(&node_crates).expect("the node crate directory exists") {
        let entry = entry.expect("a node crate entry");
        if !entry.path().is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let has_bin = entry.path().join("src/main.rs").is_file()
            || entry.path().join("src/bin").is_dir()
            || fs::read_to_string(entry.path().join("Cargo.toml"))
                .is_ok_and(|manifest| manifest.contains("[[bin]]"));
        if has_bin {
            existing.push(name);
        } else if compose_service_binaries(&compose).contains(&name) {
            pending.push(name);
        }
    }

    for name in &existing {
        assert!(
            dockerfile.contains(&format!("/out/bin/{name}")),
            "the node image copies the existing `{name}` binary"
        );
    }
    for name in &pending {
        assert!(
            !dockerfile.contains(&format!("/out/bin/{name}")),
            "the node image must not copy `{name}` before its binary target exists"
        );
    }

    let service_binaries: BTreeSet<String> = node_services(&compose)
        .iter()
        .filter_map(|(_, map)| command(map).first().cloned())
        .filter_map(|command| command.rsplit('/').next().map(str::to_owned))
        .collect();
    for binary in service_binaries {
        if binary == "leaf-agent" || binary == "wings" || binary == "node-entrypoint.sh" {
            continue;
        }
        assert!(
            existing.contains(&binary) || pending.contains(&binary),
            "compose service binary `{binary}` is either built into the node image or listed as pending"
        );
    }
}

fn compose_service_binaries(compose: &Value) -> BTreeSet<String> {
    node_services(compose)
        .iter()
        .filter_map(|(_, map)| command(map).first().cloned())
        .filter_map(|command| command.rsplit('/').next().map(str::to_owned))
        .collect()
}

#[test]
fn node_services_publish_no_vnc_wings_shim_or_sftp_listeners() {
    let compose = compose();
    for name in [
        "firewall-executor",
        "incus-executor",
        "docker-policy-broker",
        "game-executor",
        "wings",
        "upnp-service",
        "host-facts",
    ] {
        assert_no_published_ports(service(&compose, name), name);
    }
    let agent = service(&compose, "node-agent");
    assert_eq!(
        ports(agent),
        vec!["7171:7171".to_owned()],
        "the node agent publishes only the single node port"
    );

    let compose_text = read_repo("docker-compose.yml");
    assert!(
        !compose_text.contains("LEAF_SHIM_BIND: 0.0.0.0"),
        "the deployment never configures a public shim bind address"
    );
    assert!(
        !compose_text.contains("2022"),
        "the deployment publishes no SFTP port"
    );

    let script = read_repo("docker/node-entrypoint.sh");
    assert!(
        script.contains("bind_address: 127.0.0.1"),
        "the node entrypoint forces the Wings SFTP listener to loopback"
    );
    assert!(
        !script.contains("bind_address: 0.0.0.0"),
        "the node entrypoint never configures a public SFTP listener"
    );
}
