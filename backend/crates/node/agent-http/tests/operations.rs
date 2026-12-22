mod common;

use std::sync::Arc;

use agent_api::{ActionResponse, ErrorCode, Operation, OperationHandle, OperationOutcome};
use agent_core::provider::{
    ConsoleSession, ExternalId, InstanceProvider, PowerAction, ProgressSink,
};
use agent_core::{InstanceKind, InstanceSpec, InstanceState, InstanceStats, ProviderRegistry};
use agent_http::{ActionServer, operations::OperationRegistry};
use async_trait::async_trait;
use leaf_kernel::clock::FixedClock;
use leaf_kernel::error::DomainError;
use serde_json::{Value, json};

struct ImmediateProvider {
    fail: Option<String>,
}

impl ImmediateProvider {
    fn succeeding() -> Self {
        Self { fail: None }
    }

    fn failing(reason: &str) -> Self {
        Self {
            fail: Some(reason.to_owned()),
        }
    }
}

#[async_trait]
impl InstanceProvider for ImmediateProvider {
    fn kinds(&self) -> &[InstanceKind] {
        &[InstanceKind::Game]
    }

    async fn create(
        &self,
        _spec: InstanceSpec,
        mut progress: Box<dyn ProgressSink>,
    ) -> Result<ExternalId, DomainError> {
        progress.step("creating the server", Some(50)).await;
        if let Some(reason) = &self.fail {
            let error = DomainError::unavailable(reason.clone());
            progress.failed(&error).await;
            return Err(error);
        }
        let id = ExternalId::new("op-instance-1");
        progress.succeeded(&id).await;
        Ok(id)
    }

    async fn delete(&self, _id: &ExternalId) -> Result<(), DomainError> {
        Err(DomainError::not_found("instance"))
    }

    async fn power(&self, _id: &ExternalId, _action: PowerAction) -> Result<(), DomainError> {
        Err(DomainError::not_found("instance"))
    }

    async fn status(&self, _id: &ExternalId) -> Result<InstanceState, DomainError> {
        Err(DomainError::not_found("instance"))
    }

    async fn stats(&self, _id: &ExternalId) -> Result<InstanceStats, DomainError> {
        Err(DomainError::not_found("instance"))
    }

    async fn console(&self, _id: &ExternalId) -> Result<ConsoleSession, DomainError> {
        Err(DomainError::not_found("instance"))
    }
}

fn server_with(provider: Arc<ImmediateProvider>) -> Arc<ActionServer> {
    let mut registry = ProviderRegistry::new();
    registry.register(provider).expect("the provider registers");
    Arc::new(ActionServer::new(
        Arc::new(registry),
        common::identity(),
        Arc::new(common::empty_stats),
        Arc::new(common::TestSystem),
    ))
}

fn create_request() -> Value {
    json!({
        "server_id": "srv-1",
        "spec": {
            "kind": "game",
            "cores": 1,
            "memory_mb": 512,
            "disk_gb": 5,
            "image": "pelican:vanilla",
        },
    })
}

fn handle(response: ActionResponse) -> String {
    let data = response
        .into_result()
        .unwrap_or_else(|error| panic!("expected an operation handle, got {error:?}"));
    serde_json::from_value::<OperationHandle>(data)
        .expect("an operation handle")
        .operation_id
}

async fn wait_for_outcome(server: &Arc<ActionServer>, id: &str) -> Operation {
    for _ in 0..1_000 {
        let response =
            common::call_action(server, "node.operation", json!({ "operation_id": id })).await;
        if let Ok(data) = response.into_result() {
            let operation: Operation = serde_json::from_value(data).expect("an operation");
            if operation.outcome.is_some() {
                return operation;
            }
        }
        tokio::task::yield_now().await;
    }
    panic!("the operation never finished");
}

#[tokio::test]
async fn a_create_answers_a_handle_and_reports_progress_and_success() {
    let server = server_with(Arc::new(ImmediateProvider::succeeding()));

    let id = handle(common::call_action(&server, "instance.create", create_request()).await);
    let operation = wait_for_outcome(&server, &id).await;

    assert!(!operation.steps.is_empty(), "{operation:?}");
    assert_eq!(operation.progress, Some(100));
    match operation.outcome.expect("an outcome") {
        OperationOutcome::Succeeded { data } => {
            assert_eq!(data["provider_id"], "op-instance-1");
        }
        OperationOutcome::Failed { error } => panic!("expected success, got {error:?}"),
    }
}

#[tokio::test]
async fn a_failed_create_reports_the_provider_reason() {
    let server = server_with(Arc::new(ImmediateProvider::failing("wings is down")));

    let id = handle(common::call_action(&server, "instance.create", create_request()).await);
    let operation = wait_for_outcome(&server, &id).await;

    match operation.outcome.expect("an outcome") {
        OperationOutcome::Failed { error } => {
            assert_eq!(error.code(), ErrorCode::Unavailable);
            assert!(error.message().contains("wings is down"), "{error:?}");
        }
        OperationOutcome::Succeeded { data } => panic!("expected failure, got {data}"),
    }
}

#[tokio::test]
async fn an_unknown_operation_id_answers_not_found() {
    let server = server_with(Arc::new(ImmediateProvider::succeeding()));

    let answer = common::call_action(
        &server,
        "node.operation",
        json!({ "operation_id": "op-missing" }),
    )
    .await;

    assert_eq!(
        answer.action_error().expect("a failure").code(),
        ErrorCode::NotFound
    );
}

#[tokio::test]
async fn a_finished_operation_expires() {
    let clock = Arc::new(FixedClock::new(
        "2026-12-22T10:00:00Z".parse().expect("a timestamp"),
    ));
    let operations = Arc::new(OperationRegistry::new(clock.clone(), 1_000));
    let mut registry = ProviderRegistry::new();
    registry
        .register(Arc::new(ImmediateProvider::succeeding()))
        .expect("the provider registers");
    let server = Arc::new(
        ActionServer::new(
            Arc::new(registry),
            common::identity(),
            Arc::new(common::empty_stats),
            Arc::new(common::TestSystem),
        )
        .with_operations(operations),
    );

    let id = handle(common::call_action(&server, "instance.create", create_request()).await);
    wait_for_outcome(&server, &id).await;
    clock.advance(2);

    let answer =
        common::call_action(&server, "node.operation", json!({ "operation_id": id })).await;

    assert_eq!(
        answer.action_error().expect("a failure").code(),
        ErrorCode::NotFound
    );
}
