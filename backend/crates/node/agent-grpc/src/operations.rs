//! The mutation gate: operation contexts, payload digests, and outcome replay.
//!
//! Every mutating RPC passes through [`Mutation`] and the service's gate. The
//! gate validates the operation context, computes a deterministic digest of the
//! request with the context cleared, asks the ledger whether to proceed, and
//! records the terminal outcome so a retry with the same payload replays it.
//!
//! Status mapping for ledger decisions:
//!
//! - expired deadline -> `DEADLINE_EXCEEDED`
//! - changed payload under a seen id -> `ALREADY_EXISTS` (panel `Conflict`)
//! - duplicate while still in flight -> `FAILED_PRECONDITION` (panel `Conflict`)
//! - malformed or missing operation context -> `INVALID_ARGUMENT`
//! - storage failure -> `INTERNAL`

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use agent_core::{
    Begin, OperationContext, OperationDeadline, OperationError, OperationId, OperationLedger,
    OperationOutcome, payload_digest,
};
use futures::Stream;
use leaf_kernel::clock::Clock;
use leaf_proto::agent::v1;

/// A boxed server stream of protocol messages.
pub(crate) type MutationStream<T> = Pin<Box<dyn Stream<Item = Result<T, tonic::Status>> + Send>>;

/// A mutating request: it carries an operation context and a payload that can
/// be encoded deterministically once the context is cleared.
pub(crate) trait Mutation: prost::Message + Clone + Send + 'static {
    /// The operation context the request carries, when any.
    fn operation(&self) -> Option<&v1::OperationContext>;

    /// Clear the operation context before digesting the payload.
    fn clear_operation(&mut self);
}

macro_rules! mutation_requests {
    ($($request:ty),+ $(,)?) => {
        $(
            impl Mutation for $request {
                fn operation(&self) -> Option<&v1::OperationContext> {
                    self.operation.as_ref()
                }

                fn clear_operation(&mut self) {
                    self.operation = None;
                }
            }
        )+
    };
}

mutation_requests!(
    v1::UpdateNodeConfigRequest,
    v1::CreateInstanceRequest,
    v1::DeleteInstanceRequest,
    v1::PowerInstanceRequest,
    v1::DownloadMediaRequest,
    v1::DeleteMediaRequest,
    v1::CreateTemplateRequest,
    v1::AttachIsoRequest,
    v1::DetachIsoRequest,
    v1::CreateVolumeRequest,
    v1::DeleteVolumeRequest,
    v1::ResizeVolumeRequest,
    v1::ResizeDiskRequest,
    v1::RemoveOrphanedDiskRequest,
    v1::RebuildRequest,
    v1::CloneRequest,
    v1::RescueRequest,
    v1::DisableRescueRequest,
    v1::ResizeRequest,
    v1::MigrateRequest,
    v1::MigrateDiskRequest,
    v1::CancelTransferRequest,
    v1::ExportInstanceRequest,
    v1::ImportInstanceRequest,
    v1::SetHostnameRequest,
    v1::SetRootPasswordRequest,
    v1::RestoreBackupRequest,
    v1::UpdateInstanceConfigRequest,
    v1::RunInstallScriptRequest,
    v1::SetInstanceSuspendedRequest,
    v1::ApplyFirewallRequest,
    v1::RemoveFirewallRequest,
    v1::AddDynamicMappingRequest,
    v1::RemoveDynamicMappingRequest,
    v1::ConfigureVpcSubnetRequest,
    v1::ConfigureVpcTunnelRequest,
    v1::RebuildDhcpRequest,
    v1::ApplySpeedCapsRequest,
    v1::OpenVncRequest,
    v1::SetVncPasswordRequest,
    v1::AttachPassthroughDeviceRequest,
    v1::DetachPassthroughDeviceRequest,
    v1::ExecInstanceRequest,
    v1::WriteFileRequest,
    v1::CreateDirectoryRequest,
    v1::RenameFileRequest,
    v1::CopyFileRequest,
    v1::DeleteFilesRequest,
    v1::ChmodFileRequest,
    v1::CompressFilesRequest,
    v1::DecompressFileRequest,
    v1::PullFileRequest,
    v1::UploadFileRequest,
    v1::CreateBackupRequest,
    v1::DeleteBackupRequest,
);

/// What the gate decided for one request.
pub(crate) enum MutationStart {
    /// The request may run under this operation id.
    Proceed(OperationId),
    /// The request already completed; return the recorded outcome.
    Replay(OperationOutcome),
}

/// Validate a request's operation context.
pub(crate) fn operation_context(
    context: Option<&v1::OperationContext>,
) -> Result<OperationContext, tonic::Status> {
    let context = context.ok_or_else(|| {
        tonic::Status::invalid_argument("a mutating request needs an operation context")
    })?;
    let id = OperationId::parse(context.operation_id.clone())
        .map_err(|error| tonic::Status::invalid_argument(error.to_string()))?;
    let deadline = OperationDeadline::from_unix_ms(context.deadline_unix_ms)
        .map_err(|error| tonic::Status::invalid_argument(error.to_string()))?;
    Ok(OperationContext::new(id, deadline))
}

/// The digest of a request's payload, with its operation context cleared.
///
/// The protocol maps are ordered, so prost encodes the same request into the
/// same bytes on every retry.
pub(crate) fn request_digest<M: Mutation>(request: &M) -> [u8; 32] {
    let mut payload = request.clone();
    payload.clear_operation();
    payload_digest(&payload.encode_to_vec())
}

/// Map a ledger failure to the gRPC status the panel receives.
pub(crate) fn status_from_operation_error(error: &OperationError) -> tonic::Status {
    match error {
        OperationError::Expired => {
            tonic::Status::deadline_exceeded("the operation deadline has passed")
        }
        OperationError::PayloadConflict => tonic::Status::already_exists(
            "the operation id was already used with a different payload",
        ),
        OperationError::InProgress => {
            tonic::Status::failed_precondition("the operation is still in progress")
        }
        OperationError::Invalid(message) => tonic::Status::invalid_argument(message.clone()),
        OperationError::Storage(message) => tonic::Status::internal(message.clone()),
    }
}

/// Encode a gRPC failure into the recorded outcome text.
///
/// The status code rides on the first line so a replay returns the same status
/// kind the original call produced.
pub(crate) fn encode_failure(status: &tonic::Status) -> String {
    format!("{}\n{}", i32::from(status.code()), status.message())
}

/// Decode a recorded failure back into the gRPC status.
pub(crate) fn decode_failure(message: &str) -> tonic::Status {
    match message.split_once('\n') {
        Some((code, text)) => match code.parse::<i32>() {
            Ok(code) => tonic::Status::new(tonic::Code::from_i32(code), text.to_owned()),
            Err(_) => tonic::Status::internal(message.to_owned()),
        },
        None => tonic::Status::internal(message.to_owned()),
    }
}

/// Decode a recorded unary outcome, or rebuild the recorded failure.
pub(crate) fn replay_response<R>(outcome: OperationOutcome) -> Result<R, tonic::Status>
where
    R: prost::Message + Default,
{
    match outcome {
        OperationOutcome::Succeeded { response } => {
            R::decode(response.as_slice()).map_err(|error| {
                tonic::Status::internal(format!(
                    "the recorded operation response is unreadable: {error}"
                ))
            })
        }
        OperationOutcome::Failed { message } => Err(decode_failure(&message)),
    }
}

/// Rebuild a recorded streaming outcome as a single terminal message.
pub(crate) fn replay_stream<R>(
    outcome: OperationOutcome,
) -> Result<MutationStream<R>, tonic::Status>
where
    R: prost::Message + Default + 'static,
{
    let terminal = replay_response::<R>(outcome)?;
    Ok(Box::pin(futures::stream::once(async move { Ok(terminal) })))
}

/// Records the terminal outcome of a streaming mutation when it finishes.
#[derive(Clone)]
pub(crate) struct MutationRecorder {
    ledger: Arc<OperationLedger>,
    clock: Arc<dyn Clock>,
    id: OperationId,
}

impl MutationRecorder {
    /// Build a recorder for an operation that was begun.
    pub(crate) fn new(
        ledger: Arc<OperationLedger>,
        clock: Arc<dyn Clock>,
        id: OperationId,
    ) -> Self {
        Self { ledger, clock, id }
    }

    /// Record a terminal stream message as the operation's outcome.
    pub(crate) fn succeed<R: prost::Message>(&self, terminal: &R) {
        self.record(OperationOutcome::Succeeded {
            response: terminal.encode_to_vec(),
        });
    }

    /// Record a synchronous failure that prevented the stream from opening.
    pub(crate) fn fail(&self, status: &tonic::Status) {
        self.record(OperationOutcome::Failed {
            message: encode_failure(status),
        });
    }

    fn record(&self, outcome: OperationOutcome) {
        if let Err(error) = self.ledger.complete(&self.id, outcome, self.clock.now()) {
            tracing::error!(
                %error,
                operation_id = %self.id,
                "recording the operation outcome failed"
            );
        }
    }
}

/// Begin a mutation through the ledger, validating the operation context.
pub(crate) fn begin_mutation<M: Mutation>(
    ledger: &OperationLedger,
    clock: &dyn Clock,
    request: &M,
) -> Result<MutationStart, tonic::Status> {
    let context = operation_context(request.operation())?;
    let digest = request_digest(request);
    let decision = ledger
        .begin(&context, digest, clock.now())
        .map_err(|error| status_from_operation_error(&error))?;
    match decision {
        Begin::Proceed => Ok(MutationStart::Proceed(context.id().clone())),
        Begin::Replay(outcome) => Ok(MutationStart::Replay(outcome)),
    }
}

/// Run a unary mutation through the gate.
pub(crate) async fn run_unary<M, R, F, Fut>(
    ledger: &OperationLedger,
    clock: &Arc<dyn Clock>,
    request: M,
    work: F,
) -> Result<tonic::Response<R>, tonic::Status>
where
    M: Mutation,
    R: prost::Message + Default,
    F: FnOnce(M) -> Fut,
    Fut: Future<Output = Result<R, tonic::Status>>,
{
    let id = match begin_mutation(ledger, clock.as_ref(), &request)? {
        MutationStart::Replay(outcome) => {
            return replay_response(outcome).map(tonic::Response::new);
        }
        MutationStart::Proceed(id) => id,
    };

    match work(request).await {
        Ok(response) => {
            let recorded = OperationOutcome::Succeeded {
                response: response.encode_to_vec(),
            };
            ledger
                .complete(&id, recorded, clock.now())
                .map_err(|error| status_from_operation_error(&error))?;
            Ok(tonic::Response::new(response))
        }
        Err(status) => {
            let recorded = OperationOutcome::Failed {
                message: encode_failure(&status),
            };
            ledger
                .complete(&id, recorded, clock.now())
                .map_err(|error| status_from_operation_error(&error))?;
            Err(status)
        }
    }
}

/// Run a server-streaming mutation through the gate.
///
/// The stream's terminal message is recorded when the work finishes, so a
/// retry replays that terminal message without repeating the work.
pub(crate) async fn run_stream<M, R, S, F, Fut>(
    ledger: &Arc<OperationLedger>,
    clock: &Arc<dyn Clock>,
    request: M,
    work: F,
) -> Result<tonic::Response<MutationStream<R>>, tonic::Status>
where
    M: Mutation,
    R: prost::Message + Default + 'static,
    S: Stream<Item = Result<R, tonic::Status>> + Send + 'static,
    F: FnOnce(M, MutationRecorder) -> Fut,
    Fut: Future<Output = Result<S, tonic::Status>>,
{
    let recorder = match begin_mutation(ledger, clock.as_ref(), &request)? {
        MutationStart::Replay(outcome) => {
            return replay_stream::<R>(outcome).map(tonic::Response::new);
        }
        MutationStart::Proceed(id) => {
            MutationRecorder::new(Arc::clone(ledger), Arc::clone(clock), id)
        }
    };

    match work(request, recorder.clone()).await {
        Ok(stream) => Ok(tonic::Response::new(Box::pin(stream))),
        Err(status) => {
            recorder.fail(&status);
            Err(status)
        }
    }
}
