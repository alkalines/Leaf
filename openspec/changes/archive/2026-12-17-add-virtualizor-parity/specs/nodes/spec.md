# Spec Delta

## MODIFIED Requirements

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
