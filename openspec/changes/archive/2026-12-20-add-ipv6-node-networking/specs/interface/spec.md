# Spec Delta

## ADDED Requirements

### Requirement: IPv6 subnet mode and router prefix controls

The IPv6 subnet sheet SHALL present the subnet mode as a single choice field using the shared select primitive, defaulting to individual addresses, and SHALL show allocated addresses and delegated router prefixes read-only in the sheet's table. For router or mixed subnets the sheet SHALL offer granting a router prefix to a chosen server through a neutral action, and the Network table SHALL show each subnet's mode.

#### Scenario: Subnet mode defaults to individual addresses

- **WHEN** an administrator opens Add IPv6 subnet
- **THEN** the mode select shows individual addresses and the request carries that mode

#### Scenario: Mixed subnet shows and grants router prefixes

- **WHEN** an administrator opens Edit on a mixed-mode IPv6 subnet
- **THEN** the sheet lists its allocated router prefixes, offers a server select, and grants a prefix to the selected server through the router-prefix endpoint
