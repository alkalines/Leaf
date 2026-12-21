//! Detection of secret values that must never be stored in node configuration.

/// Markers that identify an embedded private key block.
const PEM_MARKERS: &[&str] = &[
    "BEGIN PRIVATE KEY",
    "BEGIN RSA PRIVATE KEY",
    "BEGIN EC PRIVATE KEY",
    "BEGIN DSA PRIVATE KEY",
    "BEGIN OPENSSH PRIVATE KEY",
    "BEGIN ENCRYPTED PRIVATE KEY",
    "BEGIN PGP PRIVATE KEY",
];

/// Key names that mark a value as a secret when assigned with `=` or `:`.
const SECRET_ASSIGNMENT_KEYS: &[&str] = &[
    "password",
    "passwd",
    "secret",
    "token",
    "api_key",
    "apikey",
    "access_key",
    "secret_key",
    "private_key",
    "credential",
    "authorization",
];

/// Prefixes of well-known bearer token formats.
const VENDOR_TOKEN_PREFIXES: &[&str] = &[
    "ghp_",
    "gho_",
    "ghs_",
    "github_pat_",
    "glpat-",
    "xoxb-",
    "xoxp-",
];

/// Whether a configuration string looks like an embedded secret value.
///
/// Configuration stores credential references and paths, never secret values.
/// This rejects private key blocks, cloud access key identifiers, URLs with
/// embedded credentials, bearer tokens, secret assignments, and encoded
/// tokens.
pub(crate) fn contains_secret_value(value: &str) -> bool {
    contains_private_key_marker(value)
        || contains_aws_access_key(value)
        || contains_embedded_userinfo(value)
        || contains_bearer_token(value)
        || contains_secret_assignment(value)
        || contains_vendor_token(value)
        || contains_encoded_secret(value)
}

/// Renders `value` as `<redacted>` when it looks like a secret value.
pub(crate) fn redacted(value: &str) -> &str {
    if contains_secret_value(value) {
        "<redacted>"
    } else {
        value
    }
}

/// Whether `value` contains a PEM private key marker.
fn contains_private_key_marker(value: &str) -> bool {
    let upper = value.to_ascii_uppercase();
    PEM_MARKERS.iter().any(|marker| upper.contains(marker))
}

/// Whether `value` contains an `AKIA`- or `ASIA`-prefixed AWS access key id.
fn contains_aws_access_key(value: &str) -> bool {
    ["AKIA", "ASIA"].iter().any(|prefix| {
        value.match_indices(prefix).any(|(index, _)| {
            value
                .get(index + prefix.len()..)
                .and_then(|rest| rest.get(..16))
                .is_some_and(|candidate| {
                    candidate
                        .bytes()
                        .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
                })
        })
    })
}

/// Whether `value` embeds credentials in a URL or a bare `user:pass@host`.
fn contains_embedded_userinfo(value: &str) -> bool {
    if let Some(scheme_end) = value.find("://") {
        let rest = &value[scheme_end + 3..];
        let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let authority = &rest[..authority_end];
        if authority.find('@').is_some_and(|at| at > 0) {
            return true;
        }
    }
    value.match_indices('@').any(|(at, _)| {
        let before = &value[..at];
        let start = before
            .rfind(|character: char| character == '/' || character.is_whitespace())
            .map_or(0, |index| index + 1);
        let userinfo = &before[start..];
        let Some(colon) = userinfo.find(':') else {
            return false;
        };
        let user = &userinfo[..colon];
        let password = &userinfo[colon + 1..];
        let host = &value[at + 1..];
        !user.is_empty()
            && !password.is_empty()
            && host
                .chars()
                .next()
                .is_some_and(|character| character.is_ascii_alphanumeric() || character == '[')
    })
}

/// Whether `value` carries a `Bearer <token>` authorization value.
fn contains_bearer_token(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    lower.match_indices("bearer").any(|(index, _)| {
        let boundary_ok = index == 0
            || !lower[..index]
                .chars()
                .next_back()
                .is_some_and(|character| character.is_ascii_alphanumeric());
        if !boundary_ok {
            return false;
        }
        let rest = &lower[index + "bearer".len()..];
        if !rest.starts_with(char::is_whitespace) {
            return false;
        }
        !rest.trim_start().is_empty()
    })
}

/// Whether `value` assigns a value to a secret-looking key name.
fn contains_secret_assignment(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    SECRET_ASSIGNMENT_KEYS.iter().any(|key| {
        lower.match_indices(key).any(|(index, _)| {
            let boundary_ok = index == 0
                || !lower[..index]
                    .chars()
                    .next_back()
                    .is_some_and(|character| character.is_ascii_alphanumeric() || character == '_');
            if !boundary_ok {
                return false;
            }
            let rest = &lower[index + key.len()..];
            let rest = rest.trim_start_matches([' ', '\t']);
            let Some(assigned) = rest.strip_prefix('=').or_else(|| rest.strip_prefix(':')) else {
                return false;
            };
            !assigned.trim_start().is_empty()
        })
    })
}

/// Whether `value` carries a known vendor token prefix with a token payload.
fn contains_vendor_token(value: &str) -> bool {
    VENDOR_TOKEN_PREFIXES.iter().any(|prefix| {
        value.match_indices(prefix).any(|(index, _)| {
            value[index + prefix.len()..]
                .chars()
                .take_while(|character| {
                    character.is_ascii_alphanumeric() || matches!(character, '_' | '-')
                })
                .count()
                >= 8
        })
    })
}

/// Whether the whole value is a JWT or a long high-entropy base64 token.
fn contains_encoded_secret(value: &str) -> bool {
    let trimmed = value.trim();
    is_jwt(trimmed) || is_base64_secret(trimmed)
}

/// Whether `value` is a three-part JWT starting with a base64url JSON header.
fn is_jwt(value: &str) -> bool {
    let mut parts = value.split('.');
    let (Some(header), Some(payload), Some(signature)) = (parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    if parts.next().is_some() || value.len() < 32 || !header.starts_with("eyJ") {
        return false;
    }
    [header, payload, signature].iter().all(|part| {
        !part.is_empty()
            && part.chars().all(|character| {
                character.is_ascii_alphanumeric() || matches!(character, '-' | '_')
            })
    })
}

/// Whether `value` is a single long base64 token with mixed character classes.
fn is_base64_secret(value: &str) -> bool {
    value.len() >= 32
        && value.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '+' | '/' | '=')
        })
        && value
            .chars()
            .any(|character| character.is_ascii_uppercase())
        && value
            .chars()
            .any(|character| character.is_ascii_lowercase())
        && value.chars().any(|character| character.is_ascii_digit())
        && value
            .chars()
            .any(|character| matches!(character, '+' | '='))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_key_blocks_are_detected() {
        assert!(contains_secret_value(
            "/etc/leaf/-----BEGIN PRIVATE KEY-----"
        ));
        assert!(contains_secret_value("-----BEGIN EC PRIVATE KEY-----abc"));
        assert!(contains_secret_value(
            "-----BEGIN OPENSSH PRIVATE KEY-----abc"
        ));
        assert!(contains_secret_value("-----BEGIN RSA PRIVATE KEY-----abc"));
    }

    #[test]
    fn s3_access_keys_are_detected() {
        assert!(contains_secret_value("AKIAIOSFODNN7EXAMPLE"));
        assert!(contains_secret_value("ASIAIOSFODNN7EXAMPLE"));
        assert!(!contains_secret_value("/etc/leaf/node-credential"));
        assert!(!contains_secret_value("AKIA-short"));
    }

    #[test]
    fn embedded_url_credentials_are_detected() {
        assert!(contains_secret_value(
            "https://admin:hunter2@panel.example.com"
        ));
        assert!(contains_secret_value("http://token@127.0.0.1:8082"));
        assert!(contains_secret_value("/srv/leaf/user:pass@host"));
        assert!(!contains_secret_value("https://panel.example.com"));
        assert!(!contains_secret_value("http://127.0.0.1:8082"));
        assert!(!contains_secret_value("env:AGENT_CREDENTIAL"));
    }

    #[test]
    fn bearer_tokens_and_secret_assignments_are_detected() {
        assert!(contains_secret_value("Bearer abcdef0123456789"));
        assert!(contains_secret_value("password=hunter2"));
        assert!(contains_secret_value("token=abc123"));
        assert!(contains_secret_value("secret: shhh"));
        assert!(contains_secret_value("api_key=abc"));
        assert!(!contains_secret_value("/etc/leaf/node-credential"));
        assert!(!contains_secret_value("no nft"));
    }

    #[test]
    fn encoded_tokens_are_detected() {
        assert!(contains_secret_value(
            "eyJhbGciOiJIUzI1NiJ9.cGF5bG9hZA.c2lnbmF0dXJl"
        ));
        assert!(contains_secret_value(
            "ghp_0123456789abcdefghij0123456789abcdef"
        ));
        assert!(contains_secret_value(
            "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY+"
        ));
        assert!(!contains_secret_value(
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
        ));
        assert!(!contains_secret_value("/srv/leaf/volumes"));
    }
}
