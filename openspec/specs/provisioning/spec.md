# Provisioning Specification

## Purpose

The asynchronous path that takes a server from requested to running (or failed), and its deletion counterpart.

## Requirements

### Requirement: Provisioning drives a server to running
Requesting a server SHALL create it in the provisioning state, enqueue provisioning work, and drive it through the node's provider: the assigned node is called to create the instance from the selected template or ISO, progress is recorded, the provider id is stored, and the server becomes running on success. On failure the server becomes error with the node's failure message recorded as the reason, without node identifiers or a duplicated status suffix.

#### Scenario: Successful provisioning
- **WHEN** a server is requested with an available template and the node's provider creates the instance
- **THEN** the server ends running with the provider id stored

#### Scenario: Failed provisioning
- **WHEN** the node's provider fails to create the instance
- **THEN** the server ends error with the failure reason recorded

#### Scenario: VM image without Secure Boot support
- **WHEN** a VM is requested from an image that is not signed for UEFI Secure Boot
- **THEN** the node creates it with Secure Boot disabled and the server ends running

#### Scenario: Reason reads as the node's message
- **WHEN** the node reports a provisioning failure with its own message
- **THEN** the recorded reason carries that message without a node id and without a repeated status word

### Requirement: Deletion removes the instance
Requesting deletion of a server SHALL mark it deleting, enqueue deletion work, call the node's provider to remove the instance and its volumes, and remove the server record once the provider confirms. A deletion whose provider call fails SHALL leave the server in error with the reason. Deletion SHALL release the server's IPs and VPC attachments.

#### Scenario: Successful deletion
- **WHEN** a server is deleted and the provider removes the instance
- **THEN** the server record is gone and its IPs are free

#### Scenario: Failed deletion
- **WHEN** a deletion is requested and the provider fails to remove the instance
- **THEN** the server ends error with the failure reason recorded

### Requirement: Power actions through the node
A power action (start, stop, restart, kill) on a server SHALL be recorded and executed through the node's provider, and the server's state SHALL follow the outcome. Kill SHALL be a forced stop at the provider level, distinct from a graceful stop. A locked, suspended, or migrating server SHALL refuse power actions with 409.

#### Scenario: Stop and start
- **WHEN** a running server is stopped and then started
- **THEN** both actions are recorded and the server ends running

#### Scenario: Kill is forced
- **WHEN** a kill action runs on a server that ignores a graceful stop
- **THEN** the provider force-stops it and the server ends stopped

#### Scenario: Locked server refuses power
- **WHEN** a locked server receives a stop request
- **THEN** the response is 409

### Requirement: Lifecycle operations through the node
Rebuild, clone, resize, migrate, rescue, template creation, volume operations, and ISO attachment SHALL be requested through the node's provider with progress reported on the task, and the panel SHALL record the provider's outcome on the server. A provider that does not serve an operation SHALL return an explicit unsupported error, which the panel SHALL surface as 422.

#### Scenario: Rebuild through provider
- **WHEN** a rebuild is requested
- **THEN** the provider receives it, progress streams to the task, and the server state follows

#### Scenario: Unsupported operation surfaced
- **WHEN** live resize is requested on a provider without live resize
- **THEN** the response is 422 naming the unsupported operation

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
