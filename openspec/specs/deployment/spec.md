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
