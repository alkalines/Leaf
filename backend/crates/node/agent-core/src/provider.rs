//! The provider port and its contract suite.
//!
//! A provider is one unit: it creates, removes, powers, reports and attaches a
//! console to the instances of the kinds it declares. `MockProvider`, Incus and
//! Wings all pass the same suite, so the agent's service layer never learns
//! which one it is talking to.

use std::sync::Arc;

use async_trait::async_trait;
use futures::stream::BoxStream;
use leaf_kernel::error::DomainError;

use crate::capabilities::CapabilityOperation;
use crate::kind::InstanceKind;
use crate::spec::InstanceSpec;
use crate::state::InstanceState;
use crate::stats::InstanceStats;

/// The identifier a provider assigns to an instance it created.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExternalId(String);

impl ExternalId {
    /// Wrap a provider-side identifier.
    #[must_use]
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// The identifier as the provider wrote it.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for ExternalId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// Where a provider reports provisioning progress.
///
/// Providers push steps as they happen and finish with success or failure; the
/// sink is what the service layer turns into the protocol's progress stream.
#[async_trait]
pub trait ProgressSink: Send {
    /// One step of the run. `percent` is absent while the provider cannot
    /// estimate.
    async fn step(&mut self, message: &str, percent: Option<u32>);

    /// The run finished; the instance exists under this identifier.
    async fn succeeded(&mut self, id: &ExternalId);

    /// The run failed and the instance does not exist.
    async fn failed(&mut self, error: &DomainError);
}

/// A power operation a caller may request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerAction {
    /// Power the instance on.
    Start,
    /// Power the instance off, waiting for a graceful shutdown.
    Stop,
    /// Power the instance off and on again.
    Restart,
    /// Power the instance off immediately, without a graceful shutdown.
    ForceStop,
}

/// A live console attached to an instance.
///
/// Input flows in through `send`, output comes out of `output`; dropping the
/// session detaches it without touching the instance.
pub struct ConsoleSession {
    /// What the instance prints.
    pub output: BoxStream<'static, Vec<u8>>,
    /// Where caller input goes.
    pub input: tokio::sync::mpsc::Sender<ConsoleInput>,
}

/// One message the console accepts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsoleInput {
    /// Bytes typed by the user.
    Data(Vec<u8>),
    /// A new terminal size.
    Resize {
        /// Columns.
        columns: u32,
        /// Rows.
        rows: u32,
    },
}

/// Everything an agent can ask of an instance backend.
#[async_trait]
pub trait InstanceProvider: Send + Sync {
    /// The kinds this provider serves. The registry dispatches on it.
    fn kinds(&self) -> &[InstanceKind];

    /// The capability operations this provider declares it serves for its
    /// kinds.
    ///
    /// The registry intersects the declaration with the handlers the provider
    /// implements. Providers that serve capability traits override this; the
    /// default covers the operations every `InstanceProvider` serves.
    fn declared_operations(&self) -> Vec<CapabilityOperation> {
        CapabilityOperation::base_operations().to_vec()
    }

    /// Provision an instance, reporting progress as it goes.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError`] when the provider cannot start or finish the run.
    /// A failure after progress was reported reaches the caller through
    /// [`ProgressSink::failed`] instead.
    async fn create(
        &self,
        spec: InstanceSpec,
        progress: Box<dyn ProgressSink>,
    ) -> Result<ExternalId, DomainError>;

    /// Remove an instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the provider does not know the id.
    async fn delete(&self, id: &ExternalId) -> Result<(), DomainError>;

    /// Apply a power action.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown id and
    /// [`DomainError::Conflict`] for an action the current state forbids.
    async fn power(&self, id: &ExternalId, action: PowerAction) -> Result<(), DomainError>;

    /// Read the current state.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the provider does not know the id.
    async fn status(&self, id: &ExternalId) -> Result<InstanceState, DomainError>;

    /// Read the instance's resource usage once.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the provider does not know the id.
    async fn stats(&self, id: &ExternalId) -> Result<InstanceStats, DomainError>;

    /// Attach a console.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the provider does not know the id.
    async fn console(&self, id: &ExternalId) -> Result<ConsoleSession, DomainError>;

    /// Drain daemon activity records buffered since the last call.
    fn drain_activity(&self) -> Vec<ActivityRecord> {
        Vec::new()
    }
}

/// One daemon activity record buffered by a provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivityRecord {
    /// The user id that performed the action, when known.
    pub user: Option<String>,
    /// The server id the event concerns.
    pub server: Option<String>,
    /// The event name.
    pub event: String,
    /// Event-specific metadata encoded as JSON.
    pub metadata_json: String,
    /// The client address, when reported.
    pub ip: Option<String>,
    /// The reported timestamp.
    pub timestamp: Option<String>,
}

/// Run the [`InstanceProvider`] contract against one implementation.
///
/// `build` hands out a provider serving `kind`; the suite creates instances of
/// that kind only, because a provider legitimately refuses the others.
pub async fn run_contract(build: impl FnOnce() -> Arc<dyn InstanceProvider>, kind: InstanceKind) {
    let provider = build();

    let id = creates_and_reports_running(provider.as_ref(), kind).await;
    reports_stats(provider.as_ref(), &id).await;
    echoes_console_input(provider.as_ref(), &id).await;
    powers_off_and_on(provider.as_ref(), &id).await;
    deletes(provider.as_ref(), &id).await;
    rejects_an_unknown_id(provider.as_ref()).await;
}

/// A spec the suite creates with.
///
/// # Panics
///
/// Panics only if this crate's own `InstanceSpec` validation changes underneath
/// the suite; the values here are valid.
#[must_use]
pub fn spec(kind: InstanceKind) -> InstanceSpec {
    InstanceSpec::new(
        kind,
        1,
        512,
        5,
        "test-image",
        std::collections::BTreeMap::new(),
    )
    .unwrap_or_else(|error| panic!("the suite only builds valid specs: {error}"))
}

async fn creates_and_reports_running(
    provider: &dyn InstanceProvider,
    kind: InstanceKind,
) -> ExternalId {
    let mut progress = RecordingSink::default();
    let id = provider
        .create(spec(kind), Box::new(std::mem::take(&mut progress)))
        .await
        .expect("the provider creates an instance of a kind it serves");

    assert_eq!(
        provider.status(&id).await.expect("the new instance"),
        InstanceState::Running
    );

    id
}

async fn reports_stats(provider: &dyn InstanceProvider, id: &ExternalId) {
    let stats = provider.stats(id).await.expect("the created instance");

    assert_eq!(stats.provider_id, id.as_str());
    assert!(stats.memory_limit_mb > 0);
}

async fn echoes_console_input(provider: &dyn InstanceProvider, id: &ExternalId) {
    use futures::StreamExt;

    let mut session = provider.console(id).await.expect("the created instance");
    session
        .input
        .send(ConsoleInput::Data(b"hello\n".to_vec()))
        .await
        .expect("the session is open");

    // A provider may replay buffered history before live output, so read the
    // chunks until the echoed line arrives.
    let expected = normalise_echo(b"hello\r\n");
    let mut seen = Vec::new();
    for _ in 0..8 {
        let output = session
            .output
            .next()
            .await
            .expect("the provider echoes what was sent");
        if normalise_echo(&output) == expected {
            return;
        }
        seen.push(String::from_utf8_lossy(&output).into_owned());
    }
    panic!("the provider did not echo the input; saw {seen:?}");
}

/// Normalise a terminal chunk's line endings so LF, CR, and CRLF compare equal.
fn normalise_echo(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .replace("\r\n", "\n")
        .replace('\r', "\n")
}

async fn powers_off_and_on(provider: &dyn InstanceProvider, id: &ExternalId) {
    provider
        .power(id, PowerAction::Stop)
        .await
        .expect("the instance is running");
    assert_eq!(
        provider.status(id).await.expect("the created instance"),
        InstanceState::Stopped
    );

    provider
        .power(id, PowerAction::Start)
        .await
        .expect("the instance is stopped");
    assert_eq!(
        provider.status(id).await.expect("the created instance"),
        InstanceState::Running
    );

    provider
        .power(id, PowerAction::ForceStop)
        .await
        .expect("the instance is running");
    assert_eq!(
        provider.status(id).await.expect("the created instance"),
        InstanceState::Stopped
    );
}

async fn deletes(provider: &dyn InstanceProvider, id: &ExternalId) {
    provider.delete(id).await.expect("the instance exists");

    let error = provider.status(id).await.expect_err("the instance is gone");

    assert!(matches!(error, DomainError::NotFound { .. }), "{error}");
}

async fn rejects_an_unknown_id(provider: &dyn InstanceProvider) {
    let unknown = ExternalId::new("no-such-instance");

    let error = provider
        .status(&unknown)
        .await
        .expect_err("the provider never created it");

    assert!(matches!(error, DomainError::NotFound { .. }), "{error}");
}

/// Records what a provider reported, for the suite's own assertions.
#[derive(Debug, Default)]
pub struct RecordingSink {
    steps: Vec<(String, Option<u32>)>,
    outcome: Option<Result<ExternalId, String>>,
}

impl RecordingSink {
    /// The steps reported so far.
    #[must_use]
    pub fn steps(&self) -> &[(String, Option<u32>)] {
        &self.steps
    }

    /// How the run ended, once it did.
    #[must_use]
    pub fn outcome(&self) -> Option<&Result<ExternalId, String>> {
        self.outcome.as_ref()
    }
}

#[async_trait]
impl ProgressSink for RecordingSink {
    async fn step(&mut self, message: &str, percent: Option<u32>) {
        self.steps.push((message.to_owned(), percent));
    }

    async fn succeeded(&mut self, id: &ExternalId) {
        self.outcome = Some(Ok(id.clone()));
    }

    async fn failed(&mut self, error: &DomainError) {
        self.outcome = Some(Err(error.to_string()));
    }
}
