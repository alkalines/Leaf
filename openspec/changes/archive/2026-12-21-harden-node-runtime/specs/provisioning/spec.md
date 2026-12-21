# Spec Delta

## ADDED Requirements

### Requirement: Interrupted operation recovery

When a node restarts or resynchronizes, the panel SHALL mark operations that were creating, installing, or restoring on that node as failed with an `interrupted_by_restart` reason, apply recovery transitions, and re-push the node's desired configuration.

#### Scenario: Interrupted create fails

- **WHEN** a node restarts while an instance creation is in flight
- **THEN** the panel marks the creation failed with an interrupted-by-restart reason

#### Scenario: Interrupted install fails

- **WHEN** a node restarts while an install is in flight
- **THEN** the panel marks the install failed and leaves the server in its install-failed state

#### Scenario: Desired configuration re-pushed

- **WHEN** a node reconnects after a restart
- **THEN** the panel pushes the node's latest desired configuration revision

### Requirement: Observed progress and reconciliation

Provisioning and lifecycle progress SHALL be derived from the node's observed state correlated by operation id. When observed state disagrees with desired state and no operation is in flight, the panel SHALL record the drift and re-issue the desired action with backoff, surfacing persistent drift.

#### Scenario: Progress comes from observed state

- **WHEN** the panel reads a provisioning server's progress
- **THEN** the progress and current step come from the node's observed state for that operation id

#### Scenario: Drift re-issued

- **WHEN** observed state disagrees with desired state and no operation is in flight
- **THEN** the panel records the drift and re-issues the desired action with backoff

#### Scenario: Persistent drift surfaced

- **WHEN** drift persists after repeated re-issues
- **THEN** the panel surfaces the drift instead of hiding it

#### Scenario: Observed progress cannot bypass transitions

- **WHEN** an observed state would require an invalid panel transition
- **THEN** the panel records the observation without performing the invalid transition
