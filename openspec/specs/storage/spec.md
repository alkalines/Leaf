# Storage Specification

## Purpose

The storage pools and storage servers nodes use for server disks, and the health information exposed for them.

## Requirements

### Requirement: Storage pools
An administrator SHALL manage storage pools with a name, type (file, LVM, ZFS, Ceph, OpenVZ, Lightbit, Linbit, or other node-supported type), path or configuration, format, oversell flag, alert threshold, primary flag, and associated nodes and server groups. Pools SHALL report total, used, and free space. A pool referenced by a server or volume SHALL NOT be deleted.

#### Scenario: Add storage pool
- **WHEN** an administrator adds a file pool on a node
- **THEN** the pool appears with its capacity and node association

#### Scenario: Delete pool in use refused
- **WHEN** an administrator deletes a pool holding a server disk
- **THEN** the response is 409

#### Scenario: Invalid storage type rejected
- **WHEN** an administrator adds a pool with an unsupported type
- **THEN** the response is 422

#### Scenario: LVM path validation
- **WHEN** an administrator adds an LVM pool without a `/dev/` device path
- **THEN** the response is 422

#### Scenario: LVM format validation
- **WHEN** an administrator adds an LVM pool with a format other than raw or VHD on XenServer
- **THEN** the response is 422

### Requirement: Storage servers
An administrator SHALL register remote storage servers (SSH or network storage) with their address, credentials, and allowed nodes. Credentials SHALL be stored encrypted and never returned by reads.

#### Scenario: Register storage server
- **WHEN** an administrator adds a storage server
- **THEN** it appears with its address and node associations, and reads omit credentials

### Requirement: Orphaned disks
The panel SHALL list disks found on nodes that are not attached to any server or volume, and an administrator SHALL be able to remove them. Removing an orphaned disk SHALL require explicit confirmation.

#### Scenario: Orphan detected
- **WHEN** a node reports a disk not owned by any server
- **THEN** the disk appears in the orphaned disk list

#### Scenario: Orphan removed
- **WHEN** an administrator confirms removal of an orphaned disk
- **THEN** the disk is removed from the node and the list

### Requirement: Per-server disk listing and overview
An administrator SHALL list the disks of a server and the storage overview per node. The overview SHALL report capacity, allocation, and disk count per node and pool.

#### Scenario: Server disks listed
- **WHEN** an administrator opens a server's disks
- **THEN** each disk appears with its pool, size, and format

#### Scenario: Storage overview read
- **WHEN** an administrator opens the disk overview
- **THEN** per-node and per-pool capacity appears

### Requirement: Disk and RAID health
The panel SHALL expose SMART health for physical disks and RAID array status on a node. A failing disk or degraded array SHALL appear in the health view with the reported status.

#### Scenario: SMART failure shown
- **WHEN** a node reports a disk with a failing SMART status
- **THEN** the health view marks the disk as failing

#### Scenario: RAID degraded shown
- **WHEN** a node reports a degraded RAID array
- **THEN** the health view marks the array as degraded

### Requirement: VM root disk listing

The Volumes & Disks page SHALL show a server's root disk for an Incus-backed VM when no recorded disk rows exist, using the server's recorded disk size.

#### Scenario: VM root disk appears

- **WHEN** an administrator opens Volumes & Disks for an Incus VM with no recorded disk rows
- **THEN** a root disk row appears with the server's pool, size, and format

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
