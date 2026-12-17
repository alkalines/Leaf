# Provisioning Specification

## Purpose

The asynchronous path that takes a server from requested to running (or failed), and its deletion counterpart.

## Requirements

### Requirement: Provisioning drives a server to running
Requesting a server SHALL create it in the provisioning state, enqueue provisioning work, and drive it through the node's provider: the assigned node is called to create the instance from the selected template or ISO, progress is recorded, the provider id is stored, and the server becomes running on success. On failure the server becomes error with the reason recorded.

#### Scenario: Successful provisioning
- **WHEN** a server is requested with an available template and the node's provider creates the instance
- **THEN** the server ends running with the provider id stored

#### Scenario: Failed provisioning
- **WHEN** the node's provider fails to create the instance
- **THEN** the server ends error with the failure reason recorded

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

