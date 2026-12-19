# Spec Delta

## ADDED Requirements

### Requirement: Webhooks as notification channels
Server-scoped webhook configurations SHALL be webhook channels in the server notification system, managed from the server's Notifications settings, and their delivery attempts SHALL be recorded in the unified notification delivery history. Global webhook configurations SHALL remain managed in the admin Webhooks screen through the unified notification channel API and SHALL NOT expose server-scoped controls there.

#### Scenario: Server webhook listed in server notifications
- **WHEN** a server-scoped webhook configuration exists
- **THEN** it appears as a webhook channel in that server's Notifications card

#### Scenario: Server webhook attempt in unified history
- **WHEN** a server webhook channel delivers an event
- **THEN** the attempt appears in the channel's unified delivery history

#### Scenario: Global webhook stays in admin screen
- **WHEN** an administrator opens the admin Webhooks screen
- **THEN** global webhook configurations appear as channels with unified delivery history, test, and retry actions

#### Scenario: Admin screen has no server-scoped leftovers
- **WHEN** an administrator opens the admin Webhooks screen
- **THEN** no server scope selector or server-scoped webhook control is rendered, and server webhooks are managed only from the server Notifications card

## MODIFIED Requirements

### Requirement: Webhook configuration
An administrator SHALL manage global webhook configurations from the admin Webhooks screen through the unified channel API, and a server owner or an administrator SHALL manage server-scoped ones from the server Notifications card. A configuration SHALL carry a name, description, endpoint URL, event list, optional type, payload template, headers, and a global or server scope, and SHALL sign deliveries with an HMAC header derived from its secret.

#### Scenario: Global webhook created
- **WHEN** an administrator creates a global webhook for the server created event
- **THEN** the configuration is stored and listed

#### Scenario: Server owner creates server webhook
- **WHEN** the owner of a server creates a server-scoped webhook for a server event
- **THEN** the configuration is stored and listed for that server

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

### Requirement: Test delivery and history
An administrator SHALL trigger a test delivery and manual retry for a global channel from the admin Webhooks screen, and a server owner or an administrator SHALL trigger one for a server channel; a test SHALL be queued and return 202. Delivery records SHALL use the unified history, survive channel soft-delete, remain restorable, and be pruned after the runtime retention setting. A failed delivery SHALL log only the endpoint host.

#### Scenario: Test delivery queued
- **WHEN** an administrator sends a test to a webhook
- **THEN** the response is 202 and a delivery is attempted with sample data

#### Scenario: Server owner test delivery queued
- **WHEN** a server owner sends a test to a server-scoped webhook
- **THEN** the response is 202 and a delivery is attempted with sample data

#### Scenario: History survives deletion
- **WHEN** an administrator deletes a webhook configuration
- **THEN** its earlier delivery records remain readable

#### Scenario: Endpoint redacted in logs
- **WHEN** a delivery fails
- **THEN** the logged error names only the endpoint host, not its full path or query
