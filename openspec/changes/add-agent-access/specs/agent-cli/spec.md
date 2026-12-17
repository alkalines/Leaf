# Spec Delta

## Purpose

A shell-friendly CLI and agent skill that let agents operate the panel through the existing HTTP API and API-key permissions.

## ADDED Requirements

### Requirement: CLI configuration and authentication
The `leaf` CLI SHALL read the panel base URL and API key from `LEAF_API_URL` and `LEAF_API_KEY` or explicit flags, and SHALL authenticate requests with the API key as a bearer credential. Missing configuration or an invalid key SHALL produce a non-zero exit and a structured error, and the key SHALL never be printed.

#### Scenario: API key authenticates CLI calls
- **WHEN** the CLI is configured with a valid panel URL and API key and runs a read command
- **THEN** the request succeeds as the API key owner

#### Scenario: Missing configuration fails cleanly
- **WHEN** the CLI runs without a panel URL or API key
- **THEN** it exits non-zero with a structured configuration error and makes no request

#### Scenario: Secret is not printed
- **WHEN** a CLI command fails or prints diagnostics
- **THEN** the API key value is not included in output

### Requirement: CLI command catalog and JSON output
The CLI SHALL provide commands for the initial shared operation catalog: server list, view, create, delete, and power; node list and view; panel info; search; tasks list; and audit log list. Successful output SHALL be stable JSON. Errors SHALL be rendered from the panel's problem document and exit non-zero.

#### Scenario: Server list returns JSON
- **WHEN** an authorized user runs the server list command
- **THEN** the output is valid JSON containing the same server data as the HTTP API

#### Scenario: Validation failure exits non-zero
- **WHEN** a create command submits invalid arguments
- **THEN** the CLI prints the structured API error and exits non-zero

#### Scenario: Destructive command requires confirmation
- **WHEN** a delete or power-off command runs without the explicit confirmation flag
- **THEN** the CLI refuses to send the request and exits non-zero

### Requirement: CLI uses backend authorization
CLI commands SHALL act as the API key owner with the owner's current permissions and visibility, and SHALL NOT accept a client-supplied identity to override it. Permission refusals SHALL surface as errors, and long-running operations SHALL return the same accepted or intermediate state as the HTTP API.

#### Scenario: Permission refusal surfaced
- **WHEN** a read-only API key runs a create or delete command
- **THEN** the CLI reports the 403 problem and exits non-zero

#### Scenario: Visibility follows owner
- **WHEN** a non-administrator lists servers through the CLI
- **THEN** only servers visible to that owner appear

#### Scenario: Long operation returns accepted state
- **WHEN** a server creation or power command succeeds
- **THEN** the CLI prints the accepted or intermediate resource state returned by the API

### Requirement: Shared operation catalog
The CLI command catalog and MCP tool catalog SHALL expose the same initial operation set and the same required permission for each operation. Adding or removing an operation from the shared catalog SHALL update both surfaces or their catalog tests SHALL fail.

#### Scenario: Both surfaces cover the catalog
- **WHEN** the shared catalog tests run
- **THEN** every initial operation is present in both the CLI and MCP catalogs with the same required permission

### Requirement: Agent skill
The repository SHALL ship an agent skill at `.agents/skills/leaf/SKILL.md`, mirrored at `.claude/skills/leaf/SKILL.md`, documenting CLI setup, command grammar, JSON output, permission and refusal handling, and the safe workflow. The skill SHALL NOT contain business rules or credentials.

#### Scenario: Agent finds CLI guidance
- **WHEN** an agent loads the Leaf skill
- **THEN** it finds how to configure and invoke the CLI, interpret errors, and perform safe read-before-write workflows

#### Scenario: Skill mirrors stay in sync
- **WHEN** the skill documentation check runs
- **THEN** the `.agents` and `.claude` copies match and every documented command exists in the CLI catalog
