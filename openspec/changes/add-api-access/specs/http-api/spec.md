# Spec Delta

## MODIFIED Requirements

### Requirement: API key bearer authentication
Requests SHALL authenticate with a session cookie, an API key bearer credential, or an administrator API credential bearer credential. A bearer request SHALL resolve to its owner with the intersection of its scope and current permissions and SHALL NOT combine with a session cookie. Missing, malformed, expired, or revoked keys or credentials SHALL receive 401; missing permission or an address outside the allowlist SHALL receive 403.

#### Scenario: Bearer key authenticates
- **WHEN** a request carries a valid API key
- **THEN** the request runs as the key's owner with the key scope intersected with the owner's current permissions

#### Scenario: Administrator credential authenticates
- **WHEN** a request carries a valid administrator API credential
- **THEN** the request runs as the credential owner with the credential scope intersected with the owner's current permissions

#### Scenario: Unknown key
- **WHEN** a request carries a malformed or unknown key or credential
- **THEN** the response is 401

#### Scenario: Key without permission
- **WHEN** a read-only key tries to create a server
- **THEN** the response is 403

#### Scenario: IP outside allowlist refused
- **WHEN** a valid key or credential is used from an address outside its allowlist
- **THEN** the response is 403

#### Scenario: Session and bearer not combined
- **WHEN** a request carries both a session cookie and a bearer key or credential
- **THEN** the request is refused rather than authenticating through either source
