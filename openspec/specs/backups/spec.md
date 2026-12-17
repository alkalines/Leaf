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
