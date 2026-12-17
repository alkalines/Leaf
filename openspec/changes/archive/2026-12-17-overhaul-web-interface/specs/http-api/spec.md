# Spec Delta

## ADDED Requirements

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

## MODIFIED Requirements

### Requirement: Every request is authorized
Each endpoint SHALL derive the caller from the verified session or API key and SHALL NOT accept a client-supplied user or owner id in place of it. Admin-only endpoints refuse callers lacking the required permission with 403. Endpoints acting on a server SHALL allow the owner (user or organization member according to role) or an administrator.

#### Scenario: Non-admin refused on an admin endpoint
- **WHEN** a logged-in non-admin calls an admin-only endpoint
- **THEN** the response is 403 problem+json

#### Scenario: Organization member allowed by role
- **WHEN** an organization member with the required role calls an endpoint for an organization resource
- **THEN** the request succeeds

#### Scenario: Member refused without permission
- **WHEN** an organization member without the required role calls an endpoint for an organization resource
- **THEN** the response is 403
