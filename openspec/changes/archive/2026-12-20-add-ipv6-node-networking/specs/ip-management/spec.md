# Spec Delta

## MODIFIED Requirements

### Requirement: IPv6 subnets

An administrator SHALL manage IPv6 subnets with a prefix, gateway, pool association, and a mode that selects individual client addresses (the default), delegated router subnets, or both. Creating a server SHALL allocate an individual public IPv6 address from a subnet in address or mixed mode and a delegated `/64` router prefix from a subnet in router mode. IPv6 allocations SHALL belong to the server, SHALL appear in the server's address listing, and SHALL be released when the server is deleted.

#### Scenario: Add IPv6 subnet
- **WHEN** an administrator adds an IPv6 subnet
- **THEN** it appears in the subnet list in address mode and can be selected for servers

#### Scenario: Server receives IPv6 address
- **WHEN** a server is created requesting IPv6 on a node with an address-mode or mixed-mode subnet
- **THEN** the server receives an individual public IPv6 address from the subnet and the subnet records the server as its owner

#### Scenario: Server receives a router prefix
- **WHEN** a server is created requesting IPv6 on a node with a router-mode subnet
- **THEN** the server receives a delegated `/64` prefix whose first host is its router address and the subnet records the server as its owner

#### Scenario: Mixed mode defaults to an individual address
- **WHEN** a server is created requesting IPv6 on a node with a mixed-mode subnet
- **THEN** the server receives an individual public IPv6 address, not a router prefix

#### Scenario: IPv6 released on delete
- **WHEN** a server holding an IPv6 address or router prefix is deleted
- **THEN** the address or prefix returns to the subnet and can be allocated again

#### Scenario: Invalid IPv6 address rejected
- **WHEN** an administrator submits an invalid IPv6 address
- **THEN** the response is 422

### Requirement: IPv6 subnet settings

An administrator SHALL manage IPv6 subnets with a name, network CIDR, gateway, netmask derived from the CIDR, mode, at most two DNS nameservers, associated nodes, and associated node groups. The subnet SHALL expose its allocated addresses and router prefixes, and an administrator SHALL update its name, mode, DNS nameservers, nodes, and node groups through `PUT /api/v1/ipv6-subnets/{id}` without changing its network or gateway.

#### Scenario: Create IPv6 subnet with nameservers and scope
- **WHEN** an administrator creates an IPv6 subnet with nameservers, nodes, and node groups
- **THEN** the subnet stores those associations and reports its netmask, mode, allocated addresses, and router prefixes

#### Scenario: Update IPv6 subnet settings
- **WHEN** an administrator renames an IPv6 subnet and replaces its nodes and node groups
- **THEN** the response carries the new settings and keeps the subnet's network, gateway, and allocations

#### Scenario: IPv6 subnet rejects more than two nameservers
- **WHEN** an administrator submits more than two DNS nameservers
- **THEN** the response is 422

#### Scenario: Router mode requires a subnet larger than a /64
- **WHEN** an administrator sets an IPv6 subnet of `/64` or smaller to router or mixed mode
- **THEN** the response is 422 and the subnet keeps its mode

#### Scenario: Mode change refused with incompatible allocations
- **WHEN** an administrator switches a subnet to address mode while it has router prefixes, or to router mode while it has owned individual addresses
- **THEN** the response is 422 and the subnet keeps its mode

## ADDED Requirements

### Requirement: IPv6 router prefixes

An administrator SHALL grant a delegated `/64` router prefix to an existing server from an IPv6 subnet in router or mixed mode, and the server SHALL belong to a node the subnet serves. A subnet SHALL refuse a prefix allocation when the server already holds a prefix or when no free `/64` block remains.

#### Scenario: Grant router prefix to a server
- **WHEN** an administrator grants a router prefix on a mixed-mode subnet to a server on one of its nodes
- **THEN** the server receives a `/64` prefix with its router address at the first host and the subnet reports the prefix

#### Scenario: Address mode refuses a router prefix
- **WHEN** an administrator requests a router prefix from an address-mode subnet
- **THEN** the response is 422

#### Scenario: Server outside the subnet scope refused
- **WHEN** an administrator requests a router prefix for a server on a node the subnet does not serve
- **THEN** the response is 422
