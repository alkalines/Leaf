# Tasks Specification

## Purpose

The asynchronous work queue that drives long operations, with visibility, cancellation, and bulk execution.

## Requirements

### Requirement: Task queue
Long operations (template creation, ISO download, backup, restore, rebuild, clone, resize, migration, imports, conversions, volume operations, recipe execution, firewall application) SHALL run as tasks with a type, subject, actor, status, progress percentage, and result or error. Tasks SHALL run in order per subject and concurrently across subjects. A task that stops reporting progress SHALL be surfaced as not updated.

#### Scenario: Task created and run
- **WHEN** a rebuild is requested
- **THEN** a task is queued, runs, and reaches succeeded with its result

#### Scenario: Task failure recorded
- **WHEN** a backup task fails
- **THEN** the task is failed with the error text

#### Scenario: Stale task reported
- **WHEN** a running task stops updating its progress
- **THEN** the task is reported as not updated

### Requirement: Task visibility and cancellation
A user SHALL list their own tasks and an administrator SHALL list all tasks, filter by type, subject, and status, and inspect task detail with progress and logs. A queued or running task SHALL be cancellable when the underlying operation supports it; cancellation SHALL mark the task cancelled and stop the work. A failed backup task SHALL support retry where the operation allows it.

#### Scenario: Owner sees their tasks
- **WHEN** a user lists their tasks
- **THEN** only tasks they initiated appear

#### Scenario: Cancel queued task
- **WHEN** an administrator cancels a queued task
- **THEN** the task is cancelled and the work never starts

#### Scenario: Uncancellable task refused
- **WHEN** an administrator cancels a task whose operation cannot be stopped
- **THEN** the response is 409

#### Scenario: Failed task retried
- **WHEN** an administrator retries a failed backup task
- **THEN** a new task is queued for the same server and backup

### Requirement: Bulk operations
An administrator SHALL select multiple servers and apply a supported operation in bulk (start, stop, restart, poweroff, suspend, unsuspend, delete, firewall apply). A bulk operation SHALL create one task per server and SHALL report per-server outcomes. Locked servers SHALL be skipped or refused per the operation and reported in the outcome.

#### Scenario: Bulk start
- **WHEN** an administrator starts ten servers in bulk
- **THEN** each server gets a task and the result lists each outcome

#### Scenario: Partial failure reported
- **WHEN** a bulk operation fails for some servers
- **THEN** the result reports successes and failures separately
