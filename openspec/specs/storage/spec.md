# Storage Specification

## Purpose

The storage pools and storage servers nodes use for server disks, and the health information exposed for them.

## Requirements

### Requirement: Storage pools

An administrator SHALL manage storage pools with a name, type (file, LVM, ZFS, Ceph, OpenVZ, Lightbit, Linbit, or other node-supported type), path or configuration, format, oversell flag, alert threshold, primary flag, and associated nodes and server groups. Pools SHALL report total, used, and free space from the node that holds them. A pool referenced by a server or volume SHALL NOT be deleted.

#### Scenario: Add storage pool

- **WHEN** an administrator adds a file pool on a node
- **THEN** the node creates the pool in Incus and the pool appears with its capacity and node association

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

### Requirement: Storage pools managed through the node

An administrator SHALL list, create, update, and delete an Incus storage pool on a node from the panel, and the node SHALL apply the change in Incus and report the outcome. A pool holding volumes SHALL NOT be deleted. A node that cannot be reached SHALL be reported as unreachable and no pool SHALL be created.

#### Scenario: Pool created on a node

- **WHEN** an administrator creates a storage pool on a node
- **THEN** the node creates the pool in Incus and the pool appears with its capacity

#### Scenario: Pool holding volumes refused

- **WHEN** an administrator deletes a pool that holds volumes
- **THEN** the response is 409 and the pool stays in Incus

#### Scenario: Pool updated on a node

- **WHEN** an administrator changes a pool's definition
- **THEN** the node updates the pool in Incus and reports the result

#### Scenario: Node unreachable

- **WHEN** the node cannot be reached
- **THEN** the response reports it as unreachable and no pool is created

### Requirement: Pool source

A pool SHALL carry its driver and its source: a directory inside an allowed parent for a `dir` pool, or a device-level source (a ZFS dataset, an LVM volume group, or a Ceph pool) for those drivers, and the node SHALL report the pool's configuration with it.

#### Scenario: Dir pool source is a directory location

- **WHEN** an administrator creates a `dir` pool on a directory location
- **THEN** Incus stores the pool's instances under that directory and the pool reports its capacity and usage

#### Scenario: Block pool source is a dataset or volume group

- **WHEN** an administrator creates a ZFS or LVM pool on a node
- **THEN** the pool's source is the dataset or volume group name and Incus stores each instance as a dataset or logical volume in it

### Requirement: Instance disk placement

Every VM and container root disk SHALL be created on the pool the panel chose for that instance, instead of a fixed pool, and the chosen pool SHALL be recorded with the server. A resize, rebuild, or configuration update SHALL keep the disk on its recorded pool, and an instance's extra volumes SHALL each carry their own pool.

#### Scenario: Root disk created on the chosen pool

- **WHEN** a VM is created with a pool chosen
- **THEN** its root disk device names that pool and the server records it

#### Scenario: Resize keeps the pool

- **WHEN** an administrator resizes a container's disk
- **THEN** the resize targets the pool the disk was created on

#### Scenario: Volume placed on its own pool

- **WHEN** an administrator attaches an extra volume to a server
- **THEN** the volume is created on the pool the volume names

#### Scenario: Disk counts against its pool's location

- **WHEN** a VM is created on a pool backed by a directory location
- **THEN** the pool's usage and the location's usage include the VM's disk

#### Scenario: Disk moved to another pool

- **WHEN** an administrator moves a server's disk to another pool on the same node
- **THEN** Incus moves the disk to the target pool and the server records the new pool
