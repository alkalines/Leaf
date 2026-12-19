//! Redaction of secrets from diagnostic text and endpoint maps.
//!
//! Diagnostics travel from a node agent to an administrator's screen. Secrets
//! can appear in log lines, URLs, headers, and endpoint configuration, so both
//! sides redact before the text leaves the process that produced it.

/// What a redacted value is replaced with.
pub const REDACTED: &str = "[redacted]";

const SENSITIVE_WORDS: &[&str] = &[
    "password",
    "passwd",
    "secret",
    "token",
    "authorization",
    "credential",
    "private",
    "signature",
    "cookie",
    "api_key",
    "apikey",
    "access_key",
    "session_id",
    "header",
];

/// Whether a key names a value that must not be shown.
///
/// Matching is case-insensitive and ignores `-` and spaces, so `API-Key`,
/// `api_key`, and `api key` all match.
#[must_use]
pub fn is_sensitive_key(key: &str) -> bool {
    let normalized = key.trim().to_ascii_lowercase().replace(['-', ' '], "_");

    if normalized.is_empty() {
        return false;
    }

    if normalized == "key" || normalized.ends_with("_key") {
        return true;
    }

    SENSITIVE_WORDS.iter().any(|word| normalized.contains(word))
}

/// Redact one endpoint value when its key is sensitive.
#[must_use]
pub fn redact_entry(key: &str, value: &str) -> String {
    if is_sensitive_key(key) {
        REDACTED.to_owned()
    } else {
        redact_text(value)
    }
}

/// Redact secrets from free-form text, line by line.
#[must_use]
pub fn redact_text(text: &str) -> String {
    text.split('\n')
        .map(redact_line)
        .collect::<Vec<_>>()
        .join("\n")
}

fn redact_line(line: &str) -> String {
    if line.to_ascii_uppercase().contains("PRIVATE KEY") {
        return REDACTED.to_owned();
    }

    let without_bearer = redact_bearer_tokens(line);
    let without_userinfo = redact_url_userinfo(&without_bearer);

    redact_pairs(&without_userinfo)
}

fn is_word_char(character: char) -> bool {
    character.is_ascii_alphanumeric() || matches!(character, '_' | '-')
}

fn matches_ascii_word(chars: &[char], start: usize, word: &str) -> bool {
    let word_chars: Vec<char> = word.chars().collect();
    if start + word_chars.len() > chars.len() {
        return false;
    }

    chars[start..start + word_chars.len()]
        .iter()
        .zip(&word_chars)
        .all(|(actual, expected)| actual.eq_ignore_ascii_case(expected))
}

fn redact_bearer_tokens(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut output = String::with_capacity(input.len());
    let mut index = 0;

    while index < chars.len() {
        let boundary = index == 0 || !is_word_char(chars[index - 1]);
        if boundary && matches_ascii_word(&chars, index, "bearer") {
            let after_word = index + "bearer".chars().count();
            if after_word < chars.len() && chars[after_word].is_whitespace() {
                output.extend(&chars[index..after_word]);
                let mut cursor = after_word;
                while cursor < chars.len() && chars[cursor].is_whitespace() {
                    output.push(chars[cursor]);
                    cursor += 1;
                }
                let token_start = cursor;
                while cursor < chars.len()
                    && !chars[cursor].is_whitespace()
                    && !matches!(chars[cursor], ',' | ';' | '"' | '\'')
                {
                    cursor += 1;
                }
                if cursor > token_start {
                    output.push_str(REDACTED);
                }
                index = cursor;
                continue;
            }
        }

        output.push(chars[index]);
        index += 1;
    }

    output
}

fn redact_url_userinfo(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut output = String::with_capacity(input.len());
    let mut index = 0;

    while index < chars.len() {
        if index + 2 < chars.len()
            && chars[index] == ':'
            && chars[index + 1] == '/'
            && chars[index + 2] == '/'
        {
            output.push_str("://");
            let mut cursor = index + 3;
            let authority_start = cursor;
            let mut at = None;
            while cursor < chars.len()
                && !chars[cursor].is_whitespace()
                && !matches!(chars[cursor], '/' | '?' | '#')
            {
                if chars[cursor] == '@' {
                    at = Some(cursor);
                }
                cursor += 1;
            }

            if let Some(at) = at {
                output.push_str(REDACTED);
                output.push('@');
                output.extend(&chars[at + 1..cursor]);
            } else {
                output.extend(&chars[authority_start..cursor]);
            }

            index = cursor;
            continue;
        }

        output.push(chars[index]);
        index += 1;
    }

    output
}

fn is_key_start(character: char) -> bool {
    character.is_ascii_alphabetic() || character == '_'
}

fn redact_pairs(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut output = String::with_capacity(input.len());
    let mut index = 0;

    while index < chars.len() {
        if !is_key_start(chars[index]) {
            output.push(chars[index]);
            index += 1;
            continue;
        }

        let key_start = index;
        let mut key_end = index + 1;
        while key_end < chars.len() && is_word_char(chars[key_end]) {
            key_end += 1;
        }
        let key: String = chars[key_start..key_end].iter().collect();

        let mut cursor = key_end;
        if cursor < chars.len() && matches!(chars[cursor], '"' | '\'') {
            cursor += 1;
        }
        while cursor < chars.len() && chars[cursor].is_whitespace() {
            cursor += 1;
        }

        if cursor >= chars.len() || !matches!(chars[cursor], '=' | ':') {
            output.extend(&chars[key_start..key_end]);
            index = key_end;
            continue;
        }

        cursor += 1;
        while cursor < chars.len() && chars[cursor].is_whitespace() {
            cursor += 1;
        }

        let quote = if cursor < chars.len() && matches!(chars[cursor], '"' | '\'') {
            let quote = chars[cursor];
            cursor += 1;
            Some(quote)
        } else {
            None
        };
        let value_start = cursor;

        if !is_sensitive_key(&key) {
            // Copy the key and separator and keep scanning from the value, so a
            // token inside a non-sensitive value such as a URL is still caught.
            output.extend(&chars[key_start..value_start]);
            index = value_start;
            continue;
        }

        if let Some(quote) = quote {
            while cursor < chars.len() && chars[cursor] != quote {
                cursor += 1;
            }
        } else {
            while cursor < chars.len()
                && !chars[cursor].is_whitespace()
                && !matches!(chars[cursor], ',' | ';' | '&' | ')' | ']' | '}')
            {
                cursor += 1;
            }
        }

        output.extend(&chars[key_start..value_start]);
        output.push_str(REDACTED);

        if quote.is_some() && cursor < chars.len() {
            output.push(chars[cursor]);
            cursor += 1;
        }

        index = cursor;
    }

    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labelled_secrets_are_redacted() {
        let line = "connecting with password=hunter2 token: abc123 user=alice";

        let redacted = redact_text(line);

        assert!(!redacted.contains("hunter2"), "{redacted}");
        assert!(!redacted.contains("abc123"), "{redacted}");
        assert!(redacted.contains("user=alice"), "{redacted}");
        assert!(redacted.contains(REDACTED), "{redacted}");
    }

    #[test]
    fn quoted_json_secrets_are_redacted() {
        let line = r#"{"api_key":"leaf_abcdef","name":"node-a"}"#;

        let redacted = redact_text(line);

        assert!(!redacted.contains("leaf_abcdef"), "{redacted}");
        assert!(redacted.contains(r#""api_key":"[redacted]""#), "{redacted}");
        assert!(redacted.contains(r#""name":"node-a""#), "{redacted}");
    }

    #[test]
    fn bearer_tokens_and_authorization_headers_are_redacted() {
        let line = "Authorization: Bearer eyJhbGciOiJIUzI1NiJ9";

        let redacted = redact_text(line);

        assert!(!redacted.contains("eyJhbGciOiJIUzI1NiJ9"), "{redacted}");
        assert!(redacted.contains(REDACTED), "{redacted}");
    }

    #[test]
    fn url_credentials_and_query_tokens_are_redacted() {
        let line = "GET https://admin:letmein@panel.example.com/api?token=s3cret&page=2";

        let redacted = redact_text(line);

        assert!(!redacted.contains("letmein"), "{redacted}");
        assert!(!redacted.contains("s3cret"), "{redacted}");
        assert!(redacted.contains("panel.example.com"), "{redacted}");
        assert!(redacted.contains("page=2"), "{redacted}");
    }

    #[test]
    fn private_key_lines_are_redacted() {
        let line = "-----BEGIN OPENSSH PRIVATE KEY-----";

        assert_eq!(redact_text(line), REDACTED);
    }

    #[test]
    fn ordinary_lines_are_unchanged() {
        let line = "agent listening on 0.0.0.0:7171";

        assert_eq!(redact_text(line), line);
    }

    #[test]
    fn endpoint_entries_redact_sensitive_keys_and_values() {
        assert_eq!(
            redact_entry("signed_url_secret", "abc"),
            REDACTED.to_owned()
        );
        assert_eq!(
            redact_entry("grpc_bind", "0.0.0.0:7171"),
            "0.0.0.0:7171".to_owned()
        );
        assert_eq!(
            redact_entry("panel_url", "https://user:pw@panel.example.com"),
            "https://[redacted]@panel.example.com".to_owned()
        );
    }
}
