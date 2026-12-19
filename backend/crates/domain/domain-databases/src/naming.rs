//! Strict database identifier validation and safe SQL quoting.
//!
//! A database name the user submits is limited to letters, digits, underscore,
//! and hyphen. The hyphen still needs backtick quoting when it reaches the
//! host, and the quoting helpers escape their input so a value can never
//! terminate the statement.

use leaf_kernel::error::DomainError;

/// Longest name a user may submit. The server prefix adds nine characters,
/// keeping the resulting MySQL user name within its 32-character limit.
pub const MAX_DATABASE_NAME_LENGTH: usize = 16;
/// Longest stored database or user identifier, including the server prefix.
pub const MAX_STORED_IDENTIFIER_LENGTH: usize = 32;
/// Longest remote access pattern.
pub const MAX_REMOTE_LENGTH: usize = 64;

/// Validate a name a user submits for a database.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when the name is empty, too long, or
/// contains a character outside letters, digits, underscore, and hyphen.
pub fn validate_database_name(name: &str) -> Result<(), DomainError> {
    validate_identifier("name", name, MAX_DATABASE_NAME_LENGTH)
}

/// Validate a stored identifier that already carries the server prefix.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when the identifier is empty, too long,
/// or contains a character outside letters, digits, underscore, and hyphen.
pub fn validate_stored_identifier(field: &'static str, value: &str) -> Result<(), DomainError> {
    validate_identifier(field, value, MAX_STORED_IDENTIFIER_LENGTH)
}

fn validate_identifier(
    field: &'static str,
    value: &str,
    max_length: usize,
) -> Result<(), DomainError> {
    if value.is_empty() {
        return Err(DomainError::validation(field, "blank"));
    }
    if value.len() > max_length {
        return Err(DomainError::validation(
            field,
            format!("must be at most {max_length} characters"),
        ));
    }
    if !value
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
    {
        return Err(DomainError::validation(
            field,
            "contains characters outside letters, digits, underscore, and hyphen",
        ));
    }
    Ok(())
}

/// Validate a remote access pattern: `%`, a host name, an address, or a CIDR.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when the pattern is empty, too long, or
/// contains a character outside the permitted set.
pub fn validate_remote(remote: &str) -> Result<(), DomainError> {
    if remote.is_empty() {
        return Err(DomainError::validation("remote", "blank"));
    }
    if remote.len() > MAX_REMOTE_LENGTH {
        return Err(DomainError::validation(
            "remote",
            format!("must be at most {MAX_REMOTE_LENGTH} characters"),
        ));
    }
    let allowed = |byte: u8| {
        byte.is_ascii_alphanumeric()
            || matches!(byte, b'%' | b'.' | b':' | b'_' | b'-' | b'/' | b'[' | b']')
    };
    if !remote.bytes().all(allowed) {
        return Err(DomainError::validation(
            "remote",
            "contains characters outside a host, address, CIDR, or percent wildcard",
        ));
    }
    Ok(())
}

/// Build the prefixed database and user name for a server.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when the requested name is invalid or
/// the server's short identifier is not alphanumeric.
pub fn prefixed_identifier(short_id: &str, requested: &str) -> Result<String, DomainError> {
    validate_database_name(requested)?;
    if short_id.is_empty() || !short_id.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        return Err(DomainError::validation(
            "short_id",
            "invalid server identifier",
        ));
    }
    Ok(format!("{short_id}_{requested}"))
}

/// Quote a MySQL identifier with backticks, doubling any embedded backtick.
#[must_use]
pub fn quote_identifier(identifier: &str) -> String {
    let mut quoted = String::with_capacity(identifier.len() + 2);
    quoted.push('`');
    for character in identifier.chars() {
        if character == '`' {
            quoted.push('`');
        }
        quoted.push(character);
    }
    quoted.push('`');
    quoted
}

/// Quote a MySQL string literal, escaping backslashes, single quotes, and
/// control characters so the value cannot terminate the literal.
#[must_use]
pub fn quote_literal(value: &str) -> String {
    let mut quoted = String::with_capacity(value.len() + 2);
    quoted.push('\'');
    for character in value.chars() {
        match character {
            '\\' => quoted.push_str("\\\\"),
            '\'' => quoted.push_str("''"),
            '\0' => quoted.push_str("\\0"),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '\u{1a}' => quoted.push_str("\\Z"),
            other => quoted.push(other),
        }
    }
    quoted.push('\'');
    quoted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_allowed_name_passes_and_a_disallowed_character_is_rejected() {
        assert!(validate_database_name("app").is_ok());
        assert!(validate_database_name("app-db_2").is_ok());

        for invalid in ["", "app db", "app;drop", "app`name", "app'name", "app.name"] {
            let error = validate_database_name(invalid).expect_err("rejected");
            assert!(matches!(error, DomainError::Validation { .. }), "{error}");
        }
    }

    #[test]
    fn a_name_over_the_length_limit_is_rejected() {
        let too_long = "a".repeat(MAX_DATABASE_NAME_LENGTH + 1);
        assert!(validate_database_name(&too_long).is_err());
        assert!(validate_database_name(&"a".repeat(MAX_DATABASE_NAME_LENGTH)).is_ok());
    }

    #[test]
    fn prefixed_names_carry_the_server_identifier() {
        let name = prefixed_identifier("abc12345", "app").expect("valid");
        assert_eq!(name, "abc12345_app");
        assert!(prefixed_identifier("abc12345", "bad name").is_err());
    }

    #[test]
    fn identifiers_are_quoted_with_backticks_and_embedded_backticks_are_doubled() {
        assert_eq!(quote_identifier("app"), "`app`");
        assert_eq!(quote_identifier("app-db"), "`app-db`");
        assert_eq!(quote_identifier("a`b"), "`a``b`");
    }

    #[test]
    fn literals_escape_quotes_and_backslashes() {
        assert_eq!(quote_literal("secret"), "'secret'");
        assert_eq!(quote_literal("a'b"), "'a''b'");
        assert_eq!(quote_literal("a\\b"), "'a\\\\b'");
        assert_eq!(quote_literal("a\nb"), "'a\\nb'");
    }

    #[test]
    fn remote_patterns_accept_wildcards_addresses_and_cidrs() {
        for valid in ["%", "127.0.0.1", "::1", "10.0.0.0/8", "db.internal"] {
            assert!(validate_remote(valid).is_ok(), "{valid}");
        }
        for invalid in ["", "a b", "%;drop", "a'b"] {
            assert!(validate_remote(invalid).is_err(), "{invalid}");
        }
    }
}
