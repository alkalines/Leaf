# Spec Delta

## Purpose

Compute nodes that host server instances and run the panel's agent.

## ADDED Requirements

### Requirement: Node identity
Every node SHALL have a unique id, a name, an address made of a hostname and a gRPC port, a location label, and a connection status drawn from a fixed set. An id, name, hostname, and port are required; a status outside the fixed set SHALL be rejected.

#### Scenario: Node record fields
- **WHEN** a node is created
- **THEN** it carries id, name, hostname, gRPC port, location, and status

#### Scenario: Unknown status rejected
- **WHEN** a node status value outside the fixed set is used
- **THEN** building or updating the node fails with a validation error

### Requirement: Node liveness tracking
A node SHALL record a last-seen timestamp, updated whenever the node reports to the panel, and MAY record the fingerprint of the certificate it presents. Before the first report the last-seen timestamp is absent.

#### Scenario: First report stamps liveness
- **WHEN** a node that has never reported sends its first report
- **THEN** its last-seen timestamp changes from absent to the report time

#### Scenario: Later report refreshes liveness
- **WHEN** a node reports again after an earlier report
- **THEN** its last-seen timestamp is replaced with the newer report time
