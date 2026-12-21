//! The broker's typed Docker request model and endpoint allowlist.
//!
//! Requests are a method, a path with optional query, and an optional JSON
//! body. The broker parses the path against an allowlist of container,
//! exec, image, and network endpoints, validates query parameters, and
//! validates the body against the typed workload specification before the
//! request can reach the Docker transport.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::BrokerError;
use crate::policy::BrokerPolicy;
use crate::workload::{validate_container_create, validate_exec_create, validate_exec_start};

/// Upper bound on a request path, in bytes.
pub const MAX_PATH_BYTES: usize = 512;
/// Upper bound on a container, exec, or network identifier, in bytes.
pub const MAX_ID_BYTES: usize = 128;

/// One Docker request the broker may forward.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DockerRequest {
    /// HTTP method, upper case (`GET`, `POST`, or `DELETE`).
    pub method: String,
    /// Docker API path with an optional query string.
    pub path: String,
    /// JSON request body, when the endpoint takes one.
    #[serde(default)]
    pub body: Option<Value>,
}

/// One Docker response returned by the transport.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DockerResponse {
    /// HTTP status code.
    pub status: u16,
    /// Response body as JSON, or a string for plain-text responses.
    pub body: Value,
}

/// A request that passed endpoint and body validation.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ValidatedRequest {
    /// HTTP method.
    pub method: String,
    /// Request path including the query string.
    pub path: String,
    /// Validated and re-serialized body, when the endpoint takes one.
    pub body: Option<Value>,
}

/// The endpoints the broker allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Endpoint {
    Ping,
    Version,
    ListContainers,
    CreateContainer,
    ContainerAction,
    DeleteContainer,
    InspectContainer,
    ContainerLogs,
    AttachContainer,
    CreateExec,
    StartExec,
    ResizeExec,
    InspectExec,
    InspectImage,
    ListNetworks,
    InspectNetwork,
}

/// Validate a request against the endpoint allowlist and the broker policy.
///
/// # Errors
///
/// Returns [`BrokerError::Refused`] for a disallowed endpoint, field, or
/// policy violation, and [`BrokerError::Malformed`] for a structurally invalid
/// request.
pub(crate) fn validate_request(
    policy: &BrokerPolicy,
    request: &DockerRequest,
) -> Result<ValidatedRequest, BrokerError> {
    let method = request.method.to_ascii_uppercase();
    if !matches!(method.as_str(), "GET" | "POST" | "DELETE") {
        return Err(refused("method", "method is not allowed"));
    }
    if request.method != method {
        return Err(malformed("method", "must be upper case"));
    }
    let (path, query) = split_path(&request.path)?;
    let query = parse_query(query)?;
    let endpoint = match_endpoint(policy, &method, path, &query)?;
    let body = validate_body(policy, endpoint, request.body.clone())?;
    Ok(ValidatedRequest {
        method,
        path: request.path.clone(),
        body,
    })
}

fn refused(field: &str, reason: &str) -> BrokerError {
    BrokerError::Refused {
        field: field.to_owned(),
        reason: reason.to_owned(),
    }
}

fn malformed(field: &str, reason: &str) -> BrokerError {
    BrokerError::Malformed {
        field: field.to_owned(),
        reason: reason.to_owned(),
    }
}

/// Split a path into its path and query parts and validate the path shape.
fn split_path(path: &str) -> Result<(&str, &str), BrokerError> {
    if path.is_empty() || !path.starts_with('/') {
        return Err(malformed("path", "must start with `/`"));
    }
    if path.len() > MAX_PATH_BYTES {
        return Err(malformed("path", "is too long"));
    }
    if path
        .chars()
        .any(|character| character == '\\' || character.is_control())
    {
        return Err(malformed("path", "contains control characters"));
    }
    let (path_part, query_part) = match path.split_once('?') {
        Some((path_part, query_part)) => (path_part, query_part),
        None => (path, ""),
    };
    if path_part.contains('%') {
        return Err(malformed("path", "percent-encoding is not allowed"));
    }
    let trimmed = path_part.strip_prefix('/').unwrap_or(path_part);
    if trimmed.is_empty() {
        return Err(malformed("path", "must name an endpoint"));
    }
    for segment in trimmed.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(malformed("path", "contains an invalid path segment"));
        }
        if !segment
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "._:@-".contains(character))
        {
            return Err(malformed("path", "contains an invalid path character"));
        }
    }
    Ok((path_part, query_part))
}

fn parse_query(query: &str) -> Result<Vec<(String, String)>, BrokerError> {
    if query.is_empty() {
        return Ok(Vec::new());
    }
    if query.len() > MAX_PATH_BYTES {
        return Err(malformed("query", "is too long"));
    }
    let mut pairs: Vec<(String, String)> = Vec::new();
    for part in query.split('&') {
        if part.is_empty() {
            return Err(malformed("query", "contains an empty parameter"));
        }
        let (key, value) = part.split_once('=').unwrap_or((part, ""));
        if key.is_empty() || key.len() > 64 {
            return Err(malformed("query", "parameter name is invalid"));
        }
        if !key
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-'))
        {
            return Err(malformed(
                "query",
                "parameter name contains invalid characters",
            ));
        }
        if value.len() > 256
            || !value
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || "_.:,+-".contains(character))
        {
            return Err(malformed(
                "query",
                "parameter value contains invalid characters",
            ));
        }
        if pairs.iter().any(|(existing, _)| existing == key) {
            return Err(malformed("query", "contains a duplicate parameter"));
        }
        pairs.push((key.to_owned(), value.to_owned()));
    }
    Ok(pairs)
}

fn match_endpoint(
    policy: &BrokerPolicy,
    method: &str,
    path: &str,
    query: &[(String, String)],
) -> Result<Endpoint, BrokerError> {
    if method == "GET"
        && let Some(image) = path
            .strip_prefix("/images/")
            .and_then(|rest| rest.strip_suffix("/json"))
    {
        ensure_no_query(query)?;
        validate_image_path(image)?;
        policy.validate_image("path", image)?;
        return Ok(Endpoint::InspectImage);
    }
    let segments: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    match (method, segments.as_slice()) {
        ("GET", ["_ping"]) => {
            ensure_no_query(query)?;
            Ok(Endpoint::Ping)
        }
        ("GET", ["version"]) => {
            ensure_no_query(query)?;
            Ok(Endpoint::Version)
        }
        ("GET", ["containers", "json"]) => {
            ensure_query_keys(query, &["all", "limit"])?;
            validate_list_query(query)?;
            Ok(Endpoint::ListContainers)
        }
        ("POST", ["containers", "create"]) => {
            ensure_query_keys(query, &["name"])?;
            if let Some(name) = query_value(query, "name") {
                validate_identifier("name", name)?;
            }
            Ok(Endpoint::CreateContainer)
        }
        ("POST", ["containers", id, action])
            if matches!(*action, "start" | "stop" | "kill" | "restart") =>
        {
            validate_identifier("path", id)?;
            validate_container_action_query(action, query)?;
            Ok(Endpoint::ContainerAction)
        }
        ("DELETE", ["containers", id]) => {
            validate_identifier("path", id)?;
            ensure_query_keys(query, &["force", "v"])?;
            validate_bool_queries(query)?;
            Ok(Endpoint::DeleteContainer)
        }
        ("GET", ["containers", id, "json"]) => {
            validate_identifier("path", id)?;
            ensure_no_query(query)?;
            Ok(Endpoint::InspectContainer)
        }
        ("GET", ["containers", id, "logs"]) => {
            validate_identifier("path", id)?;
            ensure_query_keys(
                query,
                &["follow", "stdout", "stderr", "tail", "since", "timestamps"],
            )?;
            validate_logs_query(query)?;
            Ok(Endpoint::ContainerLogs)
        }
        ("POST", ["containers", id, "attach"]) => {
            validate_identifier("path", id)?;
            ensure_query_keys(query, &["stream", "stdout", "stderr", "stdin", "logs"])?;
            validate_bool_queries(query)?;
            Ok(Endpoint::AttachContainer)
        }
        ("POST", ["containers", id, "exec"]) => {
            validate_identifier("path", id)?;
            ensure_no_query(query)?;
            Ok(Endpoint::CreateExec)
        }
        ("POST", ["exec", id, "start"]) => {
            validate_identifier("path", id)?;
            ensure_no_query(query)?;
            Ok(Endpoint::StartExec)
        }
        ("POST", ["exec", id, "resize"]) => {
            validate_identifier("path", id)?;
            ensure_query_keys(query, &["h", "w"])?;
            validate_dimension_queries(query)?;
            Ok(Endpoint::ResizeExec)
        }
        ("GET", ["exec", id, "json"]) => {
            validate_identifier("path", id)?;
            ensure_no_query(query)?;
            Ok(Endpoint::InspectExec)
        }
        ("GET", ["networks"]) => {
            ensure_no_query(query)?;
            Ok(Endpoint::ListNetworks)
        }
        ("GET", ["networks", network]) => {
            validate_network_identifier(network)?;
            ensure_no_query(query)?;
            policy.validate_network("path", network)?;
            Ok(Endpoint::InspectNetwork)
        }
        _ => Err(refused("path", "endpoint is not allowed")),
    }
}

fn validate_body(
    policy: &BrokerPolicy,
    endpoint: Endpoint,
    body: Option<Value>,
) -> Result<Option<Value>, BrokerError> {
    match endpoint {
        Endpoint::CreateContainer => Ok(Some(validate_container_create(policy, body)?)),
        Endpoint::CreateExec => Ok(Some(validate_exec_create(body)?)),
        Endpoint::StartExec => Ok(Some(validate_exec_start(body)?)),
        _ => {
            if body.is_some() {
                return Err(malformed("body", "body is not allowed for this endpoint"));
            }
            Ok(None)
        }
    }
}

fn ensure_no_query(query: &[(String, String)]) -> Result<(), BrokerError> {
    if query.is_empty() {
        Ok(())
    } else {
        Err(refused("query", "query parameters are not allowed"))
    }
}

fn ensure_query_keys(query: &[(String, String)], allowed: &[&str]) -> Result<(), BrokerError> {
    for (key, _) in query {
        if !allowed.contains(&key.as_str()) {
            return Err(refused(
                "query",
                &format!("query parameter `{key}` is not allowed"),
            ));
        }
    }
    Ok(())
}

fn query_value<'a>(query: &'a [(String, String)], key: &str) -> Option<&'a str> {
    query
        .iter()
        .find(|(existing, _)| existing == key)
        .map(|(_, value)| value.as_str())
}

fn validate_identifier(field: &str, value: &str) -> Result<(), BrokerError> {
    let valid = !value.is_empty()
        && value.len() <= MAX_ID_BYTES
        && value
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_alphanumeric())
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "_.-".contains(character));
    if valid {
        Ok(())
    } else {
        Err(malformed(field, "identifier contains invalid characters"))
    }
}

fn validate_network_identifier(value: &str) -> Result<(), BrokerError> {
    let valid = !value.is_empty()
        && value.len() <= MAX_ID_BYTES
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "_.-".contains(character));
    if valid {
        Ok(())
    } else {
        Err(malformed(
            "path",
            "network identifier contains invalid characters",
        ))
    }
}

fn validate_image_path(image: &str) -> Result<(), BrokerError> {
    let valid = !image.is_empty()
        && image.len() <= 256
        && !image.contains("..")
        && !image.split('/').any(str::is_empty)
        && image
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "._/:@-".contains(character));
    if valid {
        Ok(())
    } else {
        Err(malformed(
            "path",
            "image reference contains invalid characters",
        ))
    }
}

fn validate_container_action_query(
    action: &str,
    query: &[(String, String)],
) -> Result<(), BrokerError> {
    match action {
        "start" => ensure_no_query(query),
        "stop" | "restart" => {
            ensure_query_keys(query, &["t"])?;
            if let Some(timeout) = query_value(query, "t") {
                validate_unsigned("query", timeout)?;
            }
            Ok(())
        }
        "kill" => {
            ensure_query_keys(query, &["signal"])?;
            if let Some(signal) = query_value(query, "signal") {
                let valid = !signal.is_empty()
                    && signal.len() <= 32
                    && signal.chars().all(|character| {
                        character.is_ascii_alphanumeric() || "_+-".contains(character)
                    });
                if !valid {
                    return Err(malformed("query", "signal contains invalid characters"));
                }
            }
            Ok(())
        }
        _ => Err(refused("path", "container action is not allowed")),
    }
}

fn validate_list_query(query: &[(String, String)]) -> Result<(), BrokerError> {
    for (key, value) in query {
        match key.as_str() {
            "all" => validate_bool(value)?,
            "limit" => validate_unsigned(key, value)?,
            _ => {}
        }
    }
    Ok(())
}

fn validate_logs_query(query: &[(String, String)]) -> Result<(), BrokerError> {
    for (key, value) in query {
        match key.as_str() {
            "follow" | "stdout" | "stderr" | "timestamps" => validate_bool(value)?,
            "tail" => {
                if value != "all" {
                    validate_unsigned("tail", value)?;
                }
            }
            "since" => {
                let valid = !value.is_empty()
                    && value.len() <= 64
                    && value.chars().all(|character| {
                        character.is_ascii_alphanumeric() || ":.+-".contains(character)
                    });
                if !valid {
                    return Err(malformed("since", "invalid timestamp"));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn validate_bool_queries(query: &[(String, String)]) -> Result<(), BrokerError> {
    for (_, value) in query {
        validate_bool(value)?;
    }
    Ok(())
}

fn validate_dimension_queries(query: &[(String, String)]) -> Result<(), BrokerError> {
    for (key, value) in query {
        let parsed = value
            .parse::<u16>()
            .map_err(|_| malformed(key, "dimension must be a number"))?;
        if parsed == 0 {
            return Err(malformed(key, "dimension must be greater than zero"));
        }
    }
    Ok(())
}

fn validate_bool(value: &str) -> Result<(), BrokerError> {
    if matches!(value, "" | "0" | "1" | "true" | "false") {
        Ok(())
    } else {
        Err(malformed("query", "boolean parameter is invalid"))
    }
}

fn validate_unsigned(field: &str, value: &str) -> Result<(), BrokerError> {
    if value.is_empty() || !value.chars().all(|character| character.is_ascii_digit()) {
        return Err(malformed(field, "must be an unsigned number"));
    }
    value
        .parse::<u64>()
        .map_err(|_| malformed(field, "number is out of range"))?;
    Ok(())
}
