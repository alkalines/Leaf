# Spec Delta

## ADDED Requirements

### Requirement: UFW is available to the node agent
The node runtime SHALL install UFW so the node agent can manage the host firewall inside the node container and under `just agent-real`. When UFW is missing or cannot be used, the agent SHALL report the node firewall as unavailable with the reason and keep other node operations working.

#### Scenario: UFW available in the node container
- **WHEN** the node container is up and the agent runs
- **THEN** UFW is installed and the agent reads the node firewall state

#### Scenario: Missing UFW degrades clearly
- **WHEN** the host has no usable UFW
- **THEN** the agent reports the node firewall unavailable with the reason and other node operations still work
