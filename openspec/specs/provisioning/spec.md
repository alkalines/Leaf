# Provisioning Specification

## Purpose

The asynchronous path that takes a server from requested to running (or failed), and its deletion counterpart.

## Requirements

### Requirement: Provisioning drives a server to running
Requesting a server SHALL create it in the provisioning state, enqueue provisioning work, and drive it through the node's provider: the assigned node is called to create the instance, progress is recorded, the provider id is stored, and the server becomes running on success. On failure the server becomes error with the reason recorded.

#### Scenario: Successful provisioning
- **WHEN** a server is requested and the node's provider creates the instance
- **THEN** the server ends running with the provider id stored

#### Scenario: Failed provisioning
- **WHEN** the node's provider fails to create the instance
- **THEN** the server ends error with the failure reason recorded

### Requirement: Deletion removes the instance
Requesting deletion of a server SHALL mark it deleting, enqueue deletion work, call the node's provider to remove the instance, and remove the server record once the provider confirms. A deletion whose provider call fails SHALL leave the server in error with the reason.

#### Scenario: Successful deletion
- **WHEN** a server is deleted and the provider removes the instance
- **THEN** the server record is gone

#### Scenario: Failed deletion
- **WHEN** a deletion is requested and the provider fails to remove the instance
- **THEN** the server ends error with the failure reason recorded

### Requirement: Power actions through the node
A power action (start, stop, restart, kill) on a server SHALL be recorded and executed through the node's provider, and the server's state SHALL follow the outcome.

#### Scenario: Stop and start
- **WHEN** a running server is stopped and then started
- **THEN** both actions are recorded and the server ends running
