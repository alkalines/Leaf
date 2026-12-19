# IP Management Specification

## Purpose

Allocating and tracking the IP addresses servers use, including IPv6 subnets, reverse DNS, and MAC protection.

## Requirements

### Requirement: IPv4 IP pools
An administrator SHALL manage IP pools with a name, network, gateway, netmask, DNS servers, optional NAT, routing, internal, VLAN, MTU, and associated nodes and server groups. The panel SHALL list pool IPs with their status (free, assigned, locked, reserved) and SHALL allow adding, editing, and removing individual IPs.

#### Scenario: Create IP pool
- **WHEN** an administrator adds an IP pool with a subnet and gateway
- **THEN** the pool appears and its IPs are listed as free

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
An administrator SHALL manage IPv6 subnets with a prefix, gateway, and pool association. Creating a server SHALL allocate an address from the subnet when IPv6 is requested.

#### Scenario: Add IPv6 subnet
- **WHEN** an administrator adds an IPv6 subnet
- **THEN** it appears in the subnet list and can be selected for servers

#### Scenario: Server receives IPv6 address
- **WHEN** a server is created requesting IPv6 on a node with a subnet
- **THEN** the server receives an IPv6 address from the subnet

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
