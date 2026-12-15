# Spec Delta

## Purpose

The gRPC contract between the panel and the node agent: what each side can rely on when it opens the `agent.v1.NodeAgent` service.

## ADDED Requirements

### Requirement: The agent serves the protocol over mTLS
The agent SHALL serve the `NodeAgent` service, health checking, and reflection, and SHALL accept connections only from clients presenting a certificate from the panel's certificate authority. A client without a valid certificate SHALL be rejected.

#### Scenario: mTLS client accepted
- **WHEN** a client with a certificate from the panel's authority connects and calls node information
- **THEN** the agent answers with the node's identity

#### Scenario: Unauthenticated client rejected
- **WHEN** a client without a valid certificate connects
- **THEN** the connection is rejected before any service call is answered

### Requirement: Dispatch by instance kind
The agent SHALL route each instance operation to the provider registered for that instance's kind. An operation for a kind no registered provider serves SHALL fail with an error naming the kind.

#### Scenario: Mock provider answers
- **WHEN** a creation is requested for a kind the mock provider serves
- **THEN** the request goes to the mock provider and its progress is streamed back

#### Scenario: Unsupported kind rejected
- **WHEN** an operation is requested for a kind no provider serves
- **THEN** the agent answers with an error naming the unsupported kind

### Requirement: Mock provider behavior
The mock provider SHALL simulate provisioning with streamed progress and succeed; on success it reports status running, emits stats periodically on a stats stream, and echoes console input back as console output.

#### Scenario: Mock provisioning succeeds
- **WHEN** the mock provider creates an instance
- **THEN** progress messages are followed by success and an assigned provider id

#### Scenario: Mock console echoes
- **WHEN** console input is sent to a mock instance
- **THEN** the same text comes back as console output
