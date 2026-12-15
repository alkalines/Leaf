# Spec Delta

## Purpose

The gRPC contract between the panel and the node agent: what each side can rely on when it opens the `agent.v1.NodeAgent` service.

## ADDED Requirements

### Requirement: The pool reconnects to agents
The panel's connection to a node SHALL be established on first use and re-established after a failure, without restarting the panel. A gateway call made after the agent went away and came back SHALL succeed again.

#### Scenario: First call connects
- **WHEN** the panel makes its first gateway call to a node
- **THEN** a connection is established lazily and the call succeeds

#### Scenario: Call after agent restart
- **WHEN** the node agent restarts and the panel makes a gateway call
- **THEN** the pool re-establishes the connection and the call succeeds
