//! Long-running action handles: the operation id, its steps, progress and
//! final outcome.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::envelope::ActionError;

/// The handle a long-running action answers at once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationHandle {
    /// The operation's id, read back with `node.operation`.
    pub operation_id: String,
}

impl OperationHandle {
    /// Build a handle for `operation_id`.
    #[must_use]
    pub fn new(operation_id: impl Into<String>) -> Self {
        Self {
            operation_id: operation_id.into(),
        }
    }
}

/// One step of a long-running action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationStep {
    /// What the step is doing.
    pub message: String,
    /// 0..=100, or absent while the provider cannot estimate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent: Option<u32>,
}

/// How a finished operation ended.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum OperationOutcome {
    /// The action succeeded and carries its result.
    Succeeded {
        /// The action's result.
        data: Value,
    },
    /// The action failed with a code and message.
    Failed {
        /// The failure.
        error: ActionError,
    },
}

/// One operation's state: its steps so far, its progress, and its outcome once
/// it has finished.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Operation {
    /// The operation's id.
    pub id: String,
    /// The action the operation runs.
    pub action: String,
    /// The steps reported so far.
    #[serde(default)]
    pub steps: Vec<OperationStep>,
    /// The latest progress, 0..=100.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<u32>,
    /// The outcome once the operation finished; absent while it runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<OperationOutcome>,
}

impl Operation {
    /// Start an operation with no steps yet.
    #[must_use]
    pub fn new(id: impl Into<String>, action: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            action: action.into(),
            steps: Vec::new(),
            progress: None,
            outcome: None,
        }
    }

    /// Record one step and update progress.
    pub fn push_step(&mut self, message: impl Into<String>, percent: Option<u32>) {
        if percent.is_some() {
            self.progress = percent;
        }
        self.steps.push(OperationStep {
            message: message.into(),
            percent,
        });
    }

    /// Finish the operation with a successful result.
    pub fn succeed(&mut self, data: Value) {
        self.progress = Some(100);
        self.outcome = Some(OperationOutcome::Succeeded { data });
    }

    /// Finish the operation with a failure.
    pub fn fail(&mut self, error: ActionError) {
        self.outcome = Some(OperationOutcome::Failed { error });
    }

    /// Whether the operation has finished.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.outcome.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::envelope::ErrorCode;
    use serde_json::json;

    #[test]
    fn an_operation_records_steps_progress_and_a_successful_outcome() {
        let mut operation = Operation::new("op-1", "instance.create");
        operation.push_step("creating the instance", Some(10));
        operation.push_step("starting the instance", Some(80));

        assert!(!operation.is_finished());
        let encoded = serde_json::to_value(&operation).expect("encoded");
        assert_eq!(encoded["id"], "op-1");
        assert_eq!(encoded["progress"], 80);
        assert_eq!(encoded["steps"][0]["percent"], 10);
        assert!(encoded.get("outcome").is_none());

        operation.succeed(json!({ "provider_id": "leaf-1" }));
        let encoded = serde_json::to_value(&operation).expect("encoded");
        assert_eq!(encoded["progress"], 100);
        assert_eq!(encoded["outcome"]["status"], "succeeded");
        assert_eq!(encoded["outcome"]["data"]["provider_id"], "leaf-1");
        let decoded: Operation = serde_json::from_value(encoded).expect("decoded");
        assert_eq!(decoded, operation);
    }

    #[test]
    fn a_failed_operation_carries_the_provider_message() {
        let mut operation = Operation::new("op-2", "instance.create");
        operation.fail(ActionError::new(ErrorCode::Unavailable, "incus refused"));
        let encoded = serde_json::to_value(&operation).expect("encoded");
        assert_eq!(encoded["outcome"]["status"], "failed");
        assert_eq!(encoded["outcome"]["error"]["code"], "unavailable");
        assert_eq!(encoded["outcome"]["error"]["message"], "incus refused");
    }

    #[test]
    fn a_step_without_a_percentage_leaves_progress_unchanged() {
        let mut operation = Operation::new("op-3", "media.download");
        operation.push_step("requesting the image", Some(10));
        operation.push_step("waiting", None);

        assert_eq!(operation.progress, Some(10));
        let encoded = serde_json::to_value(&operation).expect("encoded");
        assert!(encoded["steps"][1].get("percent").is_none());
    }

    #[test]
    fn an_operation_handle_round_trips() {
        let handle = OperationHandle::new("op-1");
        assert_eq!(
            serde_json::to_value(&handle).expect("encoded"),
            json!({ "operation_id": "op-1" })
        );
        let decoded: OperationHandle =
            serde_json::from_value(json!({ "operation_id": "op-1" })).expect("decoded");
        assert_eq!(decoded, handle);
    }
}
