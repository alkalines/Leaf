# Spec Delta

## Purpose

Server instances — VMs, containers, and game servers — that users create and control through the panel.

## ADDED Requirements

### Requirement: Servers persist across restarts
The system SHALL store servers durably so that a server created before a restart can be found by id afterwards, still referencing its owner and node, with its state and, when set, its provider id and failure reason.

#### Scenario: Server survives a restart
- **WHEN** a server is saved and the system restarts
- **THEN** the server can be found by id with the same owner, node, kind, state, and extras

### Requirement: Allocations persist and belong to one server
The system SHALL store port allocations per node, each with an ip and port, optionally bound to a server. Binding an allocation already bound to another server SHALL fail.

#### Scenario: Allocation bound and found
- **WHEN** an allocation is created on a node and bound to a server
- **THEN** the allocation can be found with its ip, port, and server

#### Scenario: Double binding rejected
- **WHEN** an allocation already bound to a server is bound to another server
- **THEN** the binding fails with a conflict error

### Requirement: Power actions leave a trace
The system SHALL store a record for every requested power action with the requesting user, the action, and its outcome, so the history of a server's power actions can be read later. A failed action record carries the error.

#### Scenario: Action recorded with outcome
- **WHEN** a power action is requested and completes
- **THEN** its record shows the requesting user, the action, and the completed status

#### Scenario: Failed action carries the error
- **WHEN** a power action fails
- **THEN** its record shows the failed status and the error text
