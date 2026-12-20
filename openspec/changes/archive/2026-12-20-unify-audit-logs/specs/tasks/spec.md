# Spec Delta

## MODIFIED Requirements

### Requirement: Task visibility and cancellation
The Tasks surface SHALL show only the live queue of active tasks (`queued` and `running`). Completed, failed, and cancelled history SHALL be read from Audit Logs. A queued or running task SHALL be cancellable when its operation supports stopping; cancellation SHALL mark the task cancelled, audit it, and stop the work.

#### Scenario: Owner sees their tasks
- **WHEN** a user lists their tasks
- **THEN** only active tasks they initiated appear

#### Scenario: Completed task leaves live queue
- **WHEN** a task reaches succeeded, failed, or cancelled
- **THEN** it no longer appears in the live Tasks queue and its history appears in Audit Logs

#### Scenario: Cancel queued task
- **WHEN** an administrator cancels a queued task
- **THEN** the task is cancelled, the cancellation is audited, and the work never starts

#### Scenario: Uncancellable task refused
- **WHEN** an administrator cancels a task whose operation cannot be stopped
- **THEN** the response is 409

#### Scenario: Failed task retried
- **WHEN** an administrator retries a failed backup task
- **THEN** a new task is queued for the same server and backup and the new queued transition is audited
