# Spec Delta

## Purpose

Compute nodes that host server instances and run the panel's agent.

## ADDED Requirements

### Requirement: Nodes persist across restarts
The system SHALL store nodes durably so that a node created before a restart can be found by id and by name afterwards. Saving a node whose name another stored node already has SHALL fail, so a name identifies at most one node.

#### Scenario: Node survives a restart
- **WHEN** a node is saved and the system restarts
- **THEN** the node can be found by id with the same fields, including status and last-seen timestamp

#### Scenario: Duplicate node name rejected
- **WHEN** a second node is saved with the name of an existing node
- **THEN** the save fails with a conflict error
