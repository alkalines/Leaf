# Spec Delta

## Purpose

Unified notification system for servers: one event catalog, delivery through webhook and email channels, subscriptions, per-user and per-server preferences, delivery records and retries, permissions, and a management entry point in Server settings.

## ADDED Requirements

### Requirement: Unified server notification events

Server notification events SHALL come from the shared closed event catalog and use `server:<area>.<action>` names. Each event SHALL carry the server id, event name, and payload data. Every event recorded in the server activity feed SHALL be eligible to trigger subscribed channels, and unknown event names SHALL be rejected.

#### Scenario: Activity event triggers subscribed channel

- **WHEN** a server power event is recorded in the activity feed and a server channel subscribes to it
- **THEN** the channel receives the event payload

#### Scenario: Unknown event rejected

- **WHEN** a caller subscribes a channel to an event name outside the shared catalog
- **THEN** the response is 422

#### Scenario: Unwatched event not delivered

- **WHEN** an activity event occurs that no channel subscribes to
- **THEN** no delivery is attempted

### Requirement: Notification channels

A server SHALL support webhook and email notification channels. A webhook channel SHALL carry a name, endpoint URL, event subscriptions, optional type, headers, payload template, and signing secret; an email channel SHALL deliver to opted-in users through the configured mail transport. Channel validation SHALL reject non-HTTP endpoints, blank secrets, and line breaks in headers. Webhook deliveries SHALL be signed with the channel secret.

#### Scenario: Webhook channel created

- **WHEN** the server owner creates a webhook channel for a server event
- **THEN** the channel is stored, listed for that server, and its secret is not returned by reads

#### Scenario: Email channel delivers

- **WHEN** an event occurs for a server whose owner enabled email notifications for it
- **THEN** the panel sends the notification through the configured mail transport

#### Scenario: Invalid header rejected

- **WHEN** a webhook channel header value contains a line break
- **THEN** the response is 422

#### Scenario: Delivery signed

- **WHEN** a webhook channel delivery is sent
- **THEN** the request carries a signature header verifiable with the channel secret

### Requirement: Event subscriptions

A channel SHALL receive only the events it subscribes to. A server-scoped channel SHALL subscribe only to `server:` events from the catalog, and a global channel MAY subscribe to any catalog event. A subscription list SHALL NOT be empty, and the panel SHALL expose the event catalog for each scope so clients do not hardcode event names.

#### Scenario: Events listed for scope

- **WHEN** a caller requests the event catalog for the server scope
- **THEN** only `server:` events appear with their labels

#### Scenario: Empty subscriptions rejected

- **WHEN** a caller creates a channel with no events
- **THEN** the response is 422

#### Scenario: Event outside scope rejected

- **WHEN** a caller subscribes a server channel to a non-server event
- **THEN** the response is 422

### Requirement: Per-user and per-server preferences

A user SHALL choose, per server and per notification event, whether email notifications are delivered to them. Server-scoped channels SHALL be configured per server. Preferences SHALL apply only to that user and server, and manual and scheduled backup completion preferences SHALL default to disabled while other server events follow the installation mail setting.

#### Scenario: Backup preferences default disabled

- **WHEN** a user reads preferences for a server without stored preferences
- **THEN** manual and scheduled backup completion preferences are disabled

#### Scenario: User enables a server event

- **WHEN** a user enables email notifications for install completion on one server
- **THEN** install completions for that server notify them by email and other servers are unchanged

#### Scenario: Preference is per user

- **WHEN** one user disables scheduled backup notifications for a server
- **THEN** another user's preference for the same server is unchanged

### Requirement: Delivery records

Every notification delivery attempt SHALL be recorded with the event, channel, recipient or endpoint host, attempt number, status, outcome, and timestamp. Records SHALL remain readable after a channel is deleted, SHALL be pruned after the configured retention, and a failed delivery log SHALL name only the endpoint host, not its path or query.

#### Scenario: Delivery recorded

- **WHEN** a notification is delivered through a channel
- **THEN** a delivery record stores the event, channel, attempt, and outcome

#### Scenario: History survives deletion

- **WHEN** a channel is deleted
- **THEN** its earlier delivery records remain readable

#### Scenario: Endpoint redacted in logs

- **WHEN** a webhook delivery fails
- **THEN** the logged error names only the endpoint host

#### Scenario: Retention prunes old records

- **WHEN** delivery records are older than the configured retention
- **THEN** the retention task removes them

### Requirement: Delivery retries and test

A failed webhook delivery SHALL retry with backoff up to the channel type's attempt limit, and each attempt SHALL be recorded. A caller SHALL trigger a manual retry of a failed delivery and a test delivery that returns `202` and runs asynchronously. A delivery failure SHALL NOT fail the action that triggered the event.

#### Scenario: Failed delivery retried

- **WHEN** the first webhook attempt fails and the channel type allows retries
- **THEN** the panel retries up to the limit and records each attempt

#### Scenario: Manual retry queued

- **WHEN** a caller retries a failed delivery
- **THEN** a new attempt is queued and recorded

#### Scenario: Test delivery queued

- **WHEN** a caller sends a test to a channel
- **THEN** the response is 202 and a sample delivery is attempted asynchronously

#### Scenario: Delivery failure does not block action

- **WHEN** a watched event occurs and the endpoint is unreachable
- **THEN** the triggering action still completes and the delivery is recorded as failed

### Requirement: Notification permissions

The server owner or an administrator SHALL manage server notification channels, subscriptions, and delivery history for that server. A user with access to a server SHALL read and update only their own preferences. An administrator with the log permission SHALL manage global webhooks from the admin Webhooks screen through the unified channel API. A caller without permission SHALL receive 403, a caller who cannot see the server SHALL receive 404, and identity SHALL come from the verified session.

#### Scenario: Owner manages server channels

- **WHEN** the server owner creates, tests, or deletes a server notification channel
- **THEN** the operation succeeds without an administrator permission

#### Scenario: Subuser cannot manage channels

- **WHEN** a subuser without management permission creates a server notification channel
- **THEN** the response is 403

#### Scenario: Subuser updates own preferences

- **WHEN** a subuser updates their own email preferences for the server
- **THEN** the preferences are stored for that user and no other user changes

#### Scenario: Stranger gets not found

- **WHEN** an account with no access to the server requests its notifications
- **THEN** the response is 404

#### Scenario: Global webhook requires log permission

- **WHEN** a caller without the log permission lists or changes global webhooks
- **THEN** the response is 403

### Requirement: Notification management interface

The Server settings page SHALL include a Notifications card listing the server's channels in a ResourceTable with create, edit, test, delete, and delivery history actions, plus the signed-in user's per-event email preferences. Controls SHALL be permission-gated, page-level tabs SHALL NOT be used, the sidebar SHALL NOT offer separate Notifications or Webhooks pages, and the admin Webhooks screen SHALL manage only global channels through the same API.

#### Scenario: Card lists server channels

- **WHEN** a user with channel management permission opens Server settings
- **THEN** the Notifications card lists the server's channels and offers create, test, edit, delete, and history actions

#### Scenario: Owner creates and tests a webhook

- **WHEN** the owner creates a webhook channel from the card and sends a test
- **THEN** the channel appears in the table and a test delivery is queued

#### Scenario: Delivery history opens

- **WHEN** the owner opens a channel's delivery history
- **THEN** the recorded attempts appear with event, attempt, status, and time

#### Scenario: Sidebar has no notification pages

- **WHEN** a user opens a server
- **THEN** the sidebar offers no Notifications or Webhooks page and Server settings holds the Notifications card

#### Scenario: Admin screen manages global channels
- **WHEN** an administrator opens the admin Webhooks screen
- **THEN** only global channels are listed with unified delivery history, test, and retry actions and no server-scoped controls

### Requirement: Notification audit and activity

Creating, updating, deleting, and testing a notification channel SHALL record an audit entry carrying only changed fields, with secrets, signing keys, headers, and endpoint paths redacted. Notification delivery SHALL be driven from the same recorded activity event emission, so one event appears in the activity log and triggers matching channels.

#### Scenario: Channel change audited with redaction

- **WHEN** an administrator or owner updates a webhook channel secret and endpoint
- **THEN** an audit entry is recorded with the secret, headers, and endpoint path redacted

#### Scenario: Activity and delivery share the emission

- **WHEN** a server event is recorded
- **THEN** the activity log entry is stored and matching notification channels are dispatched from that event

### Requirement: Existing server notifications preserved

Existing server-scoped webhook configurations SHALL remain available as webhook channels after migration with the same endpoint, events, type, template, headers, and secret. Existing per-user backup notification preferences SHALL remain in effect. Global webhook configurations SHALL continue to be managed by administrators from the admin Webhooks screen through the unified channel API.

#### Scenario: Migrated server webhook delivers

- **WHEN** a server event matching a migrated server webhook occurs
- **THEN** the webhook channel delivers with the original configuration

#### Scenario: Backup preference preserved

- **WHEN** a user had manual backup notifications enabled before migration
- **THEN** the preference remains enabled after migration

#### Scenario: Global webhook stays administrator-managed

- **WHEN** an administrator opens the admin Webhooks screen
- **THEN** global webhook configurations remain listed and editable there through the unified channel API, and no server-scoped webhook controls are offered
