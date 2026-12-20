# IP Management Specification

## Purpose

Allocating and tracking the IP addresses servers use, including IPv6 subnets, reverse DNS, and MAC protection.

## Requirements

### Requirement: IPv4 IP pools
An administrator SHALL manage IP pools (surfaced as IP groups) with a name, network, gateway, netmask, DNS servers, optional NAT, routing, internal, VLAN, MTU, and associated nodes and node groups. The panel SHALL list pool IPs with their status (free, assigned, locked, reserved) and SHALL allow adding, editing, and removing individual IPs.

#### Scenario: Create IP pool
- **WHEN** an administrator adds an IP pool with a subnet and gateway
- **THEN** the pool appears and its IPs are listed as free

#### Scenario: Create IP group with nameservers and nodes
- **WHEN** an administrator adds an IP group with nameservers and associated nodes
- **THEN** the group stores the nameservers and node associations

#### Scenario: Add IP to pool
- **WHEN** an administrator adds an IP to a pool
- **THEN** the IP appears as free in the pool

#### Scenario: Assigned IP cannot be removed
- **WHEN** an administrator removes an IP assigned to a server
- **THEN** the response is 409

#### Scenario: Missing pool fields rejected
- **WHEN** an administrator adds a pool without a type, name, gateway, netmask, or nameserver
- **THEN** the response is 422

#### Scenario: Invalid netmask rejected
- **WHEN** an administrator submits a netmask outside 1 to 128
- **THEN** the response is 422

#### Scenario: VLAN tag range validated
- **WHEN** an administrator submits a VLAN tag of 0 or 5000
- **THEN** the response is 422

#### Scenario: Internal pool assigned to user rejected
- **WHEN** an administrator creates an internal pool owned by a user
- **THEN** the response is 422

#### Scenario: Internal pool missing bridge rejected
- **WHEN** an administrator creates an internal pool without a bridge
- **THEN** the response is 422

#### Scenario: NAT with multiple servers rejected
- **WHEN** an administrator creates a NAT pool targeting two servers
- **THEN** the response is 422

#### Scenario: IPv6 NAT rejected
- **WHEN** an administrator creates an IPv6 pool with NAT or routing enabled
- **THEN** the response is 422

#### Scenario: IPv6 generation limit enforced
- **WHEN** an administrator requests more than 5000 IPv6 addresses at once
- **THEN** the response is 422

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

### Requirement: IP assignment to servers
The panel SHALL allocate a free IP from the pool to a server on creation and SHALL release it on deletion. A server's IPs SHALL be listed with their pool and primary flag. Moving a server to another node SHALL reallocate from the destination node's pools.

#### Scenario: IP allocated on create
- **WHEN** a server is created on a node with a free IP
- **THEN** the server is assigned an IP from the node's pool

#### Scenario: IP released on delete
- **WHEN** a server is deleted
- **THEN** its IPs return to the pool as free

#### Scenario: No free IP refuses create
- **WHEN** a server is created on a node with no free IP
- **THEN** the response is 409

### Requirement: Reverse DNS and MAC anti-spoofing
An administrator or the owner SHALL set a PTR record for a server's IP where reverse DNS is enabled. A server SHALL have MAC anti-spoofing rules enabled or disabled, and disabling SHALL be recorded.

#### Scenario: PTR set
- **WHEN** the owner sets a reverse DNS name for a server IP
- **THEN** the PTR record is created in the configured DNS zone

#### Scenario: Anti-spoofing disabled
- **WHEN** an administrator disables MAC anti-spoofing for a server
- **THEN** the server reports anti-spoofing disabled and the change is logged

### Requirement: IP logs
IP allocation, release, and change SHALL be recorded in an IP log with the server, address, actor, and time. IP log entries SHALL NOT be deleted or pruned through the application.

#### Scenario: Allocation logged
- **WHEN** an IP is assigned to a server
- **THEN** an IP log entry records the assignment

#### Scenario: Prune refused
- **WHEN** an administrator attempts to prune IP log entries
- **THEN** the request is refused and the entries remain

### Requirement: IP group address range entry
An administrator SHALL add addresses to an IP group by entering a first IP and a last IP. The panel SHALL add only the addresses missing between the endpoints, skip addresses already present, reject an inverted range, reject endpoints outside the group subnet, and enforce the same 5000-address generation cap used for IPv6 subnets. Manual single-address entry SHALL remain available.

#### Scenario: Range fills missing addresses
- **WHEN** an administrator adds a first IP and last IP range to an IP group
- **THEN** every missing address between the endpoints is added to the group

#### Scenario: Range skips existing addresses
- **WHEN** a range includes an address already present in the group
- **THEN** the existing address is left unchanged and no duplicate is created

#### Scenario: Inverted range rejected
- **WHEN** an administrator submits a first IP greater than the last IP
- **THEN** the response is 422

#### Scenario: Range outside subnet rejected
- **WHEN** an administrator submits a range endpoint outside the group subnet
- **THEN** the response is 422

#### Scenario: Range over the generation cap rejected
- **WHEN** an administrator submits a range that would add more than 5000 addresses
- **THEN** the response is 422

#### Scenario: Manual address entry still works
- **WHEN** an administrator adds a single address manually
- **THEN** the address appears as free in the group

### Requirement: Per-location IP group selection
An IP group and an IPv6 subnet SHALL carry the gateway, netmask, and nameservers used by servers allocated from them and SHALL be associated with nodes and node groups. Server creation SHALL select the group or subnet matching the server's node directly or through a node group that contains the node, so each location receives its own gateway, netmask, and DNS servers.

#### Scenario: Server receives local group settings
- **WHEN** a server is created on a node associated with an IP group
- **THEN** the server receives that group's gateway, netmask, and nameservers

#### Scenario: Node group association serves its member nodes
- **WHEN** a server is created on a node that is a member of a node group associated with an IP group
- **THEN** the server is allocated from that group

#### Scenario: Moving a server uses the destination group
- **WHEN** a server moves to a node associated with another IP group
- **THEN** the server is reallocated from the destination node's group

### Requirement: IP group settings and address management
An administrator SHALL edit an IP group's name, DNS nameservers, nodes, and node groups through `PUT /api/v1/ip-pools/{id}` without changing its network or gateway. An administrator SHALL create an IP group with initial addresses in the same request and SHALL remove a free address through `DELETE /api/v1/ip-pools/{id}/addresses/{address_id}`, while removing an address assigned to a server returns 409.

#### Scenario: Update group settings
- **WHEN** an administrator renames an IP group and replaces its nodes and node groups
- **THEN** the response carries the new settings and keeps the group's network, gateway, and addresses

#### Scenario: Create group with addresses
- **WHEN** an administrator creates an IP group with a staged address list
- **THEN** the group is created with those addresses as free

#### Scenario: Remove a free address
- **WHEN** an administrator removes a free address from an IP group
- **THEN** the address disappears from the group and the pool address count drops

#### Scenario: Remove an assigned address is refused
- **WHEN** an administrator removes an address assigned to a server
- **THEN** the response is 409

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
