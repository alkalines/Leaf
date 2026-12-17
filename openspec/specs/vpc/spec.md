# VPC Specification

## Purpose

Isolated private networks that connect servers across one or more nodes.

## Requirements

### Requirement: Virtual private clouds
A user with VPC permission or an administrator SHALL create, list, edit, and delete VPCs within a server group. A VPC SHALL carry a name, server group, CIDR block, gateway inside the block, optional DNS servers, and subnets. A VPC name SHALL be 3 to 100 characters of letters, digits, spaces, hyphens, or underscores and unique per user within its group. A VPC with attached servers SHALL NOT be deleted.

#### Scenario: Create VPC
- **WHEN** a user creates a VPC with a name in a server group
- **THEN** the VPC appears with no subnets

#### Scenario: Duplicate name refused
- **WHEN** a user creates a second VPC with the same name in the same group
- **THEN** the response is 409

#### Scenario: Delete VPC with servers refused
- **WHEN** a user deletes a VPC that has attached servers
- **THEN** the response is 409

#### Scenario: Invalid name rejected
- **WHEN** a user creates a VPC with a one-character or malformed name
- **THEN** the response is 422

#### Scenario: Invalid CIDR rejected
- **WHEN** a user creates a VPC with a malformed CIDR block
- **THEN** the response is 422

#### Scenario: Gateway outside CIDR rejected
- **WHEN** a user creates a VPC whose gateway is outside its CIDR block
- **THEN** the response is 422

#### Scenario: Invalid DNS server rejected
- **WHEN** a user creates a VPC with an invalid DNS address
- **THEN** the response is 422

#### Scenario: Missing server group rejected
- **WHEN** a user creates a VPC without a server group
- **THEN** the response is 422

### Requirement: VPC subnets
A user SHALL add and delete subnets in a VPC with a CIDR, gateway, and optional DHCP range. Adding a subnet SHALL validate the CIDR and reject overlap with existing subnets. A subnet with attached servers SHALL NOT be deleted.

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

#### Scenario: Invalid subnet rejected
- **WHEN** the owner attaches a server to a subnet that does not exist or belongs to another user
- **THEN** the response is 422

### Requirement: Security groups
A user or administrator SHALL create security groups with ingress and egress rules (CIDR, protocol, port range) and assign them to servers. A security group assigned to a server SHALL NOT be deleted until unassigned. A security group SHALL belong to a VPC and require a name.

#### Scenario: Create security group
- **WHEN** a user creates a security group with an allow rule
- **THEN** the group appears with the rule

#### Scenario: Assign to server
- **WHEN** the owner assigns a security group to a server
- **THEN** the server reports the group and its rules apply

#### Scenario: Delete assigned group refused
- **WHEN** a user deletes a security group assigned to a server
- **THEN** the response is 409

#### Scenario: Missing group fields rejected
- **WHEN** a user creates a security group without a name or VPC
- **THEN** the response is 422

### Requirement: NAT gateways
A user SHALL enable, edit, and disable a NAT gateway on a VPC subnet with a public IP and optional bandwidth limit, and the panel SHALL report traffic counters for it. A VPC SHALL have at most one NAT gateway, and the public IP SHALL be valid.

#### Scenario: Enable NAT gateway
- **WHEN** a user enables a NAT gateway on a subnet
- **THEN** the gateway appears active and traffic counters are reported

#### Scenario: Disable NAT gateway
- **WHEN** a user disables the gateway
- **THEN** the gateway is inactive

#### Scenario: Invalid public IP rejected
- **WHEN** a user enables a NAT gateway with an invalid public IP
- **THEN** the response is 422

#### Scenario: Second NAT gateway refused
- **WHEN** a user enables a NAT gateway on a VPC that already has one
- **THEN** the response is 409

### Requirement: VPC peering
A user or administrator SHALL request peering between two VPCs, including across server groups when allowed, and the target SHALL accept or reject it. A peering SHALL be refused for the same VPC twice, an existing peering for the pair, overlapping CIDR ranges, or two VPCs in the same group already joined by VXLAN. Activating SHALL establish tunnels; deactivating SHALL tear them down. Cross-attached peering SHALL NOT be deleted.

#### Scenario: Peering request and accept
- **WHEN** a user requests peering and the target accepts
- **THEN** the peering becomes active and tunnels are established

#### Scenario: Reject peering
- **WHEN** the target rejects the request
- **THEN** the peering is rejected and no tunnels exist

#### Scenario: Delete active peering refused
- **WHEN** a user deletes peering with cross-attached servers
- **THEN** the response is 409

#### Scenario: Self peering refused
- **WHEN** a user requests peering of a VPC with itself
- **THEN** the response is 422

#### Scenario: Duplicate peering refused
- **WHEN** a user requests a peering already recorded for the pair
- **THEN** the response is 409

#### Scenario: Overlapping CIDR peering refused
- **WHEN** a user requests peering between VPCs with overlapping CIDR ranges
- **THEN** the response is 422

#### Scenario: Same-group peering refused
- **WHEN** both VPCs are in the same server group and already connected by VXLAN
- **THEN** the response is 422

### Requirement: VPC network monitor
The panel SHALL show VPC network topology with subnets, attached servers, and peering tunnels.

#### Scenario: Monitor shows attachments
- **WHEN** a user opens the VPC network monitor
- **THEN** subnets, attached servers, and tunnels appear
