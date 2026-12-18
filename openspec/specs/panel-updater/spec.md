# panel-updater Specification

## Purpose

Updating the panel from the admin area with preflight checks, maintenance mode, a database backup, and a recorded outcome.

## Requirements

### Requirement: Update preflight
Only a Root Admin SHALL launch an update. The panel SHALL run preflight checks before updating: a target version newer than the current one, no update already running, no unresolved rollback, the tools and disk space needed, extension compatibility unless forced, and confirmation or explicit skip for the database backup. The release archive SHALL be checksum-verified and paths escaping the install directory rejected. A failed preflight SHALL refuse the update with the reason.

#### Scenario: Non-root refused
- **WHEN** a non-root administrator tries to start an update
- **THEN** the response is 403

#### Scenario: Not newer refused
- **WHEN** the requested target version is not newer than the current version
- **THEN** the update is refused with the reason

#### Scenario: Concurrent update refused
- **WHEN** an update is already running and another is requested
- **THEN** the request is refused

#### Scenario: Incompatible extension blocks update
- **WHEN** an enabled extension is incompatible with the target version and forcing is not requested
- **THEN** the update is refused naming the extension

#### Scenario: Backup confirmation required
- **WHEN** no database backup tool is available and the backup is not explicitly skipped
- **THEN** the update requires confirmation before starting

#### Scenario: Unsafe archive rejected
- **WHEN** the release archive contains a path escaping the install directory
- **THEN** the update is refused

#### Scenario: Checksum mismatch rejected
- **WHEN** the downloaded archive's checksum does not match
- **THEN** the update is refused

### Requirement: Update flow
An accepted update SHALL proceed through download, dependency installation, maintenance mode, backup, replacement by the external updater process, and migration, recording each step and writing its status where the status endpoint reads it. The panel SHALL put itself in maintenance mode during replacement and SHALL allow a bypass for administrators. An unrecoverable rollback SHALL be reported as a distinct rollback-failed status.

#### Scenario: Update succeeds
- **WHEN** the update runs with all steps succeeding
- **THEN** the status reports success and the new version is current

#### Scenario: Step fails
- **WHEN** a step fails
- **THEN** the status reports failure with the step and reason

#### Scenario: Maintenance bypass
- **WHEN** an administrator presents the maintenance bypass credential during maintenance
- **THEN** the panel serves the request

#### Scenario: Rollback fails
- **WHEN** a failed update cannot restore the previous version
- **THEN** the status reports rollback failed

### Requirement: Status and progress
The panel SHALL expose the update status to a Root Admin and SHALL show progress in the admin dashboard while an update runs when the dashboard update entry is enabled.

#### Scenario: Status visible to root
- **WHEN** a Root Admin requests the update status
- **THEN** the current state and steps appear

#### Scenario: Status hidden from others
- **WHEN** a non-root user requests the update status
- **THEN** the response is 403

#### Scenario: Update entry disabled
- **WHEN** the dashboard update entry is disabled
- **THEN** no update controls appear in the dashboard while the status endpoint still answers a Root Admin
