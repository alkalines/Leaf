# Spec Delta

## MODIFIED Requirements

### Requirement: Administrator API credential record
An administrator API credential SHALL carry an id, public key id, owner, scope (`admin` or `end_user`), hashed secret, memo, allowed IPs, logging flag, revocation state, and timestamps. The secret SHALL be shown once and SHALL NOT be returned by later reads, logs, or audit entries. Allowed IP entries SHALL be valid IPs or CIDR blocks, empty SHALL allow any address, and a revoked credential SHALL stop authenticating while staying listed as revoked.

#### Scenario: Secret shown once
- **WHEN** a credential is created
- **THEN** the response contains the secret once and later reads omit the secret and hash

#### Scenario: Metadata editable
- **WHEN** the owner updates the memo, allowlist, or logging flag
- **THEN** the updated metadata persists on the credential

#### Scenario: Revoked credential removed
- **WHEN** the owner revokes a credential
- **THEN** requests using it receive 401 and the credential remains listed as revoked without its secret

#### Scenario: Invalid allowlist rejected
- **WHEN** a credential is created or updated with an entry that is neither an IP address nor a CIDR block
- **THEN** the response is 422 problem+json and the credential is unchanged

### Requirement: Administrator credential authorization
Creating an administrator-scoped credential SHALL require API credential create permission. Listing, viewing, updating, and revoking credentials outside the caller's own account SHALL require the matching list, view, update, or delete permission. An account SHALL manage its own end-user credentials without administrator permission and SHALL NOT edit or revoke another account's credentials; a refused caller SHALL receive 403 or 404 problem+json.

#### Scenario: Admin credential requires permission
- **WHEN** an account without API credential create permission requests an administrator credential
- **THEN** the response is 403

#### Scenario: Non-owner refused
- **WHEN** an account tries to edit or revoke another account's credential
- **THEN** the response is 403 or 404

#### Scenario: Own end-user credential allowed
- **WHEN** a regular account creates and revokes its own end-user credential
- **THEN** the requests succeed without administrator credential permissions

#### Scenario: Permission-gated management
- **WHEN** a caller without the matching list, view, update, or delete permission manages credentials outside their own account
- **THEN** the response is 403 problem+json

## ADDED Requirements

### Requirement: Administrator API credential bearer authentication
An administrator API credential SHALL authenticate panel HTTP API requests as its owner with the intersection of its scope and the owner's current permissions. A missing, malformed, unknown, or revoked credential SHALL receive 401; a request from an address outside the credential's allowlist or lacking the required permission SHALL receive 403. A credential SHALL NOT be combined with a session cookie, and an API key SHALL NOT authenticate as an administrator credential.

#### Scenario: Credential authenticates a request
- **WHEN** a request carries a valid administrator API credential
- **THEN** the request runs as the credential owner with the credential scope intersected with the owner's current permissions

#### Scenario: Revoked credential refused
- **WHEN** a request carries a revoked administrator API credential
- **THEN** the response is 401

#### Scenario: Allowlist refusal
- **WHEN** a request carries a valid credential from an address outside its allowlist
- **THEN** the response is 403 and the refusal is recorded in the API log

#### Scenario: Owner loses permission
- **WHEN** the credential owner loses a permission the request requires
- **THEN** the response is 403

#### Scenario: Credential not combined with session
- **WHEN** a request carries both a session cookie and an administrator API credential
- **THEN** the request is refused rather than authenticating through either source

### Requirement: Admin API credentials screen
The Admin API Credentials screen at `/admin/settings/api-credentials` SHALL replace the placeholder with a permission-gated credentials table showing key id, scope, memo, allowed IPs, logging, and status without secrets. It SHALL offer create, edit metadata, and revoke actions, show a created secret once with a copy control, surface API refusals, and SHALL NOT render an API endpoints table or request the OpenAPI document for display.

#### Scenario: Credentials table replaces placeholder
- **WHEN** an administrator opens the API Credentials screen
- **THEN** the credentials table appears with credential metadata and no to-be-constructed placeholder

#### Scenario: Create shows secret once
- **WHEN** an administrator creates a credential in the screen
- **THEN** the secret is shown once with a copy control and the credential appears in the table without the secret

#### Scenario: Revoke asks for confirmation
- **WHEN** an administrator revokes a credential from the row actions and confirms
- **THEN** the credential shows as revoked and further calls using it receive 401

#### Scenario: Permission-aware controls
- **WHEN** an administrator lacks a credential management permission
- **THEN** the unavailable controls are hidden or disabled and an API refusal surfaces as an error

#### Scenario: No endpoints table or OpenAPI request
- **WHEN** an administrator opens the API Credentials screen
- **THEN** no API endpoints table is rendered and no `/api/v1/openapi.json` request is made
