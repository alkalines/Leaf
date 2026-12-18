# Spec Delta

## ADDED Requirements

### Requirement: Per-resource rate limits
The panel SHALL rate limit resource-consuming actions per server and per user, including websocket connections, allocation creation, backup restore, database creation, schedule creation, subuser creation, and file pull. Requests beyond a limit SHALL receive 429. A user lacking the permission for the resource SHALL be throttled separately so they cannot exhaust the server's allowance.

#### Scenario: Limit exceeded
- **WHEN** a server exceeds its websocket connection allowance
- **THEN** excess requests receive 429

#### Scenario: Separate throttle for unauthorized user
- **WHEN** a user without permission repeatedly calls a limited action
- **THEN** they are throttled on their own key without affecting other users' allowances

### Requirement: Signed URL responses
Endpoints that hand off binary transfer SHALL return a signed URL object with the URL and its expiry. The URL SHALL be usable without a session and SHALL expire after its stated lifetime. The panel SHALL mint the signed URL and the node agent SHALL verify it.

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
- **THEN** it lists the file, backup, schedule, egg, role, subuser, plugin, activity, webhook, mount, database, transfer, node configuration, and daemon-facing routes

## MODIFIED Requirements

### Requirement: Every request is authorized
Each endpoint SHALL derive the caller from the verified session or API key and SHALL NOT accept a client-supplied user or owner id in place of it. Admin-only endpoints refuse callers lacking the required permission with 403. Endpoints that act on a server SHALL allow the owner (the owning user or a member of the owning organization according to their role), an administrator, or a subuser holding the matching server permission.

#### Scenario: Non-admin refused on an admin endpoint
- **WHEN** a logged-in non-admin calls an admin-only endpoint
- **THEN** the response is 403 problem+json

#### Scenario: Organization member allowed by role
- **WHEN** an organization member with the required role calls an endpoint for an organization resource
- **THEN** the request succeeds

#### Scenario: Member refused without permission
- **WHEN** an organization member without the required role calls an endpoint for an organization resource
- **THEN** the response is 403

#### Scenario: Subuser allowed by permission
- **WHEN** a subuser with file read calls the file listing endpoint
- **THEN** the request succeeds

#### Scenario: Subuser refused without permission
- **WHEN** a subuser without file delete calls the delete endpoint
- **THEN** the response is 403
