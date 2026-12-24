//! The action server state, its builder, and the control endpoint router.

use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use agent_api::{ActionRequest, ActionResponse, DataEndpoint, NodeConfig};
use agent_core::reconcile::ConfigReconciler;
use agent_core::status::StatusProvider;
use agent_core::{InstanceFirewallProvider, ProviderRegistry, TicketManager, TransferVerifier};
use axum::Router;
use axum::response::IntoResponse as _;
use leaf_kernel::clock::{Clock, SystemClock};
use tokio::sync::watch;

use crate::operations::OperationRegistry;
use crate::system::{NodeIdentity, NodeStatsSource, NodeSystemSource};
use crate::wings::{GamePortOwnership, WingsCredentials};

/// The node action server.
pub struct ActionServer {
    pub(crate) registry: Arc<ProviderRegistry>,
    pub(crate) identity: NodeIdentity,
    pub(crate) node_stats: Arc<dyn NodeStatsSource>,
    pub(crate) system: Arc<dyn NodeSystemSource>,
    pub(crate) transfers: Option<Arc<TransferVerifier>>,
    pub(crate) firewall: Option<Arc<dyn InstanceFirewallProvider>>,
    pub(crate) status_providers: Vec<Arc<dyn StatusProvider>>,
    pub(crate) reconciler: Option<Arc<dyn ConfigReconciler>>,
    pub(crate) upload_limit_bytes: u64,
    pub(crate) operations: Arc<OperationRegistry>,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) node_config: RwLock<Option<NodeConfig>>,
    pub(crate) tickets: Option<Arc<TicketManager>>,
    pub(crate) wings_config_path: PathBuf,
    pub(crate) wings_credentials: WingsCredentials,
    pub(crate) wings_updates: Option<watch::Sender<String>>,
    pub(crate) container_root: PathBuf,
    pub(crate) game_ports: Option<Arc<dyn GamePortOwnership>>,
    pub(crate) data_endpoint_watch: Option<watch::Sender<Option<DataEndpoint>>>,
    pub(crate) e2ee: Option<Arc<crate::e2ee::NodeE2ee>>,
}

impl ActionServer {
    /// Build the server over a provider registry and the node's host sources.
    #[must_use]
    pub fn new(
        registry: Arc<ProviderRegistry>,
        identity: NodeIdentity,
        node_stats: Arc<dyn NodeStatsSource>,
        system: Arc<dyn NodeSystemSource>,
    ) -> Self {
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        Self {
            registry,
            identity,
            node_stats,
            system,
            transfers: None,
            firewall: None,
            status_providers: Vec::new(),
            reconciler: None,
            upload_limit_bytes: agent_core::DEFAULT_UPLOAD_LIMIT_BYTES,
            operations: Arc::new(OperationRegistry::new(Arc::clone(&clock), 300_000)),
            clock,
            node_config: RwLock::new(None),
            tickets: None,
            wings_config_path: PathBuf::from("/etc/pelican/config.yml"),
            wings_credentials: WingsCredentials::default(),
            wings_updates: None,
            container_root: PathBuf::from("/"),
            game_ports: None,
            data_endpoint_watch: None,
            e2ee: None,
        }
    }

    /// Attach the node's E2EE identity and session state.
    #[must_use]
    pub fn with_e2ee(mut self, e2ee: Arc<crate::e2ee::NodeE2ee>) -> Self {
        self.e2ee = Some(e2ee);
        self
    }

    /// The node's E2EE state, when configured.
    #[must_use]
    pub fn e2ee(&self) -> Option<&Arc<crate::e2ee::NodeE2ee>> {
        self.e2ee.as_ref()
    }

    /// The provider registry behind this server.
    #[must_use]
    pub fn registry(&self) -> &Arc<ProviderRegistry> {
        &self.registry
    }

    /// The node identity the server answers with.
    #[must_use]
    pub fn identity(&self) -> &NodeIdentity {
        &self.identity
    }

    /// The node readings source.
    #[must_use]
    pub fn stats_source(&self) -> &Arc<dyn NodeStatsSource> {
        &self.node_stats
    }

    /// The host system source.
    #[must_use]
    pub fn system(&self) -> &Arc<dyn NodeSystemSource> {
        &self.system
    }

    /// Attach the node-level instance firewall provider.
    #[must_use]
    pub fn with_firewall(mut self, firewall: Arc<dyn InstanceFirewallProvider>) -> Self {
        self.firewall = Some(firewall);
        self
    }

    /// Attach a provider that contributes to the status snapshot.
    #[must_use]
    pub fn with_status_provider(mut self, provider: Arc<dyn StatusProvider>) -> Self {
        self.status_providers.push(provider);
        self
    }

    /// Attach the Incus configuration reconciler.
    #[must_use]
    pub fn with_reconciler(mut self, reconciler: Arc<dyn ConfigReconciler>) -> Self {
        self.reconciler = Some(reconciler);
        self
    }

    /// Attach the verifier that guards signed file transfers.
    #[must_use]
    pub fn with_transfer_verifier(mut self, verifier: Arc<TransferVerifier>) -> Self {
        self.transfers = Some(verifier);
        self
    }

    /// Cap regular file uploads at `bytes`; zero keeps the node default.
    #[must_use]
    pub fn with_upload_limit_bytes(mut self, bytes: u64) -> Self {
        self.upload_limit_bytes = bytes;
        self
    }

    /// Use `clock` for the snapshot timestamp and a fresh operation registry.
    #[must_use]
    pub fn with_clock(mut self, clock: Arc<dyn Clock>) -> Self {
        self.operations = Arc::new(OperationRegistry::new(
            Arc::clone(&clock),
            self.operations.retention_ms(),
        ));
        self.clock = clock;
        self
    }

    /// Replace the operation registry.
    #[must_use]
    pub fn with_operations(mut self, operations: Arc<OperationRegistry>) -> Self {
        self.clock = Arc::clone(operations.clock());
        self.operations = operations;
        self
    }

    /// Attach the data-port ticket manager.
    #[must_use]
    pub fn with_ticket_manager(mut self, tickets: Arc<TicketManager>) -> Self {
        self.tickets = Some(tickets);
        self
    }

    /// Set where Wings' rendered configuration is written.
    #[must_use]
    pub fn with_wings_config_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.wings_config_path = path.into();
        self
    }

    /// Set the credential and shim URL rendered into Wings' configuration.
    #[must_use]
    pub fn with_wings_credentials(mut self, credentials: WingsCredentials) -> Self {
        self.wings_credentials = credentials;
        self
    }

    /// Notify the Wings supervisor whenever the rendered configuration changes.
    #[must_use]
    pub fn with_wings_updates(mut self, updates: watch::Sender<String>) -> Self {
        self.wings_updates = Some(updates);
        self
    }

    /// Use `root` as the container root when creating allowed-parent symlinks.
    #[must_use]
    pub fn with_container_root(mut self, root: impl Into<PathBuf>) -> Self {
        self.container_root = root.into();
        self
    }

    /// Attach the game-container port ownership adapter.
    #[must_use]
    pub fn with_game_ports(mut self, game_ports: Arc<dyn GamePortOwnership>) -> Self {
        self.game_ports = Some(game_ports);
        self
    }

    /// Notify a data-port supervisor whenever the configured endpoint changes.
    #[must_use]
    pub fn with_data_endpoint_watch(
        mut self,
        updates: watch::Sender<Option<DataEndpoint>>,
    ) -> Self {
        self.data_endpoint_watch = Some(updates);
        self
    }

    /// The control endpoint router: `POST /v1/actions` and `GET /readyz`.
    pub fn router(self: &Arc<Self>) -> Router {
        Router::new()
            .route("/readyz", axum::routing::get(ready))
            .route("/v1/session", axum::routing::post(handle_session))
            .route("/v1/actions", axum::routing::post(handle_action))
            .with_state(Arc::clone(self))
    }
}

async fn ready() -> impl axum::response::IntoResponse {
    (
        axum::http::StatusCode::OK,
        axum::Json(serde_json::json!({ "ready": true })),
    )
}

async fn handle_session(
    axum::extract::State(server): axum::extract::State<Arc<ActionServer>>,
    body: axum::body::Bytes,
) -> axum::response::Response {
    let Some(e2ee) = server.e2ee.as_ref() else {
        return encode_answer(
            axum::http::StatusCode::FORBIDDEN,
            &ActionResponse::failure(
                agent_api::ErrorCode::Forbidden,
                "E2EE is not configured".to_owned(),
            ),
        );
    };
    let hello: pq_envelope::Hello = match serde_json::from_slice(&body) {
        Ok(hello) => hello,
        Err(error) => {
            return encode_answer(
                axum::http::StatusCode::BAD_REQUEST,
                &ActionResponse::failure(agent_api::ErrorCode::Validation, error.to_string()),
            );
        }
    };
    match e2ee.handshake(&hello) {
        Ok(reply) => match serde_json::to_vec(&reply) {
            Ok(bytes) => (
                axum::http::StatusCode::OK,
                [(
                    axum::http::header::CONTENT_TYPE,
                    axum::http::HeaderValue::from_static("application/json"),
                )],
                bytes,
            )
                .into_response(),
            Err(error) => (
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                format!("encoding the handshake reply failed: {error}"),
            )
                .into_response(),
        },
        Err(error) => encode_answer(
            axum::http::StatusCode::FORBIDDEN,
            &ActionResponse::failure(agent_api::ErrorCode::Forbidden, error.to_string()),
        ),
    }
}

async fn handle_action(
    axum::extract::State(server): axum::extract::State<Arc<ActionServer>>,
    body: axum::body::Bytes,
) -> axum::response::Response {
    let Some(e2ee) = server.e2ee.as_ref() else {
        return encode_answer(
            axum::http::StatusCode::FORBIDDEN,
            &ActionResponse::failure(
                agent_api::ErrorCode::Forbidden,
                "E2EE is not configured".to_owned(),
            ),
        );
    };
    let envelope = match pq_envelope::Envelope::from_json(&body) {
        Ok(envelope) => envelope,
        Err(error) => {
            return encode_answer(
                axum::http::StatusCode::BAD_REQUEST,
                &ActionResponse::failure(agent_api::ErrorCode::Validation, error.to_string()),
            );
        }
    };
    let (session, opened) = match e2ee.open(&envelope) {
        Ok(opened) => opened,
        Err(error) => {
            return encode_answer(
                axum::http::StatusCode::FORBIDDEN,
                &ActionResponse::failure(agent_api::ErrorCode::Forbidden, error.to_string()),
            );
        }
    };
    let (status, answer) = match ActionRequest::from_json(&opened.plaintext) {
        Ok(request) => (axum::http::StatusCode::OK, server.dispatch(&request).await),
        Err(error) => (
            axum::http::StatusCode::BAD_REQUEST,
            ActionResponse::failure(agent_api::ErrorCode::Validation, error.to_string()),
        ),
    };
    let Ok(answer_bytes) = answer.to_json() else {
        return encode_answer(
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            &ActionResponse::failure(
                agent_api::ErrorCode::Internal,
                "encoding the answer failed".to_owned(),
            ),
        );
    };
    let sealed = match session.seal_response(&opened.request_id, &answer_bytes, e2ee.now_ms()) {
        Ok(sealed) => sealed,
        Err(error) => {
            return encode_answer(
                axum::http::StatusCode::FORBIDDEN,
                &ActionResponse::failure(agent_api::ErrorCode::Forbidden, error.to_string()),
            );
        }
    };
    match sealed.to_json() {
        Ok(bytes) => (
            status,
            [(
                axum::http::header::CONTENT_TYPE,
                axum::http::HeaderValue::from_static("application/json"),
            )],
            bytes,
        )
            .into_response(),
        Err(error) => (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            format!("encoding the sealed answer failed: {error}"),
        )
            .into_response(),
    }
}

fn encode_answer(
    status: axum::http::StatusCode,
    answer: &ActionResponse,
) -> axum::response::Response {
    use axum::response::IntoResponse as _;

    match answer.to_json() {
        Ok(bytes) => (
            status,
            [(
                axum::http::header::CONTENT_TYPE,
                axum::http::HeaderValue::from_static("application/json"),
            )],
            bytes,
        )
            .into_response(),
        Err(error) => (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            format!("encoding the answer failed: {error}"),
        )
            .into_response(),
    }
}
