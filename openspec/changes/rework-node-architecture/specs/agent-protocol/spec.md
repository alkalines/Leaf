# Spec Delta

## ADDED Requirements

### Requirement: Instance firewall protocol

The `agent.v1.NodeAgent` service SHALL carry instance firewall operations over mTLS. `ApplyFirewall` SHALL carry the provider id, kind, public address, and rules; `RemoveFirewall` SHALL enter bypass; `GetInstanceFirewall` SHALL return public and private addresses, enabled state, rules, and mappings. Invalid input SHALL return `INVALID_ARGUMENT`, an unavailable firewall `UNAVAILABLE`, and unsupported operations `UNIMPLEMENTED`.

#### Scenario: Apply firewall with public address

- **WHEN** the panel sends `ApplyFirewall` with a provider id, kind, public address, and rules
- **THEN** the agent applies the rules to the node nftables table and answers success

#### Scenario: Remove firewall enters bypass mode

- **WHEN** the panel sends `RemoveFirewall` for an instance
- **THEN** the agent puts the instance firewall in bypass mode and answers success

#### Scenario: Read firewall state

- **WHEN** the panel sends `GetInstanceFirewall` for an instance
- **THEN** the agent returns its public address, private subnet, private address, enabled state, rules, and active dynamic mappings

#### Scenario: Invalid rules rejected

- **WHEN** the panel sends a rule with an invalid port range or protocol
- **THEN** the agent rejects the request with `INVALID_ARGUMENT` before touching nftables

#### Scenario: Missing nft reported

- **WHEN** the node has no usable `nft`
- **THEN** applying a firewall returns an unavailable status with the reason and leaves the existing firewall state unchanged
