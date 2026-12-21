//! Panel-side node event handler routing wire events to app services.
//!
//! Every event the panel acknowledges is applied at most once per process by
//! event id; the app services add their own durable or idempotent dedup. A
//! handler refusal leaves the event unacknowledged so the node retries it.

use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use app_audit::ActivityIngestionService;
use app_servers::NodeReportService;
use app_servers::transfer::{
    TransferCallback, TransferCallbackPhase, TransferEventId, TransferService,
};
use async_trait::async_trait;
use domain_audit::DaemonActivityRecord;
use domain_nodes::gateway::InstanceRef;
use domain_servers::ServerStatus;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, TransferId};
use node_protocol::event::{
    ActivityEventPayload, ArchiveCallbackEventPayload, ContainerStatusEventPayload,
    InstallLogEventPayload, NodeEventEnvelope, ResetEventPayload, TransferStatusEventPayload,
};
use node_protocol::transfer::{
    TransferCallbackPayload, TransferCallbackPhase as WireTransferPhase,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::NodeEventHandler;

/// How many applied event ids the handler remembers for duplicate suppression.
const SEEN_EVENT_CAPACITY: usize = 1024;

/// Routes node-originated events to the panel services that own each report.
pub struct PanelNodeEventHandler {
    activity: Arc<ActivityIngestionService>,
    reports: Arc<NodeReportService>,
    transfers: Arc<OnceLock<Arc<TransferService>>>,
    seen: Mutex<SeenEvents>,
}

#[derive(Default)]
struct SeenEvents {
    order: VecDeque<(NodeId, String)>,
    set: HashSet<(NodeId, String)>,
}

impl PanelNodeEventHandler {
    /// Build the handler over activity ingestion, server reports, and the
    /// transfer service slot.
    #[must_use]
    pub fn new(
        activity: Arc<ActivityIngestionService>,
        reports: Arc<NodeReportService>,
        transfers: Arc<OnceLock<Arc<TransferService>>>,
    ) -> Self {
        Self {
            activity,
            reports,
            transfers,
            seen: Mutex::new(SeenEvents::default()),
        }
    }

    fn already_applied(&self, node: NodeId, event_id: &str) -> bool {
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .set
            .contains(&(node, event_id.to_owned()))
    }

    fn mark_applied(&self, node: NodeId, event_id: &str) {
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        let key = (node, event_id.to_owned());
        if !seen.set.insert(key.clone()) {
            return;
        }
        seen.order.push_back(key);
        while seen.order.len() > SEEN_EVENT_CAPACITY {
            if let Some(old) = seen.order.pop_front() {
                seen.set.remove(&old);
            }
        }
    }

    async fn apply(&self, node: NodeId, event: &NodeEventEnvelope) -> Result<(), DomainError> {
        match event.kind() {
            "activity" => self.apply_activity(node, event).await,
            "transfer_callback" => self.apply_transfer(node, event).await,
            "install_log" => self.apply_install(node, event).await,
            "container_status" => self.apply_container_status(node, event).await,
            "archive_callback" => self.apply_archive(node, event).await,
            "reset" => self.apply_reset(node, event).await,
            _ => Ok(()),
        }
    }

    async fn apply_activity(
        &self,
        node: NodeId,
        event: &NodeEventEnvelope,
    ) -> Result<(), DomainError> {
        let payload: ActivityEventPayload = decode(event)?;
        let mut metadata = match payload.properties() {
            Value::Null => json!({}),
            other => other.clone(),
        };
        if let Some(description) = payload.description()
            && let Some(map) = metadata.as_object_mut()
        {
            map.entry("description".to_owned())
                .or_insert_with(|| Value::String(description.to_owned()));
        }
        let record = DaemonActivityRecord {
            user: payload.actor_id().map(str::to_owned),
            server: Some(payload.server().to_owned()),
            event: payload.event().to_owned(),
            metadata,
            ip: payload.ip().map(str::to_owned),
            timestamp: payload.timestamp().map(str::to_owned),
        };
        self.activity
            .ingest_event(node, event.event_id(), &record)
            .await?;
        Ok(())
    }

    async fn apply_transfer(
        &self,
        node: NodeId,
        event: &NodeEventEnvelope,
    ) -> Result<(), DomainError> {
        let transfers = self
            .transfers
            .get()
            .ok_or_else(|| DomainError::unavailable("the transfer service is not ready"))?;
        if let Ok(payload) = event.decode_payload::<TransferCallbackPayload>() {
            let callback = transfer_callback(node, event, &payload)?;
            transfers.apply_callback(callback).await?;
            return Ok(());
        }
        let status: TransferStatusEventPayload = decode(event)?;
        let Ok(server_id) = status.server().parse::<ServerId>() else {
            return Ok(());
        };
        transfers
            .apply_shim_transfer_report(node, server_id, status.successful(), event.event_id())
            .await
    }

    async fn apply_install(
        &self,
        node: NodeId,
        event: &NodeEventEnvelope,
    ) -> Result<(), DomainError> {
        let payload: InstallLogEventPayload = decode(event)?;
        let Ok(server_id) = payload.server().parse::<ServerId>() else {
            return Ok(());
        };
        self.reports
            .report_install(node, server_id, payload.successful(), payload.reinstall())
            .await
    }

    async fn apply_container_status(
        &self,
        node: NodeId,
        event: &NodeEventEnvelope,
    ) -> Result<(), DomainError> {
        let payload: ContainerStatusEventPayload = decode(event)?;
        let Ok(server_id) = payload.server().parse::<ServerId>() else {
            return Ok(());
        };
        let Ok(status) = payload.state().parse::<ServerStatus>() else {
            return Ok(());
        };
        self.reports
            .report_container_status(node, server_id, status)
            .await
    }

    async fn apply_archive(
        &self,
        node: NodeId,
        event: &NodeEventEnvelope,
    ) -> Result<(), DomainError> {
        let payload: ArchiveCallbackEventPayload = decode(event)?;
        let Ok(server_id) = payload.server().parse::<ServerId>() else {
            return Ok(());
        };
        self.reports
            .report_archive(node, server_id, payload.successful())
            .await
    }

    async fn apply_reset(
        &self,
        node: NodeId,
        event: &NodeEventEnvelope,
    ) -> Result<(), DomainError> {
        let _payload: ResetEventPayload = decode(event)?;
        self.reports.reset_node(node).await?;
        if let Some(transfers) = self.transfers.get() {
            transfers.fail_for_node(node, "the node restarted").await?;
        }
        Ok(())
    }
}

#[async_trait]
impl NodeEventHandler for PanelNodeEventHandler {
    async fn handle_event(
        &self,
        node: NodeId,
        event: NodeEventEnvelope,
    ) -> Result<(), DomainError> {
        if self.already_applied(node, event.event_id()) {
            return Ok(());
        }
        let outcome = self.apply(node, &event).await;
        if outcome.is_ok() {
            self.mark_applied(node, event.event_id());
        }
        outcome
    }
}

fn decode<T: DeserializeOwned>(event: &NodeEventEnvelope) -> Result<T, DomainError> {
    event
        .decode_payload::<T>()
        .map_err(|error| DomainError::validation("event", error.to_string()))
}

fn transfer_callback(
    node: NodeId,
    event: &NodeEventEnvelope,
    payload: &TransferCallbackPayload,
) -> Result<TransferCallback, DomainError> {
    let transfer_id = payload
        .transfer_id()
        .parse::<TransferId>()
        .map_err(|error| DomainError::validation("transfer_id", error.to_string()))?;
    let instance = InstanceRef::parse(payload.instance().kind(), payload.instance().id())?;
    let event_id = TransferEventId::new(event.event_id())?;
    let phase = match payload.phase() {
        WireTransferPhase::Progress => TransferCallbackPhase::Progress {
            percent: payload.percent(),
            message: payload.message().map(str::to_owned),
        },
        WireTransferPhase::Completed => TransferCallbackPhase::Completed,
        WireTransferPhase::Failed => TransferCallbackPhase::Failed {
            reason: payload.error().unwrap_or("transfer failed").to_owned(),
        },
    };
    TransferCallback::new(event_id, node, transfer_id, instance, phase)
}
