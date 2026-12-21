//! Game executor lifecycle tests: Wings process management and credential rotation.

use game_executor::{
    CREDENTIAL_ENV, CREDENTIAL_FILE_ENV, Capability, DOCKER_HOST_ENV, DockerAccess,
    GAME_NETWORK_ENV, GameExecutorError, GameExecutorStatus, NetworkMode, REQUIREMENTS,
    SHIM_ENDPOINT_ENV,
};

use crate::common::{FakeRunner, Layout, file_mode};

#[tokio::test]
async fn start_spawns_wings_with_restricted_env_and_running_status() {
    let layout = Layout::new();
    let runner = FakeRunner::new();
    let executor = layout.executor(&runner);
    let secret = layout
        .config()
        .node_local_credential()
        .expose_secret()
        .to_owned();

    executor.start().await.expect("start");
    assert_eq!(executor.status(), GameExecutorStatus::Running);

    let spawns = runner.spawns();
    assert_eq!(spawns.len(), 1);
    let command = &spawns[0];
    assert_eq!(command.program(), layout.wings_binary.as_path());
    assert_eq!(
        command.args(),
        [
            "--config".to_owned(),
            layout.wings_config.to_string_lossy().into_owned()
        ]
    );
    assert_eq!(command.env_value(CREDENTIAL_ENV), Some(secret.as_str()));
    assert_eq!(
        command.env_value(CREDENTIAL_FILE_ENV),
        Some(layout.credential_file.to_string_lossy().as_ref())
    );
    assert_eq!(
        command.env_value(DOCKER_HOST_ENV),
        Some(format!("unix://{}", layout.broker_socket.display()).as_str())
    );
    assert_eq!(
        command.env_value(SHIM_ENDPOINT_ENV),
        Some("unix:///tmp/leaf-shim.sock")
    );
    assert_eq!(command.env_value(GAME_NETWORK_ENV), Some("leaf-game"));
    for (key, value) in command.env() {
        assert!(
            !value.contains("leafnode_read_"),
            "env {key} leaks a panel credential"
        );
        assert_ne!(
            value, "/var/run/docker.sock",
            "env {key} exposes the Docker socket"
        );
    }
    let keys: Vec<&str> = command.env().iter().map(|(key, _)| key.as_str()).collect();
    for expected in [
        CREDENTIAL_ENV,
        CREDENTIAL_FILE_ENV,
        DOCKER_HOST_ENV,
        SHIM_ENDPOINT_ENV,
        GAME_NETWORK_ENV,
        "PATH",
    ] {
        assert!(keys.contains(&expected), "missing env {expected}");
    }

    assert!(!format!("{command:?}").contains(&secret));
    let written = std::fs::read_to_string(&layout.credential_file).expect("credential file");
    assert_eq!(written.trim_end(), secret);
    assert_eq!(file_mode(&layout.credential_file), 0o600);
}

#[tokio::test]
async fn start_is_idempotent_while_wings_is_running() {
    let layout = Layout::new();
    let runner = FakeRunner::new();
    let executor = layout.executor(&runner);

    executor.start().await.expect("start");
    executor.start().await.expect("second start");
    assert_eq!(runner.spawns().len(), 1);
    assert_eq!(executor.status(), GameExecutorStatus::Running);
}

#[tokio::test]
async fn stop_stops_the_process_and_reports_stopped() {
    let layout = Layout::new();
    let runner = FakeRunner::new();
    let executor = layout.executor(&runner);

    executor.start().await.expect("start");
    executor.stop().await.expect("stop");

    assert_eq!(executor.status(), GameExecutorStatus::Stopped);
    let stops = runner.stops();
    assert_eq!(stops.len(), 1);
    assert_eq!(Some(&stops[0]), runner.last_handle().as_ref());

    executor.stop().await.expect("stop when stopped");
    assert_eq!(runner.stops().len(), 1);
    assert_eq!(executor.status(), GameExecutorStatus::Stopped);
}

#[tokio::test]
async fn spawn_failure_reports_failed_with_a_reason() {
    let layout = Layout::new();
    let runner = FakeRunner::new();
    runner.fail_spawn("wings binary missing");
    let executor = layout.executor(&runner);

    let error = executor.start().await.expect_err("spawn failure");
    assert!(matches!(error, GameExecutorError::SpawnFailed { .. }));
    assert!(error.to_string().contains("wings binary missing"));
    assert_eq!(
        executor.status(),
        GameExecutorStatus::Failed {
            reason: "wings binary missing".to_owned()
        }
    );
    assert_eq!(runner.spawns(), Vec::new());
}

#[tokio::test]
async fn unexpected_process_exit_is_reported_as_failed() {
    let layout = Layout::new();
    let runner = FakeRunner::new();
    let executor = layout.executor(&runner);

    executor.start().await.expect("start");
    runner.mark_exited();
    assert!(matches!(
        executor.status(),
        GameExecutorStatus::Failed { .. }
    ));
}

#[tokio::test]
async fn credential_rotation_writes_a_new_secret_and_restarts_wings() {
    let layout = Layout::new();
    let runner = FakeRunner::new();
    let executor = layout.executor(&runner);
    let old_secret = layout
        .config()
        .node_local_credential()
        .expose_secret()
        .to_owned();

    executor.start().await.expect("start");
    let rotated = executor.rotate_credential().await.expect("rotate");
    let new_secret = rotated.secret().to_owned();

    assert_ne!(new_secret, old_secret);
    assert_eq!(new_secret.len(), 64);
    assert!(
        new_secret
            .chars()
            .all(|character| character.is_ascii_hexdigit())
    );
    assert_eq!(rotated.credential_file(), layout.credential_file.as_path());

    let written = std::fs::read_to_string(&layout.credential_file).expect("credential file");
    assert_eq!(written.trim_end(), new_secret);
    assert_eq!(file_mode(&layout.credential_file), 0o600);

    assert_eq!(runner.stops().len(), 1);
    let spawns = runner.spawns();
    assert_eq!(spawns.len(), 2);
    assert_eq!(
        spawns[1].env_value(CREDENTIAL_ENV),
        Some(new_secret.as_str())
    );
    assert_eq!(executor.status(), GameExecutorStatus::Running);

    let second = executor.rotate_credential().await.expect("second rotate");
    assert_ne!(second.secret(), new_secret);
}

#[tokio::test]
async fn credential_rotation_while_stopped_does_not_start_wings() {
    let layout = Layout::new();
    let runner = FakeRunner::new();
    let executor = layout.executor(&runner);

    let rotated = executor.rotate_credential().await.expect("rotate");
    assert_eq!(file_mode(&layout.credential_file), 0o600);
    assert_eq!(runner.spawns(), Vec::new());
    assert_eq!(executor.status(), GameExecutorStatus::Stopped);
    let written = std::fs::read_to_string(&layout.credential_file).expect("credential file");
    assert_eq!(written.trim_end(), rotated.secret());
}

#[test]
fn requirements_declare_private_network_no_capabilities_and_broker_only_docker() {
    assert_eq!(REQUIREMENTS.network, NetworkMode::PrivateGameNetwork);
    assert_eq!(REQUIREMENTS.docker, DockerAccess::PolicyBrokerSocketOnly);
    let capabilities: &[Capability] = REQUIREMENTS.capabilities;
    assert_eq!(capabilities, &[]);
}

#[test]
fn debug_output_redacts_the_node_local_credential() {
    let layout = Layout::new();
    let config = layout.config();
    let secret = config.node_local_credential().expose_secret().to_owned();
    assert!(!format!("{config:?}").contains(&secret));
    assert!(!format!("{:?}", config.node_local_credential()).contains(&secret));
}

#[tokio::test]
async fn stop_failure_reports_error_and_keeps_the_running_process() {
    let layout = Layout::new();
    let runner = FakeRunner::new();
    let executor = layout.executor(&runner);

    executor.start().await.expect("start");
    runner.fail_stop("process will not exit");
    let error = executor.stop().await.expect_err("stop failure");
    assert!(matches!(error, GameExecutorError::StopFailed { .. }));
    assert_eq!(executor.status(), GameExecutorStatus::Running);
    assert_eq!(runner.stops().len(), 1);
}
