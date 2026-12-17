# Nodes Specification

## Purpose

Compute nodes that host server instances and run the panel's agent.

## Requirements

### Requirement: Node identity
Every node SHALL have a unique id, a name, an address made of a hostname and a gRPC port, a location label, a hypervisor kind, membership in a node group, a maintenance flag, and a connection status drawn from a fixed set. An id, name, hostname, and port are required; a status outside the fixed set SHALL be rejected. A node in maintenance SHALL refuse server creation with 409.

#### Scenario: Node record fields
- **WHEN** a node is created
- **THEN** it carries id, name, hostname, gRPC port, location, kind, group, maintenance flag, and status

#### Scenario: Unknown status rejected
- **WHEN** a node status value outside the fixed set is used
- **THEN** building or updating the node fails with a validation error

#### Scenario: Maintenance blocks creation
- **WHEN** a server is created naming a node in maintenance
- **THEN** the response is 409

### Requirement: Node liveness tracking
A node SHALL record a last-seen timestamp, updated whenever the node reports to the panel, and MAY record the fingerprint of the certificate it presents. Before the first report the last-seen timestamp is absent.

#### Scenario: First report stamps liveness
- **WHEN** a node that has never reported sends its first report
- **THEN** its last-seen timestamp changes from absent to the report time

#### Scenario: Later report refreshes liveness
- **WHEN** a node reports again after an earlier report
- **THEN** its last-seen timestamp is replaced with the newer report time

### Requirement: Nodes persist across restarts
The system SHALL store nodes durably so that a node created before a restart can be found by id and by name afterwards. Saving a node whose name another stored node already has SHALL fail, so a name identifies at most one node.

#### Scenario: Node survives a restart
- **WHEN** a node is saved and the system restarts
- **THEN** the node can be found by id with the same fields, including status and last-seen timestamp

#### Scenario: Duplicate node name rejected
- **WHEN** a second node is saved with the name of an existing node
- **THEN** the save fails with a conflict error

### Requirement: Registering a node
An administrator SHALL be able to register a node with its name, address, location, hypervisor kind, and group, and list, inspect, update, and remove nodes. A node with servers still on it SHALL NOT be removable. Node reads SHALL include capacity (CPU, memory, disk totals and allocation) and the versions of the software it runs.

#### Scenario: Register and list
- **WHEN** an administrator registers a node
- **THEN** the node appears in the list with the registered fields and capacity

#### Scenario: Removal with servers blocked
- **WHEN** an administrator removes a node that still hosts a server
- **THEN** the removal fails with a conflict

### Requirement: Heartbeat keeps nodes fresh
Each report from a node's agent SHALL update that node's status, last-seen time, and resource readings (CPU, memory, disk usage, storage pool capacities, and bandwidth counters). A node that stops reporting SHALL become offline rather than staying online.

#### Scenario: Heartbeat updates liveness
- **WHEN** a node's agent reports
- **THEN** its last-seen time, status, and resource readings refresh

#### Scenario: Silent node goes offline
- **WHEN** a node has not reported for longer than the liveness threshold
- **THEN** its status reads offline

### Requirement: Node administration over HTTP
Node and allocation endpoints SHALL be admin-only: create, list, inspect, update, and delete nodes (409 when the node still has servers), manage allocations and IP pools per node, open the node terminal, sync media, rebuild DHCP, and stream node stats over WebSocket. A non-admin receives 403.

#### Scenario: Admin manages nodes
- **WHEN** an administrator creates and lists nodes
- **THEN** the node appears in the list with its fields

#### Scenario: Node deletion blocked with servers
- **WHEN** an administrator deletes a node that hosts a server
- **THEN** the response is 409 problem+json

#### Scenario: Node stats stream
- **WHEN** an administrator opens a node's stats WebSocket
- **THEN** stats messages keep arriving while it is open

### Requirement: Admin node screen
Administrators SHALL have a screen listing nodes with their status and last-seen time, and allowing registration, edits, and removal. The screen is not reachable by non-admins.

#### Scenario: Admin sees node status
- **WHEN** an administrator opens the nodes screen
- **THEN** each node appears with its status and last-seen time

#### Scenario: Non-admin has no access
- **WHEN** a non-admin navigates to the admin nodes route
- **THEN** the interface keeps them out of it

