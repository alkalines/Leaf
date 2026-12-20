# Spec Delta

## MODIFIED Requirements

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

## ADDED Requirements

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
