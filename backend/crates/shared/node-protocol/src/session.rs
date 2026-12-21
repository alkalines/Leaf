//! Protocol messages carried inside an established post-quantum envelope.

use pq_envelope::{ContentType, EnvelopeSession, OperationId};

use crate::control::ControlMessage;
use crate::error::ProtocolError;
use crate::frame::BinaryFrame;

/// A record opened from the envelope, tagged by its content type.
#[derive(Debug, Clone, PartialEq)]
pub enum ProtocolMessage {
    /// A versioned typed JSON control message.
    Control(ControlMessage),
    /// A bounded binary frame.
    Binary(BinaryFrame),
}

/// One connection's envelope session plus the protocol framing on top.
pub struct ProtocolSession {
    envelope: EnvelopeSession,
}

impl ProtocolSession {
    /// Wrap an established envelope session.
    #[must_use]
    pub fn new(envelope: EnvelopeSession) -> Self {
        Self { envelope }
    }

    /// The envelope session identifier shared by both ends.
    #[must_use]
    pub fn session_id(&self) -> [u8; 16] {
        self.envelope.session_id()
    }

    /// Seal a control message into an envelope record.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Oversized`] when the message exceeds the
    /// control bound and any envelope failure otherwise.
    pub fn seal_control(
        &mut self,
        message: &ControlMessage,
        operation_id: Option<OperationId>,
    ) -> Result<Vec<u8>, ProtocolError> {
        let payload = message.encode()?;
        Ok(self
            .envelope
            .seal(ContentType::ControlJson, operation_id, &payload)?)
    }

    /// Seal a binary frame into an envelope record.
    ///
    /// # Errors
    ///
    /// Returns any envelope failure.
    pub fn seal_binary(
        &mut self,
        frame: &BinaryFrame,
        operation_id: Option<OperationId>,
    ) -> Result<Vec<u8>, ProtocolError> {
        let payload = frame.encode();
        Ok(self
            .envelope
            .seal(ContentType::BinaryFrame, operation_id, &payload)?)
    }

    /// Open one envelope record as a control message or a binary frame.
    ///
    /// # Errors
    ///
    /// Returns any envelope failure or a decode error for the record's content
    /// type.
    pub fn open(&mut self, record: &[u8]) -> Result<ProtocolMessage, ProtocolError> {
        let opened = self.envelope.open(record)?;
        match opened.content_type {
            ContentType::ControlJson => Ok(ProtocolMessage::Control(ControlMessage::decode(
                &opened.plaintext,
            )?)),
            ContentType::BinaryFrame => Ok(ProtocolMessage::Binary(BinaryFrame::decode(
                &opened.plaintext,
            )?)),
        }
    }
}
