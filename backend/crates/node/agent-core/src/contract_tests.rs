//! The provider contract, run against every implementation in this crate.
//!
//! `run_contract` is the same suite real providers run, so the mock and the fake
//! cannot drift from the port without failing here.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::backups::{BackupProvider, run_backup_contract};
use crate::console::run_console_contract;
use crate::files::{FileError, FileProvider, RootPath, run_file_contract};
use crate::lifecycle::run_lifecycle_contract;
use crate::media::run_media_contract;
use crate::mock::MockProvider;
use crate::network::run_network_contract;
use crate::operations::{
    FileOperationStore, InMemoryOperationStore, OperationLedger, run_operation_ledger_contract,
};
use crate::passthrough::run_passthrough_contract;
use crate::provider::{
    ExternalId, InstanceProvider, ProgressSink, RecordingSink, run_contract, spec,
};
use crate::storage::run_storage_contract;
use crate::testing::FakeProvider;
use crate::{InstanceKind, InstanceSpec, InstanceState, PowerAction, ProviderRegistry};
use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use tokio::sync::Mutex;

#[tokio::test]
async fn mock_provider_honours_every_capability_contract() {
    run_media_contract(|| {
        let provider: Arc<dyn crate::MediaProvider> = Arc::new(MockProvider::every_kind());
        provider
    })
    .await;
    run_storage_contract(|| {
        let provider: Arc<dyn crate::StorageProvider> = Arc::new(MockProvider::every_kind());
        provider
    })
    .await;
    run_lifecycle_contract(|| {
        let provider: Arc<dyn crate::LifecycleProvider> = Arc::new(MockProvider::every_kind());
        provider
    })
    .await;
    run_network_contract(|| {
        let provider: Arc<dyn crate::NetworkProvider> = Arc::new(MockProvider::every_kind());
        provider
    })
    .await;
    run_console_contract(|| {
        let provider: Arc<dyn crate::ConsoleProvider> = Arc::new(MockProvider::every_kind());
        provider
    })
    .await;
    run_passthrough_contract(|| {
        let provider: Arc<dyn crate::PassthroughProvider> = Arc::new(MockProvider::every_kind());
        provider
    })
    .await;
}

#[test]
fn in_memory_operation_ledger_honours_the_contract() {
    let store = Arc::new(InMemoryOperationStore::new());
    run_operation_ledger_contract(move || {
        Arc::new(OperationLedger::with_store(store.clone()).expect("the in-memory store loads"))
    });
}

#[test]
fn file_operation_ledger_honours_the_contract() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let path = directory.path().join("operations.json");
    run_operation_ledger_contract(move || {
        Arc::new(
            OperationLedger::with_store(Arc::new(
                FileOperationStore::open(&path).expect("the file store opens"),
            ))
            .expect("the file store loads"),
        )
    });
}

#[tokio::test]
async fn an_unsupported_provider_answers_unsupported() {
    run_media_contract(|| {
        let provider: Arc<dyn crate::MediaProvider> =
            Arc::new(FakeProvider::serving(&[InstanceKind::Vm]));
        provider
    })
    .await;
    run_storage_contract(|| {
        let provider: Arc<dyn crate::StorageProvider> =
            Arc::new(FakeProvider::serving(&[InstanceKind::Vm]));
        provider
    })
    .await;
    run_lifecycle_contract(|| {
        let provider: Arc<dyn crate::LifecycleProvider> =
            Arc::new(FakeProvider::serving(&[InstanceKind::Vm]));
        provider
    })
    .await;
    run_network_contract(|| {
        let provider: Arc<dyn crate::NetworkProvider> =
            Arc::new(FakeProvider::serving(&[InstanceKind::Vm]));
        provider
    })
    .await;
    run_console_contract(|| {
        let provider: Arc<dyn crate::ConsoleProvider> =
            Arc::new(FakeProvider::serving(&[InstanceKind::Vm]));
        provider
    })
    .await;
    run_passthrough_contract(|| {
        let provider: Arc<dyn crate::PassthroughProvider> =
            Arc::new(FakeProvider::serving(&[InstanceKind::Vm]));
        provider
    })
    .await;
}

#[tokio::test]
async fn fake_provider_honours_the_contract() {
    run_contract(
        || Arc::new(FakeProvider::serving(&[InstanceKind::Game])),
        InstanceKind::Game,
    )
    .await;
}

#[tokio::test]
async fn mock_provider_honours_the_contract() {
    run_contract(
        || Arc::new(MockProvider::serving(&[InstanceKind::Game])),
        InstanceKind::Game,
    )
    .await;
}

#[tokio::test]
async fn mock_provider_streams_progress_and_ends_in_success() {
    let provider = MockProvider::every_kind();
    let recorder = Arc::new(Mutex::new(RecordingSink::default()));

    let created = provider
        .create(
            spec(InstanceKind::Container),
            Box::new(Recorder(Arc::clone(&recorder))),
        )
        .await
        .expect("the mock serves containers");

    let seen = recorder.lock().await;

    assert!(!seen.steps().is_empty(), "the mock reports progress");
    match seen.outcome() {
        Some(Ok(reported)) => assert_eq!(reported, &created),
        Some(Err(error)) => panic!("the mock failed to create: {error}"),
        None => panic!("the mock never reported an outcome"),
    }
}

#[tokio::test]
async fn mock_provider_refuses_a_kind_it_does_not_serve() {
    let provider = MockProvider::serving(&[InstanceKind::Vm]);

    let error = provider
        .create(spec(InstanceKind::Game), Box::new(RecordingSink::default()))
        .await
        .expect_err("the mock serves VMs only");

    assert!(error.to_string().contains("game"), "{error}");
}

#[tokio::test]
async fn mock_provider_rejects_stopping_a_stopped_instance() {
    let provider = MockProvider::every_kind();
    let id = provider
        .create(
            spec(InstanceKind::Container),
            Box::new(RecordingSink::default()),
        )
        .await
        .expect("the mock serves containers");

    provider
        .power(&id, PowerAction::Stop)
        .await
        .expect("a running instance stops");
    assert_eq!(
        provider.status(&id).await.expect("the instance"),
        InstanceState::Stopped
    );

    let error = provider
        .power(&id, PowerAction::Stop)
        .await
        .expect_err("a stopped instance cannot stop again");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

#[tokio::test]
async fn mock_console_echoes_a_terminal_ready_newline() {
    use futures::StreamExt;

    let provider = MockProvider::every_kind();
    let id = provider
        .create(
            spec(InstanceKind::Container),
            Box::new(RecordingSink::default()),
        )
        .await
        .expect("the mock serves containers");

    let mut session = provider.console(&id).await.expect("a console session");
    session
        .input
        .send(crate::ConsoleInput::Data(b"help\r".to_vec()))
        .await
        .expect("the session is open");

    let output = session
        .output
        .next()
        .await
        .expect("the mock echoes what was sent");

    // A browser terminal needs CRLF: a bare CR returns the cursor to column
    // zero, so the next line overwrites the one before it.
    assert_eq!(output, b"help\r\n");
}

#[tokio::test]
async fn the_registry_dispatches_between_two_providers() {
    let mut registry = ProviderRegistry::new();
    registry
        .register(Arc::new(MockProvider::serving(&[InstanceKind::Container])))
        .expect("a free kind");
    registry
        .register(Arc::new(FakeProvider::serving(&[InstanceKind::Game])))
        .expect("a free kind");

    assert_eq!(
        registry.kinds(),
        [InstanceKind::Container, InstanceKind::Game]
    );
    assert!(registry.for_kind(InstanceKind::Vm).is_err());
}

#[tokio::test]
async fn a_spec_reaches_the_mock_with_its_resources_intact() {
    let provider = MockProvider::every_kind();
    let created = provider
        .create(
            InstanceSpec::new(InstanceKind::Vm, 2, 2048, 10, "alpine", BTreeMap::new())
                .expect("a valid spec"),
            Box::new(RecordingSink::default()),
        )
        .await
        .expect("the mock serves VMs");

    let stats = provider.stats(&created).await.expect("the new instance");

    assert_eq!(stats.memory_limit_mb, 2048);
    assert!(provider.kinds().contains(&InstanceKind::Vm));
}

#[tokio::test]
async fn mock_provider_honours_the_file_and_backup_contracts() {
    run_file_contract(
        || {
            let provider = Arc::new(MockProvider::every_kind());
            let instance: Arc<dyn InstanceProvider> = provider.clone();
            let files: Arc<dyn FileProvider> = provider;
            (instance, files)
        },
        InstanceKind::Container,
    )
    .await;
    run_backup_contract(
        || {
            let provider = Arc::new(MockProvider::every_kind());
            let instance: Arc<dyn InstanceProvider> = provider.clone();
            let backups: Arc<dyn BackupProvider> = provider;
            (instance, backups)
        },
        InstanceKind::Container,
    )
    .await;
}

#[tokio::test]
async fn an_unsupported_provider_answers_unsupported_for_files_and_backups() {
    run_file_contract(
        || {
            let provider = Arc::new(FakeProvider::serving(&[InstanceKind::Vm]));
            let instance: Arc<dyn InstanceProvider> = provider.clone();
            let files: Arc<dyn FileProvider> = provider;
            (instance, files)
        },
        InstanceKind::Vm,
    )
    .await;
    run_backup_contract(
        || {
            let provider = Arc::new(FakeProvider::serving(&[InstanceKind::Vm]));
            let instance: Arc<dyn InstanceProvider> = provider.clone();
            let backups: Arc<dyn BackupProvider> = provider;
            (instance, backups)
        },
        InstanceKind::Vm,
    )
    .await;
}

#[tokio::test]
async fn mock_provider_refuses_writing_a_protected_file() {
    let provider = Arc::new(MockProvider::every_kind());
    let instance: Arc<dyn InstanceProvider> = provider.clone();
    let files: Arc<dyn FileProvider> = provider.clone();
    let id = instance
        .create(
            spec(InstanceKind::Container),
            Box::new(RecordingSink::default()),
        )
        .await
        .expect("the mock creates a container");
    let path = RootPath::parse("/protected.txt").expect("a valid path");
    files
        .write_file(&id, &path, b"before")
        .await
        .expect("writing the file first");
    provider.mark_not_editable(&id, &path);

    let error = files
        .write_file(&id, &path, b"after")
        .await
        .expect_err("a protected file is not editable");
    assert!(matches!(error, FileError::NotEditable(_)), "{error}");

    let read = files
        .read_file(&id, &path, 1024)
        .await
        .expect("the protected file stays readable");
    assert_eq!(read.content, b"before");
    assert!(!read.entry.editable);
}
/// Forwards every call to a shared recorder, so the test can read it afterwards.
struct Recorder(Arc<Mutex<RecordingSink>>);

#[async_trait]
impl ProgressSink for Recorder {
    async fn step(&mut self, message: &str, percent: Option<u32>) {
        self.0.lock().await.step(message, percent).await;
    }

    async fn succeeded(&mut self, id: &ExternalId) {
        self.0.lock().await.succeeded(id).await;
    }

    async fn failed(&mut self, error: &DomainError) {
        self.0.lock().await.failed(error).await;
    }
}
