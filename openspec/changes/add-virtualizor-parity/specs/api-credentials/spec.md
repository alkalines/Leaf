# Spec Delta

## Purpose

API credential pairs for external automation against the panel.

## ADDED Requirements

### Requirement: Credential pairs
An administrator SHALL create, edit, and delete administrator API credential pairs, and a user SHALL manage their own end-user pairs. A pair SHALL carry a key id and secret shown once at creation; the secret SHALL NOT be recoverable later. Credentials SHALL be stored hashed or encrypted and never returned by reads.

#### Scenario: Create pair
- **WHEN** an administrator creates a credential pair
- **THEN** the key and secret are shown once and subsequent reads omit the secret

#### Scenario: Secret not recoverable
- **WHEN** the pair is listed after creation
- **THEN** only the key id and metadata appear

### Requirement: API authentication
Calls authenticated with a credential pair SHALL act as the pair's owner with the owner's permissions. Failed authentication SHALL be recorded. Credential-based calls SHALL be recorded in the API log.

#### Scenario: Call acts as owner
- **WHEN** an end-user pair lists servers
- **THEN** the response matches that user's server list

#### Scenario: Failed authentication logged
- **WHEN** a call presents an invalid pair
- **THEN** the failure is recorded with the endpoint attempted

### Requirement: MCP configuration and CLI
The panel SHALL expose an MCP server configuration endpoint for its API so MCP clients can be configured from the panel, and SHALL provide a CLI that authenticates with credential pairs and exposes the same operations as the API.

#### Scenario: MCP configuration read
- **WHEN** a user opens the MCP configuration
- **THEN** the endpoint and credentials needed for an MCP client appear

#### Scenario: CLI operation
- **WHEN** an administrator runs a CLI command with a credential pair
- **THEN** the operation executes as through the API
