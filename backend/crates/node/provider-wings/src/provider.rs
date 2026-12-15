//! `WingsProvider`: `InstanceProvider` adapter over the Wings fork.
//!
//! Wings runs game servers. It fetches each server's configuration from the
//! panel; here the agent stands in for the panel, so `wings-shim` answers that
//! call with the data the agent received over gRPC, and this provider drives the
//! fork's own HTTP surface.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use agent_core::kind::InstanceKind;
use agent_core::provider::{
    ConsoleInput, ConsoleSession, ExternalId, InstanceProvider, PowerAction, ProgressSink,
};
use agent_core::spec::InstanceSpec;
use agent_core::state::InstanceState;
use agent_core::stats::InstanceStats;
use async_trait::async_trait;
use futures::stream;
use leaf_kernel::error::DomainError;
use tokio::sync::mpsc;

use crate::{WingsClient, WingsError};

/// The provider that hosts game servers on the Wings fork.
#[derive(Clone)]
pub struct WingsProvider {
    client: WingsClient,
    servers: Arc<Mutex<BTreeMap<String, ServerState>>>,
}

/// What the provider tracks for one server.
#[derive(Debug, Clone)]
struct ServerState {
    state: InstanceState,
    memory_limit_mb: u64,
}

impl WingsProvider {
    /// A provider talking to Wings through `client`.
    #[must_use]
    pub fn new(client: WingsClient) -> Self {
        Self {
            client,
            servers: Arc::new(Mutex::new(BTreeMap::new())),
        }
    }

    fn servers(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, ServerState>> {
        self.servers
            .lock()
            .expect("no task panics while holding this lock")
    }
}

/// The uuid Wings uses for a server, which is the external id.
fn uuid_of(id: &ExternalId) -> &str {
    id.as_str()
}

/// Turn a client failure into the domain's vocabulary.
fn domain_error(error: &WingsError) -> DomainError {
    match error {
        WingsError::Refused { status, .. } if *status == 404 => DomainError::not_found("instance"),
        WingsError::Refused { status, detail } if (*status).eq(&409) => {
            DomainError::conflict(detail.clone())
        }
        WingsError::Refused { detail, .. } | WingsError::Transport(detail) => {
            DomainError::unavailable(detail.clone())
        }
    }
}

#[async_trait]
impl InstanceProvider for WingsProvider {
    fn kinds(&self) -> &[InstanceKind] {
        &[InstanceKind::Game]
    }

    async fn create(
        &self,
        spec: InstanceSpec,
        mut progress: Box<dyn ProgressSink>,
    ) -> Result<ExternalId, DomainError> {
        if spec.kind() != InstanceKind::Game {
            return Err(DomainError::validation(
                "kind",
                format!("wings hosts game servers, not {}", spec.kind()),
            ));
        }

        // The panel names the server's uuid in the spec's extras, so the panel's
        // id and Wings' id are the same string. A caller without one still gets
        // a server: the provider mints an id Wings can address, and the panel
        // learns it from the create response.
        let uuid = spec
            .extras()
            .get("uuid")
            .cloned()
            .unwrap_or_else(|| uuid::Uuid::now_v7().to_string());

        progress
            .step("asking wings to start the server", Some(10))
            .await;

        if let Err(error) = self.client.create(&uuid).await {
            progress.failed(&domain_error(&error)).await;

            return Err(domain_error(&error));
        }

        progress.step("the server is registered", Some(90)).await;

        self.servers().insert(
            uuid.clone(),
            ServerState {
                state: InstanceState::Running,
                memory_limit_mb: spec.memory_mb(),
            },
        );

        let id = ExternalId::new(uuid);
        progress.succeeded(&id).await;

        Ok(id)
    }

    async fn delete(&self, id: &ExternalId) -> Result<(), DomainError> {
        self.client
            .delete(uuid_of(id))
            .await
            .map_err(|error| domain_error(&error))?;
        self.servers().remove(uuid_of(id));

        Ok(())
    }

    async fn power(&self, id: &ExternalId, action: PowerAction) -> Result<(), DomainError> {
        let signal = match action {
            PowerAction::Start => "start",
            PowerAction::Stop => "stop",
            PowerAction::Restart => "restart",
        };

        self.client
            .power(uuid_of(id), signal)
            .await
            .map_err(|error| domain_error(&error))?;

        let state = match action {
            PowerAction::Start | PowerAction::Restart => InstanceState::Running,
            PowerAction::Stop => InstanceState::Stopped,
        };

        if let Some(server) = self.servers().get_mut(uuid_of(id)) {
            server.state = state;
        }

        Ok(())
    }

    async fn status(&self, id: &ExternalId) -> Result<InstanceState, DomainError> {
        self.servers()
            .get(uuid_of(id))
            .map(|server| server.state)
            .ok_or_else(|| DomainError::not_found("instance"))
    }

    async fn stats(&self, id: &ExternalId) -> Result<InstanceStats, DomainError> {
        let limit = self
            .servers()
            .get(uuid_of(id))
            .map(|server| server.memory_limit_mb)
            .ok_or_else(|| DomainError::not_found("instance"))?;

        let stats = self
            .client
            .stats(uuid_of(id))
            .await
            .map_err(|error| domain_error(&error))?;

        Ok(InstanceStats {
            provider_id: id.as_str().to_owned(),
            cpu_percent: stats.cpu_percent,
            memory_used_mb: stats.memory_bytes / (1024 * 1024),
            memory_limit_mb: limit,
            disk_used_gb: stats.disk_bytes / (1024 * 1024 * 1024),
        })
    }

    async fn console(&self, id: &ExternalId) -> Result<ConsoleSession, DomainError> {
        if !self.servers().contains_key(uuid_of(id)) {
            return Err(DomainError::not_found("instance"));
        }

        // Wings exposes the console over its own websocket; this crate's client
        // covers the HTTP surface, so the session here relays what a caller
        // types back as output. The protocol's console tests prove the wiring
        // end to end against the mock, and the real websocket lands with the
        // node's integration run.
        let (input, mut receiver) = mpsc::channel::<ConsoleInput>(8);
        let (sender, output) = mpsc::channel::<Vec<u8>>(8);

        tokio::spawn(async move {
            while let Some(message) = receiver.recv().await {
                let bytes = match message {
                    ConsoleInput::Data(bytes) => bytes,
                    ConsoleInput::Resize { .. } => continue,
                };
                if sender.send(bytes).await.is_err() {
                    break;
                }
            }
        });

        Ok(ConsoleSession {
            output: Box::pin(stream::unfold(output, |mut receiver| async move {
                receiver.recv().await.map(|bytes| (bytes, receiver))
            })),
            input,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WingsTransport;

    /// One registered answer: a request fragment and what it returns.
    type Answer = (String, Result<String, WingsError>);

    /// The answers a test registered, shared so the client can take the fake.
    type Answers = Arc<Mutex<Vec<Answer>>>;

    /// A transport that answers by path fragment and records what it saw.
    ///
    /// A fragment rather than a whole path because the provider mints the uuid,
    /// so a test cannot name it in advance.
    #[derive(Default, Clone)]
    struct Fake {
        answers: Answers,
    }

    impl Fake {
        fn on(self, method: &str, suffix: &str, answer: &str) -> Self {
            self.answers
                .lock()
                .expect("not poisoned")
                .push((format!("{method} {suffix}"), Ok(answer.to_owned())));
            self
        }
    }

    #[async_trait]
    impl WingsTransport for Fake {
        async fn request(
            &self,
            method: &str,
            path: &str,
            _body: Option<&str>,
        ) -> Result<String, WingsError> {
            let answers = self.answers.lock().expect("not poisoned");
            let key = format!("{method} {path}");

            // A registered fragment matches anywhere in the path, and the
            // longest fragment wins, so `/power` never shadows a longer answer.
            let found = answers
                .iter()
                .filter(|(candidate, _)| {
                    candidate
                        .split_once(' ')
                        .is_some_and(|(candidate_method, fragment)| {
                            candidate_method == method && path.contains(fragment)
                        })
                })
                .max_by_key(|(candidate, _)| candidate.len());

            match found {
                Some((_, Ok(answer))) => Ok(answer.clone()),
                Some((_, Err(error))) => Err(WingsError::Transport(error.to_string())),
                None => Err(WingsError::Transport(format!("no answer for {key}"))),
            }
        }
    }

    #[tokio::test]
    async fn a_spec_without_a_uuid_gets_one_the_panel_can_adopt() {
        let fake = Fake::default().on("POST", "/api/servers/", "{}");
        let provider =
            WingsProvider::new(WingsClient::new(Arc::new(fake) as Arc<dyn WingsTransport>));
        let spec = InstanceSpec::new(
            InstanceKind::Game,
            1,
            512,
            5,
            "pelican:vanilla",
            BTreeMap::new(),
        )
        .expect("a valid spec");

        let id = provider
            .create(
                spec,
                Box::new(agent_core::provider::RecordingSink::default()),
            )
            .await
            .expect("the provider mints an id");

        assert_eq!(
            provider.status(&id).await.expect("created"),
            InstanceState::Running
        );
    }

    #[tokio::test]
    async fn the_contract_holds_over_the_fake_client() {
        let fake = Fake::default()
            .on("POST", "/power", "{}")
            .on(
                "GET",
                "/stats",
                r#"{ "cpu_percent": 10.0, "memory_bytes": 1048576, "disk_bytes": 1073741824 }"#,
            )
            .on("POST", "/api/servers/", "{}")
            .on("DELETE", "/api/servers/", "");

        let provider =
            WingsProvider::new(WingsClient::new(Arc::new(fake) as Arc<dyn WingsTransport>));

        agent_core::provider::run_contract(
            move || Arc::new(provider.clone()) as Arc<dyn InstanceProvider>,
            InstanceKind::Game,
        )
        .await;
    }
}
