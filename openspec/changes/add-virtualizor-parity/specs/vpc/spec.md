# Spec Delta

## Purpose

Isolated private networks that connect servers across one or more nodes.

## ADDED Requirements

### Requirement: Virtual private clouds
A user with VPC permission or an administrator SHALL create, list, edit, and delete VPCs within a server group. A VPC SHALL carry a name, a server group, and one or more subnets. A VPC name SHALL be unique per user within its server group. Deleting a VPC SHALL remove its subnets and tunnels and SHALL be refused while servers are attached.

#### Scenario: Create VPC
- **WHEN** a user creates a VPC with a name in a server group
- **THEN** the VPC appears with no subnets

#### Scenario: Duplicate name refused
- **WHEN** a user creates a second VPC with the same name in the same group
- **THEN** the response is 409

#### Scenario: Delete VPC with servers refused
- **WHEN** a user deletes a VPC that has attached servers
- **THEN** the response is 409

### Requirement: VPC subnets
A user SHALL add and delete subnets in a VPC with a CIDR, gateway, and optional DHCP settings. Adding a subnet SHALL validate the CIDR and reject overlap with existing subnets. A subnet with attached servers SHALL NOT be deleted.

#### Scenario: Add subnet
- **WHEN** a user adds a subnet with a valid CIDR
- **THEN** the subnet appears with its available IP range

#### Scenario: Overlapping CIDR refused
- **WHEN** a user adds a subnet overlapping an existing one
- **THEN** the response is 422

#### Scenario: Delete subnet with servers refused
- **WHEN** a user deletes a subnet that has servers attached
- **THEN** the response is 409

### Requirement: Server attachment
A user SHALL attach a server to a VPC subnet and detach it. Attaching SHALL allocate a VPC IP from the subnet. Detaching SHALL release the VPC IP.

#### Scenario: Attach server
- **WHEN** the owner attaches a server to a VPC subnet
- **THEN** the server receives a VPC IP and reports the attachment

#### Scenario: Detach server
- **WHEN** the owner detaches a server from a subnet
- **THEN** the VPC IP is released and the server reports no attachment

### Requirement: Security groups
A user or administrator SHALL create security groups with ingress and egress rules (CIDR, protocol, port range) and assign them to servers. A security group assigned to a server SHALL NOT be deleted until unassigned.

#### Scenario: Create security group
- **WHEN** a user creates a security group with an allow rule
- **THEN** the group appears with the rule

#### Scenario: Assign to server
- **WHEN** the owner assigns a security group to a server
- **THEN** the server reports the group and its rules apply

#### Scenario: Delete assigned group refused
- **WHEN** a user deletes a security group assigned to a server
- **THEN** the response is 409

### Requirement: NAT gateways
A user SHALL enable, edit, and disable a NAT gateway on a VPC subnet, and the panel SHALL report traffic counters for it.

#### Scenario: Enable NAT gateway
- **WHEN** a user enables a NAT gateway on a subnet
- **THEN** the gateway appears active and traffic counters are reported

#### Scenario: Disable NAT gateway
- **WHEN** a user disables the gateway
- **THEN** the gateway is inactive

### Requirement: VPC peering
A user or administrator SHALL request peering between two VPCs, including across server groups when allowed, and the target side SHALL accept or reject it. Activating peering SHALL establish tunnels; deactivating SHALL tear them down. Peering SHALL NOT be deleted while servers are cross-attached through it.

#### Scenario: Peering request and accept
- **WHEN** a user requests peering and the target accepts
- **THEN** the peering becomes active and tunnels are established

#### Scenario: Reject peering
- **WHEN** the target rejects the request
- **THEN** the peering is rejected and no tunnels exist

#### Scenario: Delete active peering refused
- **WHEN** a user deletes peering with cross-attached servers
- **THEN** the response is 409

### Requirement: VPC network monitor
The panel SHALL show VPC network topology with subnets, attached servers, and peering tunnels.

#### Scenario: Monitor shows attachments
- **WHEN** a user opens the VPC network monitor
- **THEN** subnets, attached servers, and tunnels appear
