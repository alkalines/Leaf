# Spec Delta

## ADDED Requirements

### Requirement: Bearer authentication with access tokens
Requests SHALL authenticate with either the session cookie or an access token bearer header. A token request SHALL resolve to the token's owner with the intersection of the token's scope and the owner's current permissions and SHALL NOT be combined with a session. A missing, malformed, expired, or revoked token SHALL receive 401; a valid token lacking permission SHALL receive 403.

#### Scenario: Bearer token authenticates
- **WHEN** a request carries a valid access token
- **THEN** the request runs as the token's owner

#### Scenario: Unknown token
- **WHEN** a request carries a malformed or unknown token
- **THEN** the response is 401

#### Scenario: Token without permission
- **WHEN** a read-only access token tries to create a server
- **THEN** the response is 403

### Requirement: Per-resource rate limits
The panel SHALL rate limit resource-consuming actions per server and per user, including websocket connections, allocation creation, backup restore, database creation, schedule creation, subuser creation, and file pull. Requests beyond a limit SHALL receive 429. A user lacking the permission for the resource SHALL be throttled separately so they cannot exhaust the server's allowance.

#### Scenario: Limit exceeded
- **WHEN** a server exceeds its websocket connection allowance
- **THEN** excess requests receive 429

#### Scenario: Separate throttle for unauthorized user
- **WHEN** a user without permission repeatedly calls a limited action
- **THEN** they are throttled on their own key without affecting other users' allowances

### Requirement: Signed URL responses
Endpoints that hand off binary transfer SHALL return a signed URL object with the URL and its expiry. The URL SHALL be usable without a session and SHALL expire after its stated lifetime.

#### Scenario: Signed URL returned
- **WHEN** a client requests a file download
- **THEN** the response contains a URL and expiry time

#### Scenario: Signed URL used without session
- **WHEN** the URL is fetched without a session cookie
- **THEN** the transfer succeeds until expiry

### Requirement: New routes are documented
Every new endpoint, including admin, client, and daemon-facing routes, SHALL appear in the published OpenAPI document with its methods and response codes.

#### Scenario: New routes in document
- **WHEN** the OpenAPI document is fetched
- **THEN** it lists the file, backup, schedule, egg, role, subuser, access token, activity, webhook, mount, database, transfer, and node configuration routes

## MODIFIED Requirements

### Requirement: Every request is authorized
Each endpoint SHALL derive the caller from the verified session or access token and SHALL NOT accept a client-supplied user or owner id in place of it. Admin-only endpoints refuse non-admins with 403. Endpoints that act on a server SHALL allow the owner, an administrator, or a subuser holding the matching server permission.

#### Scenario: Non-admin refused on an admin endpoint
- **WHEN** a logged-in non-admin calls an admin-only endpoint
- **THEN** the response is 403 problem+json

#### Scenario: Subuser allowed by permission
- **WHEN** a subuser with file read calls the file listing endpoint
- **THEN** the request succeeds

#### Scenario: Subuser refused without permission
- **WHEN** a subuser without file delete calls the delete endpoint
- **THEN** the response is 403
