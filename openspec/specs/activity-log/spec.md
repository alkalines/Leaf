# activity-log Specification

## Purpose

An append-only record of actions taken in the panel, readable per account, per server, and by administrators.

## Requirements

### Requirement: Recorded events
Each activity record SHALL carry an event name drawn from the shared closed event catalog, a timestamp, the actor when known, the IP address, optional description, properties, the access token used when the action came through one, and one or more subjects such as a server or user.

#### Scenario: Action recorded with actor
- **WHEN** a user renames a server
- **THEN** a record exists with the `server:rename` event, that user as actor, the server as subject, and the old and new names in properties

#### Scenario: Access token recorded
- **WHEN** an action is performed with an access token
- **THEN** the record references that token

### Requirement: Records are append-only
Activity records SHALL NOT be updated or deleted through normal application operations. Retention SHALL be configurable, and records older than the retention period SHALL be removed by the retention process.

#### Scenario: Update rejected
- **WHEN** code attempts to modify an existing activity record
- **THEN** the attempt fails with an error

#### Scenario: Old records pruned
- **WHEN** the retention process runs with a retention of 30 days
- **THEN** records older than 30 days are removed and newer records remain

### Requirement: Feeds and visibility
The panel SHALL expose account, server, and administrator global activity feeds. Server feeds are visible to the owner, administrators, and subusers with activity read. IP addresses appear only to the actor and to activity IP view permission. Administrative audit records never appear in user feeds, and hiding administrator activity removes records by administrators who are not the server's owner or a subuser from server feeds.

#### Scenario: Owner reads server feed
- **WHEN** the owner requests the server's activity
- **THEN** records for that server appear

#### Scenario: Stranger refused
- **WHEN** a user with no access to a server requests its activity
- **THEN** the response is 404

#### Scenario: IP hidden
- **WHEN** a subuser without IP view reads the server feed
- **THEN** records omit the IP address

#### Scenario: Admin activity hidden
- **WHEN** hiding administrator activity is enabled and an administrator acts on a server they do not own
- **THEN** the server feed omits that record

#### Scenario: Admin activity shown
- **WHEN** hiding administrator activity is disabled
- **THEN** the server feed includes the administrator's record

#### Scenario: Admin reads global feed
- **WHEN** an administrator opens the activity page
- **THEN** records from every server and account appear and can be filtered

### Requirement: Daemon activity ingestion
The panel SHALL accept activity batches reported by a node daemon. It SHALL keep only server events for servers owned by the reporting node, resolve the actor by user identifier when present, default a missing IP address to loopback, and record the original timestamp when it cannot be parsed while keeping the reported value in properties.

#### Scenario: Daemon event stored
- **WHEN** a node reports a file write event for one of its servers
- **THEN** the event is stored with the server as subject

#### Scenario: Foreign server ignored
- **WHEN** a node reports an event for a server on another node
- **THEN** the event is not stored

#### Scenario: Non-server event ignored
- **WHEN** a node reports an event whose name does not start with `server:`
- **THEN** the event is not stored

#### Scenario: Unparseable timestamp kept
- **WHEN** a node reports an event whose timestamp cannot be parsed
- **THEN** the record uses the current time and stores the reported timestamp in properties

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
