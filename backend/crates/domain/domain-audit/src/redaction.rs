//! Redaction and size bounds for audit properties and field changes.

use serde_json::Value;

/// The default maximum serialized size of an entry's properties in bytes.
pub const DEFAULT_MAX_PROPERTY_BYTES: usize = 4096;

/// The value that replaces a secret property.
pub const REDACTED_VALUE: &str = "[redacted]";

const TRUNCATED_MARKER: &str = "...[truncated]";

const SECRET_FRAGMENTS: [&str; 16] = [
    "password",
    "passwd",
    "secret",
    "token",
    "hash",
    "authorization",
    "cookie",
    "credential",
    "header",
    "private_key",
    "public_key",
    "ssh_key",
    "api_key",
    "apikey",
    "endpoint",
    "configuration",
];

/// Whether a property key names a secret that must never be stored.
#[must_use]
pub fn is_secret_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    if SECRET_FRAGMENTS
        .iter()
        .any(|fragment| lower.contains(fragment))
    {
        return true;
    }

    lower == "key"
        || lower.ends_with("_key")
        || lower.starts_with("key_")
        || lower.ends_with("-key")
        || lower.starts_with("key-")
        || lower.contains("access_key")
        || lower.contains("accesskey")
}

/// Redact secrets and bound the serialized size of a properties value.
#[must_use]
pub fn redact_properties(value: &Value, max_bytes: usize) -> Value {
    let bound = max_bytes.max(1);
    let redacted = redact_inner(value);
    let truncated = truncate_strings(redacted, bound.saturating_sub(64).max(16));
    if serialized_len(&truncated) <= bound {
        return truncated;
    }

    let preview = serde_json::to_string(&truncated).unwrap_or_default();
    Value::String(truncate_text(&preview, bound.saturating_sub(2)))
}

/// Redact a single value and bound its serialized size.
#[must_use]
pub fn redact_value(value: &Value, max_bytes: usize) -> Value {
    redact_properties(value, max_bytes)
}

/// Bound a free-text field such as a user agent to a byte budget.
#[must_use]
pub fn bound_text(text: &str, max_bytes: usize) -> String {
    truncate_text(text, max_bytes)
}

fn redact_inner(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, item)| {
                    if is_secret_key(key) {
                        (key.clone(), Value::String(REDACTED_VALUE.to_owned()))
                    } else {
                        (key.clone(), redact_inner(item))
                    }
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(redact_inner).collect()),
        other => other.clone(),
    }
}

fn truncate_strings(value: Value, max_text_bytes: usize) -> Value {
    match value {
        Value::String(text) => Value::String(truncate_text(&text, max_text_bytes)),
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .map(|item| truncate_strings(item, max_text_bytes))
                .collect(),
        ),
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, item)| (key, truncate_strings(item, max_text_bytes)))
                .collect(),
        ),
        other => other,
    }
}

fn serialized_len(value: &Value) -> usize {
    serde_json::to_vec(value).map_or(usize::MAX, |bytes| bytes.len())
}

fn truncate_text(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_owned();
    }
    if max_bytes <= TRUNCATED_MARKER.len() {
        return TRUNCATED_MARKER[..max_bytes.min(TRUNCATED_MARKER.len())].to_owned();
    }

    let budget = max_bytes - TRUNCATED_MARKER.len();
    let mut end = 0;
    for (index, character) in text.char_indices() {
        let next = index + character.len_utf8();
        if next > budget {
            break;
        }
        end = next;
    }

    format!("{}{}", &text[..end], TRUNCATED_MARKER)
}
