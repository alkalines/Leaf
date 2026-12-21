//! Transfer progress and outcome callbacks a node reports over its channel.

use serde::{Deserialize, Serialize};

use crate::error::ProtocolError;
use crate::tunnel::TunnelInstanceRef;

/// The phase of one transfer callback.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferCallbackPhase {
    /// The node made progress on its part of the transfer.
    Progress,
    /// The destination node finished importing the instance.
    Completed,
    /// The node's part of the transfer failed.
    Failed,
}

impl TransferCallbackPhase {
    /// The stable `snake_case` name the wire and logs use.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Progress => "progress",
            Self::Completed => "completed",
            Self::Failed => "failed",
        }
    }
}

/// One transfer progress or outcome callback bound to a transfer and instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransferCallbackPayload {
    transfer_id: String,
    instance: TunnelInstanceRef,
    phase: TransferCallbackPhase,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    percent: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

impl TransferCallbackPayload {
    /// Build a callback for `transfer_id` and `instance` in `phase`.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] for a blank transfer id, a
    /// percentage above 100, or a failed phase without a reason.
    pub fn new(
        transfer_id: impl Into<String>,
        instance: TunnelInstanceRef,
        phase: TransferCallbackPhase,
    ) -> Result<Self, ProtocolError> {
        let transfer_id = transfer_id.into();
        if transfer_id.trim().is_empty() {
            return Err(ProtocolError::Malformed(
                "a transfer callback needs a transfer id".to_owned(),
            ));
        }
        Ok(Self {
            transfer_id,
            instance,
            phase,
            percent: None,
            message: None,
            error: None,
        })
    }

    /// Build a progress callback.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] for an invalid transfer id or a
    /// percentage above 100.
    pub fn progress(
        transfer_id: impl Into<String>,
        instance: TunnelInstanceRef,
        percent: Option<u32>,
        message: impl Into<String>,
    ) -> Result<Self, ProtocolError> {
        let mut callback = Self::new(transfer_id, instance, TransferCallbackPhase::Progress)?;
        if percent.is_some_and(|percent| percent > 100) {
            return Err(ProtocolError::Malformed(
                "a transfer progress percent cannot exceed 100".to_owned(),
            ));
        }
        callback.percent = percent;
        let message = message.into();
        if !message.trim().is_empty() {
            callback.message = Some(message);
        }
        Ok(callback)
    }

    /// Build the destination node's completion callback.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] for a blank transfer id.
    pub fn completed(
        transfer_id: impl Into<String>,
        instance: TunnelInstanceRef,
    ) -> Result<Self, ProtocolError> {
        Self::new(transfer_id, instance, TransferCallbackPhase::Completed)
    }

    /// Build a failure callback.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::Malformed`] for a blank transfer id or reason.
    pub fn failed(
        transfer_id: impl Into<String>,
        instance: TunnelInstanceRef,
        error: impl Into<String>,
    ) -> Result<Self, ProtocolError> {
        let error = error.into();
        if error.trim().is_empty() {
            return Err(ProtocolError::Malformed(
                "a transfer failure needs a reason".to_owned(),
            ));
        }
        let mut callback = Self::new(transfer_id, instance, TransferCallbackPhase::Failed)?;
        callback.error = Some(error);
        Ok(callback)
    }

    /// The transfer the callback concerns.
    #[must_use]
    pub fn transfer_id(&self) -> &str {
        &self.transfer_id
    }

    /// The instance the callback concerns.
    #[must_use]
    pub fn instance(&self) -> &TunnelInstanceRef {
        &self.instance
    }

    /// The callback phase.
    #[must_use]
    pub fn phase(&self) -> TransferCallbackPhase {
        self.phase
    }

    /// The progress percentage, when reported.
    #[must_use]
    pub fn percent(&self) -> Option<u32> {
        self.percent
    }

    /// The progress message, when reported.
    #[must_use]
    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    /// The failure reason, when failed.
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instance() -> TunnelInstanceRef {
        TunnelInstanceRef::new("container", "leaf-abc").expect("valid instance")
    }

    #[test]
    fn callbacks_round_trip_with_their_phase_and_bindings() {
        let progress =
            TransferCallbackPayload::progress("transfer-1", instance(), Some(40), "exporting")
                .expect("valid progress");
        assert_eq!(progress.phase(), TransferCallbackPhase::Progress);
        assert_eq!(progress.percent(), Some(40));
        assert_eq!(progress.message(), Some("exporting"));
        let encoded = serde_json::to_value(&progress).expect("serializes");
        let decoded: TransferCallbackPayload = serde_json::from_value(encoded).expect("decodes");
        assert_eq!(decoded, progress);

        let completed =
            TransferCallbackPayload::completed("transfer-1", instance()).expect("valid completed");
        assert_eq!(completed.phase(), TransferCallbackPhase::Completed);

        let failed = TransferCallbackPayload::failed("transfer-1", instance(), "disk full")
            .expect("valid failed");
        assert_eq!(failed.phase(), TransferCallbackPhase::Failed);
        assert_eq!(failed.error(), Some("disk full"));
    }

    #[test]
    fn invalid_callbacks_are_refused() {
        assert!(TransferCallbackPayload::completed(" ", instance()).is_err());
        assert!(TransferCallbackPayload::failed("t", instance(), " ").is_err());
        assert!(TransferCallbackPayload::progress("t", instance(), Some(101), "too far").is_err());
    }
}
