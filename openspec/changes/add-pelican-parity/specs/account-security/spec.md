# Spec Delta

## Purpose

Additional ways to protect and access an account: passkeys, linked external identities, SSH keys, recovery codes, email MFA, and verified email.

## ADDED Requirements

### Requirement: Passkeys
A user SHALL register one or more passkeys for their account and use a passkey to log in. Registering a passkey SHALL require an authenticated session. A passkey SHALL be removable, and removing the last authentication method when no password fallback exists SHALL be refused.

#### Scenario: Register and log in with passkey
- **WHEN** a user registers a passkey and later logs in with it
- **THEN** the login succeeds without a password

#### Scenario: Removed passkey rejected
- **WHEN** a user removes a passkey and tries to log in with it
- **THEN** the login fails

#### Scenario: Anonymous registration refused
- **WHEN** an unauthenticated request tries to register a passkey
- **THEN** the response is 401

### Requirement: Linked external identities
A user SHALL link and unlink an external identity provider account from their profile and log in through it. Linking SHALL verify the provider's assertion, SHALL NOT link an identity already linked to another account, and SHALL NOT allow unlinking the only login method. The installation SHALL configure one generic OpenID Connect provider rather than a separate implementation per provider.

#### Scenario: Link and log in
- **WHEN** a user links a provider account and later logs in through that provider
- **THEN** the login succeeds as that user

#### Scenario: Identity already linked
- **WHEN** a user tries to link an identity linked to another account
- **THEN** the link is refused

#### Scenario: Unlink last method refused
- **WHEN** a user with no password tries to unlink their only provider
- **THEN** the request is refused

#### Scenario: Generic OIDC configuration
- **WHEN** the installation configures an OpenID Connect provider
- **THEN** users can link and log in through it without per-provider code

### Requirement: SSH keys
A user SHALL add, list, and remove SSH public keys with a name. Keys SHALL be validated and normalized, weak or unsupported key types refused, and fingerprints unique per user. SFTP authentication SHALL accept a matching key.

#### Scenario: Add key
- **WHEN** a user adds a valid Ed25519 public key
- **THEN** the key appears with its fingerprint

#### Scenario: Duplicate key refused
- **WHEN** a user adds the same key twice
- **THEN** the second add is refused with 409

#### Scenario: Unsupported key refused
- **WHEN** a user adds a DSA key
- **THEN** the response is 422

#### Scenario: SFTP authenticates with key
- **WHEN** a client presents a registered key over SFTP for a server
- **THEN** authentication succeeds with the key's owner permissions

### Requirement: Email MFA
A user SHALL enable a second factor delivered by email in addition to or instead of an authenticator app. With email MFA enabled, login SHALL send a single-use time-limited code to the verified email and SHALL require it after the password. Codes SHALL expire and SHALL NOT be reusable.

#### Scenario: Email code completes login
- **WHEN** a user with email MFA enabled submits the correct password and the emailed code
- **THEN** the login succeeds

#### Scenario: Expired email code refused
- **WHEN** the emailed code is used after expiry
- **THEN** the login fails

### Requirement: Recovery codes
Enabling two-factor authentication SHALL issue single-use recovery codes, stored encrypted. Presenting a valid unused recovery code SHALL complete login and consume the code; a used code SHALL NOT work again. Codes SHALL be regenerable with a valid second factor.

#### Scenario: Recovery code logs in
- **WHEN** a user with active two-factor logs in with a valid recovery code
- **THEN** the login succeeds and the code is consumed

#### Scenario: Used code rejected
- **WHEN** the same recovery code is presented again
- **THEN** the login fails

#### Scenario: Regenerate codes
- **WHEN** a user regenerates recovery codes with a valid code
- **THEN** old codes stop working and new codes are issued

### Requirement: Email verification
A user's email SHALL be markable as verified through a time-limited signed link. Unverified users SHALL still be able to log in unless the panel requires verification. Changing the email SHALL clear verification and require re-verification.

#### Scenario: Verify email
- **WHEN** a user follows a valid verification link
- **THEN** the email is marked verified

#### Scenario: Expired link refused
- **WHEN** a verification link is used after expiry
- **THEN** the email remains unverified

#### Scenario: Email change clears verification
- **WHEN** a user changes their email
- **THEN** the new address is unverified
