use std::str::FromStr;

use serde_json::json;

use crate::tunnel::{
    TunnelClosePayload, TunnelInstanceRef, TunnelKind, TunnelOpenPayload, TunnelOpenedPayload,
    TunnelRejectedPayload, TunnelRevokedPayload,
};
use crate::{
    BinaryFrame, ControlKind, ControlMessage, MAX_CONTROL_BYTES, MAX_FRAME_CHUNK_BYTES,
    PROTOCOL_VERSION, ProtocolError, ProtocolMessage, ProtocolSession,
};
use pq_envelope::{
    ContentType, EnvelopeSession, NodeStaticKey, OperationId, accept_handshake, begin_handshake,
};

fn session_pair() -> (ProtocolSession, ProtocolSession) {
    let key = NodeStaticKey::generate();
    let exporter = b"test-tls-exporter-binding-0123456";
    let (init, pending) = begin_handshake(&key.public_key(), exporter).expect("begins");
    let (reply, node) = accept_handshake(&key, &init, exporter).expect("accepts");
    let panel = pending.finish(&reply, exporter).expect("finishes");
    (ProtocolSession::new(panel), ProtocolSession::new(node))
}

fn raw_pair() -> (EnvelopeSession, EnvelopeSession) {
    let key = NodeStaticKey::generate();
    let exporter = b"test-tls-exporter-binding-0123456";
    let (init, pending) = begin_handshake(&key.public_key(), exporter).expect("begins");
    let (reply, node) = accept_handshake(&key, &init, exporter).expect("accepts");
    let panel = pending.finish(&reply, exporter).expect("finishes");
    (panel, node)
}

fn control(kind: ControlKind) -> ControlMessage {
    ControlMessage::new(kind, json!({ "node_id": "node-1" })).expect("valid control")
}

#[test]
fn control_message_round_trips_as_versioned_typed_json_inside_the_envelope() {
    let (mut panel, mut node) = session_pair();
    let message = control(ControlKind::GetCapabilities);
    let operation = OperationId::from_bytes([3u8; 16]);

    let record = panel
        .seal_control(&message, Some(operation))
        .expect("seals control");
    let opened = node.open(&record).expect("opens record");
    match opened {
        ProtocolMessage::Control(opened) => {
            assert_eq!(opened.kind(), ControlKind::GetCapabilities);
            assert_eq!(opened.payload(), &json!({ "node_id": "node-1" }));
            assert_eq!(opened.version(), PROTOCOL_VERSION);
        }
        ProtocolMessage::Binary(_) => panic!("a control record must open as a control message"),
    }

    // The plaintext JSON must not appear in the envelope record.
    let raw = String::from_utf8_lossy(&record);
    assert!(!raw.contains("node-1"));
}

#[test]
fn control_message_encoding_rejects_unknown_version_kind_and_shape() {
    let message = control(ControlKind::StateAck);
    let json = String::from_utf8(message.encode().expect("encodes")).expect("utf8");
    assert!(json.contains("\"version\":1"));

    let wrong_version = json.replace("\"version\":1", "\"version\":99");
    assert!(matches!(
        ControlMessage::decode(wrong_version.as_bytes()),
        Err(ProtocolError::UnsupportedVersion { .. })
    ));

    let unknown_kind = json.replace("state_ack", "launch_missiles");
    assert!(matches!(
        ControlMessage::decode(unknown_kind.as_bytes()),
        Err(ProtocolError::Malformed(_))
    ));

    let array_payload = json.replace("{\"node_id\":\"node-1\"}", "[1,2,3]");
    assert!(matches!(
        ControlMessage::decode(array_payload.as_bytes()),
        Err(ProtocolError::Malformed(_))
    ));

    let extra_field = json.replace('}', ",\"extra\":true}");
    assert!(matches!(
        ControlMessage::decode(extra_field.as_bytes()),
        Err(ProtocolError::Malformed(_))
    ));
}

#[test]
fn oversized_or_malformed_control_messages_are_refused() {
    let big = "x".repeat(MAX_CONTROL_BYTES);
    let message = ControlMessage::new(ControlKind::Event, json!({ "blob": big })).expect("valid");
    assert!(matches!(
        message.encode(),
        Err(ProtocolError::Oversized { .. })
    ));
    assert!(matches!(
        ControlMessage::decode(b"not json"),
        Err(ProtocolError::Malformed(_))
    ));

    let (mut panel, _node) = session_pair();
    let oversized = ControlMessage::new(
        ControlKind::Event,
        json!({ "blob": "y".repeat(MAX_CONTROL_BYTES) }),
    )
    .expect("valid");
    assert!(matches!(
        panel.seal_control(&oversized, None),
        Err(ProtocolError::Oversized { .. })
    ));
}

#[test]
fn binary_frames_round_trip_bounded_chunks_without_base64() {
    let (mut panel, mut node) = session_pair();
    let frame = BinaryFrame::new(7, 42, false, b"raw console bytes".to_vec()).expect("valid frame");

    let record = panel.seal_binary(&frame, None).expect("seals frame");
    let opened = node.open(&record).expect("opens frame");
    match opened {
        ProtocolMessage::Binary(opened) => {
            assert_eq!(opened, frame);
            assert_eq!(opened.stream_id(), 7);
            assert_eq!(opened.sequence(), 42);
            assert!(!opened.is_end());
            assert_eq!(opened.data(), b"raw console bytes");
        }
        ProtocolMessage::Control(_) => panic!("a binary record must open as a binary frame"),
    }
}

#[test]
fn binary_frame_bounds_and_shape_are_enforced() {
    assert!(matches!(
        BinaryFrame::new(0, 0, false, b"data".to_vec()),
        Err(ProtocolError::Malformed(_))
    ));
    assert!(matches!(
        BinaryFrame::new(1, 0, false, Vec::new()),
        Err(ProtocolError::Malformed(_))
    ));
    let too_big = vec![0u8; MAX_FRAME_CHUNK_BYTES + 1];
    assert!(matches!(
        BinaryFrame::new(1, 0, false, too_big),
        Err(ProtocolError::Oversized { .. })
    ));

    let max = vec![0u8; MAX_FRAME_CHUNK_BYTES];
    let frame = BinaryFrame::new(1, 0, false, max).expect("max chunk fits");
    let encoded = frame.encode();
    assert_eq!(BinaryFrame::decode(&encoded).expect("decodes"), frame);

    let end = BinaryFrame::new(1, 1, true, Vec::new()).expect("empty end frame allowed");
    assert!(
        BinaryFrame::decode(&end.encode())
            .expect("decodes")
            .is_end()
    );

    assert!(matches!(
        BinaryFrame::decode(&[0, 0, 0, 1]),
        Err(ProtocolError::Malformed(_))
    ));

    let mut tampered = encoded.clone();
    tampered[3] = 0;
    assert!(BinaryFrame::decode(&tampered).is_err());
}

#[test]
fn a_control_record_cannot_be_reinterpreted_as_a_binary_frame_or_tampered() {
    let (mut panel, mut node) = session_pair();
    let record = panel
        .seal_control(&control(ControlKind::TunnelOpen), None)
        .expect("seals");
    let mut tampered = record.clone();
    let last = tampered.len() - 1;
    tampered[last] ^= 0xff;
    assert!(matches!(
        node.open(&tampered),
        Err(ProtocolError::Envelope(
            pq_envelope::EnvelopeError::Authentication
        ))
    ));

    let (mut other_panel, mut other_node) = session_pair();
    let foreign = other_panel
        .seal_binary(
            &BinaryFrame::new(1, 0, false, b"x".to_vec()).expect("valid"),
            None,
        )
        .expect("seals");
    assert!(matches!(
        other_node.open(&record),
        Err(ProtocolError::Envelope(
            pq_envelope::EnvelopeError::Authentication
        ))
    ));
    let (_fresh_panel, mut fresh_node) = session_pair();
    assert!(matches!(
        fresh_node.open(&foreign),
        Err(ProtocolError::Envelope(
            pq_envelope::EnvelopeError::Authentication
        ))
    ));
}

#[test]
fn envelope_handshake_and_session_are_exposed_for_the_transport() {
    let (panel, node) = raw_pair();
    assert_eq!(panel.session_id(), node.session_id());
    let sealed = {
        let mut panel = panel;
        panel
            .seal(ContentType::ControlJson, None, b"{}")
            .expect("seals")
    };
    let mut node = node;
    node.open(&sealed).expect("opens");
}

#[test]
fn error_control_messages_round_trip_and_name_their_kind() {
    assert_eq!(ControlKind::Error.as_str(), "error");
    let message = ControlMessage::new(
        ControlKind::Error,
        serde_json::json!({ "code": "unsupported", "message": "not implemented" }),
    )
    .expect("valid control");
    let encoded = message.encode().expect("encodes");
    let decoded = ControlMessage::decode(&encoded).expect("decodes");
    assert_eq!(decoded.kind(), ControlKind::Error);
    assert_eq!(decoded.payload()["code"], "unsupported");
    assert_eq!(decoded.payload()["message"], "not implemented");
}

#[test]
fn tunnel_kinds_map_to_their_wire_names_and_capability_actions() {
    let cases = [
        (TunnelKind::Console, "console", "tunnel.console"),
        (TunnelKind::Vnc, "vnc", "tunnel.vnc"),
        (TunnelKind::File, "file", "tunnel.file"),
        (TunnelKind::Backup, "backup", "tunnel.backup"),
        (TunnelKind::Transfer, "transfer", "tunnel.transfer"),
        (TunnelKind::InstallLog, "install_log", "tunnel.install_log"),
        (TunnelKind::Sftp, "sftp", "tunnel.sftp"),
        (TunnelKind::Events, "events", "tunnel.events"),
    ];
    for (kind, name, action) in cases {
        assert_eq!(kind.as_str(), name);
        assert_eq!(kind.action(), action);
        assert_eq!(TunnelKind::from_str(name).expect("parses"), kind);
    }
    assert!(TunnelKind::from_str("other").is_err());
    assert_eq!(TunnelKind::all().len(), cases.len());
}

#[test]
fn tunnel_control_kinds_have_stable_names() {
    assert_eq!(ControlKind::TunnelOpen.as_str(), "tunnel_open");
    assert_eq!(ControlKind::TunnelOpened.as_str(), "tunnel_opened");
    assert_eq!(ControlKind::TunnelRejected.as_str(), "tunnel_rejected");
    assert_eq!(ControlKind::TunnelClose.as_str(), "tunnel_close");
    assert_eq!(ControlKind::TunnelRevoked.as_str(), "tunnel_revoked");
}

#[test]
fn tunnel_open_payload_round_trips_typed_json_inside_a_control_message() {
    let instance = TunnelInstanceRef::new("vm", "leaf-1").expect("valid instance");
    let open = TunnelOpenPayload::new(5, TunnelKind::Vnc, "leafgrant1.token")
        .expect("valid open")
        .with_instance(instance.clone())
        .with_resource("/srv/vnc")
        .expect("valid resource")
        .with_size(1_024);
    let message =
        ControlMessage::from_payload(ControlKind::TunnelOpen, &open).expect("control message");
    assert_eq!(message.kind(), ControlKind::TunnelOpen);
    assert_eq!(
        message
            .payload_as::<TunnelOpenPayload>()
            .expect("decodes payload"),
        open
    );
    assert_eq!(open.stream_id(), 5);
    assert_eq!(open.kind(), TunnelKind::Vnc);
    assert_eq!(open.capability_token(), "leafgrant1.token");
    assert_eq!(open.instance(), Some(&instance));
    assert_eq!(open.resource(), Some("/srv/vnc"));
    assert_eq!(open.size(), Some(1_024));

    assert!(TunnelOpenPayload::new(0, TunnelKind::Vnc, "token").is_err());
    assert!(TunnelOpenPayload::new(5, TunnelKind::Vnc, " ").is_err());
    assert!(
        TunnelOpenPayload::new(5, TunnelKind::Vnc, "token")
            .expect("valid")
            .with_resource(" ")
            .is_err()
    );
}

#[test]
fn tunnel_lifecycle_payloads_round_trip_and_reject_malformed_shapes() {
    let opened = TunnelOpenedPayload::new(5).expect("valid opened");
    assert_eq!(opened.stream_id(), 5);
    assert!(TunnelOpenedPayload::new(0).is_err());

    let rejected = TunnelRejectedPayload::new(5, "unauthorized", "capability refused")
        .expect("valid rejection");
    assert_eq!(rejected.stream_id(), 5);
    assert_eq!(rejected.code(), "unauthorized");
    assert_eq!(rejected.message(), "capability refused");
    assert!(TunnelRejectedPayload::new(5, " ", "message").is_err());

    let panel_close = TunnelClosePayload::panel(5).expect("valid close");
    assert_eq!(panel_close.stream_id(), 5);
    assert_eq!(panel_close.code(), None);
    let server_close = TunnelClosePayload::new(5, Some("idle_timeout"), Some("idle for 60s"))
        .expect("valid server close");
    assert_eq!(server_close.code(), Some("idle_timeout"));
    assert_eq!(server_close.message(), Some("idle for 60s"));
    assert!(TunnelClosePayload::new(5, Some(""), None).is_err());

    let instance = TunnelInstanceRef::new("vm", "leaf-1").expect("valid instance");
    let by_capability = TunnelRevokedPayload::capability("cap-1").expect("valid revocation");
    assert_eq!(by_capability.capability_id(), Some("cap-1"));
    assert_eq!(by_capability.instance(), None);
    let by_instance = TunnelRevokedPayload::for_instance(instance.clone());
    assert_eq!(by_instance.capability_id(), None);
    assert_eq!(by_instance.instance(), Some(&instance));
    assert!(TunnelRevokedPayload::new(None, None).is_err());
    assert!(TunnelRevokedPayload::capability(" ").is_err());
    assert!(TunnelInstanceRef::new("", "leaf-1").is_err());
}
