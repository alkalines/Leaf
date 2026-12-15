# Spec Delta

## ADDED Requirements

### Requirement: Installation and reinstall through the node
Provisioning SHALL drive a game server's install script through the node agent, recording progress and ending with the server installed or install failed with the reason. Reinstall SHALL rerun the install script on an existing server, marking it reinstalling and ending with the server back to its prior state or reinstall failed with the reason. A node that boots and reports an interrupted install SHALL have those servers reset to a recoverable state.

#### Scenario: Install succeeds
- **WHEN** a game server is created and the node reports its install succeeded
- **THEN** the server ends installed with its install time recorded

#### Scenario: Install fails
- **WHEN** the node reports the install failed
- **THEN** the server ends install failed with the reason

#### Scenario: Reinstall succeeds
- **WHEN** the owner reinstalls a running server and the node succeeds
- **THEN** the server returns to running

#### Scenario: Reinstall fails
- **WHEN** the node reports the reinstall failed
- **THEN** the server ends reinstall failed with the reason

#### Scenario: Node restart resets interrupted install
- **WHEN** a node reports its server list after a restart and a server was installing
- **THEN** that server is reset from installing to a recoverable state

### Requirement: Suspension propagates to the node
Suspending or unsuspending a server SHALL push the new state to its node so the instance stops and refuses to start while suspended. A node that cannot be reached SHALL leave the server marked suspended and the failure reported.

#### Scenario: Suspend reaches node
- **WHEN** an administrator suspends a server
- **THEN** the node receives the suspended configuration and stops the instance

#### Scenario: Unsuspend reaches node
- **WHEN** an administrator unsuspends a server
- **THEN** the node receives the normal configuration and the owner can start it

#### Scenario: Node unreachable on suspend
- **WHEN** the node cannot be reached during suspension
- **THEN** the server stays suspended and the failure is reported

### Requirement: Transfer and backup tasks run asynchronously
Transferring a server, restoring a backup, and creating a backup SHALL run asynchronously through the worker, with the server in an intermediate state until the node reports the outcome, and SHALL survive worker restarts without duplicating the node request.

#### Scenario: Backup task survives restart
- **WHEN** the worker restarts while a backup is in progress
- **THEN** the backup remains tracked and completes when the node reports

#### Scenario: Transfer task not duplicated
- **WHEN** a queued transfer job is retried after a worker restart
- **THEN** the node receives one transfer request, not two
