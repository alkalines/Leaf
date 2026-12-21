# HTTP API Specification

## Purpose

Cross-cutting guarantees of the panel's HTTP API: the error format, pagination, rate limiting, authorization, and the OpenAPI contract.

## Requirements

### Requirement: Errors in a machine-readable format
Error responses SHALL use `application/problem+json` carrying type, title, status, detail, and field-level validation messages. Status codes are fixed by meaning: 400 malformed input, 401 not logged in, 403 no permission, 404 nonexistent or invisible, 409 conflict or invalid transition, 422 validation, 429 rate limit.

#### Scenario: Validation failure
- **WHEN** a request fails validation
- **THEN** the response is problem+json with status 422 and the offending fields listed in `errors`

#### Scenario: Unknown id
- **WHEN** a request names an id that does not exist or is invisible to the caller
- **THEN** the response is problem+json with status 404

### Requirement: Paged lists
Collection endpoints SHALL page with `page` and `per_page` (max 200), filter by field, support `search` and a URL-encoded JSON `filter` structured search (allowlisted fields and operators, 422 on unknown), and sort, returning `{ "data": [...], "meta": { page, per_page, total } }`.

#### Scenario: Paged and filtered list
- **WHEN** a collection is requested with `per_page=1` and a status filter
- **THEN** the response holds one item, the filter applies, and meta reports the true total

#### Scenario: Structured filter narrows within scope
- **WHEN** a collection is requested with a `filter` rule for an allowed field
- **THEN** only matching rows within the caller's authorized scope are returned and the metadata reflects the narrowed total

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

### Requirement: Login is rate limited
`POST /sessions` SHALL be rate limited; requests beyond the limit receive 429.

#### Scenario: Burst refused
- **WHEN** more login attempts than the limit arrive in the window
- **THEN** the excess attempts receive 429 problem+json

### Requirement: The API documents itself
The panel SHALL publish its OpenAPI document covering every endpoint and all response codes.

#### Scenario: OpenAPI served
- **WHEN** the OpenAPI endpoint is fetched
- **THEN** the document lists every route with its methods and response codes

### Requirement: Long operations return 202
Requests that create, delete, or trigger power actions on servers SHALL return `202` with the resource in an intermediate state, and the client follows up with `GET`.

#### Scenario: Server creation is asynchronous
- **WHEN** a server is created through the API
- **THEN** the response is `202` and the returned server is in the provisioning state

### Requirement: API key bearer authentication
Requests SHALL authenticate with either the session cookie or an API key bearer credential. An API key request SHALL resolve to the key's owner with the intersection of the key's scope and the owner's current permissions and SHALL NOT be combined with a session cookie. A missing, malformed, expired, or revoked key SHALL receive 401; a valid key lacking permission SHALL receive 403.

#### Scenario: Bearer key authenticates
- **WHEN** a request carries a valid API key
- **THEN** the request runs as the key's owner

#### Scenario: Unknown key
- **WHEN** a request carries a malformed or unknown key
- **THEN** the response is 401

#### Scenario: Key without permission
- **WHEN** a read-only key tries to create a server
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

Endpoints that hand off binary transfer SHALL return a signed URL object with the URL and its expiry. The URL SHALL be usable without a session and SHALL expire after its stated lifetime. The panel SHALL mint the URL from a panel-signed asymmetric grant that the node verifies with public verification material, and bytes SHALL travel through the panel tunnel.

#### Scenario: Signed URL returned

- **WHEN** a client requests a file download
- **THEN** the response contains a URL and expiry time

#### Scenario: Signed URL used without session

- **WHEN** the URL is fetched without a session cookie
- **THEN** the transfer succeeds until expiry

#### Scenario: Node verifies with public material

- **WHEN** the node receives the grant behind the signed URL
- **THEN** it verifies the panel signature with public material and no shared secret

### Requirement: New routes are documented
Every new endpoint, including admin, client, and daemon-facing routes, SHALL appear in the published OpenAPI document with its methods and response codes.

#### Scenario: New routes in document
- **WHEN** the OpenAPI document is fetched
- **THEN** it lists the file, backup, schedule, egg, role, subuser, plugin, activity, webhook, mount, database, transfer, node configuration, and daemon-facing routes

### Requirement: VNC session responses return a scoped capability

A VNC session response SHALL return the node's authenticated VNC endpoint, a short-lived single-use capability, and its expiry, and SHALL NOT expose the node-side VNC password. The node SHALL verify the capability with public material and consult the panel for login and permission checks.

#### Scenario: VNC session response carries endpoint and capability

- **WHEN** a client opens a VNC session
- **THEN** the response contains the node endpoint, a capability, and its expiry, and no node-side password

#### Scenario: Expired or revoked capability refused

- **WHEN** a client uses an expired, replayed, or revoked VNC capability
- **THEN** the node refuses the connection
