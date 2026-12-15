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
Collection endpoints SHALL page with `page` and `per_page` (max 100), filter by field, and sort, returning `{ "data": [...], "meta": { page, per_page, total } }`.

#### Scenario: Paged and filtered list
- **WHEN** a collection is requested with `per_page=1` and a status filter
- **THEN** the response holds one item, the filter applies, and meta reports the true total

### Requirement: Every request is authorized
Each endpoint SHALL derive the caller from the verified session and SHALL NOT accept a client-supplied user or owner id in place of it. Admin-only endpoints refuse non-admins with 403.

#### Scenario: Non-admin refused on an admin endpoint
- **WHEN** a logged-in non-admin calls an admin-only endpoint
- **THEN** the response is 403 problem+json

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
