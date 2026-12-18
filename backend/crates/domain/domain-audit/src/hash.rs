//! Canonical entry hashing and hash-chain verification.

use leaf_kernel::id::AuditEntryId;
use serde_json::Value;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::entry::{Actor, AuditDraft, AuditEntry};

const HASH_VERSION: &[u8] = b"leaf-audit-v1";

/// The result of walking the audit chain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditIntegrityReport {
    valid: bool,
    checked: u64,
    first_broken_sequence: Option<u64>,
    first_broken_entry_id: Option<AuditEntryId>,
    reason: Option<String>,
    head_sequence: Option<u64>,
    head_hash: Option<Vec<u8>>,
}

impl AuditIntegrityReport {
    /// Whether the chain verified without a break.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.valid
    }

    /// How many entries were checked.
    #[must_use]
    pub fn checked(&self) -> u64 {
        self.checked
    }

    /// The sequence of the first broken entry, when the chain is invalid.
    #[must_use]
    pub fn first_broken_sequence(&self) -> Option<u64> {
        self.first_broken_sequence
    }

    /// The identifier of the first broken entry, when available.
    #[must_use]
    pub fn first_broken_entry_id(&self) -> Option<AuditEntryId> {
        self.first_broken_entry_id
    }

    /// Why the chain is invalid.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }

    /// The sequence of the chain head.
    #[must_use]
    pub fn head_sequence(&self) -> Option<u64> {
        self.head_sequence
    }

    /// The hash of the chain head.
    #[must_use]
    pub fn head_hash(&self) -> Option<&[u8]> {
        self.head_hash.as_deref()
    }

    /// The head hash encoded as lowercase hex.
    #[must_use]
    pub fn head_hash_hex(&self) -> Option<String> {
        self.head_hash.as_deref().map(hex::encode)
    }
}

/// Compute the SHA-256 hash of an entry from its canonical serialization.
#[must_use]
pub fn compute_hash(
    prev_hash: Option<&[u8]>,
    draft: &AuditDraft,
    recorded_at: jiff::Timestamp,
) -> Vec<u8> {
    let mut buffer = Vec::new();
    write_bytes(&mut buffer, HASH_VERSION);

    match prev_hash {
        None => buffer.push(0),
        Some(hash) => {
            buffer.push(1);
            write_bytes(&mut buffer, hash);
        }
    }

    write_uuid(&mut buffer, draft.id().as_uuid());
    write_uuid(&mut buffer, draft.event_id().as_uuid());
    write_timestamp(&mut buffer, draft.occurred_at());
    write_timestamp(&mut buffer, recorded_at);
    write_bytes(&mut buffer, draft.event().as_str().as_bytes());
    write_bytes(&mut buffer, draft.outcome().as_str().as_bytes());
    write_actor(&mut buffer, draft.actor());
    write_opt_uuid(&mut buffer, draft.organization_id().map(|id| id.as_uuid()));
    write_opt_uuid(&mut buffer, draft.server_id().map(|id| id.as_uuid()));
    write_opt_uuid(&mut buffer, draft.node_id().map(|id| id.as_uuid()));

    write_u64(&mut buffer, len(draft.subjects()));
    for subject in draft.subjects() {
        write_bytes(&mut buffer, subject.kind().as_str().as_bytes());
        write_bytes(&mut buffer, subject.id().as_bytes());
        write_opt_str(&mut buffer, subject.label());
    }

    write_bytes(&mut buffer, draft.source().as_str().as_bytes());
    write_opt_str(&mut buffer, draft.ip());
    write_opt_str(&mut buffer, draft.user_agent());
    write_uuid(&mut buffer, draft.correlation_id().as_uuid());
    write_opt_uuid(&mut buffer, draft.intent_id().map(|id| id.as_uuid()));

    write_u64(&mut buffer, len(draft.changes()));
    for change in draft.changes() {
        write_bytes(&mut buffer, change.field().as_bytes());
        buffer.push(u8::from(change.is_redacted()));
        write_opt_json(&mut buffer, change.previous());
        write_opt_json(&mut buffer, change.current());
    }

    write_json(&mut buffer, draft.properties());

    Sha256::digest(&buffer).to_vec()
}

/// Verify a chain of entries in sequence order and report the first break.
#[must_use]
pub fn verify_entries(entries: &[AuditEntry]) -> AuditIntegrityReport {
    let head_sequence = entries.last().map(AuditEntry::sequence);
    let head_hash = entries.last().map(|entry| entry.hash().to_vec());

    let mut expected_prev: Option<&[u8]> = None;
    let mut last_sequence: Option<u64> = None;
    let mut checked = 0_u64;

    for entry in entries {
        checked = checked.saturating_add(1);

        if let Some(previous) = last_sequence
            && entry.sequence() <= previous
        {
            return AuditIntegrityReport {
                valid: false,
                checked,
                first_broken_sequence: Some(entry.sequence()),
                first_broken_entry_id: Some(entry.id()),
                reason: Some("sequence out of order".to_owned()),
                head_sequence,
                head_hash,
            };
        }

        let prev_matches = match (entry.prev_hash(), expected_prev) {
            (None, None) => true,
            (Some(actual), Some(expected)) => actual == expected,
            _ => false,
        };
        if !prev_matches {
            return AuditIntegrityReport {
                valid: false,
                checked,
                first_broken_sequence: Some(entry.sequence()),
                first_broken_entry_id: Some(entry.id()),
                reason: Some("previous hash mismatch".to_owned()),
                head_sequence,
                head_hash,
            };
        }

        let recomputed = compute_hash(entry.prev_hash(), entry.draft(), entry.recorded_at());
        if recomputed != entry.hash() {
            return AuditIntegrityReport {
                valid: false,
                checked,
                first_broken_sequence: Some(entry.sequence()),
                first_broken_entry_id: Some(entry.id()),
                reason: Some("hash mismatch".to_owned()),
                head_sequence,
                head_hash,
            };
        }

        expected_prev = Some(entry.hash());
        last_sequence = Some(entry.sequence());
    }

    AuditIntegrityReport {
        valid: true,
        checked,
        first_broken_sequence: None,
        first_broken_entry_id: None,
        reason: None,
        head_sequence,
        head_hash,
    }
}

fn len<T>(items: &[T]) -> u64 {
    u64::try_from(items.len()).unwrap_or(u64::MAX)
}

fn write_u64(buffer: &mut Vec<u8>, value: u64) {
    buffer.extend_from_slice(&value.to_be_bytes());
}

fn write_bytes(buffer: &mut Vec<u8>, bytes: &[u8]) {
    write_u64(buffer, u64::try_from(bytes.len()).unwrap_or(u64::MAX));
    buffer.extend_from_slice(bytes);
}

fn write_opt_str(buffer: &mut Vec<u8>, value: Option<&str>) {
    match value {
        None => buffer.push(0),
        Some(text) => {
            buffer.push(1);
            write_bytes(buffer, text.as_bytes());
        }
    }
}

fn write_uuid(buffer: &mut Vec<u8>, id: Uuid) {
    buffer.extend_from_slice(id.as_bytes());
}

fn write_opt_uuid(buffer: &mut Vec<u8>, id: Option<Uuid>) {
    match id {
        None => buffer.push(0),
        Some(value) => {
            buffer.push(1);
            write_uuid(buffer, value);
        }
    }
}

fn write_timestamp(buffer: &mut Vec<u8>, timestamp: jiff::Timestamp) {
    write_bytes(buffer, timestamp.to_string().as_bytes());
}

fn write_opt_json(buffer: &mut Vec<u8>, value: Option<&Value>) {
    match value {
        None => buffer.push(0),
        Some(item) => {
            buffer.push(1);
            write_json(buffer, item);
        }
    }
}

fn write_json(buffer: &mut Vec<u8>, value: &Value) {
    match value {
        Value::Null => buffer.push(0),
        Value::Bool(flag) => {
            buffer.push(1);
            buffer.push(u8::from(*flag));
        }
        Value::Number(number) => {
            buffer.push(2);
            write_bytes(buffer, number.to_string().as_bytes());
        }
        Value::String(text) => {
            buffer.push(3);
            write_bytes(buffer, text.as_bytes());
        }
        Value::Array(items) => {
            buffer.push(4);
            write_u64(buffer, len(items));
            for item in items {
                write_json(buffer, item);
            }
        }
        Value::Object(map) => {
            buffer.push(5);
            write_u64(buffer, u64::try_from(map.len()).unwrap_or(u64::MAX));
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            for key in keys {
                write_bytes(buffer, key.as_bytes());
                if let Some(item) = map.get(key) {
                    write_json(buffer, item);
                }
            }
        }
    }
}

fn write_actor(buffer: &mut Vec<u8>, actor: &Actor) {
    write_bytes(buffer, actor.kind().as_bytes());
    match actor {
        Actor::User {
            id,
            label,
            role,
            auth_method,
            token_id,
        } => {
            write_uuid(buffer, id.as_uuid());
            write_bytes(buffer, label.as_bytes());
            write_opt_str(buffer, role.as_deref());
            write_bytes(buffer, auth_method.as_str().as_bytes());
            write_opt_uuid(buffer, token_id.map(|token| token.as_uuid()));
        }
        Actor::ApiToken {
            id,
            owner_id,
            creator_id,
            label,
            role,
        } => {
            write_uuid(buffer, id.as_uuid());
            write_uuid(buffer, owner_id.as_uuid());
            write_opt_uuid(buffer, creator_id.map(|creator| creator.as_uuid()));
            write_bytes(buffer, label.as_bytes());
            write_opt_str(buffer, role.as_deref());
        }
        Actor::System { component, rule } => {
            write_bytes(buffer, component.as_bytes());
            write_opt_str(buffer, rule.as_deref());
        }
        Actor::Agent { node_id, label } => {
            write_uuid(buffer, node_id.as_uuid());
            write_bytes(buffer, label.as_bytes());
        }
        Actor::Anonymous { identifier } => {
            write_bytes(buffer, identifier.as_bytes());
        }
    }
}
