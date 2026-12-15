//! The mock provider: a development backend that needs no Incus or Wings.
//!
//! It simulates provisioning with streamed progress, emits stats on demand and
//! echoes console input, so `just agent --mock`, the service tests and the E2E
//! flow all have a backend that behaves like a real one from the panel's side.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use futures::stream;
use leaf_kernel::error::DomainError;
use tokio::sync::mpsc;

use crate::kind::InstanceKind;
use crate::provider::{
    ConsoleInput, ConsoleSession, ExternalId, InstanceProvider, PowerAction, ProgressSink,
};
use crate::spec::InstanceSpec;
use crate::state::InstanceState;
use crate::stats::InstanceStats;

/// How long each provisioning step appears to take.
const STEP_DELAY: Duration = Duration::from_millis(50);

/// A provider that pretends to create, power and monitor instances.
#[derive(Debug)]
pub struct MockProvider {
    kinds: Vec<InstanceKind>,
    instances: Mutex<BTreeMap<ExternalId, MockInstance>>,
}

#[derive(Debug, Clone)]
struct MockInstance {
    state: InstanceState,
    spec: InstanceSpec,
}

impl MockProvider {
    /// A mock serving the kinds it is built with.
    #[must_use]
    pub fn serving(kinds: &[InstanceKind]) -> Self {
        Self {
            kinds: kinds.to_vec(),
            instances: Mutex::new(BTreeMap::new()),
        }
    }

    /// A mock serving every kind: the default mode of `just agent`.
    #[must_use]
    pub fn every_kind() -> Self {
        Self::serving(&InstanceKind::all())
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<ExternalId, MockInstance>> {
        self.instances
            .lock()
            .expect("no task panics while holding it")
    }
}

#[async_trait]
impl InstanceProvider for MockProvider {
    fn kinds(&self) -> &[InstanceKind] {
        &self.kinds
    }

    async fn create(
        &self,
        spec: InstanceSpec,
        mut progress: Box<dyn ProgressSink>,
    ) -> Result<ExternalId, DomainError> {
        if !self.kinds.contains(&spec.kind()) {
            return Err(DomainError::validation(
                "kind",
                format!("no provider serves {}", spec.kind()),
            ));
        }

        let id = ExternalId::new(format!("mock-{}", self.lock().len()));

        progress.step("reserving resources", Some(10)).await;
        tokio::time::sleep(STEP_DELAY).await;
        progress
            .step(&format!("pulling image {}", spec.image()), Some(60))
            .await;
        tokio::time::sleep(STEP_DELAY).await;

        self.lock().insert(
            id.clone(),
            MockInstance {
                state: InstanceState::Running,
                spec,
            },
        );
        progress.succeeded(&id).await;

        Ok(id)
    }

    async fn delete(&self, id: &ExternalId) -> Result<(), DomainError> {
        self.lock()
            .remove(id)
            .map(|_| ())
            .ok_or_else(|| DomainError::not_found("instance"))
    }

    async fn power(&self, id: &ExternalId, action: PowerAction) -> Result<(), DomainError> {
        let mut instances = self.lock();
        let instance = instances
            .get_mut(id)
            .ok_or_else(|| DomainError::not_found("instance"))?;

        match (action, instance.state) {
            (PowerAction::Start | PowerAction::Restart, _) => {
                instance.state = InstanceState::Running;
            }
            (PowerAction::Stop, InstanceState::Running) => {
                instance.state = InstanceState::Stopped;
            }
            (PowerAction::Stop, current) => {
                return Err(DomainError::conflict(format!(
                    "a {current} instance cannot stop"
                )));
            }
        }

        Ok(())
    }

    async fn status(&self, id: &ExternalId) -> Result<InstanceState, DomainError> {
        self.lock()
            .get(id)
            .map(|instance| instance.state)
            .ok_or_else(|| DomainError::not_found("instance"))
    }

    async fn stats(&self, id: &ExternalId) -> Result<InstanceStats, DomainError> {
        let instances = self.lock();
        let instance = instances
            .get(id)
            .ok_or_else(|| DomainError::not_found("instance"))?;

        Ok(InstanceStats {
            provider_id: id.as_str().to_owned(),
            cpu_percent: 1.5,
            memory_used_mb: instance.spec.memory_mb() / 2,
            memory_limit_mb: instance.spec.memory_mb(),
            disk_used_gb: instance.spec.disk_gb() / 2,
        })
    }

    async fn console(&self, id: &ExternalId) -> Result<ConsoleSession, DomainError> {
        if !self.lock().contains_key(id) {
            return Err(DomainError::not_found("instance"));
        }

        let (input_tx, mut input_rx) = mpsc::channel::<ConsoleInput>(8);
        let (output_tx, output_rx) = mpsc::channel::<Vec<u8>>(8);

        tokio::spawn(async move {
            while let Some(message) = input_rx.recv().await {
                match message {
                    ConsoleInput::Data(bytes) => {
                        // A browser terminal needs CRLF: the Enter key sends a
                        // bare CR, which would return the cursor to column zero
                        // and make the next line overwrite the echo.
                        let echo = terminal_newlines(&bytes);

                        if output_tx.send(echo).await.is_err() {
                            break;
                        }
                    }
                    ConsoleInput::Resize { columns, rows } => {
                        if output_tx
                            .send(format!("resized to {columns}x{rows}\n").into_bytes())
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                }
            }
        });

        Ok(ConsoleSession {
            output: Box::pin(stream::unfold(output_rx, |mut rx| async move {
                rx.recv().await.map(|bytes| (bytes, rx))
            })),
            input: input_tx,
        })
    }
}

/// Echo bytes with every bare LF or CR turned into a CRLF pair, the line
/// ending a browser terminal renders as a new line.
fn terminal_newlines(bytes: &[u8]) -> Vec<u8> {
    let mut echo = Vec::with_capacity(bytes.len() + 4);
    let mut previous_ends_cr = false;

    for &byte in bytes {
        match byte {
            // The LF of a pair the terminal already carries is kept as is.
            b'\n' if previous_ends_cr => {
                echo.push(b'\n');
                previous_ends_cr = false;
            }
            b'\n' => echo.extend_from_slice(b"\r\n"),
            b'\r' => {
                echo.push(b'\r');
                previous_ends_cr = true;
            }
            _ => echo.push(byte),
        }

        if byte != b'\r' {
            previous_ends_cr = false;
        }
    }

    // A chunk that ends on the Enter key's bare CR still owes the line feed.
    if previous_ends_cr {
        echo.push(b'\n');
    }

    echo
}

/// A shared mock, for tests that assert after the registry took ownership.
#[must_use]
pub fn mock_provider(kinds: &[InstanceKind]) -> Arc<MockProvider> {
    Arc::new(MockProvider::serving(kinds))
}
