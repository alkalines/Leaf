# API Keys Specification

## Purpose

Scoped API keys that let users and organizations call the panel API without a browser session.

## Requirements

### Requirement: API key record
An API key SHALL carry an identifier, an owner (a user or an organization), a name, a permission scope bounded by its owner, an optional expiry, an optional IP allowlist, and a last-used time. The secret SHALL be shown once at creation and SHALL NOT be returned again; reads SHALL expose only metadata.

#### Scenario: Secret shown once
- **WHEN** a user creates an API key
- **THEN** the response contains the secret and later reads omit it

#### Scenario: Key listed with metadata
- **WHEN** the user lists their API keys
- **THEN** each key shows its name, scope, expiry, and last-used time without its secret

#### Scenario: Revoked key rejected
- **WHEN** a request uses a revoked key
- **THEN** the request is refused as not authenticated

### Requirement: API key authentication
A request carrying a valid API key as a bearer credential SHALL authenticate as the key's owner with the intersection of the key's scope and the owner's current permissions. A missing, unknown, expired, or revoked key SHALL receive 401; a valid key lacking permission SHALL receive 403. An API key SHALL NOT be combined with a session cookie.

#### Scenario: Key authenticates a request
- **WHEN** a request carries a valid API key
- **THEN** the request runs as the key's owner and the key's last-used time advances

#### Scenario: Read-only key refused on write
- **WHEN** a key scoped to read-only calls a write endpoint
- **THEN** the response is 403

#### Scenario: Expired key refused
- **WHEN** a key past its expiry is used
- **THEN** the response is 401

#### Scenario: IP outside allowlist refused
- **WHEN** a key restricted to an allowlist is used from an address outside it
- **THEN** the response is 403

### Requirement: Scope bounded by owner
A user SHALL NOT grant an API key a permission they do not currently hold. When an owner loses a permission, keys they created SHALL lose it too.

#### Scenario: Privilege escalation refused
- **WHEN** a user tries to create a key with a permission they do not hold
- **THEN** the request is refused with 403

#### Scenario: Owner loses permission
- **WHEN** an owner loses server write and their key calls a server write
- **THEN** the response is 403

### Requirement: Organization API keys
An organization owner or admin SHALL create, list, and revoke API keys owned by the organization, scoped to organization resources and bounded by the creator's permissions. A regular member SHALL NOT manage organization keys.

#### Scenario: Organization key created
- **WHEN** an organization owner creates a key in the organization settings
- **THEN** the key appears as organization-owned and acts on organization resources

#### Scenario: Member cannot manage organization keys
- **WHEN** a regular member tries to create an organization key
- **THEN** the request is refused with 403

### Requirement: API key management views
The account security settings SHALL provide a personal API keys card, the organization settings SHALL provide an organization API keys card, and the admin area SHALL list keys with their owner, scope, creator, and last-used time, allowing creation and revocation.

#### Scenario: Create key from account settings
- **WHEN** the user creates a key in account settings
- **THEN** the secret is shown once with a copy control and the key appears in the list

#### Scenario: Admin revokes key
- **WHEN** an administrator revokes a key from the admin view
- **THEN** the key stops authenticating requests
