//! Hash/verify and TOTP generation/validation, through the ports `app-auth`
//! defines.

use app_auth::{PasswordHasher, TotpProvider};
use crypto::{Argon2Hasher, TotpCode};
use domain_users::PasswordHash;

#[test]
fn a_hashed_password_verifies_against_the_plaintext() {
    let hasher = Argon2Hasher;
    let hash = hasher
        .hash("correct horse battery staple")
        .expect("hashing");

    assert!(hasher.verify("correct horse battery staple", &hash));
}

#[test]
fn a_wrong_password_does_not_verify() {
    let hasher = Argon2Hasher;
    let hash = hasher
        .hash("correct horse battery staple")
        .expect("hashing");

    assert!(!hasher.verify("correct horse battery stapler", &hash));
}

#[test]
fn the_hash_is_argon2id_and_never_the_password() {
    let hasher = Argon2Hasher;
    let hash = hasher.hash("hunter2").expect("hashing");

    assert!(hash.as_str().starts_with("$argon2id$"), "{}", hash.as_str());
    assert!(!hash.as_str().contains("hunter2"));
}

#[test]
fn two_hashes_of_the_same_password_differ() {
    let hasher = Argon2Hasher;
    let first = hasher.hash("same password").expect("hashing");
    let second = hasher.hash("same password").expect("hashing");

    assert_ne!(first, second, "each hash carries its own salt");
    assert!(hasher.verify("same password", &first));
    assert!(hasher.verify("same password", &second));
}

#[test]
fn an_empty_password_is_refused() {
    let error = Argon2Hasher
        .hash("")
        .expect_err("a blank password is not a password");

    assert!(matches!(
        error,
        leaf_kernel::error::DomainError::Validation { .. }
    ));
}

#[test]
fn a_malformed_hash_verifies_against_nothing() {
    let hash = PasswordHash::from_encoded("not-a-phc-string").expect("a non-empty hash");

    assert!(!Argon2Hasher.verify("anything", &hash));
}

#[test]
fn a_generated_secret_is_base32_and_distinct_each_time() {
    let totp = TotpCode::default();
    let first = totp.generate_secret().expect("a secret");
    let second = totp.generate_secret().expect("a secret");

    assert_ne!(first, second);
    assert!(
        first
            .chars()
            .all(|character| character.is_ascii_uppercase() || character.is_ascii_digit()),
        "{first}"
    );
}

#[test]
fn the_code_for_an_instant_verifies_at_that_instant() {
    let totp = TotpCode::default();
    let secret = totp.generate_secret().expect("a secret");
    let at = 1_766_000_000;

    let code = totp.code_at(&secret, at).expect("a code");

    assert!(totp.verify_at(&secret, &code, at));
}

#[test]
fn a_code_is_refused_one_window_away() {
    let totp = TotpCode::default();
    let secret = totp.generate_secret().expect("a secret");
    let at = 1_766_000_000;
    let code = totp.code_at(&secret, at).expect("a code");

    // The crate's default skew is one step, so two steps away is outside it.
    assert!(!totp.verify_at(&secret, &code, at + 90));
}

#[test]
fn a_code_from_another_secret_is_refused() {
    let totp = TotpCode::default();
    let secret = totp.generate_secret().expect("a secret");
    let other = totp.generate_secret().expect("a secret");
    let at = 1_766_000_000;

    let code = totp.code_at(&other, at).expect("a code");

    assert!(!totp.verify_at(&secret, &code, at));
}

#[test]
fn the_otpauth_uri_names_the_issuer_and_the_account() {
    let totp = TotpCode::default();
    let secret = totp.generate_secret().expect("a secret");

    let uri = totp
        .otpauth_uri(&secret, "user@example.com")
        .expect("a URI");

    assert!(uri.starts_with("otpauth://totp/"), "{uri}");
    assert!(
        uri.contains("user%40example.com") || uri.contains("user@example.com"),
        "{uri}"
    );
    assert!(uri.contains("issuer=Leaf"), "{uri}");
    assert!(uri.contains(&secret), "{uri}");
}

#[test]
fn a_malformed_secret_is_refused_rather_than_panicking() {
    let totp = TotpCode::default();

    assert!(totp.code_at("not base32!", 0).is_err());
    assert!(!totp.verify_at("not base32!", "123456", 0));
    assert!(totp.otpauth_uri("not base32!", "user").is_err());
}
