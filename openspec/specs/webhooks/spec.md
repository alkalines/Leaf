# webhooks Specification

## Purpose

Outbound HTTP notifications delivered when panel events occur, configured globally or per server.

## Requirements

### Requirement: Webhook configuration
An administrator SHALL create, view, update, and delete webhook configurations carrying a name, description, endpoint URL, event list, optional type, payload template, headers, and a scope of global or server. A server-scoped configuration SHALL name a server; a global one SHALL NOT. Each configuration SHALL sign deliveries with an HMAC header derived from its secret.

#### Scenario: Global webhook created
- **WHEN** an administrator creates a global webhook for the server created event
- **THEN** the configuration is stored and listed

#### Scenario: Invalid header rejected
- **WHEN** a header value contains a line break
- **THEN** the response is 422

#### Scenario: Empty events rejected
- **WHEN** a configuration lists no events
- **THEN** the response is 422

#### Scenario: Server scope requires server
- **WHEN** an administrator creates a server-scoped webhook without a server
- **THEN** the response is 422

#### Scenario: Unknown event rejected
- **WHEN** an administrator lists an event outside the scope's catalog
- **THEN** the response is 422

### Requirement: Event and type catalogs
The panel SHALL expose the registered webhook types and the events allowed for a given scope, so administrators can choose valid events without hardcoding them. Event names SHALL come from the shared closed event catalog: a global scope accepts every event and a server scope accepts only `server:` events. Each type SHALL be able to provide a payload template and its own delivery behavior, and an extension may register another webhook type.

#### Scenario: Events listed for scope
- **WHEN** an administrator requests the event catalog for the server scope
- **THEN** the server events appear with their labels

#### Scenario: Types listed
- **WHEN** an administrator requests the webhook types
- **THEN** each registered type appears

### Requirement: Event delivery
When a watched event occurs, the panel SHALL send the event payload to the webhook endpoint, applying configured headers and payload template, signed with the configuration's secret, and SHALL record every delivery attempt with the event, endpoint, payload, and success time. Delivery SHALL have a configurable timeout, and a failure SHALL not block the action that triggered the event.

#### Scenario: Type payload template applied
- **WHEN** a webhook uses a type with a payload template
- **THEN** the delivery body follows the template and the configured headers

#### Scenario: Delivery recorded
- **WHEN** a watched server power event occurs
- **THEN** the endpoint receives a signed payload and a delivery record is stored

#### Scenario: Delivery signed
- **WHEN** a webhook delivery is sent
- **THEN** the request carries a signature header verifiable with the configuration's secret

#### Scenario: Failed delivery retried
- **WHEN** the first attempt fails and the type allows retries
- **THEN** the panel retries up to the configured limit and records each attempt

#### Scenario: Unwatched event not sent
- **WHEN** an event no configuration watches occurs
- **THEN** no delivery is attempted

#### Scenario: Delivery failure does not block action
- **WHEN** a watched event occurs and the endpoint is unreachable
- **THEN** the action that triggered the event still completes and the delivery is recorded as failed

### Requirement: Server events and activity integration
Server-scoped webhooks SHALL receive events named `server:<area>.<action>`, including power, console command, file operations, backup operations, schedule and task changes, subuser changes, startup changes, settings changes, allocation changes, database changes, and SFTP denials. Server events reported by a node daemon SHALL trigger matching webhooks.

#### Scenario: Daemon event triggers webhook
- **WHEN** a node reports a server file delete event and a server webhook watches it
- **THEN** the webhook receives that event

#### Scenario: Global webhook watches activity
- **WHEN** a global webhook watches the `system.activity_logged` event
- **THEN** it receives server activity events

### Requirement: Test delivery and history
An administrator SHALL trigger a test delivery to a configuration, which SHALL be queued and return 202. Delivery records SHALL be pruned after the configured retention. Deleting a configuration SHALL keep its delivery history and SHALL keep the configuration restorable from its soft-deleted state. A failed delivery SHALL log only the endpoint host, not its path or query.

#### Scenario: Test delivery queued
- **WHEN** an administrator sends a test to a webhook
- **THEN** the response is 202 and a delivery is attempted with sample data

#### Scenario: History survives deletion
- **WHEN** an administrator deletes a webhook configuration
- **THEN** its earlier delivery records remain readable

#### Scenario: Endpoint redacted in logs
- **WHEN** a delivery fails
- **THEN** the logged error names only the endpoint host, not its full path or query

### Requirement: Webhook replication
An administrator SHALL replicate a webhook configuration, creating a new configuration with the same events, scope, type, headers, payload template, and endpoint.

#### Scenario: Webhook replicated
- **WHEN** an administrator replicates a webhook configuration
- **THEN** a new configuration is created with the same events, scope, and endpoint
