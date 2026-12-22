# wings-shim Specification

## Purpose

The daemon-facing endpoints the Wings fork calls on the panel, served by the Wings shim and authenticated with the node's own credential.

## Requirements

### Requirement: Daemon endpoint authentication
Every daemon-facing endpoint SHALL require the calling node's credential, scoped to the requesting node and short-lived where a scoped token is used. A request with a missing, expired, or foreign-node credential SHALL be refused with 403, and a server addressed by the request SHALL belong to the calling node, or to one of the two nodes of an active transfer.

#### Scenario: Foreign node refused
- **WHEN** a node requests details for a server that belongs to another node
- **THEN** the response is 403

#### Scenario: Expired credential refused
- **WHEN** a request uses an expired node credential
- **THEN** the response is 403

### Requirement: Server listing and configuration

The shim SHALL list the calling node's instances with their runtime configuration, from the records the agent holds and applies through the control endpoint, paginated, and SHALL return one instance's configuration and process configuration (startup detection, stop, and resolved config files). Both the instance being transferred's old node and its new node SHALL be allowed to read its details during an active transfer.

#### Scenario: Node lists its servers

- **WHEN** a node requests the server list
- **THEN** only servers assigned to that node appear with their configuration

#### Scenario: Server details include process configuration

- **WHEN** a node requests one of its servers
- **THEN** the response contains the server settings and the resolved process configuration

#### Scenario: Old node reads during transfer

- **WHEN** the old node requests details for a server being transferred
- **THEN** the response is allowed

### Requirement: Daemon restart recovery
When a node restarts it SHALL report its state reset, and the panel SHALL clear transient states for that node's servers: servers in `installing` or `restoring_backup` return to normal with their interrupted restore recorded as failed, and in-progress transfers involving the node are marked failed. Suspended and failed install states SHALL remain.

#### Scenario: Interrupted install reset
- **WHEN** a node reports a state reset while one of its servers is installing
- **THEN** the server returns to normal and is no longer in a conflict state

#### Scenario: Interrupted restore marked failed
- **WHEN** a node reports a state reset while one of its servers is restoring a backup
- **THEN** the restore is marked failed with a node-restart reason and the server returns to normal

#### Scenario: Interrupted transfer failed
- **WHEN** a node reports a state reset while a transfer involves it
- **THEN** the transfer is marked failed

### Requirement: Install script and completion report
The shim SHALL return a server's install script container, entry point, and script to its node, and SHALL accept the node's install completion report. On success the server leaves the installing state and records its install time; on failure it becomes `install_failed`, or `reinstall_failed` when the report marks a reinstall. A suspended server SHALL stay suspended. A server created from a backup SHALL start its recorded restore once the install completes.

#### Scenario: Install script served
- **WHEN** the node requests the install script for one of its servers
- **THEN** the container image, entry point, and script are returned

#### Scenario: Install success reported
- **WHEN** the node reports a successful initial install
- **THEN** the server leaves the installing state and records its install time

#### Scenario: Reinstall failure reported
- **WHEN** the node reports a failed reinstall
- **THEN** the server becomes `reinstall_failed`

#### Scenario: Suspended server stays suspended
- **WHEN** the node reports install completion for a suspended server
- **THEN** the server remains suspended

### Requirement: Transfer callbacks
The shim SHALL accept transfer success and failure reports from the daemon. Only the new node reports success; either node reports failure. On success the panel moves the server to the new node and allocation, releases old allocations, moves listed backups, deletes unlisted backups held by the old node, leaves other nodes' backups untouched, marks the transfer successful, and asks the old node to delete its copy. On failure it marks the transfer failed and releases reservations.

#### Scenario: New node reports success
- **WHEN** the new node reports transfer success
- **THEN** the server points to the new node and the listed backups move with it

#### Scenario: Old node success refused
- **WHEN** the old node reports transfer success
- **THEN** the response is 403

#### Scenario: Failure from either node
- **WHEN** either node reports transfer failure
- **THEN** the transfer is failed and the reserved allocations are free

#### Scenario: Report without active transfer
- **WHEN** a node reports a transfer outcome for a server not being transferred
- **THEN** the response is 409

### Requirement: Container status report
The shim SHALL accept a server's container status from its node and use the latest reported status when reporting the server's condition, discarding a stale status after its freshness window.

#### Scenario: Container status updated
- **WHEN** the node reports a server's container status as running
- **THEN** the panel reports the server as running while the status is fresh

### Requirement: Backup upload parts
The shim SHALL return presigned upload parts to the node for a backup on an S3-compatible host, with part size bounds and a concurrent upload cap. It SHALL refuse a completed backup with 409, a non-S3 host with 400, and a backup belonging to another node with 403.

#### Scenario: Presigned upload parts returned
- **WHEN** the node requests upload parts for an in-progress backup on an S3 host with a byte size
- **THEN** the response contains the presigned parts for the archive

#### Scenario: Upload for completed backup refused
- **WHEN** the node requests upload parts for a backup already completed
- **THEN** the response is 409

#### Scenario: Upload for foreign backup refused
- **WHEN** a node requests upload parts for a backup belonging to another node's server
- **THEN** the response is 403

### Requirement: Backup and restore reports
The shim SHALL accept the node's backup completion report: success records size, checksum, and completion time, stores the server configuration next to an S3 archive, and triggers completion notifications; failure marks the backup failed, unlocked, and zero bytes. It SHALL accept a restore completion report that clears the restoring state, records the outcome, and completes a restore into a new server.

#### Scenario: Backup completion reported
- **WHEN** the node reports a backup completed with size and checksum
- **THEN** the backup is successful and its completion is recorded

#### Scenario: Backup report from foreign node refused
- **WHEN** a node reports status for a backup belonging to another node's server
- **THEN** the response is 403

#### Scenario: Restore report completes restore
- **WHEN** the node reports a restore succeeded
- **THEN** the server leaves the restoring state and the restore is recorded as complete

### Requirement: Node holds no client data

The node's instance records, shim, and providers SHALL carry only what an instance needs to run — provider id, kind, resources, image, network addresses, and game runtime spec — and SHALL NOT carry the owner, user accounts, passwords, SSH keys, billing data, or display labels.

#### Scenario: No user accounts on the node

- **WHEN** a server with an owner, subusers, and SFTP users exists
- **THEN** none of those accounts appear in any node-side record

#### Scenario: SFTP login answered by the panel

- **WHEN** Wings posts an SFTP login to the shim
- **THEN** the shim forwards it to the panel with the node's credential and returns the panel's answer

#### Scenario: Refusal recorded by the panel

- **WHEN** the panel refuses an SFTP login
- **THEN** the panel records the refusal as an activity event
