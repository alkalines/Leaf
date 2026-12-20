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
An administrator SHALL apply an administrator firewall plan to a server, and a user SHALL apply an end-user firewall plan. Applying SHALL push the rules to the node. Removing SHALL clear the rules. A user SHALL NOT apply an administrator plan.

#### Scenario: Apply plan
- **WHEN** an administrator applies a firewall plan to a server
- **THEN** the node receives the rules and the server reports the plan

#### Scenario: End-user plan only by user
- **WHEN** a user tries to apply an administrator firewall plan
- **THEN** the response is 403

### Requirement: Server firewall
An administrator SHALL view and manage server-level firewall rules on a node and SHALL enable or disable the node's firewall. Rules SHALL support bulk application to multiple servers.

#### Scenario: View node rules
- **WHEN** an administrator opens the server firewall
- **THEN** the node's current rules appear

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
