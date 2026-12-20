# deployment Specification

## Purpose

Choosing a node and port allocation automatically when a server is created without naming them.

## Requirements

### Requirement: Viable node query
The panel SHALL expose a deployable node query taking required memory, disk, and CPU and optional tags, returning public nodes that have capacity after allocated resources and overallocation are counted, and that match every requested tag. Nodes in maintenance SHALL be excluded.

#### Scenario: Node with capacity returned
- **WHEN** an administrator queries for 2048 MB memory and a node has room
- **THEN** that node appears in the result

#### Scenario: Full node excluded
- **WHEN** the required memory exceeds the node's remaining capacity including overallocation
- **THEN** the node does not appear

#### Scenario: Tag filter
- **WHEN** the query names a tag the node lacks
- **THEN** the node does not appear

### Requirement: Automatic placement on creation
When server creation omits the node, the panel SHALL select a viable node and a free allocation on it. When creation names a node but omits the allocation, the panel SHALL select a free allocation on that node. When no node or no free allocation can satisfy the request, creation SHALL fail with 409 naming the unmet requirement.

#### Scenario: Node chosen automatically
- **WHEN** a server is created without a node
- **THEN** the server is placed on a viable node with a free allocation

#### Scenario: Allocation chosen automatically
- **WHEN** a server is created on a named node without an allocation
- **THEN** a free allocation on that node is assigned

#### Scenario: No viable node
- **WHEN** no node can host the requested resources
- **THEN** the response is 409 naming the missing capacity

#### Scenario: Concurrent creates do not oversubscribe
- **WHEN** two creates race for the last available capacity
- **THEN** one succeeds and the other fails with 409

### Requirement: Explicit allocation on creation
Server creation SHALL accept an allocation id naming a free allocation on the named node and bind it to the new server. Naming an allocation already bound to another server SHALL fail with 409, and naming an unknown allocation or one belonging to another node SHALL fail with 404. A refused create SHALL store no server.

#### Scenario: Allocation chosen explicitly
- **WHEN** a server is created on a named node with a free allocation id on that node
- **THEN** that allocation is bound to the new server

#### Scenario: Bound allocation refused
- **WHEN** a server is created naming an allocation already bound to another server
- **THEN** creation fails with 409 and no server is stored

#### Scenario: Foreign allocation refused
- **WHEN** a server is created naming an unknown allocation or an allocation belonging to another node
- **THEN** creation fails with 404 and no server is stored

### Requirement: Available allocations for creation
The panel SHALL expose `GET /api/v1/allocations/available` filtered by `node_id`, open to any authenticated caller that can see the node, listing only free allocations on that node with their id and displayed address. The displayed address SHALL replace an unspecified bind IP with the node hostname, prefer the alias when set, and omit the port when port display is disabled. An unknown or invisible node SHALL return 404. The administrative node allocation list SHALL stay permission-gated.

#### Scenario: Regular user lists free allocations
- **WHEN** a regular user lists available allocations for a visible node
- **THEN** only free allocations on that node are returned with their displayed address

#### Scenario: Bound allocations omitted
- **WHEN** an allocation on the node is bound to a server
- **THEN** it is absent from the available allocations list

#### Scenario: Wildcard address shows the node hostname
- **WHEN** a free allocation binds `0.0.0.0` on port `25565` and the node hostname is `host.docker.internal`
- **THEN** the available allocation view reports `host.docker.internal:25565`

#### Scenario: Invisible node refused
- **WHEN** a caller lists available allocations for a node outside their visibility
- **THEN** the response is 404
