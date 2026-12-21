# activity-log Specification

## Purpose

An append-only record of actions taken in the panel, readable per account, per server, and by administrators.

## Requirements

### Requirement: Recorded events
Each operational activity record SHALL be stored as an audit entry carrying an event name drawn from the shared closed event catalog, a timestamp, the actor when known, the client address, optional description, properties, the access token used when the action came through one, and one or more subjects such as a server or user. Activity records SHALL use the audit ledger schema and SHALL NOT be stored in a separate activity table.

#### Scenario: Action recorded with actor
- **WHEN** a user renames a server
- **THEN** an audit entry exists with the `server:rename` event, that user as actor, the server as subject, and the old and new names in properties

#### Scenario: Access token recorded
- **WHEN** an action is performed with an access token
- **THEN** the audit entry references that token

### Requirement: Records are append-only
Operational activity records SHALL be append-only through the audit ledger and SHALL NOT be updated or deleted through normal application operations. Operational activity SHALL NOT be pruned by an activity retention process.

#### Scenario: Update rejected
- **WHEN** code attempts to modify an existing operational activity entry
- **THEN** the attempt fails with an error

#### Scenario: Old records pruned
- **WHEN** the panel runs with an activity retention value configured
- **THEN** operational activity entries older than that value remain in the audit ledger

### Requirement: Feeds and visibility
The panel SHALL expose account, server, and administrator global activity feeds as projections of audit entries. Administrator actions SHALL always appear in server feeds, with administrator client details omitted from non-administrator server viewers when hiding administrator activity is enabled. Administrative, organization, security, and system entries SHALL NOT appear in user or server activity feeds.

#### Scenario: Owner reads server feed
- **WHEN** the owner requests the server's activity
- **THEN** audit entries for that server appear

#### Scenario: Stranger refused
- **WHEN** a user with no access to a server requests its activity
- **THEN** the response is 404

#### Scenario: IP hidden
- **WHEN** a subuser without IP view reads the server feed
- **THEN** entries omit the IP address for restricted administrator actions

#### Scenario: Admin activity hidden
- **WHEN** hiding administrator activity is enabled and an administrator acts on a server they do not own
- **THEN** the server feed includes the action with administrator client details omitted

#### Scenario: Admin activity shown
- **WHEN** hiding administrator activity is disabled
- **THEN** the server feed includes the administrator's record with its client details

#### Scenario: Admin reads global feed
- **WHEN** an administrator opens the global activity feed
- **THEN** audit entries from every server and account appear and can be filtered

### Requirement: Daemon activity ingestion

The panel SHALL accept activity batches reported by a node over the authenticated node channel, acknowledge each event id, deduplicate retried events, and append them to the audit ledger. It SHALL keep only server events for servers owned by the reporting node, resolve the actor by user identifier when present, default a missing IP address to loopback, and record the original timestamp when it cannot be parsed while keeping the reported value in properties.

#### Scenario: Daemon event stored

- **WHEN** a node reports a file write event for one of its servers
- **THEN** an audit entry is stored with the server as subject and the agent as source

#### Scenario: Foreign server ignored

- **WHEN** a node reports an event for a server on another node
- **THEN** the event is not stored

#### Scenario: Non-server event ignored

- **WHEN** a node reports an event whose name does not start with `server:`
- **THEN** the event is not stored

#### Scenario: Unparseable timestamp kept

- **WHEN** a node reports an event whose timestamp cannot be parsed
- **THEN** the entry uses the current time and stores the reported timestamp in properties

#### Scenario: Duplicate event stored once

- **WHEN** the same event id is delivered twice
- **THEN** one audit entry is stored and both deliveries are acknowledged

### Requirement: Administrative audit
Administrator changes to managed records SHALL produce audit records carrying only changed fields, with secrets, passwords, tokens, access tokens, webhook headers, and endpoints redacted.

#### Scenario: Changed field audited
- **WHEN** an administrator changes a node's memory limit
- **THEN** an audit record shows the previous and new values

#### Scenario: Secret redacted
- **WHEN** an administrator rotates a database host password
- **THEN** the audit record omits both password values

#### Scenario: Unchanged save skipped
- **WHEN** an administrator saves a record without changing it
- **THEN** no audit record is created

### Requirement: Acknowledged node event delivery

The node SHALL keep an outbox for activity and callback events, retry unacknowledged events, and rely on panel acknowledgement and deduplication by event id.

#### Scenario: Acknowledgement clears the outbox

- **WHEN** the panel acknowledges an event id
- **THEN** the node removes it from the outbox

#### Scenario: Lost acknowledgement retries

- **WHEN** the acknowledgement is lost
- **THEN** the node retries the same event id until acknowledged

#### Scenario: Retry is deduplicated

- **WHEN** a retried event reaches the panel after the first was stored
- **THEN** the panel does not duplicate the audit entry

#### Scenario: Outbox survives restart

- **WHEN** the node restarts with unacknowledged events
- **THEN** it resumes sending them after reconnecting
