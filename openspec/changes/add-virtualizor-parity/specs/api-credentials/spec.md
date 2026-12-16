# Spec Delta

## Purpose

API credential pairs for external automation against the panel.

## ADDED Requirements

### Requirement: Credential pairs
An administrator SHALL create, edit, and delete administrator API credential pairs, and a user SHALL manage their own end-user pairs. A pair SHALL carry a key id and secret shown once at creation, an optional IP allowlist, and a logging flag; the secret SHALL NOT be recoverable later. Credentials SHALL be stored hashed or encrypted and never returned by reads. A request from an address outside the allowlist SHALL be refused.

#### Scenario: Create pair
- **WHEN** an administrator creates a credential pair
- **THEN** the key and secret are shown once and subsequent reads omit the secret

#### Scenario: Secret not recoverable
- **WHEN** the pair is listed after creation
- **THEN** only the key id and metadata appear

#### Scenario: IP outside allowlist refused
- **WHEN** a credential configured with an allowlist is used from an address outside it
- **THEN** the request is refused with 403 and the attempt is logged

#### Scenario: Logging flag controls API log
- **WHEN** a pair has API logging disabled and makes a call
- **THEN** the call succeeds and is not written to the API log

### Requirement: API authentication
Calls authenticated with a credential pair SHALL act as the pair's owner with the owner's permissions. Failed authentication SHALL be recorded. Credential-based calls SHALL be recorded in the API log when logging is enabled.

#### Scenario: Call acts as owner
- **WHEN** an end-user pair lists servers
- **THEN** the response matches that user's server list

#### Scenario: Failed authentication logged
- **WHEN** a call presents an invalid pair
- **THEN** the failure is recorded with the endpoint attempted

### Requirement: MCP configuration and CLI
The panel SHALL expose an MCP server configuration endpoint for its API so MCP clients can be configured from the panel, and SHALL provide a CLI that authenticates with credential pairs and exposes the same operations as the API. An MCP key SHALL carry the list of tools it may call, SHALL refuse an unchecked tool with an explicit not-allowed error, and SHALL be blocked when MCP is disabled globally. An administrator SHALL generate, rotate, and revoke MCP keys.

#### Scenario: MCP configuration read
- **WHEN** a user opens the MCP configuration
- **THEN** the endpoint and credentials needed for an MCP client appear

#### Scenario: Disallowed MCP tool refused
- **WHEN** an MCP key calls a tool not in its allowlist
- **THEN** the call is refused with an explicit not-allowed error

#### Scenario: MCP disabled globally
- **WHEN** an administrator disables the MCP server
- **THEN** MCP calls from every key are refused with a disabled status

#### Scenario: CLI operation
- **WHEN** an administrator runs a CLI command with a credential pair
- **THEN** the operation executes as through the API
