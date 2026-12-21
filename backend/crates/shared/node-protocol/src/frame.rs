//! Bounded binary frames for console, VNC, file, backup, and archive bytes.

use crate::error::ProtocolError;

/// The largest plaintext payload a single binary frame carries (64 KiB).
pub const MAX_FRAME_CHUNK_BYTES: usize = 64 * 1024;

/// Fixed frame header length: stream id (4) + sequence (8) + flags (1).
const HEADER_LEN: usize = 13;

const FLAG_END: u8 = 0x01;

/// One bounded chunk of a binary stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinaryFrame {
    stream_id: u32,
    sequence: u64,
    end: bool,
    data: Vec<u8>,
}

impl BinaryFrame {
    /// Build a frame for `stream_id` at `sequence`, marking the last chunk with
    /// `end`.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] for a zero stream id or an empty
    /// non-terminal frame, and [`ProtocolError::Oversized`] when the payload
    /// exceeds [`MAX_FRAME_CHUNK_BYTES`].
    pub fn new(
        stream_id: u32,
        sequence: u64,
        end: bool,
        data: Vec<u8>,
    ) -> Result<Self, ProtocolError> {
        if stream_id == 0 {
            return Err(ProtocolError::Malformed(
                "a binary frame needs a non-zero stream id".to_owned(),
            ));
        }
        if data.len() > MAX_FRAME_CHUNK_BYTES {
            return Err(ProtocolError::Oversized {
                len: data.len(),
                max: MAX_FRAME_CHUNK_BYTES,
            });
        }
        if data.is_empty() && !end {
            return Err(ProtocolError::Malformed(
                "an empty binary frame must be terminal".to_owned(),
            ));
        }
        Ok(Self {
            stream_id,
            sequence,
            end,
            data,
        })
    }

    /// The stream this frame belongs to.
    #[must_use]
    pub fn stream_id(&self) -> u32 {
        self.stream_id
    }

    /// The frame's position in its stream.
    #[must_use]
    pub fn sequence(&self) -> u64 {
        self.sequence
    }

    /// Whether this is the last frame of the stream.
    #[must_use]
    pub fn is_end(&self) -> bool {
        self.end
    }

    /// The raw chunk bytes.
    #[must_use]
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// Encode the frame as a header followed by the raw bytes (no base64).
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(HEADER_LEN + self.data.len());
        bytes.extend_from_slice(&self.stream_id.to_be_bytes());
        bytes.extend_from_slice(&self.sequence.to_be_bytes());
        bytes.push(if self.end { FLAG_END } else { 0 });
        bytes.extend_from_slice(&self.data);
        bytes
    }

    /// Decode a frame produced by [`Self::encode`].
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] for a truncated header, an unknown
    /// flag, or a zero stream id, and [`ProtocolError::Oversized`] (see
    /// [`ProtocolError::Oversized`]) when the payload exceeds the bound.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtocolError> {
        if bytes.len() < HEADER_LEN {
            return Err(ProtocolError::Malformed(
                "binary frame is shorter than its header".to_owned(),
            ));
        }
        let stream_id = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        let sequence = u64::from_be_bytes([
            bytes[4], bytes[5], bytes[6], bytes[7], bytes[8], bytes[9], bytes[10], bytes[11],
        ]);
        let flags = bytes[12];
        if flags & !FLAG_END != 0 {
            return Err(ProtocolError::Malformed(
                "binary frame has unknown flags".to_owned(),
            ));
        }
        let data = bytes[HEADER_LEN..].to_vec();
        Self::new(stream_id, sequence, flags & FLAG_END != 0, data)
    }
}
