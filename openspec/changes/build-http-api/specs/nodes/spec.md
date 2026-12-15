# Spec Delta

## Purpose

Compute nodes that host server instances and run the panel's agent.

## ADDED Requirements

### Requirement: Node administration over HTTP
Node and allocation endpoints SHALL be admin-only: create, list, inspect, update, and delete nodes (409 when the node still has servers), manage allocations per node, and stream node stats over WebSocket. A non-admin receives 403.

#### Scenario: Admin manages nodes
- **WHEN** an administrator creates and lists nodes
- **THEN** the node appears in the list with its fields

#### Scenario: Node deletion blocked with servers
- **WHEN** an administrator deletes a node that hosts a server
- **THEN** the response is 409 problem+json

#### Scenario: Node stats stream
- **WHEN** an administrator opens a node's stats WebSocket
- **THEN** stats messages keep arriving while it is open
