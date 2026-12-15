# Spec Delta

## Purpose

Scoped bearer tokens that let a user or an integration call the panel API without a browser session.

## ADDED Requirements

### Requirement: Access tokens authenticate as their owner
A user SHALL create, list, and revoke access tokens for their account. A token's secret SHALL be shown once at creation and never returned again. Presenting a token SHALL authenticate requests as its owner and update its last-used time.

#### Scenario: Token shown once
- **WHEN** a user creates an access token
- **THEN** the response contains the secret and later reads of the token omit it

#### Scenario: Token authenticates a request
- **WHEN** a request carries a valid access token
- **THEN** the request runs as the token's owner and the token's last-used time advances

#### Scenario: Revoked token rejected
- **WHEN** a request uses a token that was revoked
- **THEN** the request is refused as not authenticated

### Requirement: Token permissions are bounded by the owner
A token SHALL act with its owner's current permissions, optionally narrowed to a subset chosen at creation. A request SHALL be allowed only when both the token's scope and the owner's current permissions allow it. A user SHALL NOT grant a token a permission they do not hold.

#### Scenario: Token narrowed to read
- **WHEN** a token scoped to read-only calls a write endpoint
- **THEN** the response is 403

#### Scenario: Owner loses permission
- **WHEN** the owner's role stops granting server write and their token calls a server write
- **THEN** the response is 403

#### Scenario: Privilege escalation refused
- **WHEN** a user tries to create a token with a permission they do not hold
- **THEN** the request is refused with 403

### Requirement: Application tokens carry a resource permission map
An administrator with token-management permission SHALL create application tokens carrying a map of resources to none, read, or write permission, with the resources covering servers, nodes, allocations, users, eggs, database hosts, databases, mounts, roles, extensions, webhooks, and backup hosts. An application token SHALL allow a request only when the map grants the required permission for the resource. An application token SHALL NOT call user self-service endpoints.

#### Scenario: Read permission allowed
- **WHEN** an application token with read access to servers lists servers
- **THEN** the request succeeds

#### Scenario: Write permission required
- **WHEN** an application token with read-only access to servers tries to create a server
- **THEN** the response is 403

#### Scenario: Application token cannot use account endpoints
- **WHEN** an application token calls an account self-service endpoint
- **THEN** the response is 403

### Requirement: Application tokens never exceed their creator
An application token SHALL NOT grant a permission its creator does not hold, and a non-admin SHALL NOT create application tokens. Node read permission SHALL require the creator to hold node update permission, because the node configuration exposes credentials.

#### Scenario: Privilege escalation refused
- **WHEN** an administrator without node update tries to grant node read on a token
- **THEN** the request is refused with 403

#### Scenario: Non-admin refused
- **WHEN** a regular user tries to create an application token
- **THEN** the response is 403

### Requirement: Token restrictions
Each token SHALL have a memo, an optional list of allowed IP addresses or CIDR ranges, an optional expiry time, and an optional per-account token limit. A token presented from outside its allowed addresses or after its expiry SHALL be refused.

#### Scenario: Allowed address accepted
- **WHEN** a token restricted to an address is used from that address
- **THEN** the request succeeds

#### Scenario: Other address refused
- **WHEN** a token restricted to one address is used from another
- **THEN** the response is 403

#### Scenario: Expired token refused
- **WHEN** a token whose expiry has passed is used
- **THEN** the response is 401

### Requirement: Token management interface
A user SHALL manage their own access tokens from the account screen. An administrator SHALL have a screen listing application tokens with their memo, permission map, creator, last-used time, and creation time, and creating and revoking them.

#### Scenario: Admin lists application tokens
- **WHEN** an administrator opens the application tokens screen
- **THEN** every application token appears with its permissions and last-used time

#### Scenario: Admin creates token
- **WHEN** an administrator creates an application token with server read
- **THEN** the secret is shown once and the token appears in the list
