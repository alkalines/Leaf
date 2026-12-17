# VM Resize Specification

## Purpose

Changing the resources assigned to an existing server and moving it to a larger plan.

## Requirements

### Requirement: Vertical scaling
An administrator or a user with resize permission SHALL change a server's CPU cores, memory, and disk size. Scaling up SHALL be allowed on a running server when the node supports live resize; scaling down SHALL require the server to be stopped. A resize SHALL validate that the new values are positive and within the node's capacity, SHALL record the change, and SHALL leave the server in its prior state on success. A locked server SHALL refuse resize with 409.

#### Scenario: Scale up running server
- **WHEN** the owner raises a running server's memory and the node supports live resize
- **THEN** the node applies the new memory and the server reports it

#### Scenario: Scale down running server refused
- **WHEN** the owner lowers CPU cores on a running server
- **THEN** the response is 409 until the server is stopped

#### Scenario: Invalid resize rejected
- **WHEN** the owner requests zero memory
- **THEN** the response is 422

#### Scenario: Locked server resize refused
- **WHEN** the owner resizes a locked server
- **THEN** the response is 409

### Requirement: Automatic vertical scaling
A server SHALL carry automatic scaling settings: maximum RAM, RAM threshold, RAM increment or decrement, maximum CPU, CPU threshold, CPU increment or decrement, and whether exceeding a threshold raises an alert or suspends the server. When a threshold is crossed and an action is selected, the panel SHALL scale or suspend the server as configured. Enabling automatic scaling without a threshold or without an action SHALL be rejected with 422.

#### Scenario: RAM scale triggered
- **WHEN** a server with automatic RAM scaling crosses its threshold and has an increment configured
- **THEN** the server's RAM is raised toward its maximum and the change is recorded

#### Scenario: CPU threshold suspends server
- **WHEN** a server with automatic scaling set to suspend crosses its CPU threshold
- **THEN** the server is suspended and the event is recorded

#### Scenario: Missing action rejected
- **WHEN** automatic scaling is enabled without an alert or suspend action
- **THEN** the response is 422

### Requirement: Disk resize
A user with resize permission SHALL grow a server's disk. Growing SHALL update the volume size on the node and SHALL optionally resize the filesystem. Shrinking a disk SHALL be refused. A disk resize on a server with a filesystem resize failure SHALL report the volume size change and the filesystem error separately.

#### Scenario: Disk grown
- **WHEN** the owner grows a server disk with filesystem resize enabled
- **THEN** the volume is larger and the filesystem resize succeeds

#### Scenario: Disk shrink refused
- **WHEN** the owner requests a smaller disk
- **THEN** the response is 422

#### Scenario: Filesystem resize failure reported
- **WHEN** the volume grows and the filesystem resize fails
- **THEN** the server reports the new volume size and the filesystem error

### Requirement: Plan upgrade
An administrator or the owner SHALL move a server to another plan. The upgrade SHALL apply the plan's resource limits and SHALL refuse a plan with smaller limits than the current usage unless the server is stopped. The server record SHALL reference the new plan.

#### Scenario: Upgrade plan
- **WHEN** the owner upgrades a server to a plan with more memory
- **THEN** the server carries the new plan and the new memory limit

#### Scenario: Downgrade below usage refused
- **WHEN** the owner selects a plan whose disk is smaller than the current disk
- **THEN** the response is 409

### Requirement: Resize events
Vertical scaling, disk resize, and plan upgrade SHALL each record an activity event and a task entry.

#### Scenario: Resize recorded
- **WHEN** a resize completes
- **THEN** an activity record and a completed task exist for the server
