# Spec Delta

## Purpose

Exposes the panel to Model Context Protocol clients under administrator control, with per-key tool allowlists and the same permission model as the HTTP API.

## ADDED Requirements

### Requirement: MCP server switch
An administrator SHALL enable or disable the panel's MCP server globally. While disabled, the MCP endpoint SHALL refuse every request with 409 and no tool SHALL run. MCP SHALL be disabled by default.

#### Scenario: Disabled server refuses calls
- **WHEN** MCP is disabled and an authenticated MCP client calls a tool
- **THEN** the response is 409 and the tool does not run

#### Scenario: Enabled server accepts calls
- **WHEN** an administrator enables MCP and a client presents a valid MCP key
- **THEN** the request is processed

#### Scenario: Fresh installation is disabled
- **WHEN** a fresh installation starts without MCP configuration
- **THEN** MCP is disabled

### Requirement: MCP key lifecycle
An administrator SHALL list, view, create, rotate, and revoke MCP keys. A key SHALL carry a public key id, an owner, a non-empty tool allowlist, and a hashed secret. The secret SHALL be shown once at creation or rotation and SHALL NOT appear in later reads. Rotating SHALL replace the secret, revoking SHALL stop authentication, and an empty allowlist SHALL be rejected with 422.

#### Scenario: Secret shown once
- **WHEN** an MCP key is created
- **THEN** the response contains the secret once and later reads omit the secret and hash

#### Scenario: Empty allowlist rejected
- **WHEN** a key is created with no tools
- **THEN** the response is 422

#### Scenario: Rotation invalidates old secret
- **WHEN** a key is rotated
- **THEN** the new secret authenticates and the previous secret is refused

#### Scenario: Revocation stops access
- **WHEN** a key is revoked
- **THEN** requests using it are refused and it remains listed as revoked

#### Scenario: Unknown key
- **WHEN** rotate or revoke names an unknown key
- **THEN** the response is 404

### Requirement: MCP key authentication
The MCP endpoint SHALL authenticate requests with an MCP key bearer credential of key id and secret and SHALL NOT accept a session cookie or a panel API key in its place. A missing, malformed, unknown, or revoked key SHALL receive 401. An MCP key SHALL NOT authenticate panel REST endpoints.

#### Scenario: Valid key authenticates
- **WHEN** a request presents a valid key id and secret
- **THEN** it runs as the key's owner

#### Scenario: Session or API key refused on MCP
- **WHEN** a request to the MCP endpoint carries only a session cookie or panel API key
- **THEN** the response is 401

#### Scenario: MCP key refused on REST
- **WHEN** an MCP key is presented to a panel REST endpoint
- **THEN** the response is 401

#### Scenario: Revoked key refused
- **WHEN** a revoked MCP key calls the MCP endpoint
- **THEN** the response is 401

### Requirement: MCP tool authorization
Each MCP tool call SHALL require the tool to be in the key's allowlist and the key owner to currently hold the permission the tool requires. Tool execution SHALL act as the owner and apply the same ownership and visibility rules as the HTTP API; client-supplied user or owner ids SHALL NOT override the owner. An unknown tool SHALL receive 422 and an unlisted or unpermitted tool SHALL receive 403.

#### Scenario: Unlisted tool refused
- **WHEN** a key allows only `list_servers` and calls a server deletion tool
- **THEN** the response is 403 and no server changes

#### Scenario: Owner permission loss
- **WHEN** the key owner loses a permission and the key calls a tool requiring it
- **THEN** the response is 403

#### Scenario: Visibility follows owner
- **WHEN** a non-administrator owner lists servers through MCP
- **THEN** only servers visible to that owner appear

#### Scenario: Unknown tool rejected
- **WHEN** a client calls a tool not in the catalog
- **THEN** the response is 422

#### Scenario: Client-supplied identity ignored
- **WHEN** tool arguments include another user's id
- **THEN** the call still acts as the key owner

### Requirement: MCP tool catalog and execution
The panel SHALL advertise its MCP tools with names, descriptions, and input schemas, and each tool SHALL invoke the corresponding panel operation with the same validation, results, and structured errors as the HTTP API. Long-running operations SHALL return the same accepted or intermediate state the HTTP API returns rather than blocking until completion.

#### Scenario: Tools advertised
- **WHEN** a client lists tools
- **THEN** every catalog tool appears with its name, description, and input schema

#### Scenario: Tool result matches HTTP API
- **WHEN** a client calls a server list tool
- **THEN** the returned servers match the HTTP API result for the key owner

#### Scenario: Validation error structured
- **WHEN** a tool is called with invalid arguments
- **THEN** a structured error is returned and no state changes

#### Scenario: Long operation returns accepted state
- **WHEN** a tool triggers a server creation or power action
- **THEN** it returns the accepted or intermediate state as the HTTP API does

### Requirement: MCP administration endpoints
An administrator holding the matching permission SHALL read MCP settings and keys, toggle MCP, create, rotate, and revoke keys, and read client configuration showing the MCP endpoint, bearer scheme, and enabled state. A caller without the required permission SHALL receive 403. Management endpoints SHALL be documented in OpenAPI and return errors in the panel's problem+json format.

#### Scenario: Client configuration read
- **WHEN** an administrator fetches MCP configuration
- **THEN** the endpoint, bearer credential scheme, and enabled state are returned

#### Scenario: Permission required
- **WHEN** a caller without MCP permission reads or changes MCP settings or keys
- **THEN** the response is 403 problem+json

#### Scenario: OpenAPI documented
- **WHEN** the OpenAPI document is fetched
- **THEN** every MCP management route and response code is listed

### Requirement: MCP administration screen
The admin interface SHALL provide an MCP settings screen to toggle MCP, list keys with owner, tools, and revoked state, create, rotate, and revoke keys, and display client configuration. A newly created or rotated secret SHALL be displayed once with a copy control and SHALL NOT be shown again; controls the caller lacks permission for SHALL be hidden or disabled and API refusals SHALL surface as errors.

#### Scenario: Create key in admin screen
- **WHEN** an administrator creates a key in the MCP screen
- **THEN** the secret is shown once with a copy control and the key appears in the list without the secret

#### Scenario: Rotate key in admin screen
- **WHEN** an administrator rotates a key
- **THEN** the new secret is shown once and the previous secret stops authenticating

#### Scenario: Permission-aware screen
- **WHEN** a user without MCP permission opens the admin area
- **THEN** the MCP section is not offered

#### Scenario: Refusal surfaced
- **WHEN** an offered MCP action is refused by the API
- **THEN** the screen shows the API error instead of success

### Requirement: MCP audit logging
MCP key management and tool calls SHALL be recorded in the audit log with the actor or key id, owner, action or tool, subject, and outcome. Secrets SHALL NOT be written to the audit log or application logs.

#### Scenario: Key lifecycle audited
- **WHEN** an administrator creates, rotates, revokes, enables, or disables MCP
- **THEN** an audit entry records the action and outcome without the secret

#### Scenario: Tool call audited
- **WHEN** an MCP tool call is allowed or refused
- **THEN** an audit entry records the key, owner, tool, and outcome without the secret
