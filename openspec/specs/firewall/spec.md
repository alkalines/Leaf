# Firewall Specification

## Purpose

Filtering network traffic to servers with reusable rule sets and node-level policies.

## Requirements

### Requirement: Firewall plans
An administrator SHALL manage administrator firewall plans and end-user firewall plans. A plan SHALL carry a unique name per owner, a default policy, and an ordered list of rules with direction, action (accept or drop), protocol, source address, and port range. A plan in use by a server SHALL NOT be deleted. A plan without a name SHALL be rejected, and saving a plan without rules SHALL be rejected when the plan is submitted for saving.

#### Scenario: Create firewall plan
- **WHEN** an administrator creates a plan with an allow rule on port 22
- **THEN** the plan appears with the rule

#### Scenario: Delete plan in use refused
- **WHEN** an administrator deletes a plan assigned to a server
- **THEN** the response is 409

#### Scenario: Duplicate plan name refused
- **WHEN** an administrator creates a plan with a name already in use for that owner
- **THEN** the response is 409

#### Scenario: Missing plan name rejected
- **WHEN** an administrator creates a plan without a name
- **THEN** the response is 422

#### Scenario: Plan without rules rejected
- **WHEN** an administrator saves a plan that has no rules
- **THEN** the response is 422

### Requirement: Apply firewall to server

An administrator SHALL apply an administrator firewall plan to a server, and a user SHALL apply an end-user firewall plan. Applying SHALL push the rules and the server's public ports to the node through the control endpoint and the server SHALL report the state the node reports for it. Removing SHALL clear the rules. A user SHALL NOT apply an administrator plan.

#### Scenario: Apply plan

- **WHEN** an administrator applies a firewall plan to a server
- **THEN** the node receives the rules, applies them, and the server reports the plan and the node's firewall state

#### Scenario: End-user plan only by user

- **WHEN** a user tries to apply an administrator firewall plan
- **THEN** the response is 403

### Requirement: Server firewall

An administrator SHALL view and manage server-level firewall rules on a node through the existing server firewall endpoints. Replacing rules SHALL enable filtering for the server; disabling the server firewall SHALL put it in bypass mode so traffic flows through. Rules SHALL support allow and deny actions with protocol, source, destination, and port or port range, and SHALL support bulk application to multiple servers.

#### Scenario: View node rules

- **WHEN** an administrator opens the server firewall
- **THEN** the server's current rules appear

#### Scenario: View server rules

- **WHEN** an administrator opens the server firewall
- **THEN** the server's current rules appear

#### Scenario: Allow a port through the public address

- **WHEN** an administrator adds an allow rule for TCP port 3389 to a VM with an assigned public address
- **THEN** the node firewall forwards the public address's TCP port 3389 to the VM's private address and blocks other inbound ports

#### Scenario: Disable the server firewall

- **WHEN** an administrator disables the server firewall
- **THEN** the server's rules are cleared and its node firewall enters bypass mode so all traffic between its public address and private address passes

#### Scenario: Bulk apply

- **WHEN** an administrator applies rules to several servers
- **THEN** each server reports the applied rules

### Requirement: CSF and native firewall
Where the node runs CSF or a native firewall, the panel SHALL expose its status and allow enabling, disabling, and reloading it. Unsupported nodes SHALL report the firewall as unavailable.

#### Scenario: CSF status read
- **WHEN** an administrator opens CSF on a node running CSF
- **THEN** its status and controls appear

#### Scenario: Unsupported node
- **WHEN** an administrator opens CSF on a node without CSF
- **THEN** the panel reports it as unavailable

### Requirement: IPv6 instance address NAT

The node firewall SHALL own an instance's public IPv6 address and SHALL NOT attach it to the instance interface. It SHALL forward allowed ports on the public IPv6 address to the instance's private IPv6 address, drop other inbound ports while filtering is enabled, pass all ports in bypass mode, and source-NAT the instance's private IPv6 egress to the public IPv6 address.

#### Scenario: IPv6 egress reports the public address
- **WHEN** an instance sends IPv6 traffic to an external address
- **THEN** the node source-NATs the traffic to the instance's public IPv6 address and the response returns to the instance

#### Scenario: IPv6 default deny blocks unlisted ports
- **WHEN** an instance firewall is enabled with only TCP port 3389 allowed
- **THEN** TCP 3389 reaches the instance over IPv6 and an unlisted port such as 22 does not

#### Scenario: IPv6 bypass passes all ports
- **WHEN** an instance firewall is disabled
- **THEN** a connection to any port on its public IPv6 address reaches the instance

### Requirement: IPv6 routed router prefixes

The node firewall SHALL forward traffic addressed to a delegated router prefix to the instance's private IPv6 address and SHALL allow egress sourced from the delegated prefix without source NAT, so clients behind the instance keep their public prefix addresses. Delegated-prefix traffic SHALL bypass the instance's per-port rules, while the instance's own individual public IPv6 address keeps them.

#### Scenario: Prefix traffic reaches the instance
- **WHEN** an external host connects to any address in an instance's delegated prefix
- **THEN** the node forwards the connection to the instance's private IPv6 address

#### Scenario: Prefix egress keeps client addresses
- **WHEN** a client behind the instance's router sends IPv6 traffic to an external address
- **THEN** the node forwards it with the client's public prefix source address and returns the reply to the instance

#### Scenario: Prefix is removed with the instance
- **WHEN** an instance with a delegated prefix is removed from the node
- **THEN** its prefix forwarding entries are removed

### Requirement: IPv6 tenant isolation and host protection

The node firewall SHALL drop traffic between instance private IPv6 subnets regardless of either instance's firewall state, and SHALL drop new traffic from instance private IPv6 subnets to host-local services except DHCPv6, DNS, and neighbor discovery to the instance's own gateway. It SHALL also drop new traffic addressed to a public IPv6 address or delegated prefix owned by the node unless it belongs to an instance mapping.

#### Scenario: Instances cannot reach each other over IPv6
- **WHEN** one instance opens an IPv6 connection to another instance's private IPv6 address
- **THEN** the node drops the packet before any per-instance allow rule

#### Scenario: Instance cannot reach host services over IPv6
- **WHEN** an instance opens a new IPv6 connection to a host-local service through its gateway
- **THEN** the node drops it while DHCPv6, DNS, and neighbor discovery to the instance's own gateway still work

#### Scenario: Owned public IPv6 addresses are not reachable on node services
- **WHEN** new inbound IPv6 traffic targets an instance public address without a matching mapping
- **THEN** the node drops it instead of delivering it to a node management service

### Requirement: IPv6 firewall rule matching

Firewall rules SHALL accept an IPv6 address or CIDR as source or destination. A rule with an IPv4 match SHALL apply only to IPv4 traffic, a rule with an IPv6 match only to IPv6 traffic, and a rule with `any` source and destination to both. An ICMP rule SHALL match `icmp` for IPv4 and `icmpv6` for IPv6.

#### Scenario: IPv6 rule filters IPv6 traffic
- **WHEN** an administrator adds an allow rule with an IPv6 source and a port
- **THEN** the node renders the rule in the IPv6 forward rules and accepts matching IPv6 traffic on the allowed port

#### Scenario: IPv4 rule does not match IPv6 traffic
- **WHEN** an instance has an allow rule whose source is an IPv4 CIDR
- **THEN** the node does not apply that rule to IPv6 traffic

### Requirement: Instance firewall with public-IP NAT

The node firewall SHALL own the public addresses assigned to instances and SHALL NOT attach them directly to instance interfaces. With filtering enabled, inbound traffic SHALL be forwarded only for matching allow rules and dynamic mappings, deny rules SHALL be evaluated before allow rules, other inbound traffic SHALL be dropped, and outbound traffic SHALL be source-NATed to the public address.

#### Scenario: Egress reports the public address

- **WHEN** an instance sends a request to an external address such as `myip.com`
- **THEN** the node source-NATs the traffic to the instance's public address and the response returns to the instance

#### Scenario: Default deny blocks unlisted ports

- **WHEN** an instance firewall is enabled with only port 3389 allowed
- **THEN** TCP 3389 reaches the instance and an unlisted port such as 22 does not

#### Scenario: Deny rule wins over allow

- **WHEN** an instance has a deny rule and an allow rule matching the same port
- **THEN** the deny rule is emitted first and the traffic is dropped

#### Scenario: Public addresses are not reachable on node services

- **WHEN** new inbound traffic targets an instance public address without a matching instance mapping
- **THEN** the node drops it instead of delivering it to a node management service

### Requirement: Firewall bypass mode

Disabling an instance firewall SHALL place that instance in bypass mode: the node forwards all traffic between its public address and its private address and accepts forwarding for its subnet, while still source-NATing egress to the public address. Bypass SHALL NOT allow instance-to-instance traffic or new instance-to-host traffic. Removing an instance SHALL remove its networks, rules, mappings, and public-address NAT entries.

#### Scenario: Disabled firewall passes all ports

- **WHEN** an instance firewall is disabled
- **THEN** a connection to any port on its public address reaches the instance and the node does not filter its forwarding

#### Scenario: Removing an instance clears its firewall state

- **WHEN** an instance is deleted from the node
- **THEN** its private subnet, public-address NAT entries, rules, and dynamic mappings are removed

### Requirement: Tenant isolation

The node firewall SHALL isolate every instance subnet from every other instance subnet regardless of whether either instance's firewall is enabled or bypassed. It SHALL also drop new traffic from an instance subnet to host-local services, allowing only DHCP and DNS to the instance's own gateway, so an instance cannot reach management or internal services through private addresses or the host gateway.

#### Scenario: Instance cannot reach another instance

- **WHEN** one VM opens a connection to another instance's private address or port
- **THEN** the node drops the forwarded packet before any per-instance allow rule, even if the destination instance's firewall is disabled

#### Scenario: Instance cannot reach host services

- **WHEN** an instance opens a connection to a host-local service through its gateway or another private host address
- **THEN** the node drops the new connection, while DHCP and DNS to the instance's own gateway still work

### Requirement: Dynamic port mappings and UPnP

The node SHALL accept temporary port mappings for an instance from its private address through a UPnP IGD responder. A mapping SHALL name a protocol (TCP or UDP), public port, private port, and TTL; the node SHALL clamp the TTL, reject mappings from addresses that do not belong to an instance, reject attempts to map another instance's public address, and remove expired mappings. Dynamic mappings SHALL be applied only while the instance firewall is enabled.

#### Scenario: Instance requests a mapping

- **WHEN** an instance at its private address sends a valid `AddPortMapping` request for TCP port 25565 with a TTL
- **THEN** the node forwards the instance's public address TCP port 25565 to the instance's private port and removes the mapping when the TTL expires

#### Scenario: Foreign source refused

- **WHEN** a request arrives from an address that is not an instance private address
- **THEN** the UPnP responder refuses the mapping and the firewall state is unchanged

#### Scenario: Mapping another public address refused

- **WHEN** an instance requests a mapping on a public address that is not assigned to it
- **THEN** the responder refuses the request and records no mapping

#### Scenario: Mapping ignored while firewall is disabled

- **WHEN** an instance firewall is disabled and the instance requests a UPnP mapping
- **THEN** the firewall stays in bypass mode and no separate mapping rule is added

### Requirement: Dedicated IP container single-port passthrough

A container with a dedicated public address SHALL receive a single-port passthrough to its private address while its firewall is enabled, and other inbound ports SHALL remain blocked unless explicitly allowed.

#### Scenario: Dedicated container port forwarded

- **WHEN** a dedicated-IP container has an allow rule for one TCP port
- **THEN** only that port on its public address reaches the container's private address

### Requirement: Agent-backed server firewall

Server firewall changes SHALL reach the node through the agent protocol carrying the instance kind and the server's assigned public address. The node SHALL derive the instance's private network from the kind and provider id and apply the firewall through its nftables manager. When the node firewall is unavailable or the node is unreachable, the panel SHALL surface the failure and SHALL NOT save the rules as applied.

#### Scenario: Rules reach the node firewall

- **WHEN** an administrator replaces a server's firewall rules
- **THEN** the agent receives the rules, kind, and public address and applies them to the nftables table

#### Scenario: Node firewall unavailable

- **WHEN** the node's `nft` is missing or cannot be used
- **THEN** the panel receives an unavailable failure and the server firewall record is not updated as applied

### Requirement: Firewall state reported by the node

The node SHALL report its firewall state in the status snapshot: for each instance whether filtering is enabled or bypassed, its public addresses, its forwarded public ports, the rules it applied, and its active dynamic mappings. The panel SHALL show the state the node reports rather than the rules it last sent.

#### Scenario: Instance firewall state in the snapshot

- **WHEN** the panel reads a node's status
- **THEN** each instance's firewall state, public addresses, forwarded ports, applied rules, and active mappings appear

#### Scenario: Expired mapping disappears

- **WHEN** a dynamic mapping's lease expires
- **THEN** the next snapshot omits that mapping

#### Scenario: Unavailable firewall reported

- **WHEN** the node has no usable `nft`
- **THEN** the snapshot reports the instance firewall unavailable with the reason

### Requirement: Node firewall owns public ports for every instance kind

The node firewall SHALL own an instance's public ports for every instance kind, including game containers. A game container SHALL run on its private bridge only and SHALL NOT publish host ports through Docker; its allocation ports SHALL be forwarded by the node firewall from its public address to its private address, with egress source-NATed to the public address.

#### Scenario: Game allocation forwarded through the firewall

- **WHEN** a game server has a TCP allocation on a public address
- **THEN** the node firewall forwards that public port to the container's private address and the container receives the connection

#### Scenario: Game container has no Docker host port bindings

- **WHEN** a game container is created with the node firewall owning ports
- **THEN** the container has no Docker host port mapping and is reachable only through the firewall

#### Scenario: Game egress uses the allocation address

- **WHEN** a game container sends traffic to an external address
- **THEN** the node firewall source-NATs it to the server's public address and the reply returns to the container

#### Scenario: LAN host sees the public address

- **WHEN** a game container connects to a host on the uplink's LAN
- **THEN** the node source-NATs the connection to the instance's public address and the LAN host sees that address as the source

### Requirement: Allocations and rules in the firewall

An allocation SHALL be what opens a port for a game container, a plan rule SHALL add or restrict ports, and removing an allocation SHALL remove its forwarding. Unlisted ports SHALL stay denied while the instance's firewall is enabled.

#### Scenario: Unlisted port denied

- **WHEN** a game server's firewall is enabled and a client connects to a port that is not an allocation and has no allow rule
- **THEN** the node firewall drops the connection

#### Scenario: Allocation removed closes its port

- **WHEN** an administrator releases a game server's allocation
- **THEN** the node firewall removes that port's forwarding and the port no longer reaches the container

#### Scenario: Public address must reach the node

- **WHEN** an instance's public address is routed to the node or assigned to a host interface
- **THEN** the node firewall forwards its allowed ports to the instance and drops new traffic to the address that no forwarding entry matched, so host services are not reached on it
