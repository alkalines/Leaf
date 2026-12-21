# Spec Delta

## ADDED Requirements

### Requirement: Observed instance lifecycle and reconciliation

The panel SHALL correlate each server with the node's observed instance lifecycle by provider id and operation id, keep the observed lifecycle separate from its own server status, and reconcile drift, orphans, and missing instances. A node report SHALL never mutate panel business rules directly.

#### Scenario: Observed lifecycle recorded

- **WHEN** a node reports an instance as installing, starting, running, stopping, stopped, failed, or restoring
- **THEN** the panel stores that observed lifecycle beside the server's own status

#### Scenario: Drift is re-issued with backoff

- **WHEN** the panel wants a server running, the node observes it stopped, and no operation is in flight
- **THEN** the panel records the drift and re-issues the desired action with backoff

#### Scenario: Orphan is listed, not adopted

- **WHEN** a node reports an instance the panel has no server for
- **THEN** the panel lists it as an orphan and does not adopt it automatically

#### Scenario: Missing instance becomes an error

- **WHEN** a node reports ready and a panel server's provider id is absent
- **THEN** the panel marks that server missing or in error

#### Scenario: Node report cannot change ownership

- **WHEN** a node report names a server the node does not own
- **THEN** the panel ignores the report

### Requirement: Node restart resynchronizes server state

When a node reports a new boot id, the panel SHALL request a full snapshot and mark operations interrupted by the restart as failed with an `interrupted_by_restart` reason while keeping suspended and failed states.

#### Scenario: New boot id requests a snapshot

- **WHEN** a node reconnects with a new boot id
- **THEN** the panel discards the old revision chain and requests a full observed-state snapshot

#### Scenario: Interrupted operation fails

- **WHEN** a server was creating, installing, or restoring when the node restarted
- **THEN** the panel marks that operation failed with an interrupted-by-restart reason

#### Scenario: Suspended and failed states remain

- **WHEN** a node restarts while a server is suspended or failed
- **THEN** the panel keeps that state
