# Spec Delta

## Purpose

Scheduled and on-demand copies of a server's disk and configuration, with retention and restore.

## ADDED Requirements

### Requirement: Backup servers
An administrator SHALL register backup destinations of kind local, SSH, S3-compatible, Dropbox, Google Drive, or OneDrive, with credentials, a directory or bucket, and associated nodes. Credentials SHALL be stored encrypted and never returned by reads. An administrator SHALL test a backup server's connectivity.

#### Scenario: Add S3 backup server
- **WHEN** an administrator registers an S3 destination
- **THEN** it appears with its bucket and node associations and reads omit its secret

#### Scenario: Connectivity test fails
- **WHEN** an administrator tests an unreachable destination
- **THEN** the result reports the connection error

### Requirement: Backup plans
An administrator SHALL manage backup plans with a name, backup type (full, incremental, differential, or Backuply chain), frequency cron, run time, rotation count, compression setting, and target backup server. A plan SHALL define limits for backup count and restore count where set.

#### Scenario: Create backup plan
- **WHEN** an administrator creates a daily plan with rotation 7
- **THEN** the plan appears with its schedule and rotation

#### Scenario: Invalid rotation rejected
- **WHEN** an administrator creates a plan with zero rotation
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
A backup plan SHALL rotate backups so only the configured number remain, deleting the oldest first. Locked backups SHALL NOT be deleted by rotation. A backup SHALL support incremental chains with full, differential, and incremental members.

#### Scenario: Rotation deletes oldest
- **WHEN** a plan with rotation 2 produces a third backup
- **THEN** the oldest backup is deleted

#### Scenario: Locked backup survives rotation
- **WHEN** the oldest backup is locked and rotation runs
- **THEN** the locked backup remains and the next oldest is deleted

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

### Requirement: Database and panel backups
An administrator SHALL back up a server's database and the panel database, and SHALL restore the panel database from a backup file. A restore SHALL require confirmation and SHALL be recorded in the admin log.

#### Scenario: Panel database backup
- **WHEN** an administrator requests a panel database backup
- **THEN** an archive is produced and its location is reported

#### Scenario: Panel database restore confirmed
- **WHEN** an administrator restores the panel database
- **THEN** the restore runs and the event is recorded in the admin log
