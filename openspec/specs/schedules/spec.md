# schedules Specification

## Purpose

Per-server cron schedules that run ordered tasks such as power actions, commands, file deletion, and backups.

## Requirements

### Requirement: Schedule definition
A user with schedule create permission SHALL create a schedule with a name, cron fields (minute, hour, day of month, month, day of week), a timezone, an active flag, and an online-only flag. Invalid cron expressions SHALL be rejected without saving. The panel SHALL compute the next run time in the schedule's timezone.

#### Scenario: Valid schedule stored
- **WHEN** the owner creates a daily schedule at 04:00 in UTC
- **THEN** the schedule is stored with a next run at the next 04:00 UTC

#### Scenario: Invalid cron rejected
- **WHEN** the owner submits an invalid minute expression
- **THEN** the response is 422 and nothing is saved

#### Scenario: Update recomputes next run
- **WHEN** the owner changes the schedule's hour
- **THEN** the next run time is recomputed

#### Scenario: Next run uses schedule timezone
- **WHEN** the owner creates a daily schedule at 04:00 in a non-UTC timezone
- **THEN** the next run time is computed in that timezone

### Requirement: Tasks
A user with schedule update permission SHALL add, update, reorder, and delete tasks on a schedule. Each task SHALL have an action of power, command, delete files, or backup, a payload, a sequence position, an offset from 0 to 900 seconds, a queued flag, and a continue-on-failure flag. Task permissions SHALL follow the action, and a schedule SHALL hold at most the configured task limit. An extension may register another task action.

#### Scenario: Add power task
- **WHEN** the owner adds a restart task at offset 60
- **THEN** the task appears in sequence with offset 60

#### Scenario: Offset out of range rejected
- **WHEN** the owner adds a task with offset 901
- **THEN** the response is 422

#### Scenario: Action permission enforced
- **WHEN** a subuser with schedule update but without console control adds a command task
- **THEN** the response is 403

#### Scenario: Task limit enforced
- **WHEN** the owner adds a task beyond the per-schedule limit
- **THEN** the response is 422

#### Scenario: Backup task refused at zero limit
- **WHEN** the owner adds a backup task to a server with backup limit zero
- **THEN** the response is 422

#### Scenario: Delete reorders remaining tasks
- **WHEN** the owner deletes the middle task
- **THEN** later tasks shift down one position

#### Scenario: Unknown task action rejected
- **WHEN** the owner adds a task whose action is not registered
- **THEN** the response is 422

### Requirement: Execution
An active schedule SHALL run at its next run time, executing tasks in sequence order with their offsets. An online-only schedule skips when the server is offline or stopping, or its state cannot be read. A user with schedule update permission runs a schedule immediately regardless of its active flag. A schedule never runs while already processing. A failed task ends the schedule unless it allows continuing on failure; a conflict state skips the task and ends the schedule.

#### Scenario: Scheduled tasks run in order
- **WHEN** a schedule with a restart task and a command task reaches its run time
- **THEN** the restart runs first and the command after its offset

#### Scenario: Online-only skipped
- **WHEN** an online-only schedule fires while the server is stopped
- **THEN** no tasks run and the schedule is not left processing

#### Scenario: Manual run
- **WHEN** the owner runs an inactive schedule immediately
- **THEN** its tasks execute and the response is 202

#### Scenario: Disabled schedule does not run
- **WHEN** an inactive schedule reaches its next run time
- **THEN** no tasks execute

#### Scenario: Failed task stops schedule
- **WHEN** a task fails and does not allow continuing on failure
- **THEN** later tasks do not run and the schedule ends processing

#### Scenario: Continue on failure runs next task
- **WHEN** a task allowing continuation fails to reach the node
- **THEN** the next task runs and the schedule continues

#### Scenario: Conflict state ends schedule
- **WHEN** a queued task runs while the server is suspended, installing, transferring, or on a maintenance node
- **THEN** the task is not executed and the schedule ends processing

#### Scenario: Schedule already processing skipped
- **WHEN** the run time arrives while the schedule is still processing
- **THEN** no second run starts

### Requirement: Schedule management and events
A user with schedule read permission SHALL list and view schedules with their tasks. A user with schedule delete permission SHALL delete a schedule and its tasks. Creating, updating, running, and deleting a schedule and its tasks SHALL record activity events.

#### Scenario: Delete cascades tasks
- **WHEN** the owner deletes a schedule
- **THEN** its tasks are removed with it

#### Scenario: Execute logged
- **WHEN** the owner runs a schedule manually
- **THEN** a schedule execute activity record exists

### Requirement: Schedule import and export
A user with schedule read permission SHALL export a schedule as a portable document, and a user with schedule create permission SHALL import a schedule from a document or URL. Import SHALL validate the document and SHALL NOT import a schedule whose task actions or payloads are invalid.

#### Scenario: Export then import
- **WHEN** the owner exports a schedule and imports it
- **THEN** the imported schedule carries the same cron fields and tasks

#### Scenario: Invalid document rejected
- **WHEN** the imported document has an unknown task action
- **THEN** the response is 422 and no schedule is created
