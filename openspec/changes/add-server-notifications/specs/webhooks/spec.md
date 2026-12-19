# Spec Delta

## ADDED Requirements

### Requirement: Webhooks as notification channels
Server-scoped webhook configurations SHALL be webhook channels in the server notification system, managed from the server's Notifications settings, and their delivery attempts SHALL be recorded in the unified notification delivery history. Global webhook configurations SHALL remain managed in the admin Webhooks screen.

#### Scenario: Server webhook listed in server notifications
- **WHEN** a server-scoped webhook configuration exists
- **THEN** it appears as a webhook channel in that server's Notifications card

#### Scenario: Server webhook attempt in unified history
- **WHEN** a server webhook channel delivers an event
- **THEN** the attempt appears in the channel's unified delivery history

#### Scenario: Global webhook stays in admin screen
- **WHEN** an administrator opens the admin Webhooks screen
- **THEN** global webhook configurations remain listed there

## MODIFIED Requirements

### Requirement: Webhook configuration
An administrator SHALL manage global webhook configurations, and a server owner or an administrator SHALL manage server-scoped ones. A configuration SHALL carry a name, description, endpoint URL, event list, optional type, payload template, headers, and a scope of global or server. A server-scoped configuration SHALL name a server; a global one SHALL NOT. Each configuration SHALL sign deliveries with an HMAC header derived from its secret.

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
An administrator SHALL trigger a test delivery to a global configuration, and a server owner or an administrator SHALL trigger one to a server configuration; the test SHALL be queued and return 202. Delivery records SHALL be pruned after the configured retention. Deleting a configuration SHALL keep its delivery history and SHALL keep the configuration restorable from its soft-deleted state. A failed delivery SHALL log only the endpoint host, not its path or query.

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
