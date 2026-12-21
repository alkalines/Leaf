//! Versioned AES-256-GCM records, sequence enforcement, and rekeying.

use aes_gcm::aead::{Aead, Nonce, Payload};
use aes_gcm::{Aes256Gcm, KeyInit};
use hkdf::Hkdf;
use sha2::Sha256;
use zeroize::{Zeroize, Zeroizing};

use crate::error::EnvelopeError;

/// Envelope record format version.
pub const ENVELOPE_VERSION: u8 = 1;
/// Session identifier length in bytes.
pub const SESSION_ID_LEN: usize = 16;

/// SHA-256 digest of the TLS exporter length in bytes.
pub(crate) const EXPORTER_HASH_LEN: usize = 32;

const KEY_LEN: usize = 32;
const IV_LEN: usize = 12;
const TAG_LEN: usize = 16;
const OPERATION_ID_LEN: usize = 16;
const FIXED_HEADER_LEN: usize = 19;
const FLAG_OPERATION_ID: u8 = 0x01;

/// Direction byte for panel-to-node records.
pub(crate) const DIR_PANEL_TO_NODE: u8 = 0;
/// Direction byte for node-to-panel records.
pub(crate) const DIR_NODE_TO_PANEL: u8 = 1;

const LABEL_REKEY: &[u8] = b"leaf node envelope v1 rekey";

/// Content kind carried inside a sealed record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ContentType {
    /// A typed JSON control message.
    ControlJson = 1,
    /// A bounded binary frame.
    BinaryFrame = 2,
}

impl From<ContentType> for u8 {
    fn from(content_type: ContentType) -> Self {
        match content_type {
            ContentType::ControlJson => 1,
            ContentType::BinaryFrame => 2,
        }
    }
}

impl TryFrom<u8> for ContentType {
    type Error = EnvelopeError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            1 => Ok(Self::ControlJson),
            2 => Ok(Self::BinaryFrame),
            _ => Err(EnvelopeError::Malformed),
        }
    }
}

/// A mutation operation identifier bound into a record's AAD.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OperationId([u8; OPERATION_ID_LEN]);

impl OperationId {
    /// Wrap 16 operation identifier bytes.
    #[must_use]
    pub fn from_bytes(bytes: [u8; OPERATION_ID_LEN]) -> Self {
        Self(bytes)
    }

    /// Borrow the 16 operation identifier bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; OPERATION_ID_LEN] {
        &self.0
    }
}

impl TryFrom<&[u8]> for OperationId {
    type Error = EnvelopeError;

    fn try_from(bytes: &[u8]) -> Result<Self, Self::Error> {
        let array: [u8; OPERATION_ID_LEN] =
            bytes.try_into().map_err(|_| EnvelopeError::Malformed)?;
        Ok(Self::from_bytes(array))
    }
}

/// A record that passed version, sequence, and tag verification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenedRecord {
    /// Content kind declared in the record header.
    pub content_type: ContentType,
    /// Operation identifier declared in the record header, if any.
    pub operation_id: Option<OperationId>,
    /// Authenticated plaintext payload.
    pub plaintext: Vec<u8>,
}

/// Per-direction rekey budgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnvelopeLimits {
    /// Maximum records sealed or opened under one epoch in one direction.
    pub max_records: u64,
    /// Maximum plaintext bytes sealed or opened under one epoch in one direction.
    pub max_bytes: u64,
}

impl Default for EnvelopeLimits {
    fn default() -> Self {
        Self {
            max_records: 1 << 31,
            max_bytes: 32 << 30,
        }
    }
}

/// Sender or receiver state for one direction of a session.
pub(crate) struct DirectionState {
    direction: u8,
    key: Zeroizing<[u8; KEY_LEN]>,
    iv: Zeroizing<[u8; IV_LEN]>,
    epoch: u32,
    seq: u64,
    records: u64,
    bytes: u64,
}

impl DirectionState {
    pub(crate) fn new(
        direction: u8,
        key: Zeroizing<[u8; KEY_LEN]>,
        iv: Zeroizing<[u8; IV_LEN]>,
    ) -> Self {
        Self {
            direction,
            key,
            iv,
            epoch: 0,
            seq: 0,
            records: 0,
            bytes: 0,
        }
    }

    fn zeroize(&mut self) {
        self.key.zeroize();
        self.iv.zeroize();
        self.epoch = 0;
        self.seq = 0;
        self.records = 0;
        self.bytes = 0;
    }

    /// Whether sealing or opening one more record would exceed the epoch budget.
    fn needs_rekey(&self, payload_len: u64, limits: EnvelopeLimits) -> bool {
        self.records.saturating_add(1) > limits.max_records
            || self.bytes.saturating_add(payload_len) > limits.max_bytes
    }

    /// Derive the next epoch key and IV from the current key and roll the epoch.
    ///
    /// The key and IV are two halves of one 44-byte expand under the rekey
    /// label, so the IV is never a prefix of the key.
    fn rekey(&mut self) -> Result<(), EnvelopeError> {
        let mut info = Vec::with_capacity(LABEL_REKEY.len() + 5);
        info.extend_from_slice(LABEL_REKEY);
        info.push(self.direction);
        info.extend_from_slice(&self.epoch.to_be_bytes());

        let hkdf =
            Hkdf::<Sha256>::from_prk(&self.key[..]).map_err(|_| EnvelopeError::KeySchedule)?;
        let mut material = Zeroizing::new([0u8; KEY_LEN + IV_LEN]);
        hkdf.expand(&info, &mut material[..])
            .map_err(|_| EnvelopeError::KeySchedule)?;

        let mut next_key = Zeroizing::new([0u8; KEY_LEN]);
        next_key.copy_from_slice(&material[..KEY_LEN]);
        let mut next_iv = Zeroizing::new([0u8; IV_LEN]);
        next_iv.copy_from_slice(&material[KEY_LEN..]);

        self.key = next_key;
        self.iv = next_iv;
        self.epoch = self.epoch.checked_add(1).ok_or(EnvelopeError::Sequence)?;
        self.seq = 0;
        self.records = 0;
        self.bytes = 0;
        Ok(())
    }

    /// Build the deterministic nonce `iv XOR u96(seq)`.
    fn nonce(&self) -> Result<Nonce<Aes256Gcm>, EnvelopeError> {
        let mut bytes = [0u8; IV_LEN];
        bytes.copy_from_slice(&self.iv[..]);
        for (slot, seq_byte) in bytes[4..].iter_mut().zip(self.seq.to_be_bytes()) {
            *slot ^= seq_byte;
        }
        bytes
            .as_slice()
            .try_into()
            .map_err(|_| EnvelopeError::Malformed)
    }
}

/// Header fields parsed from a received record.
struct ParsedHeader {
    epoch: u32,
    seq: u64,
    payload_len: u32,
    content_type: ContentType,
    operation_id: Option<OperationId>,
    header_len: usize,
}

fn fixed<const N: usize>(bytes: &[u8]) -> Result<[u8; N], EnvelopeError> {
    bytes.try_into().map_err(|_| EnvelopeError::Malformed)
}

fn parse_header(record: &[u8]) -> Result<ParsedHeader, EnvelopeError> {
    if record.len() < FIXED_HEADER_LEN + TAG_LEN {
        return Err(EnvelopeError::Malformed);
    }
    if record[0] != ENVELOPE_VERSION {
        return Err(EnvelopeError::UnsupportedVersion);
    }

    let epoch = u32::from_be_bytes(fixed::<4>(&record[1..5])?);
    let content_type = ContentType::try_from(record[5])?;
    let flags = record[6];
    if flags & !FLAG_OPERATION_ID != 0 {
        return Err(EnvelopeError::Malformed);
    }
    let seq = u64::from_be_bytes(fixed::<8>(&record[7..15])?);
    let payload_len = u32::from_be_bytes(fixed::<4>(&record[15..19])?);

    let has_operation_id = flags & FLAG_OPERATION_ID != 0;
    let header_len = FIXED_HEADER_LEN
        + if has_operation_id {
            OPERATION_ID_LEN
        } else {
            0
        };
    if record.len() < header_len + TAG_LEN {
        return Err(EnvelopeError::Malformed);
    }
    let operation_id = if has_operation_id {
        let bytes = fixed::<OPERATION_ID_LEN>(&record[FIXED_HEADER_LEN..header_len])?;
        Some(OperationId::from_bytes(bytes))
    } else {
        None
    };

    let ciphertext_len = record.len() - header_len - TAG_LEN;
    if usize::try_from(payload_len).map_err(|_| EnvelopeError::Malformed)? != ciphertext_len {
        return Err(EnvelopeError::Malformed);
    }

    Ok(ParsedHeader {
        epoch,
        seq,
        payload_len,
        content_type,
        operation_id,
        header_len,
    })
}

/// One established envelope session per connection.
///
/// The initiator seals direction 0 (panel to node) and opens direction 1; the
/// acceptor opens direction 0 and seals direction 1. Any failed [`Self::seal`]
/// or [`Self::open`] closes the session, and [`Self::zeroize`] erases the keys.
pub struct EnvelopeSession {
    session_id: [u8; SESSION_ID_LEN],
    exporter_hash: [u8; EXPORTER_HASH_LEN],
    limits: EnvelopeLimits,
    send: DirectionState,
    recv: DirectionState,
    closed: bool,
}

impl EnvelopeSession {
    pub(crate) fn new(
        session_id: [u8; SESSION_ID_LEN],
        exporter_hash: [u8; EXPORTER_HASH_LEN],
        send: DirectionState,
        recv: DirectionState,
    ) -> Self {
        Self {
            session_id,
            exporter_hash,
            limits: EnvelopeLimits::default(),
            send,
            recv,
            closed: false,
        }
    }

    /// Identifier shared by both ends of this session.
    #[must_use]
    pub fn session_id(&self) -> [u8; SESSION_ID_LEN] {
        self.session_id
    }

    /// Apply per-direction rekey budgets to this session.
    #[must_use]
    pub fn with_limits(mut self, limits: EnvelopeLimits) -> Self {
        self.limits = limits;
        self
    }

    /// Seal a plaintext payload as a versioned record.
    ///
    /// # Errors
    ///
    /// Returns [`EnvelopeError::Closed`] when the session is closed,
    /// [`EnvelopeError::Limit`] when the payload alone exceeds the byte limit,
    /// and [`EnvelopeError::KeySchedule`] or [`EnvelopeError::Sequence`] when
    /// rekeying fails. Any error closes the session.
    pub fn seal(
        &mut self,
        content_type: ContentType,
        operation_id: Option<OperationId>,
        plaintext: &[u8],
    ) -> Result<Vec<u8>, EnvelopeError> {
        if self.closed {
            return Err(EnvelopeError::Closed);
        }
        let result = self.seal_record(content_type, operation_id, plaintext);
        if result.is_err() {
            self.closed = true;
        }
        result
    }

    fn seal_record(
        &mut self,
        content_type: ContentType,
        operation_id: Option<OperationId>,
        plaintext: &[u8],
    ) -> Result<Vec<u8>, EnvelopeError> {
        let payload_len = u32::try_from(plaintext.len()).map_err(|_| EnvelopeError::Limit)?;
        let payload_len_u64 = u64::from(payload_len);
        self.roll_send_epoch_if_needed(payload_len_u64)?;

        let header_len = FIXED_HEADER_LEN
            + if operation_id.is_some() {
                OPERATION_ID_LEN
            } else {
                0
            };
        let mut record = Vec::with_capacity(header_len + plaintext.len() + TAG_LEN);
        record.push(ENVELOPE_VERSION);
        record.extend_from_slice(&self.send.epoch.to_be_bytes());
        record.push(u8::from(content_type));
        record.push(if operation_id.is_some() {
            FLAG_OPERATION_ID
        } else {
            0
        });
        record.extend_from_slice(&self.send.seq.to_be_bytes());
        record.extend_from_slice(&payload_len.to_be_bytes());
        if let Some(id) = operation_id {
            record.extend_from_slice(id.as_bytes());
        }

        let aad = self.aad(&record, self.send.direction);
        let nonce = self.send.nonce()?;
        let cipher =
            Aes256Gcm::new_from_slice(&self.send.key[..]).map_err(|_| EnvelopeError::InvalidKey)?;
        let ciphertext = cipher
            .encrypt(
                &nonce,
                Payload {
                    msg: plaintext,
                    aad: &aad,
                },
            )
            .map_err(|_| EnvelopeError::Malformed)?;
        record.extend_from_slice(&ciphertext);

        self.send.seq = self
            .send
            .seq
            .checked_add(1)
            .ok_or(EnvelopeError::Sequence)?;
        self.send.records = self.send.records.saturating_add(1);
        self.send.bytes = self.send.bytes.saturating_add(payload_len_u64);
        Ok(record)
    }

    /// Verify and decrypt a record.
    ///
    /// # Errors
    ///
    /// Returns the matching [`EnvelopeError`] when the record is malformed,
    /// unsupported, out of sequence, or fails authentication. Any error closes
    /// the session.
    pub fn open(&mut self, record: &[u8]) -> Result<OpenedRecord, EnvelopeError> {
        if self.closed {
            return Err(EnvelopeError::Closed);
        }
        let result = self.open_record(record);
        if result.is_err() {
            self.closed = true;
        }
        result
    }

    fn open_record(&mut self, record: &[u8]) -> Result<OpenedRecord, EnvelopeError> {
        let header = parse_header(record)?;
        let payload_len_u64 = u64::from(header.payload_len);
        self.roll_recv_epoch_if_needed(payload_len_u64)?;

        if header.epoch != self.recv.epoch || header.seq != self.recv.seq {
            return Err(EnvelopeError::Sequence);
        }

        let aad = self.aad(&record[..header.header_len], self.recv.direction);
        let nonce = self.recv.nonce()?;
        let cipher =
            Aes256Gcm::new_from_slice(&self.recv.key[..]).map_err(|_| EnvelopeError::InvalidKey)?;
        let plaintext = cipher
            .decrypt(
                &nonce,
                Payload {
                    msg: &record[header.header_len..],
                    aad: &aad,
                },
            )
            .map_err(|_| EnvelopeError::Authentication)?;

        self.recv.seq = self
            .recv
            .seq
            .checked_add(1)
            .ok_or(EnvelopeError::Sequence)?;
        self.recv.records = self.recv.records.saturating_add(1);
        self.recv.bytes = self.recv.bytes.saturating_add(payload_len_u64);

        Ok(OpenedRecord {
            content_type: header.content_type,
            operation_id: header.operation_id,
            plaintext,
        })
    }

    /// Roll the send epoch when the next record would exceed a limit.
    fn roll_send_epoch_if_needed(&mut self, payload_len: u64) -> Result<(), EnvelopeError> {
        if self.send.needs_rekey(payload_len, self.limits) {
            if self.send.records == 0 {
                // The record alone exceeds the limits; rekeying cannot make it fit.
                return Err(EnvelopeError::Limit);
            }
            self.send.rekey()?;
        }
        Ok(())
    }

    /// Roll the receive epoch when the next record would exceed a limit.
    fn roll_recv_epoch_if_needed(&mut self, payload_len: u64) -> Result<(), EnvelopeError> {
        if self.recv.needs_rekey(payload_len, self.limits) {
            if self.recv.records == 0 {
                // The record alone exceeds the limits; rekeying cannot make it fit.
                return Err(EnvelopeError::Limit);
            }
            self.recv.rekey()?;
        }
        Ok(())
    }

    fn aad(&self, header: &[u8], direction: u8) -> Vec<u8> {
        let mut aad = Vec::with_capacity(header.len() + 1 + SESSION_ID_LEN + EXPORTER_HASH_LEN);
        aad.extend_from_slice(header);
        aad.push(direction);
        aad.extend_from_slice(&self.session_id);
        aad.extend_from_slice(&self.exporter_hash);
        aad
    }

    /// Erase the session keys and close the session.
    pub fn zeroize(&mut self) {
        self.send.zeroize();
        self.recv.zeroize();
        self.closed = true;
    }

    #[cfg(test)]
    pub(crate) fn key_material(&self) -> ([u8; 32], [u8; 12], [u8; 32], [u8; 12]) {
        (*self.send.key, *self.send.iv, *self.recv.key, *self.recv.iv)
    }
}

impl Drop for EnvelopeSession {
    fn drop(&mut self) {
        self.zeroize();
    }
}
