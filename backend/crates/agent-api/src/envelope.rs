//! The action envelope and the shared error model.
//!
//! A request is `{"action": "namespace.operation", "data": {...}}`; an answer is
//! `{"ok": true, "data": {...}}` or
//! `{"ok": false, "error": {"code": "...", "message": "..."}}`. The shapes are
//! enforced in both directions so a malformed answer cannot deserialize into a
//! contradictory state.

use leaf_kernel::error::DomainError;
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

/// Why an action envelope could not be parsed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EnvelopeError {
    /// The bytes were not valid JSON or did not match the envelope.
    #[error("invalid action envelope: {0}")]
    Json(String),
    /// The envelope decoded but its fields contradict each other.
    #[error("invalid action envelope: {0}")]
    Malformed(&'static str),
}

/// A request posted to the node agent's control endpoint.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActionRequest {
    action: String,
    #[serde(default)]
    data: Value,
}

impl ActionRequest {
    /// Build a request for `action` carrying `data`.
    #[must_use]
    pub fn new(action: impl Into<String>, data: Value) -> Self {
        Self {
            action: action.into(),
            data,
        }
    }

    /// Decode a request, refusing a blank action name.
    ///
    /// # Errors
    ///
    /// Returns [`EnvelopeError`] when the bytes are not an action envelope or
    /// the action name is blank.
    pub fn from_json(bytes: &[u8]) -> Result<Self, EnvelopeError> {
        let request: Self = serde_json::from_slice(bytes)
            .map_err(|error| EnvelopeError::Json(error.to_string()))?;
        if request.action.trim().is_empty() {
            return Err(EnvelopeError::Malformed("the action name is blank"));
        }
        Ok(request)
    }

    /// The namespaced action name.
    #[must_use]
    pub fn action(&self) -> &str {
        &self.action
    }

    /// The action's typed payload.
    #[must_use]
    pub fn data(&self) -> &Value {
        &self.data
    }

    /// Take the payload out of the request.
    #[must_use]
    pub fn into_data(self) -> Value {
        self.data
    }
}

/// The machine-readable failure code every answer carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// The agent does not serve the named action.
    UnknownAction,
    /// An input value failed validation.
    Validation,
    /// The named resource does not exist.
    NotFound,
    /// The operation contradicts the current state.
    Conflict,
    /// The caller is not allowed to perform the operation.
    Forbidden,
    /// A dependency the operation needs is unreachable.
    Unavailable,
    /// The node does not serve this operation.
    Unsupported,
    /// The operation cannot proceed with the current state or capacity.
    NotAcceptable,
    /// The caller must wait before retrying.
    RateLimited,
    /// The caller exceeded a rate limit.
    TooManyRequests,
    /// The agent failed for an unexpected reason.
    Internal,
}

impl ErrorCode {
    /// The code a domain rule maps to.
    #[must_use]
    pub fn from_domain(error: &DomainError) -> Self {
        match error {
            DomainError::Validation { .. } => Self::Validation,
            DomainError::NotFound { .. } => Self::NotFound,
            DomainError::Conflict(_) => Self::Conflict,
            DomainError::Forbidden => Self::Forbidden,
            DomainError::Unavailable(_) => Self::Unavailable,
            DomainError::Unsupported(_) => Self::Unsupported,
            DomainError::NotAcceptable(_) => Self::NotAcceptable,
            DomainError::RateLimited { .. } => Self::RateLimited,
            DomainError::TooManyRequests(_) => Self::TooManyRequests,
        }
    }

    /// Rebuild a domain error from a code and the message the node sent.
    ///
    /// The panel adapter uses this to map an answer's error back into the
    /// domain's vocabulary without knowing the transport.
    #[must_use]
    pub fn to_domain(self, message: impl Into<String>) -> DomainError {
        let message = message.into();
        match self {
            Self::Validation => DomainError::validation("agent", message),
            Self::NotFound => DomainError::not_found("resource"),
            Self::Conflict => DomainError::conflict(message),
            Self::Forbidden => DomainError::Forbidden,
            Self::Unavailable | Self::Internal => DomainError::unavailable(message),
            Self::Unsupported | Self::UnknownAction => DomainError::unsupported(message),
            Self::NotAcceptable => DomainError::not_acceptable(message),
            Self::RateLimited => DomainError::rate_limited(0),
            Self::TooManyRequests => DomainError::TooManyRequests(message),
        }
    }
}

/// A failure answer's code and human-readable message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionError {
    code: ErrorCode,
    message: String,
}

impl ActionError {
    /// Build an error with a code and message.
    #[must_use]
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    /// The error for an action the agent does not serve, naming the action.
    #[must_use]
    pub fn unknown_action(action: &str) -> Self {
        Self::new(
            ErrorCode::UnknownAction,
            format!("unknown action `{action}`"),
        )
    }

    /// Map a domain error, keeping its message.
    #[must_use]
    pub fn from_domain(error: &DomainError) -> Self {
        Self::new(ErrorCode::from_domain(error), error.to_string())
    }

    /// The machine-readable code.
    #[must_use]
    pub fn code(&self) -> ErrorCode {
        self.code
    }

    /// The human-readable message.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl From<DomainError> for ActionError {
    fn from(error: DomainError) -> Self {
        Self::from_domain(&error)
    }
}

/// An answer to an action: the result on success, an error on failure.
#[derive(Debug, Clone, PartialEq)]
pub enum ActionResponse {
    /// The action succeeded and carries its result under `data`.
    Success(Value),
    /// The action failed with a code and message.
    Failure(ActionError),
}

impl ActionResponse {
    /// A successful answer carrying `data`.
    #[must_use]
    pub fn success(data: Value) -> Self {
        Self::Success(data)
    }

    /// A successful answer carrying an empty object.
    #[must_use]
    pub fn empty() -> Self {
        Self::Success(Value::Object(serde_json::Map::new()))
    }

    /// A failure answer.
    #[must_use]
    pub fn failure(code: ErrorCode, message: impl Into<String>) -> Self {
        Self::Failure(ActionError::new(code, message))
    }

    /// A failure answer from an [`ActionError`].
    #[must_use]
    pub fn error(error: ActionError) -> Self {
        Self::Failure(error)
    }

    /// The unknown-action failure naming `action`.
    #[must_use]
    pub fn unknown_action(action: &str) -> Self {
        Self::Failure(ActionError::unknown_action(action))
    }

    /// A failure mapped from a domain error.
    #[must_use]
    pub fn from_domain(error: &DomainError) -> Self {
        Self::Failure(ActionError::from_domain(error))
    }

    /// Whether the answer is a success.
    #[must_use]
    pub fn is_ok(&self) -> bool {
        matches!(self, Self::Success(_))
    }

    /// The success payload, when the answer succeeded.
    #[must_use]
    pub fn data(&self) -> Option<&Value> {
        match self {
            Self::Success(data) => Some(data),
            Self::Failure(_) => None,
        }
    }

    /// The error, when the answer failed.
    #[must_use]
    pub fn action_error(&self) -> Option<&ActionError> {
        match self {
            Self::Success(_) => None,
            Self::Failure(error) => Some(error),
        }
    }

    /// Turn the answer into the result the caller decodes.
    ///
    /// # Errors
    ///
    /// Returns the answer's [`ActionError`] when it failed.
    pub fn into_result(self) -> Result<Value, ActionError> {
        match self {
            Self::Success(data) => Ok(data),
            Self::Failure(error) => Err(error),
        }
    }

    /// Decode an answer, refusing an inconsistent `ok` flag.
    ///
    /// # Errors
    ///
    /// Returns [`EnvelopeError`] when the bytes are not a valid answer.
    pub fn from_json(bytes: &[u8]) -> Result<Self, EnvelopeError> {
        serde_json::from_slice(bytes).map_err(|error| EnvelopeError::Json(error.to_string()))
    }

    /// Encode the answer as JSON.
    ///
    /// # Errors
    ///
    /// Returns [`EnvelopeError`] when the value cannot be encoded.
    pub fn to_json(&self) -> Result<Vec<u8>, EnvelopeError> {
        serde_json::to_vec(self).map_err(|error| EnvelopeError::Json(error.to_string()))
    }
}

impl Serialize for ActionResponse {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        #[derive(Serialize)]
        struct Raw<'a> {
            ok: bool,
            #[serde(skip_serializing_if = "Option::is_none")]
            data: Option<&'a Value>,
            #[serde(skip_serializing_if = "Option::is_none")]
            error: Option<&'a ActionError>,
        }

        match self {
            Self::Success(data) => Raw {
                ok: true,
                data: Some(data),
                error: None,
            }
            .serialize(serializer),
            Self::Failure(error) => Raw {
                ok: false,
                data: None,
                error: Some(error),
            }
            .serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for ActionResponse {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct Raw {
            ok: bool,
            #[serde(default)]
            data: Option<Value>,
            #[serde(default)]
            error: Option<ActionError>,
        }

        let raw = Raw::deserialize(deserializer)?;
        match (raw.ok, raw.data, raw.error) {
            (true, Some(data), None) => Ok(Self::Success(data)),
            (false, None, Some(error)) => Ok(Self::Failure(error)),
            (true, None, None) => Err(D::Error::custom("a successful answer must carry `data`")),
            (true, _, Some(_)) => Err(D::Error::custom(
                "a successful answer must not carry `error`",
            )),
            (false, _, None) => Err(D::Error::custom("a failed answer must carry `error`")),
            (false, Some(_), Some(_)) => {
                Err(D::Error::custom("a failed answer must not carry `data`"))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_action_request_round_trips_through_json() {
        let request = ActionRequest::new("wings.create_server", json!({ "uuid": "abc" }));
        let encoded = serde_json::to_vec(&request).expect("encoded");
        let decoded = ActionRequest::from_json(&encoded).expect("decoded");

        assert_eq!(decoded.action(), "wings.create_server");
        assert_eq!(decoded.data()["uuid"], "abc");
        assert_eq!(decoded, request);
    }

    #[test]
    fn a_blank_action_name_is_refused() {
        let error = ActionRequest::from_json(br#"{"action":"  ","data":{}}"#)
            .expect_err("blank action refused");
        assert!(error.to_string().contains("blank"), "{error}");
    }

    #[test]
    fn answers_use_the_documented_envelope_shape() {
        let success = ActionResponse::success(json!({ "provider_id": "leaf-1" }));
        let failure = ActionResponse::failure(ErrorCode::NotFound, "instance `leaf-1` not found");

        assert_eq!(
            serde_json::to_value(&success).expect("encoded"),
            json!({ "ok": true, "data": { "provider_id": "leaf-1" } })
        );
        assert_eq!(
            serde_json::to_value(&failure).expect("encoded"),
            json!({
                "ok": false,
                "error": { "code": "not_found", "message": "instance `leaf-1` not found" }
            })
        );

        let round_trip =
            ActionResponse::from_json(&success.to_json().expect("bytes")).expect("decoded success");
        assert_eq!(round_trip, success);
        let round_trip =
            ActionResponse::from_json(&failure.to_json().expect("bytes")).expect("decoded failure");
        assert_eq!(round_trip, failure);
    }

    #[test]
    fn inconsistent_answers_are_rejected() {
        let cases = [
            r#"{"ok":true}"#,
            r#"{"ok":true,"data":{},"error":{"code":"conflict","message":"x"}}"#,
            r#"{"ok":false}"#,
            r#"{"ok":false,"data":{},"error":{"code":"conflict","message":"x"}}"#,
        ];
        for case in cases {
            assert!(
                ActionResponse::from_json(case.as_bytes()).is_err(),
                "{case} must be rejected"
            );
        }
    }

    #[test]
    fn an_unknown_action_names_the_action() {
        let response = ActionResponse::unknown_action("incus.nope");
        let error = response.action_error().expect("an error");

        assert_eq!(error.code(), ErrorCode::UnknownAction);
        assert!(
            error.message().contains("incus.nope"),
            "{}",
            error.message()
        );
        assert!(!response.is_ok());
    }

    #[test]
    fn error_codes_map_to_domain_errors_and_back() {
        let cases = [
            (
                DomainError::validation("field", "bad"),
                ErrorCode::Validation,
            ),
            (DomainError::not_found("instance"), ErrorCode::NotFound),
            (DomainError::conflict("busy"), ErrorCode::Conflict),
            (DomainError::Forbidden, ErrorCode::Forbidden),
            (DomainError::unavailable("incus"), ErrorCode::Unavailable),
            (DomainError::unsupported("raid"), ErrorCode::Unsupported),
            (
                DomainError::not_acceptable("too full"),
                ErrorCode::NotAcceptable,
            ),
            (DomainError::rate_limited(3), ErrorCode::RateLimited),
            (
                DomainError::TooManyRequests("slow down".to_owned()),
                ErrorCode::TooManyRequests,
            ),
        ];

        for (domain, expected) in cases {
            assert_eq!(ErrorCode::from_domain(&domain), expected);
            let mapped = ActionError::from_domain(&domain);
            assert_eq!(mapped.code(), expected);
            assert_eq!(mapped.message(), domain.to_string());
            let rebuilt = mapped.code().to_domain(mapped.message());
            assert_eq!(ErrorCode::from_domain(&rebuilt), expected);
        }
    }

    #[test]
    fn a_not_found_code_rebuilds_a_not_found_domain_error() {
        let rebuilt = ErrorCode::NotFound.to_domain("instance `leaf-1` not found");
        assert_eq!(rebuilt, DomainError::not_found("resource"));
    }

    #[test]
    fn a_conflict_code_keeps_its_message() {
        let rebuilt = ErrorCode::Conflict.to_domain("the pool holds volumes");
        assert_eq!(rebuilt, DomainError::conflict("the pool holds volumes"));
    }
}
