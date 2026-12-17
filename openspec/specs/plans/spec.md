# Plans Specification

## Purpose

Reusable resource and feature bundles that servers and users are placed on.

## Requirements

### Requirement: VPS plans
An administrator SHALL manage VPS plans with a name, virtualization kind, resources (cores, guaranteed and burst memory, swap, disk, bandwidth, network speeds), features (ISO, rescue, self-shutdown, rebuild, VPC, CPU threshold, topology, VNC keymap, IOPS and byte limits, recipes), the OS reinstall limit, and pricing metadata where set. Creating a server from a plan SHALL apply its limits. A plan in use SHALL NOT be deleted. Plan names SHALL be unique.

#### Scenario: Create plan
- **WHEN** an administrator creates a plan with 2 cores and 4 GB
- **THEN** it appears and can be selected at server creation

#### Scenario: Delete plan in use refused
- **WHEN** an administrator deletes a plan referenced by servers
- **THEN** the response is 409

#### Scenario: Missing plan fields rejected
- **WHEN** an administrator creates a plan without a virtualization kind, cores, memory, disk, or bandwidth
- **THEN** the response is 422

#### Scenario: Invalid topology rejected
- **WHEN** an administrator creates a plan with a CPU topology value of zero
- **THEN** the response is 422

#### Scenario: Duplicate plan name refused
- **WHEN** an administrator creates a plan with an existing name
- **THEN** the response is 409

### Requirement: User plans
An administrator SHALL manage user plans that cap a user's total resource usage and feature access (number of servers, total RAM, disk, bandwidth, backups, VPCs, IPv4, IPv6, internal IPs) and define the account type. A user exceeding the plan SHALL be refused with 409. A user plan SHALL require a name and account type.

#### Scenario: Server count cap
- **WHEN** a user at their server limit creates another
- **THEN** the response is 409

#### Scenario: RAM cap
- **WHEN** a user's total server memory reaches the plan cap
- **THEN** creating a server that exceeds it is refused with 409

#### Scenario: Missing user plan fields rejected
- **WHEN** an administrator creates a user plan without a name or account type
- **THEN** the response is 422

### Requirement: DNS, backup, and firewall plans
An administrator SHALL manage DNS plans (zone and record limits), backup plans (count, rotation, frequency, destinations), and firewall plans (rule sets assignable to servers), as described in their capabilities. The plans capability SHALL define the shared rules: unique names, validation of limits, and deletion guards when in use.

#### Scenario: Plan name unique
- **WHEN** an administrator creates a plan with an existing name
- **THEN** the response is 409

### Requirement: Plan assignment and visibility
A user SHALL be placed on a user plan by an administrator and SHALL see the plans available to them at server creation. Changing a user's plan SHALL apply the new caps to subsequent operations.

#### Scenario: User sees available plans
- **WHEN** a user opens the creation dialog
- **THEN** only plans allowed for their user plan appear

#### Scenario: Plan change applies to new operations
- **WHEN** an administrator lowers a user's server cap
- **THEN** further creations beyond the cap are refused
