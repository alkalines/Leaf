# Spec Delta

## MODIFIED Requirements

### Requirement: Network management screen

The admin Network screen SHALL manage IP groups and IPv6 subnets as stacked `ResourceTable` sections without page-level tabs. Both SHALL carry name, network CIDR, gateway, netmask derived from the CIDR, at most two DNS nameservers, associated nodes, and associated node groups; IPv6 subnets SHALL also carry a mode of individual addresses, router subnets, or both. Nodes and node groups SHALL use multi-value chip inputs instead of typed ids, and IP groups SHALL NOT carry server group associations.

#### Scenario: Network sections are visible
- **WHEN** an administrator opens Network
- **THEN** IP Groups and IPv6 subnets appear without a tab bar, and no VPCs, security groups, or DNS sections appear

#### Scenario: IP group form selects nodes and node groups with chips
- **WHEN** an administrator opens Add IP group
- **THEN** nodes and node groups are multi-value chip inputs, no server group field renders, and the request carries node and node group ids

#### Scenario: IPv6 subnet form has the same fields
- **WHEN** an administrator opens Add IPv6 subnet
- **THEN** name, CIDR, gateway, nameservers, nodes, and node groups are offered with the same chip inputs plus the subnet mode, and the IPv6 table shows netmask, mode, nameservers, nodes, and node groups

#### Scenario: Removed network features are not requested
- **WHEN** an administrator opens Network
- **THEN** the screen makes no requests to DNS, VPC, security-group, or reverse DNS endpoints

#### Scenario: Old DNS path redirects
- **WHEN** an administrator opens `/admin/dns`
- **THEN** the interface redirects to `/admin/network`

### Requirement: IPv6 subnet sheet

The Add and Edit IPv6 subnet sheet SHALL carry the same fields as an IP group plus a mode select with individual addresses as the default, and SHALL show the subnet's allocated addresses and router prefixes read-only. For a router or mixed subnet, the sheet SHALL offer granting a router prefix to a server.

#### Scenario: IPv6 subnet sheet shows allocated addresses
- **WHEN** an administrator opens Edit on an IPv6 subnet
- **THEN** the sheet shows the subnet's allocated addresses and router prefixes read-only

#### Scenario: IPv6 subnet sheet selects a mode
- **WHEN** an administrator creates an IPv6 subnet
- **THEN** the mode defaults to individual addresses and the request carries the selected mode

#### Scenario: IPv6 subnet sheet grants a router prefix
- **WHEN** an administrator grants a router prefix on a router or mixed subnet to a chosen server
- **THEN** the sheet calls the router-prefix endpoint and shows the new prefix after the list refreshes
