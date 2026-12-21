//! Envelope contract tests: handshake, record binding, replay, rekey, and
//! zeroization.

use super::*;

const EXPORTER: &[u8] = b"tls exporter bytes for the panel node connection";

fn establish(limits: EnvelopeLimits) -> (EnvelopeSession, EnvelopeSession) {
    let key = NodeStaticKey::generate();
    let public = key.public_key();
    let (init, pending) = begin_handshake(&public, EXPORTER).expect("handshake begins");
    let (reply, node) = accept_handshake(&key, &init, EXPORTER).expect("handshake is accepted");
    let panel = pending
        .finish(&reply, EXPORTER)
        .expect("handshake finishes");
    (panel.with_limits(limits), node.with_limits(limits))
}

#[test]
fn handshake_derives_one_session_and_exchanges_control_records() {
    let (mut panel, mut node) = establish(EnvelopeLimits::default());
    assert_eq!(panel.session_id(), node.session_id());

    let plaintext = br#"{"jsonrpc":"2.0","method":"node.ping"}"#;
    let record = panel
        .seal(ContentType::ControlJson, None, plaintext)
        .expect("panel seals");
    assert!(
        !record
            .windows(plaintext.len())
            .any(|window| window == plaintext),
        "the plaintext must not appear in the record bytes"
    );
    let opened = node.open(&record).expect("node opens the panel record");
    assert_eq!(opened.content_type, ContentType::ControlJson);
    assert_eq!(opened.operation_id, None);
    assert_eq!(opened.plaintext, plaintext);

    let reply_plaintext = br#"{"jsonrpc":"2.0","result":"pong"}"#;
    let reply_record = node
        .seal(ContentType::ControlJson, None, reply_plaintext)
        .expect("node seals");
    let opened_reply = panel.open(&reply_record).expect("panel opens the reply");
    assert_eq!(opened_reply.content_type, ContentType::ControlJson);
    assert_eq!(opened_reply.operation_id, None);
    assert_eq!(opened_reply.plaintext, reply_plaintext);
}

#[test]
fn mismatched_static_key_sessions_cannot_open_records() {
    let node_key = NodeStaticKey::generate();
    let other_key = NodeStaticKey::generate();
    let (init, pending) =
        begin_handshake(&other_key.public_key(), EXPORTER).expect("handshake begins");
    let (reply, mut node) =
        accept_handshake(&node_key, &init, EXPORTER).expect("handshake is accepted");
    let mut panel = pending
        .finish(&reply, EXPORTER)
        .expect("handshake finishes");

    let record = panel
        .seal(ContentType::ControlJson, None, b"secret")
        .expect("panel seals");
    assert_eq!(node.open(&record), Err(EnvelopeError::Authentication));
}

#[test]
fn mismatched_tls_exporter_sessions_cannot_open_records() {
    let key = NodeStaticKey::generate();
    let (init, pending) = begin_handshake(&key.public_key(), EXPORTER).expect("handshake begins");
    let (reply, mut node) =
        accept_handshake(&key, &init, b"a different exporter").expect("handshake is accepted");
    let mut panel = pending
        .finish(&reply, EXPORTER)
        .expect("handshake finishes");

    let record = panel
        .seal(ContentType::ControlJson, None, b"secret")
        .expect("panel seals");
    assert_eq!(node.open(&record), Err(EnvelopeError::Authentication));
}

fn panel_record(operation_id: Option<OperationId>) -> (EnvelopeSession, EnvelopeSession, Vec<u8>) {
    let (mut panel, node) = establish(EnvelopeLimits::default());
    let record = panel
        .seal(ContentType::ControlJson, operation_id, b"control payload")
        .expect("panel seals");
    (panel, node, record)
}

#[test]
fn altering_any_authenticated_header_field_fails() {
    // content type is part of the AAD
    let (_panel, mut node, mut record) = panel_record(None);
    record[5] = 2;
    assert_eq!(node.open(&record), Err(EnvelopeError::Authentication));

    // epoch is checked before decryption
    let (_panel, mut node, mut record) = panel_record(None);
    record[1..5].copy_from_slice(&1u32.to_be_bytes());
    assert_eq!(node.open(&record), Err(EnvelopeError::Sequence));

    // sequence number is checked before decryption
    let (_panel, mut node, mut record) = panel_record(None);
    record[7..15].copy_from_slice(&1u64.to_be_bytes());
    assert_eq!(node.open(&record), Err(EnvelopeError::Sequence));

    // operation id is part of the AAD
    let operation_id = OperationId::from_bytes([3u8; 16]);
    let (_panel, mut node, mut record) = panel_record(Some(operation_id));
    record[19] ^= 0x01;
    assert_eq!(node.open(&record), Err(EnvelopeError::Authentication));

    // an inconsistent payload length is rejected as malformed
    let (_panel, mut node, mut record) = panel_record(None);
    record[18] ^= 0x01;
    assert_eq!(node.open(&record), Err(EnvelopeError::Malformed));

    // a consistent but shortened payload length fails the tag check
    let (_panel, mut node, mut record) = panel_record(None);
    record.pop();
    let payload_len = u32::from_be_bytes([record[15], record[16], record[17], record[18]]);
    record[15..19].copy_from_slice(&(payload_len - 1).to_be_bytes());
    assert_eq!(node.open(&record), Err(EnvelopeError::Authentication));

    // a panel-to-node record is rejected when opened on the panel's own
    // node-to-panel direction
    let (mut panel, _node, record) = panel_record(None);
    assert_eq!(panel.open(&record), Err(EnvelopeError::Authentication));
}

#[test]
fn tampered_tag_fails_and_poisons_the_session() {
    let (mut panel, mut node) = establish(EnvelopeLimits::default());
    let mut record = panel
        .seal(ContentType::ControlJson, None, b"payload")
        .expect("panel seals");
    let tag_byte = record.len() - 1;
    record[tag_byte] ^= 0x01;
    assert_eq!(node.open(&record), Err(EnvelopeError::Authentication));

    let follow_up = panel
        .seal(ContentType::ControlJson, None, b"next")
        .expect("panel still seals its own direction");
    assert_eq!(node.open(&follow_up), Err(EnvelopeError::Closed));
    assert_eq!(
        node.seal(ContentType::ControlJson, None, b"reply"),
        Err(EnvelopeError::Closed)
    );
}

#[test]
fn tampered_ciphertext_fails_authentication() {
    let (mut panel, mut node) = establish(EnvelopeLimits::default());
    let mut record = panel
        .seal(ContentType::ControlJson, None, b"payload")
        .expect("panel seals");
    // the first ciphertext byte sits right after the 19-byte header
    record[19] ^= 0x01;
    assert_eq!(node.open(&record), Err(EnvelopeError::Authentication));
}

#[test]
fn replaying_a_record_is_rejected() {
    let (mut panel, mut node) = establish(EnvelopeLimits::default());
    let record = panel
        .seal(ContentType::ControlJson, None, b"once")
        .expect("panel seals");
    node.open(&record).expect("the first open succeeds");
    assert_eq!(node.open(&record), Err(EnvelopeError::Sequence));
}

#[test]
fn a_record_from_another_session_is_rejected() {
    let (mut panel_a, _node_a) = establish(EnvelopeLimits::default());
    let (_panel_b, mut node_b) = establish(EnvelopeLimits::default());
    let record = panel_a
        .seal(ContentType::ControlJson, None, b"foreign")
        .expect("panel seals");
    assert_eq!(node_b.open(&record), Err(EnvelopeError::Authentication));
}

#[test]
fn out_of_order_sequence_is_rejected() {
    let (mut panel, mut node) = establish(EnvelopeLimits::default());
    let _first = panel
        .seal(ContentType::ControlJson, None, b"first")
        .expect("panel seals");
    let second = panel
        .seal(ContentType::ControlJson, None, b"second")
        .expect("panel seals");
    assert_eq!(node.open(&second), Err(EnvelopeError::Sequence));
}

#[test]
fn rekey_rolls_epoch_at_the_record_limit() {
    let limits = EnvelopeLimits {
        max_records: 3,
        max_bytes: 1 << 20,
    };
    let (mut panel, mut node) = establish(limits);

    let mut epoch_zero_record = Vec::new();
    for index in 0..3u64 {
        let record = panel
            .seal(ContentType::BinaryFrame, None, b"chunk")
            .expect("panel seals");
        assert_eq!(
            record[1..5],
            0u32.to_be_bytes(),
            "record {index} is epoch 0"
        );
        assert_eq!(
            record[7..15],
            index.to_be_bytes(),
            "record {index} keeps its sequence"
        );
        if index == 0 {
            epoch_zero_record = record.clone();
        }
        node.open(&record).expect("peer opens the epoch 0 record");
    }

    let record = panel
        .seal(ContentType::BinaryFrame, None, b"chunk")
        .expect("panel seals after the limit");
    assert_eq!(
        record[1..5],
        1u32.to_be_bytes(),
        "the limit rolls the epoch"
    );
    assert_eq!(record[7..15], 0u64.to_be_bytes(), "the sequence restarts");
    node.open(&record).expect("peer follows the rekey");

    // replaying an unmodified epoch 0 record fails the epoch check
    assert_eq!(node.open(&epoch_zero_record), Err(EnvelopeError::Sequence));

    // rewriting an epoch 0 record to the current epoch and sequence still fails
    // because the key and the AAD changed
    let (mut panel, mut node) = establish(limits);
    let mut epoch_zero_record = Vec::new();
    for index in 0..3u64 {
        let record = panel
            .seal(ContentType::BinaryFrame, None, b"chunk")
            .expect("panel seals");
        if index == 0 {
            epoch_zero_record = record.clone();
        }
        node.open(&record).expect("peer opens the epoch 0 record");
    }
    let current = panel
        .seal(ContentType::BinaryFrame, None, b"chunk")
        .expect("panel seals in epoch 1");
    node.open(&current).expect("peer opens the epoch 1 record");
    epoch_zero_record[1..5].copy_from_slice(&1u32.to_be_bytes());
    epoch_zero_record[7..15].copy_from_slice(&1u64.to_be_bytes());
    assert_eq!(
        node.open(&epoch_zero_record),
        Err(EnvelopeError::Authentication)
    );
}

#[test]
fn rekey_rolls_epoch_at_the_byte_limit() {
    let limits = EnvelopeLimits {
        max_records: u64::MAX,
        max_bytes: 10,
    };
    let (mut panel, mut node) = establish(limits);

    let first = panel
        .seal(ContentType::BinaryFrame, None, b"123456")
        .expect("panel seals");
    assert_eq!(first[1..5], 0u32.to_be_bytes());
    node.open(&first).expect("peer opens");

    let second = panel
        .seal(ContentType::BinaryFrame, None, b"123456")
        .expect("panel seals");
    assert_eq!(
        second[1..5],
        1u32.to_be_bytes(),
        "6 + 6 bytes exceeds the 10-byte limit"
    );
    assert_eq!(second[7..15], 0u64.to_be_bytes());
    node.open(&second)
        .expect("peer follows the byte-limit rekey");
}

#[test]
fn a_record_larger_than_the_byte_limit_is_refused() {
    let limits = EnvelopeLimits {
        max_records: 100,
        max_bytes: 4,
    };
    let (mut panel, _node) = establish(limits);
    assert_eq!(
        panel.seal(ContentType::BinaryFrame, None, b"12345"),
        Err(EnvelopeError::Limit)
    );
}

#[test]
fn operation_ids_round_trip_and_tampering_fails() {
    let operation_id = OperationId::from_bytes([7u8; 16]);
    assert_eq!(operation_id.as_bytes(), &[7u8; 16]);

    let (mut panel, mut node) = establish(EnvelopeLimits::default());
    let record = panel
        .seal(ContentType::ControlJson, Some(operation_id), b"mutate")
        .expect("panel seals");
    let opened = node.open(&record).expect("node opens");
    assert_eq!(opened.operation_id, Some(operation_id));

    let (mut panel, mut node) = establish(EnvelopeLimits::default());
    let record = panel
        .seal(ContentType::ControlJson, None, b"read")
        .expect("panel seals");
    let opened = node.open(&record).expect("node opens");
    assert_eq!(opened.operation_id, None);

    // tampering the operation id bytes fails authentication
    let (mut panel, mut node) = establish(EnvelopeLimits::default());
    let mut record = panel
        .seal(ContentType::ControlJson, Some(operation_id), b"mutate")
        .expect("panel seals");
    record[19] ^= 0x01;
    assert_eq!(node.open(&record), Err(EnvelopeError::Authentication));

    // clearing the operation id flag breaks the payload length
    let (mut panel, mut node) = establish(EnvelopeLimits::default());
    let mut record = panel
        .seal(ContentType::ControlJson, Some(operation_id), b"mutate")
        .expect("panel seals");
    record[6] = 0;
    assert!(matches!(
        node.open(&record),
        Err(EnvelopeError::Malformed | EnvelopeError::Authentication)
    ));

    // setting the operation id flag on a record without one breaks the length
    let (mut panel, mut node) = establish(EnvelopeLimits::default());
    let mut record = panel
        .seal(ContentType::ControlJson, None, b"read")
        .expect("panel seals");
    record[6] = 1;
    assert!(matches!(
        node.open(&record),
        Err(EnvelopeError::Malformed | EnvelopeError::Authentication)
    ));
}

#[test]
fn malformed_records_return_errors_without_panicking() {
    let (mut panel, _node) = establish(EnvelopeLimits::default());
    let valid = panel
        .seal(ContentType::ControlJson, None, b"hello")
        .expect("panel seals");

    let mut wrong_version = valid.clone();
    wrong_version[0] = 2;
    let mut unknown_content_type = valid.clone();
    unknown_content_type[5] = 9;
    let mut unknown_flag = valid.clone();
    unknown_flag[6] = 0x80;
    let mut bad_length = valid.clone();
    bad_length[18] ^= 0x01;
    let truncated_header = valid[..10].to_vec();
    let truncated_tag = valid[..valid.len() - 1].to_vec();

    let cases = [
        (Vec::new(), EnvelopeError::Malformed),
        (truncated_header, EnvelopeError::Malformed),
        (truncated_tag, EnvelopeError::Malformed),
        (wrong_version, EnvelopeError::UnsupportedVersion),
        (unknown_content_type, EnvelopeError::Malformed),
        (unknown_flag, EnvelopeError::Malformed),
        (bad_length, EnvelopeError::Malformed),
        (vec![0u8; 64], EnvelopeError::UnsupportedVersion),
    ];

    for (index, (case, expected)) in cases.into_iter().enumerate() {
        let (_panel, mut node) = establish(EnvelopeLimits::default());
        let error = node
            .open(&case)
            .expect_err(&format!("malformed case {index} must fail"));
        assert_eq!(error, expected, "malformed case {index}");
    }
}

#[test]
fn malformed_handshake_messages_are_rejected() {
    let key = NodeStaticKey::generate();
    let public = key.public_key();
    let (init, pending) = begin_handshake(&public, EXPORTER).expect("handshake begins");
    let (reply, _node) = accept_handshake(&key, &init, EXPORTER).expect("handshake is accepted");

    let mut short_public = init.clone();
    short_public.ephemeral_public.pop();
    assert_eq!(
        accept_handshake(&key, &short_public, EXPORTER).err(),
        Some(EnvelopeError::Malformed)
    );

    let mut short_ciphertext = init.clone();
    short_ciphertext.static_ciphertext.pop();
    assert_eq!(
        accept_handshake(&key, &short_ciphertext, EXPORTER).err(),
        Some(EnvelopeError::Malformed)
    );

    let mut invalid_public = init.clone();
    invalid_public.ephemeral_public = vec![0xFF; PUBLIC_KEY_LEN];
    assert_eq!(
        accept_handshake(&key, &invalid_public, EXPORTER).err(),
        Some(EnvelopeError::InvalidKey)
    );

    let short_reply = HandshakeReply {
        ephemeral_ciphertext: reply.ephemeral_ciphertext[..16].to_vec(),
    };
    assert_eq!(
        pending.finish(&short_reply, EXPORTER).err(),
        Some(EnvelopeError::Malformed)
    );

    assert_eq!(
        begin_handshake(&public, &[]).err(),
        Some(EnvelopeError::Exporter)
    );

    let (init, pending) = begin_handshake(&public, EXPORTER).expect("handshake begins");
    let (reply, _node) = accept_handshake(&key, &init, EXPORTER).expect("handshake is accepted");
    assert_eq!(
        pending.finish(&reply, b"a different exporter").err(),
        Some(EnvelopeError::Exporter)
    );
}

#[test]
fn zeroize_clears_session_keys_and_closes_the_session() {
    let (mut panel, mut node) = establish(EnvelopeLimits::default());
    let before = panel.key_material();
    assert!(before.0.iter().any(|byte| *byte != 0));
    assert!(before.1.iter().any(|byte| *byte != 0));

    panel.zeroize();
    let after = panel.key_material();
    assert_eq!(after.0, [0u8; 32]);
    assert_eq!(after.1, [0u8; 12]);
    assert_eq!(after.2, [0u8; 32]);
    assert_eq!(after.3, [0u8; 12]);

    assert_eq!(
        panel.seal(ContentType::ControlJson, None, b"x"),
        Err(EnvelopeError::Closed)
    );
    let record = node
        .seal(ContentType::ControlJson, None, b"y")
        .expect("the peer still seals");
    assert_eq!(panel.open(&record), Err(EnvelopeError::Closed));
}

#[test]
fn static_key_secret_bytes_round_trip_and_debug_is_redacted() {
    let seed = [0x5Au8; 64];
    let key = NodeStaticKey::from_secret_bytes(&seed).expect("valid seed");
    let exported: zeroize::Zeroizing<Vec<u8>> = key.secret_bytes();
    assert_eq!(&exported[..], &seed[..]);
    assert_eq!(format!("{key:?}"), "NodeStaticKey(<redacted>)");
}

#[test]
fn node_keys_round_trip_through_bytes_and_reject_invalid_keys() {
    let key = NodeStaticKey::generate();
    let public = key.public_key();
    assert_eq!(public.as_bytes().len(), PUBLIC_KEY_LEN);
    let parsed = NodePublicKey::from_bytes(public.as_bytes()).expect("public key round trip");
    assert_eq!(parsed, public);

    let secret = key.secret_bytes();
    assert_eq!(secret.len(), SECRET_KEY_LEN);
    let restored = NodeStaticKey::from_secret_bytes(&secret).expect("secret key round trip");
    assert_eq!(restored.public_key(), public);

    let (init, pending) = begin_handshake(&parsed, EXPORTER).expect("handshake begins");
    let (reply, _node) = accept_handshake(&key, &init, EXPORTER).expect("handshake is accepted");
    pending
        .finish(&reply, EXPORTER)
        .expect("handshake finishes");

    assert_eq!(
        NodePublicKey::from_bytes(&[]).err(),
        Some(EnvelopeError::InvalidKey)
    );
    assert_eq!(
        NodePublicKey::from_bytes(&[0u8; PUBLIC_KEY_LEN - 1]).err(),
        Some(EnvelopeError::InvalidKey)
    );
    assert_eq!(
        NodePublicKey::from_bytes(&[0xFF; PUBLIC_KEY_LEN]).err(),
        Some(EnvelopeError::InvalidKey)
    );
    assert_eq!(
        NodeStaticKey::from_secret_bytes(&[0u8; SECRET_KEY_LEN - 1]).err(),
        Some(EnvelopeError::InvalidKey)
    );
    assert_eq!(
        NodeStaticKey::from_secret_bytes(&[0u8; SECRET_KEY_LEN + 1]).err(),
        Some(EnvelopeError::InvalidKey)
    );
}

#[test]
fn default_limits_match_the_design_budgets() {
    let limits = EnvelopeLimits::default();
    assert_eq!(limits.max_records, 1 << 31);
    assert_eq!(limits.max_bytes, 32 << 30);
}
