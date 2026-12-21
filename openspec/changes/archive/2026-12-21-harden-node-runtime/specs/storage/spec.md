# Spec Delta

## ADDED Requirements

### Requirement: Multiple data roots and placement

The node configuration SHALL define named data roots with purposes and an optional reserve. The panel SHALL assign each volume, backup, archive, media, and temp placement to a root on the same node and SHALL reject placement on an unknown, absent, read-only, or full root.

#### Scenario: Multiple roots configured

- **WHEN** the panel configures a volumes root and a backups root on a node
- **THEN** both roots appear in the node's configuration and each serves its purpose

#### Scenario: Placement uses a root on the same node

- **WHEN** a workload is placed on a data root
- **THEN** the root belongs to the workload's node and has a matching purpose

#### Scenario: Unhealthy root rejected

- **WHEN** a workload is placed on a root that is absent, read-only, or full
- **THEN** the panel rejects the placement and names the root

#### Scenario: Root health reported

- **WHEN** a configured root changes health
- **THEN** the node reports its capacity, writability, and availability to the panel

### Requirement: Storage pools bound to data roots

Storage pools SHALL reference a configured data root. Pool creation and removal SHALL run through the Incus executor and SHALL be rejected as restart-required or unavailable when the node cannot apply them.

#### Scenario: Pool references a root

- **WHEN** an administrator creates a storage pool
- **THEN** the pool names a configured data root on the same node

#### Scenario: Pool change runs through the executor

- **WHEN** an administrator creates or removes a pool
- **THEN** the Incus executor performs the change and reports its result

#### Scenario: Unsupported pool change rejected

- **WHEN** a pool change requires a restart or the node cannot apply it
- **THEN** the panel rejects it and reports restart-required or unavailable

### Requirement: Migration between data roots

Moving a workload between data roots SHALL report progress and commit the new placement only after verification; the source data SHALL remain until the move succeeds.

#### Scenario: Migration succeeds

- **WHEN** a workload moves from one data root to another
- **THEN** the node reports progress and the panel commits the new placement after verification

#### Scenario: Failed migration keeps the source

- **WHEN** a move between data roots fails
- **THEN** the panel keeps the original placement and the source data remains
