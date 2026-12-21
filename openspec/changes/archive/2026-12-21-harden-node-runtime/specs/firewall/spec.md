# Spec Delta

## ADDED Requirements

### Requirement: Firewall executor

Firewall changes SHALL be applied by a dedicated firewall executor with `CAP_NET_ADMIN` only, in the host network namespace, through validated desired-state operations. The executor SHALL reject arbitrary nft scripts, apply atomically with snapshot and rollback, and preserve last-known-good filtering while refusing new exposure when enforcement is unavailable.

#### Scenario: Validated desired-state operation applied

- **WHEN** the node runtime sends a validated firewall desired-state operation
- **THEN** the executor applies it atomically to the host nftables table

#### Scenario: Arbitrary nft script rejected

- **WHEN** a caller sends raw nftables script text instead of a desired-state operation
- **THEN** the executor rejects the request

#### Scenario: Failed apply rolls back

- **WHEN** a firewall change fails after snapshot
- **THEN** the executor restores the previous table and reports the failure

#### Scenario: Unavailable executor fails closed

- **WHEN** the firewall executor is unavailable
- **THEN** existing filtering is preserved and new exposure is refused

### Requirement: Firewall configuration from node config

The node firewall SHALL take its uplink, subnets, and feature settings from the node configuration and apply changes with the firewall step last. A failed firewall apply SHALL keep existing filtering and refuse new exposure.

#### Scenario: Configured uplink applied

- **WHEN** the node configuration sets the firewall uplink
- **THEN** the firewall executor source-NATs through that interface

#### Scenario: Configuration change hot reloads

- **WHEN** the panel changes the firewall feature settings in a valid revision
- **THEN** the executor applies them without restarting the agent

#### Scenario: Failed apply preserves filtering

- **WHEN** the firewall step fails during configuration apply
- **THEN** the previous filtering stays in place and new exposure is refused
