# Spec Delta

## Purpose

Point-in-time copies of a server's disks or data, and the single-file archives exported from them for keeping, verifying, restoring, or downloading.

## ADDED Requirements

### Requirement: Snapshot lifecycle

An administrator SHALL create, list, restore, and delete a snapshot of a server. A snapshot of a VM or container SHALL be an Incus snapshot of the instance, and a snapshot of a game server SHALL be a copy of its data directory. Each snapshot SHALL record its server, kind, size, and creation time. Restoring a snapshot SHALL return the server to the state the snapshot holds.

#### Scenario: VM snapshot created and restored

- **WHEN** an administrator snapshots a running VM and later restores it
- **THEN** the VM's disks return to the snapshot state and the restore is recorded

#### Scenario: Game server snapshot created

- **WHEN** an administrator snapshots a game server
- **THEN** a snapshot of its data directory exists and is listed with its size and creation time

#### Scenario: Snapshot deleted

- **WHEN** an administrator deletes a snapshot
- **THEN** the snapshot is removed from the node and from the list

#### Scenario: Snapshot of an unknown server refused

- **WHEN** a snapshot is requested for a server the node does not hold
- **THEN** the node answers not found

### Requirement: Archive export to a location

An administrator SHALL export a snapshot or a backup as one archive file — a compressed tarball — into a storage location with an archive purpose or to an S3-compatible host. The archive SHALL record its size, SHA-256 checksum, storage location, and a manifest naming the server, its kind, its configuration at export time, and its contents.

#### Scenario: Snapshot exported to a location

- **WHEN** an administrator exports a snapshot to a storage location
- **THEN** one archive file exists under that location with its size, checksum, and manifest recorded

#### Scenario: Export to an S3 host

- **WHEN** an administrator exports a snapshot to an S3-compatible host
- **THEN** the archive is uploaded and recorded with its checksum and object key

#### Scenario: Export into a location without the archive purpose refused

- **WHEN** an administrator exports an archive into a location whose purpose is not archive
- **THEN** the export is refused with a validation error

### Requirement: Archive written and verified safely

The node SHALL write an archive to a partial file, flush it, and rename it into place, and SHALL record the SHA-256 of the finished file. It SHALL verify the checksum before a restore and on demand. A file that is absent or whose checksum does not match SHALL be reported as missing or corrupt, never as a successful archive.

#### Scenario: Interrupted export leaves no archive

- **WHEN** an export is interrupted before it finishes
- **THEN** no archive is recorded and no partial file is presented as an archive

#### Scenario: Corrupt archive refused on restore

- **WHEN** an administrator restores an archive whose checksum no longer matches
- **THEN** the restore is refused and the archive is reported corrupt

#### Scenario: Missing archive reported

- **WHEN** an archive's file has been removed outside the panel
- **THEN** the archive is reported missing rather than shown as restorable

#### Scenario: Verification on demand

- **WHEN** an administrator verifies an archive
- **THEN** the node re-reads the file and reports whether its checksum matches

### Requirement: Archive restore

An administrator SHALL restore an archive into a new or existing server on the same node, into a chosen storage location, after its checksum is verified. A restore that cannot complete SHALL leave the existing server unchanged and report the reason.

#### Scenario: Archive restored into a new server

- **WHEN** an administrator restores an archive into a new server
- **THEN** the server is created with the archived configuration and data

#### Scenario: Restore into an existing server

- **WHEN** an administrator restores an archive into an existing server
- **THEN** the server's data returns to the archived state and the restore is recorded

#### Scenario: Failed restore leaves the server unchanged

- **WHEN** a restore fails partway
- **THEN** the existing server keeps its previous data and the failure is reported with its reason

### Requirement: Archive retention and locking

The panel SHALL keep the newest archives per server according to a retention count, prune the oldest beyond it, and never prune a locked archive. Pruning SHALL remove the archive's file and its record together.

#### Scenario: Oldest archive pruned

- **WHEN** a server has more archives than its retention count
- **THEN** the oldest unlocked archive is removed from the node and from the list

#### Scenario: Locked archive kept

- **WHEN** an archive is locked and is the oldest beyond the count
- **THEN** the lock keeps it and the next oldest is pruned instead

### Requirement: Node reports its archives

A node's status snapshot SHALL list every archive it holds with its size and integrity state (present, missing, or corrupt), and the panel SHALL show the state the node reports.

#### Scenario: Archive state in the snapshot

- **WHEN** the panel reads a node's status
- **THEN** each archive on the node appears with its size and integrity state

#### Scenario: Archive removed outside the panel

- **WHEN** an archive's file is deleted on the node outside the panel
- **THEN** the next snapshot reports it missing

### Requirement: Archive download

An administrator SHALL download an archive's file from the node through the node's data port with a ticket the panel hands out after authorization, so the archive bytes do not cross the panel.

#### Scenario: Download with a ticket

- **WHEN** an administrator requests an archive download
- **THEN** the panel answers a node data URL with a ticket and the browser downloads the file from the node
