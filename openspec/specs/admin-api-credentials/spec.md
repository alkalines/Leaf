# Admin API Credentials Specification

## Purpose

Administrator API credential pairs managed separately from user and organization API keys.

## Requirements

### Requirement: Administrator API credential record
An administrator API credential SHALL carry an id, key id, owner, scope, hashed secret, optional memo, optional IP allowlist, and logging flag. The secret SHALL be shown once at creation and SHALL NOT be returned by later reads. Credentials SHALL be owner-scoped for non-administrators, and managing another account's credential SHALL require the matching credential permission.

#### Scenario: Secret shown once
- **WHEN** a credential is created
- **THEN** the response contains the secret once and later reads omit it

#### Scenario: Metadata editable
- **WHEN** the owner updates the memo, allowlist, or logging flag
- **THEN** the updated metadata persists on the credential

#### Scenario: Revoked credential removed
- **WHEN** the owner revokes a credential
- **THEN** it no longer appears in the owner's credential list

### Requirement: Administrator credential authorization
Creating an administrator-scoped credential SHALL require the API credential create permission. A regular account SHALL manage its own end-user credentials without the administrator permission, and SHALL NOT edit or revoke another account's credentials.

#### Scenario: Admin credential requires permission
- **WHEN** an account without API credential create permission requests an administrator credential
- **THEN** the response is 403

#### Scenario: Non-owner refused
- **WHEN** an account tries to edit or revoke another account's credential
- **THEN** the response is 403 or 404
