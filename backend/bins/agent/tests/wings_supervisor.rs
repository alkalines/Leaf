use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use agent_http::wings::{ChildProcess, RunningChild, WingsSupervisor};
use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use tempfile::TempDir;
use tokio::sync::{Notify, oneshot, watch};

#[derive(Default)]
struct FakeState {
    spawns: Mutex<Vec<PathBuf>>,
    stops: AtomicUsize,
    spawned: Notify,
    stopped: Notify,
}

struct FakeProcess {
    state: Arc<FakeState>,
}

struct FakeChild {
    state: Arc<FakeState>,
}

#[async_trait]
impl ChildProcess for FakeProcess {
    async fn spawn(&self, config_path: &Path) -> Result<Box<dyn RunningChild>, DomainError> {
        self.state
            .spawns
            .lock()
            .expect("not poisoned")
            .push(config_path.to_path_buf());
        self.state.spawned.notify_waiters();
        Ok(Box::new(FakeChild {
            state: Arc::clone(&self.state),
        }))
    }
}

#[async_trait]
impl RunningChild for FakeChild {
    async fn stop(&mut self) -> Result<(), DomainError> {
        self.state.stops.fetch_add(1, Ordering::SeqCst);
        self.state.stopped.notify_waiters();
        Ok(())
    }
}

async fn wait_for_spawns(state: &FakeState, count: usize) {
    loop {
        if state.spawns.lock().expect("not poisoned").len() >= count {
            return;
        }
        state.spawned.notified().await;
    }
}

#[tokio::test]
async fn wings_starts_restarts_on_change_and_stops_on_shutdown() {
    let root = TempDir::new().expect("a temp directory");
    let config_path = root.path().join("config.yml");
    let state = Arc::new(FakeState::default());
    let (updates_tx, updates_rx) = watch::channel(String::new());
    let (shutdown_tx, shutdown_rx) = oneshot::channel();
    let supervisor = WingsSupervisor::new(
        Arc::new(FakeProcess {
            state: Arc::clone(&state),
        }),
        config_path.clone(),
        updates_rx,
    );
    let handle = tokio::spawn(async move {
        supervisor
            .run(async move {
                let _ = shutdown_rx.await;
            })
            .await
    });

    updates_tx.send("first: true\n".to_owned()).expect("send");
    wait_for_spawns(&state, 1).await;
    assert_eq!(state.spawns.lock().expect("not poisoned")[0], config_path);

    updates_tx.send("first: true\n".to_owned()).expect("send");
    updates_tx.send("second: true\n".to_owned()).expect("send");
    wait_for_spawns(&state, 2).await;
    assert_eq!(
        state.spawns.lock().expect("not poisoned").len(),
        2,
        "an unchanged configuration must not restart Wings"
    );

    shutdown_tx.send(()).expect("shutdown");
    handle
        .await
        .expect("the task joins")
        .expect("the supervisor");
    assert_eq!(
        state.stops.load(Ordering::SeqCst),
        2,
        "the old child stopped on restart and the new one on shutdown"
    );
}

#[tokio::test]
async fn wings_starts_from_an_existing_rendered_configuration_on_agent_restart() {
    let root = TempDir::new().expect("a temp directory");
    let config_path = root.path().join("config.yml");
    std::fs::write(&config_path, "uuid: node-1\n").expect("the rendered configuration");
    let state = Arc::new(FakeState::default());
    let (_updates_tx, updates_rx) = watch::channel(String::new());
    let (shutdown_tx, shutdown_rx) = oneshot::channel();
    let supervisor = WingsSupervisor::new(
        Arc::new(FakeProcess {
            state: Arc::clone(&state),
        }),
        config_path.clone(),
        updates_rx,
    );
    let handle = tokio::spawn(async move {
        supervisor
            .run(async move {
                let _ = shutdown_rx.await;
            })
            .await
    });

    wait_for_spawns(&state, 1).await;
    assert_eq!(state.spawns.lock().expect("not poisoned")[0], config_path);

    shutdown_tx.send(()).expect("shutdown");
    handle
        .await
        .expect("the task joins")
        .expect("the supervisor");
    assert_eq!(state.stops.load(Ordering::SeqCst), 1);
}
