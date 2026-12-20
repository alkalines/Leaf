# Spec Delta

## MODIFIED Requirements

### Requirement: Network operations over the protocol

The protocol SHALL expose firewall rule application and removal, VPC subnet and tunnel configuration, IP allocation hooks for DHCP rebuild, and bandwidth metering reports for instances and nodes. Firewall application SHALL carry the instance kind, the public IPv4 address, the public IPv6 address, and any delegated IPv6 router prefix, and firewall state SHALL report the public IPv6 address, router prefix, and private IPv6 subnet and address.

#### Scenario: Firewall rules applied
- **WHEN** the panel sends firewall rules for a server
- **THEN** the node applies them and reports success

#### Scenario: IPv6 mapping carried over the protocol
- **WHEN** the panel sends firewall rules for a server with a public IPv6 address or delegated router prefix
- **THEN** the node receives the IPv6 values and reports the private IPv6 subnet and address in the firewall state

#### Scenario: Bandwidth metering reported
- **WHEN** the panel requests a node's bandwidth metering
- **THEN** per-instance usage counters are returned
