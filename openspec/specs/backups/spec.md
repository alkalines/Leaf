# Backups Specification

## Purpose

Scheduled and on-demand copies of a server's disk and configuration, with retention and restore.

## Requirements

### Requirement: Backup servers
An administrator SHALL register backup destinations of kind local, SSH, FTP, S3-compatible, Dropbox, Google Drive, OneDrive, or Backuply, with credentials, a directory or bucket, and associated nodes. Credentials SHALL be stored encrypted and never returned by reads. An administrator SHALL test a backup server's connectivity.

#### Scenario: Add S3 backup server
- **WHEN** an administrator registers an S3 destination
- **THEN** it appears with its bucket and node associations and reads omit its secret

#### Scenario: Connectivity test fails
- **WHEN** an administrator tests an unreachable destination
- **THEN** the result reports the connection error

### Requirement: Backup plans
An administrator SHALL manage backup plans with a name, backup type (manual or scheduled), frequency, run time, rotation count, backup and restore limits, compression setting, process and I/O priority, I/O speed limit, backup scheme (always full, weekly full with daily incremental, monthly full with weekly differential and daily incremental, or custom cron), and target backup server. A plan SHALL define limits for backup count and restore count where set.

#### Scenario: Create backup plan
- **WHEN** an administrator creates a daily plan with rotation 7
- **THEN** the plan appears with its schedule and rotation

#### Scenario: Invalid rotation rejected
- **WHEN** an administrator creates a plan with zero rotation
- **THEN** the response is 422

#### Scenario: Invalid backup type rejected
- **WHEN** an administrator creates a plan with a type outside the allowed set
- **THEN** the response is 422

#### Scenario: Missing backup scheme rejected
- **WHEN** an administrator creates a plan without selecting a backup scheme
- **THEN** the response is 422

#### Scenario: Invalid cron rejected
- **WHEN** an administrator creates a plan with a malformed cron field
- **THEN** the response is 422

#### Scenario: Directory with spaces rejected
- **WHEN** an administrator creates a plan whose backup directory contains spaces
- **THEN** the response is 422

### Requirement: Manual and scheduled backups
An administrator or a user with backup permission SHALL create a backup of a server, choosing a backup server and optional plan. Scheduled backups SHALL run for servers matching their plan. Backups SHALL run as tasks, report progress, and record the archive path, size, and status. A suspended server SHALL be skipped by scheduled backups and the skip SHALL be recorded.

#### Scenario: Manual backup
- **WHEN** the owner creates a manual backup
- **THEN** a task runs, the archive is stored on the destination, and the backup is recorded successful

#### Scenario: Backup failure
- **WHEN** the node fails to create the backup
- **THEN** the backup is recorded failed with the reason

#### Scenario: Scheduled backup skips suspended server
- **WHEN** a scheduled backup reaches a suspended server
- **THEN** the server is skipped and the skip is recorded

### Requirement: Backup rotation and retention
A backup plan SHALL rotate backups so only the configured number remain, deleting the oldest first. A backup SHALL support full, incremental, differential, and Backuply chain members, and the plan SHALL carry separate chain and incremental rotation counts.

#### Scenario: Rotation deletes oldest
- **WHEN** a plan with rotation 2 produces a third backup
- **THEN** the oldest backup is deleted

#### Scenario: Chain rotation respects chain members
- **WHEN** a rotation count is set for a chain and the chain exceeds it
- **THEN** only the oldest complete chain is deleted

### Requirement: Restore and history
An administrator or the owner SHALL restore a server from a backup, choosing a restore target. Restore SHALL run as a task and SHALL mark the server restoring until complete. The panel SHALL expose backup history for a server and a master history across servers, and SHALL record backup events in the activity log.

#### Scenario: Restore backup
- **WHEN** the owner restores a backup into a server
- **THEN** the server enters restoring, the task completes, and the server returns to running

#### Scenario: Restore failure
- **WHEN** the restore fails
- **THEN** the server returns to its prior state with the failure recorded

#### Scenario: History listed
- **WHEN** an administrator opens the master backup history
- **THEN** backups from all servers appear with their status

#### Scenario: Missing backup refused
- **WHEN** the owner requests restore of a backup that no longer exists
- **THEN** the response is 404

### Requirement: Database and panel backups
An administrator SHALL back up a server's database and the panel database, and SHALL restore the panel database from a backup file. A restore SHALL require confirmation and SHALL be recorded in the admin log.

#### Scenario: Panel database backup
- **WHEN** an administrator requests a panel database backup
- **THEN** an archive is produced and its location is reported

#### Scenario: Panel database restore confirmed
- **WHEN** an administrator restores the panel database
- **THEN** the restore runs and the event is recorded in the admin log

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

### Requirement: Backup storage access without node credentials

The node SHALL NOT hold long-lived backup host credentials. The panel SHALL provide object-scoped presigned URLs or short-lived scoped credentials for each backup upload or download, and SHALL control completion and deletion.

#### Scenario: Presigned upload URL issued

- **WHEN** a node uploads a backup part to an S3-compatible host
- **THEN** the panel provides an object-scoped presigned URL or short-lived scoped credential

#### Scenario: Node holds no S3 secret

- **WHEN** the node's configuration, state, and environment are inspected
- **THEN** no long-lived backup host access key or secret is present

#### Scenario: Expired upload URL refused

- **WHEN** a node uses a backup upload URL after its expiry
- **THEN** the storage host refuses it

#### Scenario: Panel controls completion

- **WHEN** the node reports a backup upload complete
- **THEN** the panel finalizes the backup and is the only side that marks it successful or deletes it

### Requirement: Streamed backup transfer through the node tunnel

Backup archives SHALL stream in bounded chunks through the node tunnel with progress, checksum, cancellation, and no whole-archive JSON payload.

#### Scenario: Backup downloads in chunks

- **WHEN** a user downloads a backup
- **THEN** the archive streams in bounded chunks through the panel tunnel

#### Scenario: Cancellation stops the download

- **WHEN** the client cancels a backup download
- **THEN** the panel cancels the stream and the node stops reading the archive

#### Scenario: Checksum mismatch fails the backup

- **WHEN** the archive checksum does not match the reported value
- **THEN** the backup is marked failed and the partial archive is not committed

#### Scenario: No base64 archive in JSON

- **WHEN** a backup archive travels to or from a node
- **THEN** it uses binary frames rather than a JSON byte field
