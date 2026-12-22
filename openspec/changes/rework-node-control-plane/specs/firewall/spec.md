# Spec Delta

## ADDED Requirements

### Requirement: Firewall state reported by the node

The node SHALL report its firewall state in the status snapshot: for each instance whether filtering is enabled or bypassed, its public addresses, the rules it applied, and its active dynamic mappings. The panel SHALL show the state the node reports rather than the rules it last sent.

#### Scenario: Instance firewall state in the snapshot

- **WHEN** the panel reads a node's status
- **THEN** each instance's firewall state, public addresses, applied rules, and active mappings appear

#### Scenario: Expired mapping disappears

- **WHEN** a dynamic mapping's lease expires
- **THEN** the next snapshot omits that mapping

#### Scenario: Unavailable firewall reported

- **WHEN** the node has no usable `nft`
- **THEN** the snapshot reports the instance firewall unavailable with the reason

## MODIFIED Requirements

### Requirement: Apply firewall to server

An administrator SHALL apply an administrator firewall plan to a server, and a user SHALL apply an end-user firewall plan. Applying SHALL push the rules to the node through the control endpoint and the server SHALL report the state the node reports for it. Removing SHALL clear the rules. A user SHALL NOT apply an administrator plan.

#### Scenario: Apply plan

- **WHEN** an administrator applies a firewall plan to a server
- **THEN** the node receives the rules, applies them, and the server reports the plan and the node's firewall state

#### Scenario: End-user plan only by user

- **WHEN** a user tries to apply an administrator firewall plan
- **THEN** the response is 403
