# Spec Delta

## Purpose

Moving a server, or only its disk, between nodes and storage pools.

## ADDED Requirements

### Requirement: Server migration
An administrator SHALL migrate a server from its current node to another node in the same cluster. Migration SHALL support a live mode for running servers when the node supports it and an offline mode otherwise. The source node SHALL stop or transfer the instance, the destination node SHALL receive it, and the server record SHALL update its node after success. A failed migration SHALL leave the server on its original node with the reason recorded.

#### Scenario: Offline migration
- **WHEN** an administrator migrates a stopped server to another node
- **THEN** the server runs on the destination node and its record names the new node

#### Scenario: Live migration
- **WHEN** an administrator migrates a running server in live mode
- **THEN** the server remains running on the destination node after the transfer

#### Scenario: Migration failure
- **WHEN** the destination node cannot receive the server
- **THEN** the server remains on the source node and the error is recorded

#### Scenario: Migration to same node refused
- **WHEN** the destination node equals the current node
- **THEN** the response is 422

### Requirement: Disk migration
An administrator SHALL migrate a server's disk from one storage pool to another on the same node. Disk migration SHALL copy the disk, update the server's storage reference, and remove the old disk only after the copy succeeds.

#### Scenario: Disk moved
- **WHEN** an administrator migrates a disk to another pool
- **THEN** the server uses the new pool and the old disk is removed

#### Scenario: Copy failure keeps old disk
- **WHEN** the copy fails
- **THEN** the server still uses the original disk and the error is recorded

### Requirement: QCOW2 migration
An administrator SHALL migrate a server's disk as a QCOW2 image, converting from or to another format when requested. The conversion SHALL run as a task and SHALL report progress.

#### Scenario: Convert to QCOW2
- **WHEN** an administrator requests conversion of a server disk to QCOW2
- **THEN** a task runs and the server disk is reported in QCOW2 format

### Requirement: Migration state and events
A server SHALL enter the migrating state while a migration runs and SHALL reject power and lifecycle actions during that state. Starting, completing, and failing a migration SHALL each record an activity event.

#### Scenario: Power refused during migration
- **WHEN** the owner tries to stop a migrating server
- **THEN** the response is 409

#### Scenario: Migration logged
- **WHEN** a migration completes
- **THEN** a migration activity record exists for the server
