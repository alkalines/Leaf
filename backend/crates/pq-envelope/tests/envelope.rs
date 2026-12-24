use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use pq_envelope::{
    Direction, E2eeError, HybridKemKeypair, HybridSigningKey, IdentityKeypair, MAX_SKEW_MS,
    Session, SessionCache, open_bootstrap, open_stream, seal_bootstrap, seal_stream,
    sign_node_binding, verify_node_binding,
};

const NOW: i64 = 1_766_400_000_000;

fn pair() -> (IdentityKeypair, IdentityKeypair) {
    let panel = IdentityKeypair::generate().expect("panel identity");
    let node = IdentityKeypair::generate().expect("node identity");
    (panel, node)
}

fn sessions(panel: &IdentityKeypair, node: &IdentityKeypair, now: i64) -> (Session, Session) {
    let (hello, pending) =
        pq_envelope::initiate(panel, &node.public(), "node-1", now).expect("hello");
    let (reply, responder) =
        pq_envelope::respond(node, &panel.public(), &hello, now).expect("reply");
    let initiator = pending
        .finish(&reply, &node.public(), now)
        .expect("session");
    (initiator, responder)
}

fn flip_base64_byte(text: &str) -> String {
    let mut bytes = STANDARD.decode(text).expect("base64");
    bytes[0] ^= 0x01;
    STANDARD.encode(bytes)
}

#[test]
fn hybrid_signatures_require_both_halves() {
    let key = HybridSigningKey::generate().expect("signing key");
    let verifying = key.verifying_key();
    let message = b"panel signs this transcript";
    let signature = key.sign(message).expect("signed");
    verifying.verify(message, &signature).expect("valid");

    let mut json = serde_json::to_value(&signature).expect("json");
    let mut ed = json["ed25519"].as_str().expect("ed").to_owned();
    ed = flip_base64_byte(&ed);
    json["ed25519"] = serde_json::Value::String(ed);
    let tampered: pq_envelope::HybridSignature = serde_json::from_value(json).expect("signature");
    assert_eq!(
        verifying.verify(message, &tampered),
        Err(E2eeError::InvalidSignature)
    );

    let mut json = serde_json::to_value(&signature).expect("json");
    let mut ml = json["ml_dsa"].as_str().expect("ml").to_owned();
    ml = flip_base64_byte(&ml);
    json["ml_dsa"] = serde_json::Value::String(ml);
    let tampered: pq_envelope::HybridSignature = serde_json::from_value(json).expect("signature");
    assert_eq!(
        verifying.verify(message, &tampered),
        Err(E2eeError::InvalidSignature)
    );

    let other = HybridSigningKey::generate().expect("other key");
    assert_eq!(
        other.verifying_key().verify(message, &signature),
        Err(E2eeError::InvalidSignature)
    );
}

#[test]
fn hybrid_kem_both_halves_derive_the_same_secret() {
    let recipient = HybridKemKeypair::generate().expect("recipient");
    let (ciphertext, sender_secret) =
        HybridKemKeypair::encapsulate(&recipient.public()).expect("encapsulated");
    let receiver_secret = recipient.decapsulate(&ciphertext).expect("decapsulated");
    assert_eq!(sender_secret.as_slice(), receiver_secret.as_slice());
    assert_eq!(sender_secret.len(), 64);

    let other = HybridKemKeypair::generate().expect("other");
    let other_secret = other.decapsulate(&ciphertext).expect("decapsulated");
    assert_ne!(sender_secret.as_slice(), other_secret.as_slice());
}

#[test]
fn handshake_derives_matching_directional_keys() {
    let (panel, node) = pair();
    let (initiator, responder) = sessions(&panel, &node, NOW);
    assert_eq!(initiator.node_id(), "node-1");
    assert_eq!(responder.node_id(), "node-1");
    assert_eq!(initiator.peer_fingerprint(), node.public().fingerprint());
    assert_eq!(responder.peer_fingerprint(), panel.public().fingerprint());

    let request_id = [7u8; 16];
    let request = initiator
        .seal(&request_id, b"node.status", NOW + 1)
        .expect("sealed request");
    assert_eq!(request.direction, Direction::InitiatorToResponder);
    let opened = responder.open(&request, NOW + 1).expect("opened request");
    assert_eq!(opened.plaintext, b"node.status");
    assert_eq!(opened.request_id, request_id);

    let response = responder
        .seal_response(&request_id, b"{\"ok\":true}", NOW + 2)
        .expect("sealed response");
    assert_eq!(response.direction, Direction::ResponderToInitiator);
    let opened = initiator
        .open_response(&response, &request_id, NOW + 2)
        .expect("opened response");
    assert_eq!(opened.plaintext, b"{\"ok\":true}");
}

#[test]
fn handshake_refuses_downgraded_suite_and_unknown_version() {
    let (panel, node) = pair();
    let (mut hello, _pending) =
        pq_envelope::initiate(&panel, &node.public(), "node-1", NOW).expect("hello");
    hello.suite = "x25519-chacha20poly1305".to_owned();
    assert!(matches!(
        pq_envelope::respond(&node, &panel.public(), &hello, NOW),
        Err(E2eeError::UnsupportedSuite(_))
    ));

    let (mut hello, _pending) =
        pq_envelope::initiate(&panel, &node.public(), "node-1", NOW).expect("hello");
    hello.v = 99;
    assert!(matches!(
        pq_envelope::respond(&node, &panel.public(), &hello, NOW),
        Err(E2eeError::UnsupportedVersion(99))
    ));
}

#[test]
fn handshake_refuses_a_transcript_signed_by_another_key() {
    let (panel, node) = pair();
    let attacker = IdentityKeypair::generate().expect("attacker");
    let (hello, _pending) =
        pq_envelope::initiate(&attacker, &node.public(), "node-1", NOW).expect("hello");
    assert!(matches!(
        pq_envelope::respond(&node, &panel.public(), &hello, NOW),
        Err(E2eeError::InvalidSignature)
    ));

    let (mut hello, _pending) =
        pq_envelope::initiate(&panel, &node.public(), "node-1", NOW).expect("hello");
    hello.node_id = "node-2".to_owned();
    assert!(matches!(
        pq_envelope::respond(&node, &panel.public(), &hello, NOW),
        Err(E2eeError::InvalidSignature)
    ));
}

#[test]
fn a_reply_signed_by_another_panel_key_is_refused() {
    let (panel, node) = pair();
    let other_panel = IdentityKeypair::generate().expect("other panel");
    let (hello, pending) =
        pq_envelope::initiate(&panel, &node.public(), "node-1", NOW).expect("hello");
    let (reply, _responder) =
        pq_envelope::respond(&node, &panel.public(), &hello, NOW).expect("reply");
    let error = pending
        .finish(&reply, &other_panel.public(), NOW)
        .expect_err("another panel");
    assert_eq_panel_mismatch(&error);
}

fn assert_eq_panel_mismatch(error: &E2eeError) {
    assert!(matches!(error, E2eeError::PanelMismatch), "{error:?}");
}

#[test]
fn handshake_state_redacts_ephemeral_material() {
    let (panel, node) = pair();
    let (hello, pending) =
        pq_envelope::initiate(&panel, &node.public(), "node-1", NOW).expect("hello");
    let debug = format!("{pending:?}");
    assert!(debug.contains("PendingHandshake"));
    assert!(!debug.contains(&hello.kem_ciphertext));
    let secret = panel.encode_secret().expect("secret");
    assert!(!format!("{panel:?}").contains(&secret));
    let public = serde_json::to_string(&panel.public()).expect("public json");
    assert!(!public.contains("signing_ed25519"));
    assert!(!public.contains("kem_x25519"));
}

#[test]
fn node_bindings_verify_against_the_pinned_panel() {
    let (panel, node) = pair();
    let binding = sign_node_binding(&panel, "node-1", &node.public(), NOW).expect("binding");
    verify_node_binding(&panel.public(), &binding).expect("verified");

    let other = IdentityKeypair::generate().expect("other panel");
    assert!(matches!(
        verify_node_binding(&other.public(), &binding),
        Err(E2eeError::InvalidBinding(_))
    ));
    let mut tampered = binding.clone();
    tampered.node_id = "node-2".to_owned();
    assert!(matches!(
        verify_node_binding(&panel.public(), &tampered),
        Err(E2eeError::InvalidBinding(_))
    ));
}

#[test]
fn bootstrap_sealing_round_trips_and_rejects_another_purpose() {
    let panel = IdentityKeypair::generate().expect("panel");
    let sealed =
        seal_bootstrap(&panel.kem().public(), "enroll-request", b"token and csr").expect("sealed");
    let opened = open_bootstrap(panel.kem(), "enroll-request", &sealed).expect("opened");
    assert_eq!(opened, b"token and csr");
    assert_eq!(
        open_bootstrap(panel.kem(), "enroll-response", &sealed),
        Err(E2eeError::DecryptionFailed)
    );
    let mut tampered = sealed.clone();
    tampered.ciphertext = flip_base64_byte(&tampered.ciphertext);
    assert_eq!(
        open_bootstrap(panel.kem(), "enroll-request", &tampered),
        Err(E2eeError::DecryptionFailed)
    );
}

#[test]
fn envelope_rejects_tampering_and_wrong_metadata() {
    let (panel, node) = pair();
    let (initiator, responder) = sessions(&panel, &node, NOW);
    let request_id = [3u8; 16];
    let envelope = initiator
        .seal(&request_id, b"payload", NOW)
        .expect("sealed");

    let mut tampered = envelope.clone();
    tampered.ciphertext = flip_base64_byte(&tampered.ciphertext);
    assert_eq!(
        responder.open(&tampered, NOW),
        Err(E2eeError::DecryptionFailed)
    );

    let mut wrong_aad = envelope.clone();
    wrong_aad.seq += 1;
    assert_eq!(
        responder.open(&wrong_aad, NOW),
        Err(E2eeError::DecryptionFailed)
    );

    let mut wrong_direction = envelope.clone();
    wrong_direction.direction = Direction::ResponderToInitiator;
    assert_eq!(
        responder.open(&wrong_direction, NOW),
        Err(E2eeError::WrongDirection)
    );

    let mut wrong_session = envelope.clone();
    wrong_session.session_id = STANDARD.encode([9u8; 16]);
    assert_eq!(
        responder.open(&wrong_session, NOW),
        Err(E2eeError::WrongSession)
    );

    let mut wrong_version = envelope.clone();
    wrong_version.v = 2;
    assert_eq!(
        responder.open(&wrong_version, NOW),
        Err(E2eeError::UnsupportedVersion(2))
    );

    let mut wrong_suite = envelope.clone();
    wrong_suite.suite = "x25519".to_owned();
    assert!(matches!(
        responder.open(&wrong_suite, NOW),
        Err(E2eeError::UnsupportedSuite(_))
    ));

    assert_eq!(
        responder.open(&envelope, NOW + MAX_SKEW_MS + 1),
        Err(E2eeError::StaleTimestamp)
    );
}

#[test]
fn envelope_rejects_replays_and_reused_request_ids() {
    let (panel, node) = pair();
    let (initiator, responder) = sessions(&panel, &node, NOW);
    let first_id = [1u8; 16];
    let first = initiator.seal(&first_id, b"one", NOW).expect("first");
    responder.open(&first, NOW).expect("first accepted");
    assert_eq!(responder.open(&first, NOW), Err(E2eeError::Replay));

    let reused = initiator.seal(&first_id, b"again", NOW).expect("second");
    assert_eq!(
        responder.open(&reused, NOW),
        Err(E2eeError::ReusedRequestId)
    );

    let second = initiator.seal(&[2u8; 16], b"two", NOW).expect("second");
    responder.open(&second, NOW).expect("second accepted");

    let mut out_of_window = first.clone();
    out_of_window.seq = 1;
    out_of_window.request_id = STANDARD.encode([4u8; 16]);
    assert_eq!(responder.open(&out_of_window, NOW), Err(E2eeError::Replay));
}

#[test]
fn response_must_carry_the_request_id_it_answers() {
    let (panel, node) = pair();
    let (initiator, responder) = sessions(&panel, &node, NOW);
    let request_id = [5u8; 16];
    let request = initiator.seal(&request_id, b"req", NOW).expect("req");
    responder.open(&request, NOW).expect("opened");
    let response = responder
        .seal_response(&[6u8; 16], b"res", NOW)
        .expect("res");
    assert_eq!(
        initiator.open_response(&response, &request_id, NOW),
        Err(E2eeError::RequestMismatch)
    );
}

#[test]
fn sessions_expire_and_enforce_limits() {
    let (panel, node) = pair();
    let (initiator, responder) = sessions(&panel, &node, NOW);
    let limited = responder.with_limits(1_000, 1, 1_024);
    let first = initiator.seal(&[1u8; 16], b"one", NOW).expect("first");
    limited.open(&first, NOW).expect("first accepted");
    let second = initiator.seal(&[2u8; 16], b"two", NOW).expect("second");
    assert_eq!(limited.open(&second, NOW), Err(E2eeError::Expired));

    let (initiator, responder) = sessions(&panel, &node, NOW);
    let short_ttl = responder.with_limits(1_000, 100, 1_024 * 1_024);
    let first = initiator.seal(&[3u8; 16], b"one", NOW).expect("first");
    assert_eq!(short_ttl.open(&first, NOW + 1_001), Err(E2eeError::Expired));
}

#[test]
fn streams_reassemble_and_reject_a_replayed_frame() {
    let (panel, node) = pair();
    let (initiator, responder) = sessions(&panel, &node, NOW);
    let payload: Vec<u8> = (0..(150 * 1024))
        .map(|index| u8::try_from(index % 251).expect("a byte"))
        .collect();
    let frames = seal_stream(&initiator, &payload, NOW).expect("stream");
    assert!(frames.len() >= 3);
    let opened = open_stream(&responder, &frames, NOW).expect("opened stream");
    assert_eq!(opened, payload);
    assert_eq!(
        open_stream(&responder, &frames, NOW),
        Err(E2eeError::Replay)
    );
}

#[test]
fn session_cache_is_bounded_and_revokes_by_node() {
    let (panel, node) = pair();
    let cache = SessionCache::new(2);
    let (first, _) = sessions(&panel, &node, NOW);
    let first_id = first.session_id();
    let (second, _) = sessions(&panel, &node, NOW);
    let (third, _) = sessions(&panel, &node, NOW);
    assert!(!cache.insert(Arc::new(first)));
    assert!(!cache.insert(Arc::new(second)));
    assert!(cache.insert(Arc::new(third)));
    assert_eq!(cache.len(), 2);
    assert_eq!(cache.node_session_count("node-1"), 2);
    assert_eq!(cache.revoke_node("node-1"), 2);
    assert_eq!(cache.len(), 0);
    assert!(cache.get(&first_id).is_none());
}
