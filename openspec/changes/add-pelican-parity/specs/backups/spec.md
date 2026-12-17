# Spec Delta

## Purpose

Creating, storing, restoring, and downloading point-in-time backups of a server's files and configuration.

## ADDED Requirements

### Requirement: Backup hosts
An administrator SHALL manage backup hosts, each with a name, a storage schema of node-local or S3-compatible, a configuration, and associated nodes; an extension may register another schema. A node uses its associated host or, when random host selection is enabled, a global host with no node associations. Host credentials are encrypted and never returned, configuration is visible only with update permission, and a node-restricted administrator only associates accessible nodes.

#### Scenario: Host associated with node
- **WHEN** an administrator creates an S3 host and associates a node
- **THEN** backups on that node use the host and reads omit its secret key

#### Scenario: Global host fallback
- **WHEN** a node has no associated host and a global host exists
- **THEN** backups on that node use the global host

#### Scenario: No host available
- **WHEN** a backup is requested on a node with no usable host
- **THEN** the request fails with 409

#### Scenario: Global host requires random selection
- **WHEN** random host selection is disabled and a node has no associated host
- **THEN** a backup on that node fails with 409

#### Scenario: Configuration hidden
- **WHEN** a user without update permission reads a backup host
- **THEN** its configuration is omitted

#### Scenario: Restricted admin scoped
- **WHEN** a node-restricted administrator creates a backup host
- **THEN** only accessible nodes can be associated

### Requirement: Creating a backup
A user with backup create permission SHALL request a backup with a name, ignored files, an optional lock flag, and whether to include the server configuration. The backup starts in progress and the panel records completion status, size, checksum, and completion time when the node reports. Concurrent creates for one server are serialized, the server's backup limit and the configured throttle apply, and a scheduled backup is marked as scheduled.

#### Scenario: Backup completes
- **WHEN** the owner requests a backup and the node reports success
- **THEN** the backup is successful with size and checksum recorded

#### Scenario: Backup fails
- **WHEN** the node reports failure
- **THEN** the backup is failed, unlocked, and has zero bytes

#### Scenario: Limit reached
- **WHEN** a server already has backups equal to its limit and a new one is requested
- **THEN** the response is 409

#### Scenario: Concurrent create serialized
- **WHEN** two create requests arrive together for one server
- **THEN** one is processed first and the other sees the first's backup in the count

#### Scenario: Completion reported twice
- **WHEN** the node reports completion for an already successful backup
- **THEN** the second report is rejected

### Requirement: Stale backups pruned
A backup left in progress longer than the configured prune age SHALL be marked failed and SHALL be deletable.

#### Scenario: Stale backup marked failed
- **WHEN** a backup has been in progress beyond the prune age
- **THEN** the pruning process marks it failed with zero bytes

### Requirement: Backup actions
A user with backup read permission SHALL list and view backups. A user with backup delete permission SHALL rename, lock or unlock, and delete backups. A user with backup download permission SHALL obtain a short-lived signed download URL. A locked successful backup SHALL NOT be deleted until unlocked; a failed backup SHALL always be deletable.

#### Scenario: Rename and lock
- **WHEN** the owner renames and locks a successful backup
- **THEN** the backup shows the new name and locked state

#### Scenario: Locked backup not deletable
- **WHEN** the owner tries to delete a locked successful backup
- **THEN** the request fails with 409

#### Scenario: Download link
- **WHEN** the owner requests a download URL
- **THEN** the URL downloads the archive and expires

### Requirement: Restoring a backup
A user with backup restore permission SHALL restore a successful backup into its server, choosing whether to truncate existing files. Restore is refused while the server is not installed, suspended, or already restoring, and sets the server to restoring until the node reports the outcome. A backup is restorable into a newly created server that starts the restore after its install completes. An administrator may also restore from an S3 key or a public URL, rejecting non-public URLs.

#### Scenario: Restore starts
- **WHEN** the owner restores a successful backup with truncate enabled
- **THEN** the server enters the restoring state and the node receives the restore request

#### Scenario: Restore completes
- **WHEN** the node reports restore success
- **THEN** the server returns to normal and the restore is recorded as complete

#### Scenario: Restore fails
- **WHEN** the node reports restore failure
- **THEN** the server returns to normal and the failure is recorded

#### Scenario: Restore while busy refused
- **WHEN** a restore is requested while the server is restoring or suspended
- **THEN** the response is 409

#### Scenario: Restore on uninstalled server refused
- **WHEN** a restore is requested for a server that is not installed
- **THEN** the response is 409

#### Scenario: Restore from URL
- **WHEN** an administrator restores from a public URL
- **THEN** the node downloads the archive and restores it

#### Scenario: Private URL rejected
- **WHEN** the URL resolves to a private address
- **THEN** the request is rejected with 422

#### Scenario: Restore from S3 key
- **WHEN** an administrator restores from an S3 object key on a configured host
- **THEN** the node restores the object

### Requirement: Backups survive server deletion
When a server is deleted with keep-backups requested, its successful backups SHALL remain available with no server and SHALL be restorable into a new server. Otherwise backups SHALL be deleted with the server.

#### Scenario: Kept backup listed
- **WHEN** a server is deleted with keep-backups and the owner lists orphaned backups
- **THEN** the successful backups appear naming the deleted server

#### Scenario: Restore into new server
- **WHEN** an administrator creates a server from an orphaned backup
- **THEN** the new server receives the backup's configuration and contents

### Requirement: Server configuration export and import
A backup created with configuration included SHALL contain the server's configuration document. An administrator SHALL export a server's configuration separately and SHALL create a server from a backup or configuration, restoring the configuration and contents. A restore into a newly created server SHALL be tracked with pending, running, completed, or failed status, and a node restart SHALL mark an interrupted restore failed.

#### Scenario: Config included
- **WHEN** a backup is created with configuration included
- **THEN** the backup stores the server's configuration

#### Scenario: Create from configuration
- **WHEN** an administrator creates a server from an exported configuration
- **THEN** the new server matches the configuration's kind, resources, and startup

#### Scenario: Restore tracks status
- **WHEN** a restore is pending, running, completed, or failed
- **THEN** the restore record reports that status and any error, and a node restart marks interrupted restores failed

### Requirement: Backup events
Starting, completing, failing, renaming, locking, unlocking, downloading, deleting, and restoring a backup SHALL each record an activity event.

#### Scenario: Completion logged
- **WHEN** a backup completes
- **THEN** a backup complete activity record exists for the server

#### Scenario: Scheduled backup marked
- **WHEN** a backup is created by a schedule
- **THEN** the backup is marked as scheduled
