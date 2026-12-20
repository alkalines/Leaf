# Spec Delta

## ADDED Requirements

### Requirement: Node firewall over the protocol
The `NodeAgent` service SHALL expose mTLS calls to read the node's host firewall state, replace its rules, and enable or disable it. State SHALL report UFW availability with a reason when unavailable, whether it is enabled, and ordered rules with action, protocol, source, destination, and ports. Failed applies SHALL restore the previous rules and enabled state; a node without UFW SHALL report unavailable and refuse changes.

#### Scenario: Firewall state read over the protocol
- **WHEN** the panel requests a node's firewall state from a connected agent
- **THEN** the agent answers with UFW availability, enabled state, and the current rules

#### Scenario: Rules replaced over the protocol
- **WHEN** the panel sends a complete rule list for the node
- **THEN** the agent applies the rules to UFW and answers with the resulting state

#### Scenario: Enable and disable over the protocol
- **WHEN** the panel asks the agent to enable or disable the node firewall
- **THEN** the agent changes UFW's enabled state and answers with the resulting state

#### Scenario: Failed apply rolls back over the protocol
- **WHEN** UFW fails while applying a rule list
- **THEN** the agent restores the previous rules and enabled state and returns an error

#### Scenario: UFW unavailable over the protocol
- **WHEN** the agent runs on a host without UFW
- **THEN** the state call reports the firewall unavailable with the reason and changes return an unavailable error

#### Scenario: mTLS applies to node firewall calls
- **WHEN** a client without a valid certificate attempts a node firewall call
- **THEN** the connection is rejected before the call is answered

#### Scenario: Mock agent firewall
- **WHEN** the panel calls the node firewall calls against the mock agent
- **THEN** it receives deterministic state and changes
