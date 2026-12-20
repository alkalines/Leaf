# Spec Delta

## ADDED Requirements

### Requirement: Node exporter runs alongside the agent
The node runtime SHALL provide node_exporter to the agent so the node container and `just agent-real` can collect node-exporter metrics without a host installation. The agent SHALL reach node_exporter over loopback and SHALL enable a textfile collector directory used for GPU metrics. When node_exporter is absent or cannot start, the node runtime SHALL report that node_exporter is unavailable and what still works rather than failing the agent or other node operations.

#### Scenario: Node exporter reachable in container
- **WHEN** the node container is up and the agent runs
- **THEN** node_exporter answers on loopback and the agent collects node-exporter metrics

#### Scenario: GPU textfile directory available
- **WHEN** the node runtime starts node_exporter
- **THEN** its textfile collector directory exists and is writable by the agent

#### Scenario: Missing node_exporter degrades clearly
- **WHEN** the node runtime cannot start or find node_exporter
- **THEN** it reports node_exporter as unavailable with the reason and states that basic node operations still work
