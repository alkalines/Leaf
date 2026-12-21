# Spec Delta

## ADDED Requirements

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
