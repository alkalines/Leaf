# Spec Delta

## ADDED Requirements

### Requirement: Per-instance private IPv6 networks

Every instance SHALL own a fixed private IPv6 `/64` derived from its kind and provider id, alongside its private IPv4 `/24`, with gateway `::1` and instance address `::2`. Incus bridges and Wings Docker bridges SHALL be created with that private IPv6 subnet and IPv6 NAT disabled so public IPv6 addresses never appear on instance interfaces.

#### Scenario: Incus bridge carries the private IPv6 subnet
- **WHEN** the agent creates an Incus instance
- **THEN** its per-instance bridge is configured with the derived private IPv6 gateway and `/64`, IPv6 NAT disabled, and a DHCPv6 range pinned to the instance address

#### Scenario: Docker bridge carries the private IPv6 subnet
- **WHEN** the agent creates a game container bridge
- **THEN** Docker creates the bridge with the derived private IPv6 subnet and gateway

#### Scenario: Private IPv6 collides like IPv4
- **WHEN** two instances derive the same private subnet
- **THEN** the node firewall refuses the second registration with a validation error
