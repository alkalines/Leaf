# Spec Delta

## Purpose

Extra block volumes that can be attached to servers independently of the root disk.

## ADDED Requirements

### Requirement: Volume management
An administrator or a user with volume permission SHALL create, list, inspect, resize, and delete volumes. A volume SHALL carry a name, size, storage pool, and optional server attachment. Creating a volume SHALL require enough free space on the storage pool.

#### Scenario: Create volume
- **WHEN** an administrator creates a volume with a size and pool
- **THEN** the volume appears with the requested size and no server

#### Scenario: Pool full rejected
- **WHEN** the requested size exceeds the pool's free space
- **THEN** the response is 409

### Requirement: Attach and detach volumes
A user SHALL attach a free volume to a server and detach it. Attaching SHALL be refused when the server already has the maximum number of volumes or when the volume belongs to another server. Detaching SHALL be refused while the server is running unless the node supports hot-unplug.

#### Scenario: Attach volume
- **WHEN** the owner attaches a free volume to a stopped server
- **THEN** the server reports the volume attached

#### Scenario: Volume owned by another server
- **WHEN** the owner attaches a volume already attached to another server
- **THEN** the response is 409

#### Scenario: Detach running server refused
- **WHEN** the owner detaches a volume from a running server on a node without hot-unplug
- **THEN** the response is 409

### Requirement: Volume resize and delete
A user SHALL resize a volume up to the pool capacity and SHALL delete a detached volume. Deleting an attached volume SHALL be refused. Resizing SHALL record the change and SHALL reject shrinking.

#### Scenario: Volume grown
- **WHEN** the owner grows an attached volume
- **THEN** the volume reports the new size

#### Scenario: Delete attached volume refused
- **WHEN** the owner deletes an attached volume
- **THEN** the response is 409

### Requirement: Volume actions and events
A volume SHALL support a set of node actions reported by the provider, and create, attach, detach, resize, and delete SHALL each record an activity event.

#### Scenario: Volume action executed
- **WHEN** the owner runs a volume action supported by the node
- **THEN** the node executes it and the result is recorded

#### Scenario: Volume creation logged
- **WHEN** a volume is created
- **THEN** a volume creation activity record exists
