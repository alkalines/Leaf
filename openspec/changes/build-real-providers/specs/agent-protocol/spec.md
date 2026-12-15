# Spec Delta

## Purpose

The gRPC contract between the panel and the node agent: what each side can rely on when it opens the `agent.v1.NodeAgent` service.

## ADDED Requirements

### Requirement: Incus hosts containers
For container instances, the agent SHALL create, delete, power, and report the status of instances in Incus, streaming provisioning progress and reporting the provider id of a created instance. A failing Incus operation SHALL surface as creation failure with the reason.

#### Scenario: Container created in Incus
- **WHEN** the panel requests creation of a container on the Incus provider
- **THEN** an Incus instance exists, progress was streamed, and the provider id refers to it

#### Scenario: Container stopped and started
- **WHEN** stop and start power actions run for a container
- **THEN** the Incus instance's state follows the actions

#### Scenario: Incus failure reported
- **WHEN** the Incus operation for a creation fails
- **THEN** the progress stream ends with failure and the Incus error text

### Requirement: Wings hosts game servers
For game instances, the agent SHALL manage servers through the Wings fork, and the fork SHALL get its configuration by calling the shim instead of a real panel, so a game server created through the panel is created in Wings and its lifecycle is managed there.

#### Scenario: Game server created through Wings
- **WHEN** the panel requests creation of a game server on the Wings provider
- **THEN** a server exists in Wings and its state is reported back to the panel

#### Scenario: Wings gets its configuration from the shim
- **WHEN** the Wings fork boots and fetches the servers it manages
- **THEN** it calls the shim and receives the configuration the agent was given over gRPC
