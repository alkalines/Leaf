# VM Migration Specification

## Purpose

Moving a server, or only its disk, between nodes and storage pools.

## Requirements

### Requirement: Server migration
An administrator SHALL migrate a server to another node in the same cluster, live when the node supports it and offline otherwise. The destination node SHALL receive the instance and the server record SHALL name it after success. A failed migration SHALL leave the server on its original node with the reason recorded. Migration SHALL require matching virtualization, a different node, an unlocked server, no passthrough devices, and sufficient destination RAM and storage.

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

#### Scenario: Different virtualization refused
- **WHEN** the destination node runs a different virtualization kind than the server
- **THEN** the response is 422

#### Scenario: Locked server migration refused
- **WHEN** an administrator migrates a locked server
- **THEN** the response is 409

#### Scenario: Passthrough server migration refused
- **WHEN** an administrator migrates a server that has a USB or PCI passthrough device attached
- **THEN** the response is 409

#### Scenario: Insufficient destination RAM refused
- **WHEN** the destination node lacks enough free RAM for the server
- **THEN** the response is 409

#### Scenario: Insufficient destination storage refused
- **WHEN** no destination storage pool has enough free space for the server disk
- **THEN** the response is 409

#### Scenario: Live migration unsupported refused
- **WHEN** live migration is requested for a server whose virtualization does not support it
- **THEN** the response is 422

### Requirement: Disk migration
An administrator SHALL migrate a server's disk from one storage pool to another on the same node. Disk migration SHALL copy the disk, update the server's storage reference, and remove the old disk only after the copy succeeds. A locked server or a server in HA SHALL refuse disk migration with 409. A destination pool with insufficient space or mismatched format SHALL be refused.

#### Scenario: Disk moved
- **WHEN** an administrator migrates a disk to another pool
- **THEN** the server uses the new pool and the old disk is removed

#### Scenario: Copy failure keeps old disk
- **WHEN** the copy fails
- **THEN** the server still uses the original disk and the error is recorded

#### Scenario: Same pool refused
- **WHEN** the destination pool equals the source pool
- **THEN** the response is 422

#### Scenario: HA disk migration refused
- **WHEN** an administrator migrates a disk of a server in HA
- **THEN** the response is 409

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
