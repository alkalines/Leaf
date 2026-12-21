# Spec Delta

## MODIFIED Requirements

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

## ADDED Requirements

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
