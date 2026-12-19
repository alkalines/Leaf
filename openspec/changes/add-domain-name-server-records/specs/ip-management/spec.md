# Spec Delta

## REMOVED Requirements

### Requirement: Reverse DNS and MAC anti-spoofing
**Reason**: Reverse DNS is now owned by the `dns` capability with PTR synchronization tied to server IP assignments, and MAC anti-spoofing remains an IP-management behavior without the combined PTR wording.
**Migration**: Use the `dns` reverse DNS requirements for PTR records and the `MAC anti-spoofing` requirement for anti-spoofing.

## MODIFIED Requirements

### Requirement: IPv4 IP pools
An administrator SHALL manage IP pools (surfaced as IP groups) with a name, network, gateway, netmask, DNS servers, optional NAT, routing, internal, VLAN, MTU, and associated nodes and server groups. Each IPv4 pool SHALL carry a reverse DNS flag that an administrator enables or disables; IPv6 pools SHALL NOT offer reverse DNS. The panel SHALL list pool IPs with their status (free, assigned, locked, reserved) and SHALL allow adding, editing, and removing individual IPs.

#### Scenario: Create IP pool
- **WHEN** an administrator adds an IP pool with a subnet and gateway
- **THEN** the pool appears and its IPs are listed as free

#### Scenario: Create IP group with nameservers and nodes
- **WHEN** an administrator adds an IP group with nameservers and associated nodes
- **THEN** the group stores the nameservers and node associations

#### Scenario: Reverse DNS toggle on IPv4 pool
- **WHEN** an administrator enables reverse DNS for an IPv4 pool
- **THEN** the pool reports reverse DNS enabled and its reverse zone is published as defined by the `dns` capability

#### Scenario: IPv6 pool has no reverse DNS
- **WHEN** an administrator enables reverse DNS for an IPv6 pool
- **THEN** the response is 422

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

### Requirement: IP assignment to servers
The panel SHALL allocate a free IP from the pool to a server on creation and SHALL release it on deletion. A server's IPs SHALL be listed with their pool and primary flag. Moving a server to another node SHALL reallocate from the destination node's pools. Allocating an address, releasing it, and reallocating it during a move SHALL update its reverse DNS PTR record as defined by the `dns` capability, and a DNS backend failure SHALL NOT fail the allocation, release, or move.

#### Scenario: IP allocated on create
- **WHEN** a server is created on a node with a free IP
- **THEN** the server is assigned an IP from the node's pool

#### Scenario: IP released on delete
- **WHEN** a server is deleted
- **THEN** its IPs return to the pool as free

#### Scenario: No free IP refuses create
- **WHEN** a server is created on a node with no free IP
- **THEN** the response is 409

#### Scenario: Allocation updates reverse DNS
- **WHEN** an address in a pool with reverse DNS enabled is assigned to, released from, or reallocated for a server
- **THEN** its PTR record follows the assignment, release, or move as defined by the `dns` capability

#### Scenario: DNS outage does not fail allocation
- **WHEN** the DNS backend is unavailable while an address in a reverse-enabled pool is assigned or released
- **THEN** the IP operation succeeds and the PTR change is reconciled later

## ADDED Requirements

### Requirement: MAC anti-spoofing
A server SHALL have MAC anti-spoofing rules enabled or disabled, and disabling SHALL be recorded.

#### Scenario: Anti-spoofing disabled
- **WHEN** an administrator disables MAC anti-spoofing for a server
- **THEN** the server reports anti-spoofing disabled and the change is logged
