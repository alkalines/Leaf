use std::collections::BTreeMap;

use domain_nodes::{
    ConfigApplyOutcome, ConfigFieldErrorKind, ConfigSubsystem, ConfigSubsystemStatus,
    ConfigSubsystemStatuses, DataRoot, DataRootPurpose, DesiredNodeConfig, FeaturesConfig,
    FirewallConfig, FirewallToggles, NetworkSpec, PoolSpec, UpnpConfig,
};
use futures::StreamExt;
use leaf_kernel::error::DomainError;
use leaf_proto::agent::v1;
use node_protocol::config::{
    ApplyConfigOutcomeDto, ApplyConfigPayload, ApplyConfigResultPayload, FieldErrorDto,
    FieldErrorKindDto, SubsystemDto, SubsystemResultDto, SubsystemResultStatusDto,
};
use node_protocol::observed_state::{
    FirewallEnforcementDto, NodeHealthDto, ObservedDeltaDto, ObservedStateDto, StateAckPayload,
    StateDeltaPayload, StateSnapshotPayload, SubscribeObservedStatePayload,
};
use node_protocol::tunnel::{
    TunnelClosePayload, TunnelKind, TunnelOpenPayload, TunnelOpenedPayload, TunnelRejectedPayload,
};
use node_protocol::{
    BinaryFrame, ControlKind, ControlMessage, MAX_FRAME_CHUNK_BYTES, ProtocolMessage,
    ProtocolSession,
};
use node_transport::{ExporterBinding, PeerIdentity};
use pq_envelope::{HandshakeInit, NodeStaticKey, accept_handshake};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use super::{EnvelopeClient, ObservedStateEvent};

const FAKE_BOOT: &str = "00000000-0000-4000-8000-0000000000aa";

fn fake_state() -> ObservedStateDto {
    ObservedStateDto::new(
        NodeHealthDto::Healthy,
        BTreeMap::new(),
        Vec::new(),
        Vec::new(),
        FirewallEnforcementDto::Enforced,
        None,
        Vec::new(),
    )
}

fn snapshot_payload(revision: u64) -> StateSnapshotPayload {
    StateSnapshotPayload::new(FAKE_BOOT, revision, fake_state()).expect("a valid snapshot")
}

fn delta_payload(revision: u64) -> StateDeltaPayload {
    StateDeltaPayload::new(
        FAKE_BOOT,
        ObservedDeltaDto::HealthChanged {
            revision,
            health: NodeHealthDto::Degraded {
                reason: "fake".to_owned(),
            },
        },
    )
    .expect("a valid delta")
}

fn exporter() -> ExporterBinding {
    ExporterBinding {
        bytes: [7u8; 32],
        peer: PeerIdentity {
            name: "node-1".to_owned(),
            fingerprint_sha256: "00".repeat(32),
        },
        negotiated_group: node_transport::REQUIRED_GROUP.to_owned(),
    }
}

fn frame(payload: v1::envelope_frame::Payload) -> v1::EnvelopeFrame {
    v1::EnvelopeFrame {
        payload: Some(payload),
    }
}

/// A fake node that answers the handshake, opens tunnels for a `valid` token,
/// echoes binary frames, reports a final frame when a tunnel closes, and
/// serves a fixed observed-state stream.
async fn fake_agent(
    key: NodeStaticKey,
    exporter_bytes: [u8; 32],
    mut incoming: mpsc::Receiver<v1::EnvelopeFrame>,
    outgoing: mpsc::Sender<v1::EnvelopeFrame>,
) {
    let Some(first) = incoming.recv().await else {
        return;
    };
    let Some(v1::envelope_frame::Payload::HandshakeInit(init)) = first.payload else {
        return;
    };
    let init = HandshakeInit {
        ephemeral_public: init.ephemeral_public,
        static_ciphertext: init.static_ciphertext,
    };
    let Ok((reply, envelope)) = accept_handshake(&key, &init, &exporter_bytes) else {
        return;
    };
    let mut session = ProtocolSession::new(envelope);
    let reply = frame(v1::envelope_frame::Payload::HandshakeReply(
        v1::EnvelopeHandshakeReply {
            ephemeral_ciphertext: reply.ephemeral_ciphertext,
        },
    ));
    if outgoing.send(reply).await.is_err() {
        return;
    }

    let mut acked_revision: Option<u64> = None;
    while let Some(next) = incoming.recv().await {
        let Some(v1::envelope_frame::Payload::Record(record)) = next.payload else {
            return;
        };
        let Ok(message) = session.open(&record) else {
            return;
        };
        match message {
            ProtocolMessage::Control(control) => {
                if !handle_fake_control(&mut session, &outgoing, &control, &mut acked_revision)
                    .await
                {
                    return;
                }
            }
            ProtocolMessage::Binary(binary) => {
                let Ok(record) = session.seal_binary(&binary, None) else {
                    return;
                };
                if outgoing
                    .send(frame(v1::envelope_frame::Payload::Record(record)))
                    .await
                    .is_err()
                {
                    return;
                }
            }
        }
    }
}

/// Handle one control message for the fake node. Returns whether the
/// connection keeps running.
async fn handle_fake_control(
    session: &mut ProtocolSession,
    outgoing: &mpsc::Sender<v1::EnvelopeFrame>,
    control: &ControlMessage,
    acked_revision: &mut Option<u64>,
) -> bool {
    match control.kind() {
        ControlKind::TunnelOpen => {
            let Ok(open) = control.payload_as::<TunnelOpenPayload>() else {
                return false;
            };
            let response = match open.capability_token() {
                "valid" => ControlMessage::from_payload(
                    ControlKind::TunnelOpened,
                    &TunnelOpenedPayload::new(open.stream_id()).expect("valid opened"),
                ),
                "expired" => rejection(open.stream_id(), "unauthorized"),
                "missing" => rejection(open.stream_id(), "unknown_stream"),
                "down" => rejection(open.stream_id(), "attachment_unavailable"),
                "busy" => rejection(open.stream_id(), "limit_exceeded"),
                _ => rejection(open.stream_id(), "malformed"),
            };
            match response {
                Ok(response) => send_control_message(session, outgoing, &response).await,
                Err(_) => false,
            }
        }
        ControlKind::TunnelClose => {
            let Ok(close) = control.payload_as::<TunnelClosePayload>() else {
                return false;
            };
            let end =
                BinaryFrame::new(close.stream_id(), 0, true, Vec::new()).expect("valid end frame");
            let Ok(record) = session.seal_binary(&end, None) else {
                return false;
            };
            outgoing
                .send(frame(v1::envelope_frame::Payload::Record(record)))
                .await
                .is_ok()
        }
        ControlKind::SubscribeObservedState => {
            let Ok(subscribe) = control.payload_as::<SubscribeObservedStatePayload>() else {
                return false;
            };
            if subscribe.boot_id() == Some("fail") {
                return send_control_message(
                    session,
                    outgoing,
                    &error_control("malformed", "bad subscribe"),
                )
                .await;
            }
            let replay_only =
                subscribe.boot_id() == Some(FAKE_BOOT) && subscribe.acked_revision() == Some(1);
            if !replay_only {
                let Ok(snapshot) =
                    ControlMessage::from_payload(ControlKind::StateSnapshot, &snapshot_payload(1))
                else {
                    return false;
                };
                if !send_control_message(session, outgoing, &snapshot).await {
                    return false;
                }
            }
            let Ok(delta) =
                ControlMessage::from_payload(ControlKind::StateDelta, &delta_payload(2))
            else {
                return false;
            };
            send_control_message(session, outgoing, &delta).await
        }
        ControlKind::PullStateSnapshot => {
            let revision = acked_revision.unwrap_or(1);
            let Ok(snapshot) = ControlMessage::from_payload(
                ControlKind::StateSnapshot,
                &snapshot_payload(revision),
            ) else {
                return false;
            };
            send_control_message(session, outgoing, &snapshot).await
        }
        ControlKind::StateAck => {
            if let Ok(ack) = control.payload_as::<StateAckPayload>()
                && ack.boot_id() == FAKE_BOOT
            {
                *acked_revision = Some(ack.revision());
            }
            true
        }
        ControlKind::ApplyConfig => handle_fake_apply_config(session, outgoing, control).await,
        _ => true,
    }
}

async fn handle_fake_apply_config(
    session: &mut ProtocolSession,
    outgoing: &mpsc::Sender<v1::EnvelopeFrame>,
    control: &ControlMessage,
) -> bool {
    let Ok(payload) = control.payload_as::<ApplyConfigPayload>() else {
        return false;
    };
    if payload.revision() == 6 {
        return false;
    }
    let result = fake_apply_result(&payload);
    let Ok(response) = ControlMessage::from_payload(ControlKind::ApplyConfigResult, &result) else {
        return false;
    };
    send_control_message(session, outgoing, &response).await
}

fn fake_apply_result(payload: &ApplyConfigPayload) -> ApplyConfigResultPayload {
    match payload.revision() {
        9 => ApplyConfigResultPayload::new(
            payload.revision(),
            payload.digest(),
            ApplyConfigOutcomeDto::Failed,
        )
        .with_subsystems(vec![SubsystemResultDto::new(
            SubsystemDto::Firewall,
            SubsystemResultStatusDto::Failed,
            Some("nftables unavailable".to_owned()),
        )])
        .with_new_exposure_refused(true),
        8 => ApplyConfigResultPayload::new(
            payload.revision(),
            payload.digest(),
            ApplyConfigOutcomeDto::Conflict,
        )
        .with_applied_revision(5)
        .with_current_revision(5),
        7 => ApplyConfigResultPayload::new(
            payload.revision(),
            payload.digest(),
            ApplyConfigOutcomeDto::Rejected,
        )
        .with_field_errors(vec![FieldErrorDto::new(
            "pools[0].driver",
            "changing the driver of pool `default` requires a restart",
            FieldErrorKindDto::RestartRequired,
        )])
        .with_restart_required_fields(vec!["pools[0].driver".to_owned()]),
        _ => {
            let subsystems = [
                SubsystemDto::DataRoots,
                SubsystemDto::Pools,
                SubsystemDto::Network,
                SubsystemDto::Firewall,
                SubsystemDto::Features,
            ]
            .into_iter()
            .map(|subsystem| {
                SubsystemResultDto::new(subsystem, SubsystemResultStatusDto::Applied, None)
            })
            .collect();
            ApplyConfigResultPayload::new(
                payload.revision(),
                payload.digest(),
                ApplyConfigOutcomeDto::Applied,
            )
            .with_applied_revision(payload.revision())
            .with_subsystems(subsystems)
        }
    }
}

fn desired_config(revision: u64) -> DesiredNodeConfig {
    DesiredNodeConfig::new(
        revision,
        vec![
            DataRoot::new(
                "volumes",
                "/srv/volumes",
                vec![DataRootPurpose::Volumes],
                None,
            )
            .expect("a root"),
        ],
        vec![PoolSpec::new("default", "volumes", "dir").expect("a pool")],
        vec![
            NetworkSpec::new(
                "private",
                "10.10.0.0/24".parse().expect("a CIDR"),
                Some("10.10.0.1".parse().expect("a gateway")),
            )
            .expect("a network"),
        ],
        FirewallConfig::new("eth0", true, FirewallToggles::new(true, true)).expect("a firewall"),
        FeaturesConfig::new(UpnpConfig::new(false, 60).expect("valid UPnP settings")),
    )
    .expect("a valid desired document")
}

#[tokio::test]
async fn apply_config_returns_the_nodes_structured_report() {
    let mut client = connect().await;
    let desired = desired_config(2);

    let report = client
        .apply_config(&desired)
        .await
        .expect("the node applies the revision");

    assert_eq!(report.outcome(), &ConfigApplyOutcome::Applied);
    assert_eq!(report.applied_revision(), 2);
    assert_eq!(report.digest(), desired.digest());
    assert_eq!(
        report.subsystem_statuses(),
        &ConfigSubsystemStatuses::all_applied()
    );
    assert_eq!(report.restart_required_fields().to_vec(), Vec::new());
    assert!(!report.new_exposure_refused());
}

#[tokio::test]
async fn apply_config_maps_a_subsystem_failure_and_exposure_refusal() {
    let mut client = connect().await;

    let report = client
        .apply_config(&desired_config(9))
        .await
        .expect("the node answers");

    match report.outcome() {
        ConfigApplyOutcome::Failed {
            subsystem, reason, ..
        } => {
            assert_eq!(subsystem, &ConfigSubsystem::Firewall);
            assert_eq!(reason, "nftables unavailable");
        }
        other => panic!("expected a failed outcome, got {other:?}"),
    }
    assert!(report.new_exposure_refused());
    assert_eq!(
        report
            .subsystem_statuses()
            .status(ConfigSubsystem::Firewall),
        &ConfigSubsystemStatus::Failed {
            reason: "nftables unavailable".to_owned(),
        }
    );
}

#[tokio::test]
async fn apply_config_maps_a_stale_conflict_to_the_current_revision() {
    let mut client = connect().await;

    let report = client
        .apply_config(&desired_config(8))
        .await
        .expect("the node answers");

    assert_eq!(
        report.outcome(),
        &ConfigApplyOutcome::Stale {
            pushed_revision: 8,
            current_revision: 5,
        }
    );
    assert_eq!(report.applied_revision(), 5);
}

#[tokio::test]
async fn apply_config_maps_rejected_field_errors_and_restart_required_fields() {
    let mut client = connect().await;

    let report = client
        .apply_config(&desired_config(7))
        .await
        .expect("the node answers");

    match report.outcome() {
        ConfigApplyOutcome::Rejected { errors } => {
            assert_eq!(errors.len(), 1);
            assert_eq!(errors[0].field(), "pools[0].driver");
            assert_eq!(errors[0].kind(), ConfigFieldErrorKind::RestartRequired);
        }
        other => panic!("expected a rejected outcome, got {other:?}"),
    }
    assert_eq!(report.restart_required_fields().len(), 1);
    assert_eq!(
        report.restart_required_fields()[0].field(),
        "pools[0].driver"
    );
    assert_eq!(
        report.restart_required_fields()[0].kind(),
        ConfigFieldErrorKind::RestartRequired
    );
}

#[tokio::test]
async fn apply_config_reports_a_closed_envelope_as_unavailable() {
    let mut client = connect().await;

    let error = client
        .apply_config(&desired_config(6))
        .await
        .expect_err("the closed envelope is unavailable");

    assert!(matches!(error, DomainError::Unavailable(_)), "{error}");
}

async fn send_control_message(
    session: &mut ProtocolSession,
    outgoing: &mpsc::Sender<v1::EnvelopeFrame>,
    message: &ControlMessage,
) -> bool {
    let Ok(record) = session.seal_control(message, None) else {
        return false;
    };
    outgoing
        .send(frame(v1::envelope_frame::Payload::Record(record)))
        .await
        .is_ok()
}

fn error_control(code: &str, message: &str) -> ControlMessage {
    ControlMessage::new(
        ControlKind::Error,
        serde_json::json!({ "code": code, "message": message }),
    )
    .expect("a valid error control")
}

fn rejection(stream_id: u32, code: &str) -> Result<ControlMessage, node_protocol::ProtocolError> {
    let payload = TunnelRejectedPayload::new(stream_id, code, "refused").expect("valid payload");
    ControlMessage::from_payload(ControlKind::TunnelRejected, &payload)
}

async fn connect() -> EnvelopeClient {
    let key = NodeStaticKey::generate();
    let public_key = key.public_key();
    let exporter = exporter();
    let (client_out, server_in) = mpsc::channel(16);
    let (server_out, client_in) = mpsc::channel(16);
    tokio::spawn(fake_agent(key, exporter.bytes, server_in, server_out));
    let incoming = ReceiverStream::new(client_in).map(Ok::<v1::EnvelopeFrame, tonic::Status>);
    EnvelopeClient::open_over_stream(client_out, incoming, &exporter, &public_key)
        .await
        .expect("the fake agent accepts the handshake")
}

#[tokio::test]
async fn tunnel_open_send_recv_close_round_trip() {
    let mut client = connect().await;

    client
        .open_tunnel(5, TunnelKind::Console, "valid", None, None, None)
        .await
        .expect("a valid capability opens the tunnel");

    client
        .send_tunnel_frame(5, 0, b"ping".to_vec(), false)
        .await
        .expect("sends a tunnel frame");
    let ProtocolMessage::Binary(echoed) =
        client.recv().await.expect("a response").expect("a message")
    else {
        panic!("the fake agent echoes binary frames");
    };
    assert_eq!(echoed.stream_id(), 5);
    assert_eq!(echoed.data(), b"ping");

    client.close_tunnel(5).await.expect("closes the tunnel");
    let ProtocolMessage::Binary(end) = client.recv().await.expect("a response").expect("a message")
    else {
        panic!("the fake agent ends the stream with a binary frame");
    };
    assert!(end.is_end());
}

#[tokio::test]
async fn oversized_tunnel_frames_are_refused_client_side() {
    let client = connect().await;

    let oversized = vec![0u8; MAX_FRAME_CHUNK_BYTES + 1];
    let error = client
        .send_tunnel_frame(5, 0, oversized, false)
        .await
        .expect_err("a frame above the chunk bound is refused");
    assert!(
        matches!(error, DomainError::Validation { field: "frame", .. }),
        "{error}"
    );

    let error = client
        .send_tunnel_frame(0, 0, b"x".to_vec(), false)
        .await
        .expect_err("a zero stream id is refused");
    assert!(
        matches!(error, DomainError::Validation { field: "frame", .. }),
        "{error}"
    );
}

#[tokio::test]
async fn invalid_tunnel_open_parameters_are_refused_client_side() {
    let mut client = connect().await;

    let error = client
        .open_tunnel(0, TunnelKind::Console, "valid", None, None, None)
        .await
        .expect_err("a zero stream id is refused");
    assert!(
        matches!(
            error,
            DomainError::Validation {
                field: "tunnel",
                ..
            }
        ),
        "{error}"
    );

    let error = client
        .open_tunnel(5, TunnelKind::Console, " ", None, None, None)
        .await
        .expect_err("a blank token is refused");
    assert!(
        matches!(
            error,
            DomainError::Validation {
                field: "tunnel",
                ..
            }
        ),
        "{error}"
    );
}

#[tokio::test]
async fn tunnel_rejection_codes_map_to_domain_errors() {
    let mut client = connect().await;

    let forbidden = client
        .open_tunnel(1, TunnelKind::Console, "expired", None, None, None)
        .await
        .expect_err("unauthorized maps to forbidden");
    assert_eq!(forbidden, DomainError::Forbidden);

    let missing = client
        .open_tunnel(2, TunnelKind::Console, "missing", None, None, None)
        .await
        .expect_err("unknown stream maps to not found");
    assert!(matches!(missing, DomainError::NotFound { .. }), "{missing}");

    let unavailable = client
        .open_tunnel(3, TunnelKind::Console, "down", None, None, None)
        .await
        .expect_err("an unavailable attachment maps to unavailable");
    assert!(
        matches!(unavailable, DomainError::Unavailable(_)),
        "{unavailable}"
    );

    let busy = client
        .open_tunnel(4, TunnelKind::Console, "busy", None, None, None)
        .await
        .expect_err("a limit maps to too many requests");
    assert!(matches!(busy, DomainError::TooManyRequests(_)), "{busy}");
}

#[tokio::test]
async fn observed_state_subscribe_receives_a_snapshot_then_a_delta() {
    let mut client = connect().await;

    client
        .subscribe_observed_state(None, None)
        .await
        .expect("subscribes");
    let event = client
        .recv_observed_state()
        .await
        .expect("an event")
        .expect("a message");
    match event {
        ObservedStateEvent::Snapshot(snapshot) => {
            assert_eq!(snapshot.boot_id(), FAKE_BOOT);
            assert_eq!(snapshot.revision(), 1);
        }
        other => panic!("expected a snapshot, got {other:?}"),
    }

    let event = client
        .recv_observed_state()
        .await
        .expect("an event")
        .expect("a message");
    match event {
        ObservedStateEvent::Delta(delta) => {
            assert_eq!(delta.boot_id(), FAKE_BOOT);
            assert_eq!(delta.delta().revision(), 2);
        }
        other => panic!("expected a delta, got {other:?}"),
    }
}

#[tokio::test]
async fn observed_state_subscribe_replays_after_reconnect() {
    let mut client = connect().await;

    client
        .subscribe_observed_state(Some(FAKE_BOOT), Some(1))
        .await
        .expect("subscribes");
    let event = client
        .recv_observed_state()
        .await
        .expect("an event")
        .expect("a message");
    match event {
        ObservedStateEvent::Delta(delta) => assert_eq!(delta.delta().revision(), 2),
        other => panic!("expected replayed deltas, got {other:?}"),
    }
}

#[tokio::test]
async fn observed_state_pull_returns_the_current_snapshot() {
    let mut client = connect().await;

    let snapshot = client
        .pull_state_snapshot()
        .await
        .expect("a pulled snapshot");

    assert_eq!(snapshot.boot_id(), FAKE_BOOT);
    assert_eq!(snapshot.revision(), 1);
}

#[tokio::test]
async fn observed_state_ack_reaches_the_node() {
    let mut client = connect().await;

    client
        .ack_observed_state(FAKE_BOOT, 5)
        .await
        .expect("sends the acknowledgement");
    let snapshot = client
        .pull_state_snapshot()
        .await
        .expect("the connection still works");

    assert_eq!(snapshot.revision(), 5);
}

#[tokio::test]
async fn observed_state_control_errors_map_to_domain_errors() {
    let mut client = connect().await;

    client
        .subscribe_observed_state(Some("fail"), None)
        .await
        .expect("sends the subscribe");
    let error = client
        .recv_observed_state()
        .await
        .expect_err("an error control maps to a domain error");

    assert!(matches!(error, DomainError::Unavailable(_)), "{error}");
}
