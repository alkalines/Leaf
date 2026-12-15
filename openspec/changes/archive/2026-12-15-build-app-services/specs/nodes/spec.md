# Spec Delta

## Purpose

Compute nodes that host server instances and run the panel's agent.

## ADDED Requirements

### Requirement: Registering a node
An administrator SHALL be able to register a node with its name, address, and location, and list, inspect, update, and remove nodes. A node with servers still on it SHALL NOT be removable.

#### Scenario: Register and list
- **WHEN** an administrator registers a node
- **THEN** the node appears in the list with the registered fields

#### Scenario: Removal with servers blocked
- **WHEN** an administrator removes a node that still hosts a server
- **THEN** the removal fails with a conflict

### Requirement: Heartbeat keeps nodes fresh
Each report from a node's agent SHALL update that node's status and last-seen time. A node that stops reporting SHALL become offline rather than staying online.

#### Scenario: Heartbeat updates liveness
- **WHEN** a node's agent reports
- **THEN** the node's last-seen time is refreshed and its status reflects the report

#### Scenario: Silent node goes offline
- **WHEN** a node has not reported for longer than the liveness threshold
- **THEN** its status reads offline
